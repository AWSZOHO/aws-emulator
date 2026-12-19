// SPDX-License-Identifier: CC0-1.0

//! The client-error surface of this service: WHICH refusal a request that
//! cannot be served earns, and in whose words, end to end over the wire (the
//! `Xray` harness in [`super::xray_wire`]).
//!
//! One rule per section, each asserted over a table whose rows differ along
//! what the rule generalises over rather than along the one request that showed
//! it:
//!
//! 1. A taggable resource is REGIONAL and its ARN carries the region it lives
//!    in, so an ARN naming any other region addresses a resource no call to this
//!    endpoint can reach: it is refused on the ARN alone — `InvalidRequestException`
//!    (400), in fixed words — BEFORE the resource is looked up, so the refusal
//!    is the same whether or not something stands behind the ARN. An ARN of
//!    THIS region that names nothing is the other class, and keeps the 404.
//!
//! 2. A retrieval is started for at most the trace ids one call may retrieve;
//!    a longer list is refused with the sentence that states the ceiling, and
//!    starts nothing.
//!
//! 3. The group listing serves every group in ONE answer, so it hands out no
//!    cursor and refuses ANY `NextToken` — for being a token at all rather than
//!    for not being one it issued.
//!
//! 4. The trace-graph read serves exactly ONE trace id; a list naming more is
//!    refused on its arity, before the ids are read and before any lookup.
//!
//! 5. A call that would leave a resource carrying more than the published
//!    per-resource maximum of user tags is refused with ONE fixed sentence,
//!    whatever operation carried the tags and however many of them there were.
//!
//! 6. A tag list past the bound the MODEL declares is the other class: AWS's
//!    validation envelope, quoting the list the request submitted — its elements
//!    in the order they were sent, each rendered as the structure it is.
//!
//! The expected sentences are spelled here rather than read off the service, so
//! each test pins the text instead of restating whatever the service produced.

use serde_json::{json, Value};

use service_com_amazonaws_xray_awsxray::state::{
    MAX_TAGS_PER_RESOURCE, MAX_TRACE_IDS_PER_RETRIEVAL,
};

use super::xray_wire::{array, root_document, trace_id, Answer, Xray, DEFAULT_REGION};

/// Now, in the epoch seconds every timestamp on this wire travels as.
fn now() -> f64 {
    service_com_amazonaws_xray_awsxray::state::now_epoch_seconds()
}

/// The refusal message of an answer, or the empty string.
fn said(answer: &Answer) -> &str {
    answer.message().unwrap_or_default()
}

/// One group, created in the harness's own region, and the `GroupARN` it was
/// minted with.
async fn create_group(xray: &Xray, name: &str) -> String {
    let created = xray
        .call(
            "/CreateGroup",
            &json!({"GroupName": name, "FilterExpression": "ok"}),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "creating {name:?} must succeed, got {created:?}"
    );
    created
        .get("Group")
        .get("GroupARN")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("CreateGroup must answer a GroupARN, got {created:?}"))
        .to_string()
}

/// `n` tags, each inside `TagKey` / `TagValue`'s own modelled `@length` and of
/// the documented character set, so the only rule a row can break is the one it
/// is about.
fn tag_list(n: usize) -> Vec<Value> {
    (0..n)
        .map(|index| json!({"Key": format!("team-{index:03}"), "Value": format!("value-{index:03}")}))
        .collect()
}

// =============================================================================
// 1. A tagging ARN naming another region
// =============================================================================

/// The refusal an ARN of another region earns: entirely fixed text.
const CROSS_REGION: &str = "Invalid ARN. Cross-region calls are not supported";

/// The three operations that resolve a `ResourceARN`
/// (`smithy_query(query="operation",operation="TagResource,UntagResource,
/// ListTagsForResource")`), each with the body that reaches its ARN check.
fn tagging_calls(arn: &str) -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "TagResource",
            "/TagResource",
            json!({"ResourceARN": arn, "Tags": [{"Key": "Stage", "Value": "Production"}]}),
        ),
        (
            "UntagResource",
            "/UntagResource",
            json!({"ResourceARN": arn, "TagKeys": ["Stage"]}),
        ),
        (
            "ListTagsForResource",
            "/ListTagsForResource",
            json!({"ResourceARN": arn}),
        ),
    ]
}

#[tokio::test]
async fn a_tagging_arn_of_another_region_is_refused_before_the_resource_is_looked_up() {
    let xray = Xray::new();
    // A group that EXISTS in the harness's region, so one row addresses a
    // resource that is really there through an ARN of another region: the
    // refusal cannot be coming from the lookup.
    let live = create_group(&xray, "regional").await;
    let elsewhere = live.replace(DEFAULT_REGION, "eu-west-1");
    assert_ne!(
        elsewhere, live,
        "the row must address another region than the call is signed for"
    );

    // Rows differ in HOW the ARN's region differs from the endpoint's: no region
    // at all, another region of the same partition, another partition, another
    // X-Ray resource type, another vendor's service, and the ARN of a group that
    // does exist here read in another region's spelling.
    let rows: Vec<(&str, String)> = vec![
        (
            "a group ARN carrying no region",
            "arn:aws:xray::000000000000:group/ggg/000000000000".to_string(),
        ),
        (
            "a group ARN of another region",
            "arn:aws:xray:eu-west-1:000000000000:group/absent/000000000000".to_string(),
        ),
        (
            "a group ARN of another partition's region",
            "arn:aws-cn:xray:cn-north-1:000000000000:group/absent/000000000000".to_string(),
        ),
        (
            "a sampling-rule ARN of another region",
            "arn:aws:xray:us-west-2:000000000000:sampling-rule/absent".to_string(),
        ),
        (
            "another vendor's ARN, which carries no region",
            "arn:aws:s3:::some-bucket".to_string(),
        ),
        ("the live group's ARN under another region", elsewhere),
    ];

    for (case, arn) in &rows {
        for (operation, path, body) in tagging_calls(arn) {
            let refused = xray.call(path, &body).await;
            assert_eq!(
                (refused.status, refused.error_type.as_deref()),
                (400, Some("InvalidRequestException")),
                "case {case:?} on {operation}: expected 400 InvalidRequestException, got {refused:?}"
            );
            assert_eq!(
                said(&refused),
                CROSS_REGION,
                "case {case:?} on {operation}: expected {CROSS_REGION:?}, got {:?}",
                said(&refused)
            );
            assert!(
                !said(&refused).contains(arn.as_str()),
                "case {case:?} on {operation}: the refusal quotes nothing of the request, got \
                 {:?}",
                said(&refused)
            );
        }
    }

    // The boundary of the same rule: an ARN of THIS region is judged by the
    // lookup instead, so it keeps the missing-resource class.
    for (case, arn) in [
        (
            "a group ARN of this region naming no group",
            format!("arn:aws:xray:{DEFAULT_REGION}:000000000000:group/absent/000000000000"),
        ),
        (
            "a sampling-rule ARN of this region naming no rule",
            format!("arn:aws:xray:{DEFAULT_REGION}:000000000000:sampling-rule/absent"),
        ),
    ] {
        for (operation, path, body) in tagging_calls(&arn) {
            let refused = xray.call(path, &body).await;
            assert_eq!(
                (refused.status, refused.error_type.as_deref()),
                (404, Some("ResourceNotFoundException")),
                "case {case:?} on {operation}: expected 404 ResourceNotFoundException, got \
                 {refused:?}"
            );
        }
    }

    // The other boundary: a value that is no ARN at all carries no region to
    // judge, so it is refused for its FORM — ahead of both this check and the
    // lookup (`malformed_input_precedes_resource_lookup.rs` states that rule).
    for (operation, path, body) in tagging_calls("not-an-arn") {
        let refused = xray.call(path, &body).await;
        assert_eq!(
            (refused.status, refused.error_type.as_deref()),
            (400, Some("InvalidRequestException")),
            "on {operation}: a value that is no ARN at all must be refused for its form, got \
             {refused:?}"
        );
        assert_ne!(
            said(&refused),
            CROSS_REGION,
            "on {operation}: a value carrying no region cannot be refused as a cross-region \
             call, got {:?}",
            said(&refused)
        );
    }

    // And the live group still reads, with the tags it was created with: none of
    // the refusals above reached it.
    let listed = xray
        .call("/ListTagsForResource", &json!({"ResourceARN": &live}))
        .await;
    assert_eq!(
        listed.status, 200,
        "the live group's tags must still read, got {listed:?}"
    );
    assert!(
        array(&listed.body, "Tags").is_empty(),
        "no refused call may have tagged the live group, got {listed:?}"
    );
}

// =============================================================================
// 2. The trace ids one retrieval may be started for
// =============================================================================

#[tokio::test]
async fn a_retrieval_naming_more_traces_than_the_limit_is_refused_and_starts_nothing() {
    let expected =
        format!("Exceeding maximum limit for retrieving traces: {MAX_TRACE_IDS_PER_RETRIEVAL}");

    // Rows differ in how far past the ceiling the list reaches, up to the
    // maximum `TraceIdListForRetrieval` itself declares
    // (`smithy_query(query="shape",shape="TraceIdListForRetrieval")`), so a row
    // exists that the modelled bound would not have refused either.
    for count in [
        MAX_TRACE_IDS_PER_RETRIEVAL + 1,
        MAX_TRACE_IDS_PER_RETRIEVAL + 2,
        MAX_TRACE_IDS_PER_RETRIEVAL * 4,
        100,
    ] {
        let xray = Xray::new();
        let ids: Vec<String> = (0..count)
            .map(|index| trace_id(u32::try_from(index).expect("the index fits") + 500))
            .collect();
        let refused = xray
            .call(
                "/StartTraceRetrieval",
                &json!({"TraceIds": ids, "StartTime": now() - 600.0, "EndTime": now()}),
            )
            .await;
        assert_eq!(
            (refused.status, refused.error_type.as_deref()),
            (400, Some("InvalidRequestException")),
            "case {count} ids: expected 400 InvalidRequestException, got {refused:?}"
        );
        assert_eq!(
            said(&refused),
            expected,
            "case {count} ids: expected {expected:?}, got {:?}",
            said(&refused)
        );
        assert!(
            refused.get("RetrievalToken").is_null(),
            "case {count} ids: a refused call must mint no token, got {refused:?}"
        );
    }

    // The boundary: every count up to the ceiling is accepted and mints a token.
    // One emulator per row, because the accepted call spends the account's
    // request budget.
    for count in 1..=MAX_TRACE_IDS_PER_RETRIEVAL {
        let xray = Xray::new();
        let ids: Vec<String> = (0..count)
            .map(|index| trace_id(u32::try_from(index).expect("the index fits") + 600))
            .collect();
        let started = xray
            .call(
                "/StartTraceRetrieval",
                &json!({"TraceIds": ids, "StartTime": now() - 600.0, "EndTime": now()}),
            )
            .await;
        assert_eq!(
            started.status, 200,
            "case {count} ids: a list at or inside the ceiling must be accepted, got {started:?}"
        );
        assert!(
            started.get("RetrievalToken").as_str().is_some(),
            "case {count} ids: the answer must carry a RetrievalToken, got {started:?}"
        );
    }
}

// =============================================================================
// 3. The group listing serves one page and resumes from none
// =============================================================================

/// The refusal the group listing answers any `NextToken` with: entirely fixed
/// text.
const NEXT_TOKEN_UNSUPPORTED: &str = "Next Token not supported";

#[tokio::test]
async fn the_group_listing_refuses_any_next_token() {
    let xray = Xray::new();
    // One group per name, so the store holds a keyspace a cursor could have
    // named — the refusal is about the token being a token, not about where it
    // falls.
    for index in 0..7 {
        create_group(&xray, &format!("group-{index:02}")).await;
    }

    // Rows differ in the FORM of the token: a word, a group name that IS in the
    // listed keyspace, the reserved group's name, a number, one sorting past
    // every name, punctuation, and the longest value `GetGroupsNextToken`
    // admits (`smithy_query(query="shape",shape="GetGroupsNextToken")`).
    for token in [
        "bogus",
        "group-03",
        "Default",
        "0",
        "zzz-past-every-name",
        "tok+en/with=special&chars",
        &"x".repeat(100),
    ] {
        let refused = xray.get_groups(Some(token)).await;
        assert_eq!(
            (refused.status, refused.error_type.as_deref()),
            (400, Some("InvalidRequestException")),
            "case {token:?}: expected 400 InvalidRequestException, got {refused:?}"
        );
        assert_eq!(
            said(&refused),
            NEXT_TOKEN_UNSUPPORTED,
            "case {token:?}: expected {NEXT_TOKEN_UNSUPPORTED:?}, got {:?}",
            said(&refused)
        );
        assert!(
            !said(&refused).contains(token),
            "case {token:?}: the refusal quotes nothing of the request, got {:?}",
            said(&refused)
        );
    }

    // And the listing itself answers every group at once, so no caller needs a
    // token: the reserved `Default` group plus the seven created ones.
    let listed = xray.get_groups(None).await;
    assert_eq!(
        listed.status, 200,
        "the listing must succeed, got {listed:?}"
    );
    let names: Vec<&str> = array(&listed.body, "Groups")
        .iter()
        .filter_map(|group| group.get("GroupName").and_then(Value::as_str))
        .collect();
    assert_eq!(
        names,
        vec![
            "Default", "group-00", "group-01", "group-02", "group-03", "group-04", "group-05",
            "group-06",
        ],
        "one answer must carry every group, got {names:?}"
    );
    assert!(
        listed.get("NextToken").is_null(),
        "the listing hands out no cursor, got {:?}",
        listed.get("NextToken")
    );
}

// =============================================================================
// 4. The graph read serves exactly one trace id
// =============================================================================

/// The refusal a `TraceIds` list naming more than one id earns: entirely fixed
/// text.
const ONE_TRACE_ID_ONLY: &str = "Currently only one trace Id is supported";

#[tokio::test]
async fn the_trace_graph_read_refuses_a_list_naming_more_than_one_trace() {
    let xray = Xray::new();
    let stored: Vec<String> = (0..3)
        .map(|index| trace_id(u32::try_from(index).expect("the index fits") + 700))
        .collect();
    let documents: Vec<String> = stored
        .iter()
        .enumerate()
        .map(|(index, trace)| {
            root_document(
                &format!("7000000000{index:06}"),
                trace,
                "frontend",
                now() - 60.0,
                Some(now() - 59.0),
            )
            .to_string()
        })
        .collect();
    let put = xray.put_segments(&documents).await;
    assert_eq!(put.status, 200, "seeding must succeed, got {put:?}");
    let absent = trace_id(799);

    // Rows differ in how many ids the list carries, whether the store holds them,
    // and whether one of them is repeated — the rule is about the ARITY of the
    // list, so none of that moves it.
    let rows: Vec<(&str, Vec<String>)> = vec![
        ("two stored ids", vec![stored[0].clone(), stored[1].clone()]),
        (
            "a stored id beside one nothing is stored under",
            vec![stored[0].clone(), absent.clone()],
        ),
        (
            "two ids nothing is stored under",
            vec![absent.clone(), trace_id(798)],
        ),
        (
            "the same stored id twice",
            vec![stored[0].clone(), stored[0].clone()],
        ),
        ("three stored ids", stored.clone()),
        (
            "more ids than one call retrieves",
            (0..=service_com_amazonaws_xray_awsxray::state::MAX_TRACE_IDS_PER_CALL)
                .map(|index| trace_id(u32::try_from(index).expect("the index fits") + 700))
                .collect(),
        ),
    ];

    for (case, ids) in &rows {
        let refused = xray.call("/TraceGraph", &json!({"TraceIds": ids})).await;
        assert_eq!(
            (refused.status, refused.error_type.as_deref()),
            (400, Some("InvalidRequestException")),
            "case {case:?}: expected 400 InvalidRequestException, got {refused:?}"
        );
        assert_eq!(
            said(&refused),
            ONE_TRACE_ID_ONLY,
            "case {case:?}: expected {ONE_TRACE_ID_ONLY:?}, got {:?}",
            said(&refused)
        );
    }

    // The boundary: ONE id is served, and one id naming no stored trace keeps
    // its own refusal, so the rule above is about the arity and not about the
    // store.
    let served = xray
        .call("/TraceGraph", &json!({"TraceIds": [&stored[0]]}))
        .await;
    assert_eq!(
        served.status, 200,
        "one stored id must be served, got {served:?}"
    );
    assert!(
        !array(&served.body, "Services").is_empty(),
        "the graph of a stored trace must carry its services, got {served:?}"
    );
    let missing = xray
        .call("/TraceGraph", &json!({"TraceIds": [&absent]}))
        .await;
    assert_eq!(
        said(&missing),
        "Trace id not found",
        "one id naming no stored trace keeps the lookup's own refusal, got {missing:?}"
    );
}

// =============================================================================
// 5. The published per-resource user-tag ceiling
// =============================================================================

/// A `CreateSamplingRule` body carrying `tags`, with every other member a value
/// the model and the service accept.
fn rule_with_tags(name: &str, tags: Vec<Value>) -> Value {
    json!({
        "SamplingRule": {
            "RuleName": name,
            "ResourceARN": "*",
            "Priority": 100,
            "FixedRate": 0.1,
            "ReservoirSize": 5,
            "ServiceName": "*",
            "ServiceType": "*",
            "Host": "*",
            "HTTPMethod": "*",
            "URLPath": "*",
            "Version": 1,
        },
        "Tags": tags,
    })
}

#[tokio::test]
async fn the_user_tag_ceiling_is_refused_in_one_fixed_sentence() {
    let expected =
        format!("The resultant tag set must not have more than {MAX_TAGS_PER_RESOURCE} user tags.");

    // Rows differ in how far past the ceiling the request reaches, and in WHICH
    // operation carries the tags — the sentence belongs to the rule, not to the
    // operation, so one text answers all of them.
    for over in [1usize, 2, 10] {
        let count = MAX_TAGS_PER_RESOURCE + over;
        let xray = Xray::new();
        let arn = create_group(&xray, "tagged").await;
        let calls: Vec<(&str, &str, Value)> = vec![
            (
                "CreateGroup",
                "/CreateGroup",
                json!({"GroupName": format!("fresh-{over}"), "FilterExpression": "ok", "Tags": tag_list(count)}),
            ),
            (
                "CreateSamplingRule",
                "/CreateSamplingRule",
                rule_with_tags(&format!("rule-{over}"), tag_list(count)),
            ),
            (
                "TagResource",
                "/TagResource",
                json!({"ResourceARN": &arn, "Tags": tag_list(count)}),
            ),
        ];
        for (operation, path, body) in calls {
            let refused = xray.call(path, &body).await;
            assert_eq!(
                refused.status, 400,
                "case {count} tags on {operation}: expected HTTP 400, got {refused:?}"
            );
            assert_eq!(
                said(&refused),
                expected,
                "case {count} tags on {operation}: expected {expected:?}, got {:?}",
                said(&refused)
            );
            assert!(
                !said(&refused).contains(&count.to_string()),
                "case {count} tags on {operation}: the sentence states the ceiling and not the \
                 count supplied, got {:?}",
                said(&refused)
            );
        }
    }

    // The boundary: exactly the ceiling is accepted by every one of them.
    let xray = Xray::new();
    let arn = create_group(&xray, "at-the-cap").await;
    let at_cap: Vec<(&str, &str, Value)> = vec![
        (
            "CreateGroup",
            "/CreateGroup",
            json!({"GroupName": "capped", "FilterExpression": "ok", "Tags": tag_list(MAX_TAGS_PER_RESOURCE)}),
        ),
        (
            "CreateSamplingRule",
            "/CreateSamplingRule",
            rule_with_tags("capped-rule", tag_list(MAX_TAGS_PER_RESOURCE)),
        ),
        (
            "TagResource",
            "/TagResource",
            json!({"ResourceARN": &arn, "Tags": tag_list(MAX_TAGS_PER_RESOURCE)}),
        ),
    ];
    for (operation, path, body) in at_cap {
        let accepted = xray.call(path, &body).await;
        assert_eq!(
            accepted.status, 200,
            "{MAX_TAGS_PER_RESOURCE} tags on {operation} are the published maximum and must be \
             accepted, got {accepted:?}"
        );
    }
}

// =============================================================================
// 6. A tag list past the bound the MODEL declares
// =============================================================================

/// The modelled maximum of `TagList`
/// (`smithy_query(query="shape",shape="TagList")`).
const MAX_TAG_LIST: usize = 200;

/// The tags as the request's JSON array writes them, in the order given: written
/// as TEXT, because the order a JSON array's elements are sent in is what this
/// section varies and a `Value` holds them in an order of its own.
fn written_tags(keys: &[String]) -> String {
    let written: Vec<String> = keys
        .iter()
        .map(|key| format!(r#"{{"Key":"{key}","Value":"value-of-{key}"}}"#))
        .collect();
    format!("[{}]", written.join(","))
}

/// The list as the clause about it quotes one: the elements in the order the
/// request sent them, each rendered as the structure it is.
fn quoted_tags(keys: &[String]) -> String {
    let rendered: Vec<String> = keys
        .iter()
        .map(|key| format!("Tag(key={key}, value=value-of-{key})"))
        .collect();
    format!("[{}]", rendered.join(", "))
}

#[tokio::test]
async fn a_tag_list_past_its_modelled_bound_quotes_the_tags_in_the_order_they_were_sent() {
    let xray = Xray::new();
    let arn = create_group(&xray, "modelled").await;

    let ascending: Vec<String> = (0..=MAX_TAG_LIST)
        .map(|index| format!("team-{index:03}"))
        .collect();
    let descending: Vec<String> = ascending.iter().rev().cloned().collect();
    let far_past: Vec<String> = (0..MAX_TAG_LIST + 5)
        .map(|index| format!("team-{index:03}"))
        .collect();

    // Rows differ in which operation carries the list, how far past the bound it
    // reaches, and the ORDER the elements were written in — two rows carrying
    // the SAME tags in two document orders, so the quoted order is shown to come
    // from the request rather than from a sort over the keys.
    let rows: Vec<(&str, &str, String, &Vec<String>)> = vec![
        (
            "one tag past the bound, on CreateGroup",
            "/CreateGroup",
            format!(
                r#"{{"GroupName":"over","Tags":{}}}"#,
                written_tags(&ascending)
            ),
            &ascending,
        ),
        (
            "the same tags written in the other order",
            "/CreateGroup",
            format!(
                r#"{{"GroupName":"over","Tags":{}}}"#,
                written_tags(&descending)
            ),
            &descending,
        ),
        (
            "several tags past the bound",
            "/CreateGroup",
            format!(
                r#"{{"GroupName":"over","Tags":{}}}"#,
                written_tags(&far_past)
            ),
            &far_past,
        ),
        (
            "the same bound on the tagging call's own list",
            "/TagResource",
            format!(
                r#"{{"ResourceARN":"{arn}","Tags":{}}}"#,
                written_tags(&ascending)
            ),
            &ascending,
        ),
    ];

    for (case, path, body, keys) in rows {
        let refused = xray.call_raw(path, &body).await;
        assert_eq!(
            (refused.status, refused.error_type.as_deref()),
            (400, Some("ValidationException")),
            "case {case:?}: expected 400 ValidationException, got {refused:?}"
        );
        let expected = format!(
            "1 validation error detected: Value '{}' at 'tags' failed to satisfy constraint: \
             Member must have length less than or equal to {MAX_TAG_LIST}",
            quoted_tags(keys)
        );
        assert_eq!(
            said(&refused),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            said(&refused)
        );
    }

    // The two orders render two different values, so the clause quotes what the
    // request carried rather than a canonical ordering of it.
    assert_ne!(
        quoted_tags(&ascending),
        quoted_tags(&descending),
        "the two written orders must be quoted differently"
    );

    // The boundary: exactly the modelled maximum is not a constraint refusal —
    // it is the service's own user-tag ceiling that answers it instead.
    let at_bound = xray
        .call_raw(
            "/CreateGroup",
            &format!(
                r#"{{"GroupName":"at-bound","Tags":{}}}"#,
                written_tags(&ascending[..MAX_TAG_LIST])
            ),
        )
        .await;
    assert_ne!(
        at_bound.error_type.as_deref(),
        Some("ValidationException"),
        "a list AT the modelled bound breaks no modelled constraint, got {at_bound:?}"
    );
}
