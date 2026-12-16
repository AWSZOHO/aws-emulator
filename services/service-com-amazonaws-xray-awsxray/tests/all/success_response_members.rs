// SPDX-License-Identifier: CC0-1.0

//! What a 2xx CARRIES: the published form of the members a successful read
//! answers, over the class each rule generalises across rather than over one
//! recorded response.
//!
//! Every case drives the same front door the production router does (the
//! harness is `xray_wire::Xray`), so the assertions are about HTTP responses.
//!
//! The rules these tables check:
//!
//! * the id a group's `GroupARN` carries after the group name is written in ONE
//!   published form — exactly `GROUP_ID_LENGTH` characters of
//!   `GROUP_ID_ALPHABET` — whichever operation answers the group and whichever
//!   region it lives in, and no two groups share an id;
//! * every group reports an `InsightsConfiguration`: a group created without one
//!   is a group whose insights are not enabled, both flags false;
//! * a `SamplingRuleRecord`'s `CreatedAt` and `ModifiedAt` are WHOLE epoch
//!   seconds, on every operation that answers a record;
//! * `GetSamplingTargets` reports as `LastRuleModification` the last change of
//!   the configuration the reported statistics resolve against, in whole epoch
//!   seconds, and the epoch origin when no reported document resolves to one;
//! * `ListTagsForResource` answers the resource's whole tag set in one page, up
//!   to the ceiling on the tags a resource holds, and hands out no `NextToken`;
//! * a trace graph's nodes and edges carry what a trace graph reports: a
//!   response-time histogram over the calls each covers, `Root` stated only on
//!   the root service, an empty `Aliases` on every edge, no `StartTime` or
//!   `EndTime` on a node, there being no window a graph of named traces covers,
//!   and nothing measured on the `client` node, which reported no segment of its
//!   own.

use serde_json::{json, Value};

use service_com_amazonaws_xray_awsxray::ops::list_tags_for_resource::TAGS_PAGE_SIZE;
use service_com_amazonaws_xray_awsxray::state::{
    GROUP_ID_ALPHABET, GROUP_ID_LENGTH, MAX_TAGS_PER_RESOURCE, SERVICE_TYPE_CLIENT,
};

use crate::sampling_targets::{client_id, create_rule, get_targets, now, statistics};
use crate::xray_wire::{array, trace_id, Answer, Xray, DEFAULT_REGION};

// =============================================================================
// 1. The id a group ARN carries
// =============================================================================

/// The id segment of a group ARN minted in `region` for `name`, failing the case
/// when the ARN is not of the form a group's ARN has.
fn group_id_of(case: &str, region: &str, name: &str, arn: &str) -> String {
    let prefix = format!("arn:aws:xray:{region}:000000000000:group/{name}/");
    assert!(
        arn.starts_with(&prefix),
        "case {case:?}: expected a GroupARN starting {prefix:?}, got {arn:?}"
    );
    arn[prefix.len()..].to_string()
}

/// Assert the published form of a group ARN's id: exactly `GROUP_ID_LENGTH`
/// characters, every one of them from `GROUP_ID_ALPHABET`.
fn assert_group_id_form(case: &str, id: &str) {
    assert_eq!(
        id.chars().count(),
        GROUP_ID_LENGTH,
        "case {case:?}: expected a {GROUP_ID_LENGTH}-character group id, got {id:?}"
    );
    let stray: Vec<char> = id
        .chars()
        .filter(|c| !GROUP_ID_ALPHABET.contains(*c))
        .collect();
    assert!(
        stray.is_empty(),
        "case {case:?}: a group id is written in {GROUP_ID_ALPHABET:?}, got {stray:?} in {id:?}"
    );
}

/// The `Group.GroupARN` of an answer, failing the case when there is none.
fn group_arn_of(case: &str, answer: &Answer) -> String {
    answer
        .get("Group")
        .get("GroupARN")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: the answer must carry a GroupARN, got {answer:?}"))
        .to_string()
}

#[tokio::test]
async fn a_group_arn_carries_the_published_id_form_on_every_read() {
    let xray = Xray::new();
    // Rows differ along what the name can be — its length, its character
    // classes — and along the region the group lives in, because the id's FORM
    // is the same for every one of them.
    let cases: Vec<(&str, &str, &str)> = vec![
        ("a one-character name", DEFAULT_REGION, "a"),
        ("a plain name", DEFAULT_REGION, "checkout"),
        ("a name carrying the punctuation a name may", DEFAULT_REGION, "svc-1_2.3"),
        ("a name at the modelled maximum length", DEFAULT_REGION, "g234567890123456789012345678901"),
        ("a group in another region", "eu-west-1", "elsewhere"),
    ];

    let mut ids: Vec<String> = Vec::new();
    for (case, region, name) in &cases {
        let created = xray
            .call_in_region(
                region,
                "/CreateGroup",
                &json!({"GroupName": name, "FilterExpression": "fault = true"}),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateGroup must succeed, got {created:?}"
        );
        let minted = group_arn_of(case, &created);
        let id = group_id_of(case, region, name, &minted);
        assert_group_id_form(case, &id);

        // The SAME ARN comes back from every read of the group: the id is the
        // stored record's, not something a serializer makes up per answer.
        let read = xray
            .call_in_region(region, "/GetGroup", &json!({"GroupName": name}))
            .await;
        assert_eq!(
            (read.status, group_arn_of(case, &read)),
            (200, minted.clone()),
            "case {case:?}: GetGroup must answer the minted ARN {minted:?}, got {read:?}"
        );
        let listed = xray.call_in_region(region, "/Groups", &json!({})).await;
        let found: Vec<&str> = array(&listed.body, "Groups")
            .iter()
            .filter_map(|group| group.get("GroupARN").and_then(Value::as_str))
            .collect();
        assert!(
            found.contains(&minted.as_str()),
            "case {case:?}: GetGroups must list the minted ARN {minted:?}, got {found:?}"
        );
        ids.push(id);
    }

    let mut distinct = ids.clone();
    distinct.sort_unstable();
    distinct.dedup();
    assert_eq!(
        distinct.len(),
        ids.len(),
        "every group must carry its own id, got {ids:?}"
    );

    // A name taken again after the group is deleted is a DIFFERENT group, so it
    // carries a different id — and that id is of the same published form.
    let name = "checkout";
    let before = group_arn_of("recreated", &xray.call("/GetGroup", &json!({"GroupName": name})).await);
    let deleted = xray
        .call("/DeleteGroup", &json!({"GroupName": name}))
        .await;
    assert_eq!(
        deleted.status, 200,
        "DeleteGroup must succeed, got {deleted:?}"
    );
    let again = xray
        .call(
            "/CreateGroup",
            &json!({"GroupName": name, "FilterExpression": "error = true"}),
        )
        .await;
    let after = group_arn_of("recreated", &again);
    assert_group_id_form(
        "recreated",
        &group_id_of("recreated", DEFAULT_REGION, name, &after),
    );
    assert_ne!(
        after, before,
        "a group created again under a taken name must carry its own ARN, got {after:?}"
    );
}

// =============================================================================
// 2. The insights configuration every group reports
// =============================================================================

/// The `(InsightsEnabled, NotificationsEnabled)` a group answer reports, or
/// `None` when the member is absent.
fn insights_of(group: &Value) -> Option<(bool, bool)> {
    let configuration = group.get("InsightsConfiguration")?;
    Some((
        configuration.get("InsightsEnabled")?.as_bool()?,
        configuration.get("NotificationsEnabled")?.as_bool()?,
    ))
}

/// One insights case: `(label, group name, what the create supplied, what every
/// read must report)`, each configuration being
/// `(InsightsEnabled, NotificationsEnabled)`.
type InsightsCase = (
    &'static str,
    &'static str,
    Option<(bool, bool)>,
    (bool, bool),
);

#[tokio::test]
async fn every_group_reports_an_insights_configuration() {
    let xray = Xray::new();
    // Rows differ along what the create supplied: nothing at all, and each
    // combination of the two flags — a group that was given none is one whose
    // insights are not enabled, not one with no configuration.
    let cases: Vec<InsightsCase> = vec![
        ("no configuration at all", "unconfigured", None, (false, false)),
        ("both flags off", "both-off", Some((false, false)), (false, false)),
        ("insights without notifications", "insights-only", Some((true, false)), (true, false)),
        ("insights and notifications", "both-on", Some((true, true)), (true, true)),
    ];

    for (case, name, supplied, expected) in cases {
        let mut body = json!({"GroupName": name, "FilterExpression": "fault = true"});
        if let Some((insights, notifications)) = supplied {
            body["InsightsConfiguration"] =
                json!({"InsightsEnabled": insights, "NotificationsEnabled": notifications});
        }
        let created = xray.call("/CreateGroup", &body).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateGroup must succeed, got {created:?}"
        );
        assert_eq!(
            insights_of(created.get("Group")),
            Some(expected),
            "case {case:?}: CreateGroup must report {expected:?}, got {created:?}"
        );

        let read = xray.call("/GetGroup", &json!({"GroupName": name})).await;
        assert_eq!(
            insights_of(read.get("Group")),
            Some(expected),
            "case {case:?}: GetGroup must report {expected:?}, got {read:?}"
        );

        let listed = xray.call("/Groups", &json!({})).await;
        let summary = array(&listed.body, "Groups")
            .iter()
            .find(|group| group.get("GroupName").and_then(Value::as_str) == Some(name))
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the group must be listed, got {listed:?}"));
        assert_eq!(
            insights_of(&summary),
            Some(expected),
            "case {case:?}: GetGroups must report {expected:?}, got {summary:?}"
        );

        // An update that supplies no configuration keeps the one in force, and
        // still reports it.
        let updated = xray
            .call(
                "/UpdateGroup",
                &json!({"GroupName": name, "FilterExpression": "error = true"}),
            )
            .await;
        assert_eq!(
            insights_of(updated.get("Group")),
            Some(expected),
            "case {case:?}: UpdateGroup must report the configuration in force {expected:?}, got \
             {updated:?}"
        );
    }
}

// =============================================================================
// 3. A sampling rule record's timestamps
// =============================================================================

/// The `CreatedAt`/`ModifiedAt` of a `SamplingRuleRecord`, failing the case when
/// the record carries neither.
fn record_times(case: &str, record: &Value) -> (f64, f64) {
    let member = |name: &str| -> f64 {
        record
            .get(name)
            .and_then(Value::as_f64)
            .unwrap_or_else(|| panic!("case {case:?}: a record must carry {name}, got {record:?}"))
    };
    (member("CreatedAt"), member("ModifiedAt"))
}

/// Assert that both instants of a record are whole epoch seconds, and that the
/// modification is not before the creation.
fn assert_whole_seconds(case: &str, what: &str, record: &Value) {
    let (created, modified) = record_times(case, record);
    for (member, value) in [("CreatedAt", created), ("ModifiedAt", modified)] {
        assert_eq!(
            value.fract(),
            0.0,
            "case {case:?}: {what} {member} must be whole epoch seconds, got {value}"
        );
        assert!(
            value > 0.0,
            "case {case:?}: {what} {member} must be the instant the rule was written, got {value}"
        );
    }
    assert!(
        modified >= created,
        "case {case:?}: {what} must not be modified before it was created, got {created} then \
         {modified}"
    );
}

#[tokio::test]
async fn every_sampling_rule_record_carries_whole_epoch_seconds() {
    // Rows differ along the rule the record is of — its name, priority, rate and
    // reservoir — because the form of the two instants is the same for all of
    // them.
    let rows: Vec<(&str, &str, i64, f64, i64)> = vec![
        ("a one-character rule name", "r", 1, 0.0, 0),
        ("a plain rule", "checkout-rule", 1_000, 0.05, 2),
        ("a rule sampling everything", "all-of-it", 9_999, 1.0, 100),
    ];

    for (case, name, priority, fixed_rate, reservoir) in rows {
        let xray = Xray::new();
        let created = create_rule(&xray, name, priority, fixed_rate, reservoir, None).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateSamplingRule must succeed, got {created:?}"
        );
        assert_whole_seconds(case, "the created record", created.get("SamplingRuleRecord"));

        let listed = xray.call("/GetSamplingRules", &json!({})).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: GetSamplingRules must succeed, got {listed:?}"
        );
        let record = array(&listed.body, "SamplingRuleRecords")
            .iter()
            .find(|record| {
                record
                    .get("SamplingRule")
                    .and_then(|rule| rule.get("RuleName"))
                    .and_then(Value::as_str)
                    == Some(name)
            })
            .cloned()
            .unwrap_or_else(|| {
                panic!("case {case:?}: the created rule must be listed, got {listed:?}")
            });
        assert_whole_seconds(case, "the listed record", &record);

        let updated = xray
            .call(
                "/UpdateSamplingRule",
                &json!({"SamplingRuleUpdate": {"RuleName": name, "FixedRate": 0.5}}),
            )
            .await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: UpdateSamplingRule must succeed, got {updated:?}"
        );
        assert_whole_seconds(case, "the updated record", updated.get("SamplingRuleRecord"));

        let removed = xray
            .call("/DeleteSamplingRule", &json!({"RuleName": name}))
            .await;
        assert_eq!(
            removed.status, 200,
            "case {case:?}: DeleteSamplingRule must succeed, got {removed:?}"
        );
        assert_whole_seconds(case, "the deleted record", removed.get("SamplingRuleRecord"));
    }
}

// =============================================================================
// 4. What GetSamplingTargets reports as the last rule modification
// =============================================================================

#[tokio::test]
async fn the_last_rule_modification_is_the_epoch_origin_when_nothing_resolves() {
    let reported_at = now();
    let client = client_id(1);
    // Rows differ in WHAT was reported and in whether any of it resolves against
    // the account's sampling configuration: a call that resolves none of its
    // documents has no modification of one to report.
    let unresolved: Vec<(&str, Vec<Value>)> = vec![
        ("no statistics documents at all", vec![]),
        (
            "statistics for one rule nothing configures",
            vec![statistics("absent-rule", &client, reported_at, 10, 1, 0)],
        ),
        (
            "statistics for several rules nothing configures",
            vec![
                statistics("absent-one", &client, reported_at, 10, 1, 0),
                statistics("absent-two", &client, reported_at, 20, 2, 0),
            ],
        ),
    ];

    for (case, documents) in unresolved {
        let xray = Xray::new();
        let answer = get_targets(&xray, &documents).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: GetSamplingTargets must succeed, got {answer:?}"
        );
        let modification = answer.get("LastRuleModification").as_f64();
        assert_eq!(
            modification,
            Some(0.0),
            "case {case:?}: nothing resolved, so there is no modification to report, got \
             {modification:?}"
        );
        assert_eq!(
            array(&answer.body, "SamplingTargetDocuments").len(),
            0,
            "case {case:?}: no rule resolved, so no target is allocated, got {answer:?}"
        );
    }

    // And a call that DOES resolve a rule reports when that configuration last
    // changed, in whole epoch seconds.
    let xray = Xray::new();
    let before = now().floor();
    let created = create_rule(&xray, "resolves", 100, 0.1, 2, None).await;
    assert_eq!(
        created.status, 200,
        "CreateSamplingRule must succeed, got {created:?}"
    );
    let answer = get_targets(
        &xray,
        &[statistics("resolves", &client, reported_at, 10, 1, 0)],
    )
    .await;
    let modification = answer.get("LastRuleModification").as_f64();
    assert!(
        modification.is_some_and(|at| at >= before && at.fract() == 0.0),
        "a resolved rule reports its configuration's last change in whole seconds (at or after \
         {before}), got {modification:?}"
    );
}

// =============================================================================
// 5. The whole tag set in one page
// =============================================================================

#[tokio::test]
async fn a_resource_at_the_tag_ceiling_is_listed_in_one_page() {
    let xray = Xray::new();
    let created = xray
        .call(
            "/CreateGroup",
            &json!({
                "GroupName": "fully-tagged",
                "FilterExpression": "fault = true",
                "Tags": (0..MAX_TAGS_PER_RESOURCE)
                    .map(|n| json!({"Key": format!("team-{n:03}"), "Value": format!("v{n:03}")}))
                    .collect::<Vec<Value>>(),
            }),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "a group at the tag ceiling must be created, got {created:?}"
    );
    let arn = group_arn_of("fully tagged", &created);

    let listed = xray
        .call("/ListTagsForResource", &json!({"ResourceARN": arn}))
        .await;
    assert_eq!(
        listed.status, 200,
        "ListTagsForResource must succeed, got {listed:?}"
    );
    let keys: Vec<&str> = array(&listed.body, "Tags")
        .iter()
        .filter_map(|tag| tag.get("Key").and_then(Value::as_str))
        .collect();
    assert_eq!(
        keys.len(),
        MAX_TAGS_PER_RESOURCE,
        "the ceiling of {MAX_TAGS_PER_RESOURCE} tags fits one page of {TAGS_PAGE_SIZE}, got {} \
         keys",
        keys.len()
    );
    for n in 0..MAX_TAGS_PER_RESOURCE {
        let expected = format!("team-{n:03}");
        assert!(
            keys.contains(&expected.as_str()),
            "the one page must carry every stored tag, {expected:?} is missing from {keys:?}"
        );
    }
    assert!(
        listed.get("NextToken").is_null(),
        "a complete listing signals end-of-list by carrying no NextToken, got {listed:?}"
    );
}

// =============================================================================
// 6. What a trace graph's nodes and edges carry
// =============================================================================

/// A segment document, root when `parent` is absent.
fn segment(trace: &str, id: &str, parent: Option<&str>, name: &str, start: f64, end: f64) -> Value {
    let mut document = json!({
        "trace_id": trace,
        "id": id,
        "name": name,
        "start_time": start,
        "end_time": end,
    });
    if let Some(parent) = parent {
        document["parent_id"] = json!(parent);
    }
    document
}

/// How many samples a histogram member counts, and whether the member is there
/// at all.
fn histogram_count(owner: &Value, member: &str) -> Option<i64> {
    let entries = owner.get(member)?.as_array()?;
    Some(
        entries
            .iter()
            .filter_map(|entry| entry.get("Count").and_then(Value::as_i64))
            .sum(),
    )
}

/// `SummaryStatistics.TotalCount` of a node or an edge.
fn total_count(owner: &Value) -> i64 {
    owner
        .get("SummaryStatistics")
        .and_then(|statistics| statistics.get("TotalCount"))
        .and_then(Value::as_i64)
        .unwrap_or_default()
}

/// One segment of a trace fixture: `(id, parent, service name, start, end)`.
type SegmentRow = (&'static str, Option<&'static str>, &'static str, f64, f64);

#[tokio::test]
async fn a_trace_graphs_nodes_and_edges_carry_what_a_trace_graph_reports() {
    // Rows differ in the SHAPE of the trace the graph is of: a single service, a
    // chain, a fan-out, and a chain three services deep — the axes the
    // derivation generalises over.
    let rows: Vec<(&str, u32, Vec<SegmentRow>)> = vec![
        (
            "one service",
            901,
            vec![("9010000000000001", None, "frontend", 100.0, 102.0)],
        ),
        (
            "a chain of two services",
            902,
            vec![
                ("9020000000000001", None, "frontend", 100.0, 102.0),
                (
                    "9020000000000002",
                    Some("9020000000000001"),
                    "backend",
                    100.5,
                    101.5,
                ),
            ],
        ),
        (
            "a fan-out to two services",
            903,
            vec![
                ("9030000000000001", None, "frontend", 100.0, 102.0),
                (
                    "9030000000000002",
                    Some("9030000000000001"),
                    "backend",
                    100.5,
                    101.0,
                ),
                (
                    "9030000000000003",
                    Some("9030000000000001"),
                    "cache",
                    100.6,
                    100.8,
                ),
            ],
        ),
        (
            "a chain three services deep",
            904,
            vec![
                ("9040000000000001", None, "frontend", 100.0, 103.0),
                (
                    "9040000000000002",
                    Some("9040000000000001"),
                    "backend",
                    100.5,
                    102.5,
                ),
                (
                    "9040000000000003",
                    Some("9040000000000002"),
                    "db",
                    101.0,
                    102.0,
                ),
            ],
        ),
    ];

    for (case, seed, documents) in rows {
        let xray = Xray::new();
        let trace = trace_id(seed);
        let put = xray
            .put_segments(
                &documents
                    .iter()
                    .map(|(id, parent, name, start, end)| {
                        segment(&trace, id, *parent, name, *start, *end).to_string()
                    })
                    .collect::<Vec<String>>(),
            )
            .await;
        assert_eq!(
            put.status, 200,
            "case {case:?}: the segments must be stored, got {put:?}"
        );

        let answer = xray
            .call("/TraceGraph", &json!({"TraceIds": [&trace]}))
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: GetTraceGraph must succeed, got {answer:?}"
        );
        let services = array(&answer.body, "Services");
        assert!(
            !services.is_empty(),
            "case {case:?}: the graph must carry the trace's nodes, got {answer:?}"
        );

        let mut roots = 0;
        let mut clients = 0;
        for service in services {
            let name = service
                .get("Name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            // `Root` STATES that the service was the first to process the
            // request: true on the root service, and absent everywhere else.
            match service.get("Root") {
                None | Some(Value::Null) => {}
                Some(Value::Bool(true)) => roots += 1,
                other => panic!(
                    "case {case:?}: {name} must report Root only by stating it, got {other:?}"
                ),
            }
            // A graph of named traces covers no window, so a node of one bounds
            // none.
            for member in ["StartTime", "EndTime"] {
                assert!(
                    service.get(member).is_none_or(Value::is_null),
                    "case {case:?}: {name} must report no {member} in a trace graph, got {service:?}"
                );
            }
            // Every completed call a REPORTING node covers is in its
            // response-time distribution, exactly as in its duration
            // distribution. The `client` node reported no segment and measured
            // nothing of its own: what is known about the requests it sent is
            // carried by its edge into the root service.
            if service.get("Type").and_then(Value::as_str) == Some(SERVICE_TYPE_CLIENT) {
                for member in [
                    "SummaryStatistics",
                    "DurationHistogram",
                    "ResponseTimeHistogram",
                ] {
                    assert!(
                        service.get(member).is_none_or(Value::is_null),
                        "case {case:?}: the client node of {name} measures nothing of its own, so \
                         {member} must be absent, got {service:?}"
                    );
                }
                clients += 1;
            } else {
                let total = total_count(service);
                for member in ["ResponseTimeHistogram", "DurationHistogram"] {
                    let counted = histogram_count(service, member);
                    assert_eq!(
                        counted,
                        Some(total),
                        "case {case:?}: {name} must report {member} over its {total} counted \
                         calls, got {service:?}"
                    );
                }
            }
            for edge in array(service, "Edges") {
                let downstream = edge.get("ReferenceId").and_then(Value::as_i64);
                let counted = histogram_count(edge, "ResponseTimeHistogram");
                assert_eq!(
                    counted,
                    Some(total_count(edge)),
                    "case {case:?}: the edge from {name} to {downstream:?} must report a \
                     response-time histogram over its calls, got {edge:?}"
                );
                assert_eq!(
                    edge.get("Aliases").and_then(Value::as_array),
                    Some(&Vec::new()),
                    "case {case:?}: the edge from {name} to {downstream:?} has no alias, so \
                     Aliases is empty, got {edge:?}"
                );
            }
        }
        assert_eq!(
            roots, 1,
            "case {case:?}: exactly the service that entered the trace states Root, got {services:?}"
        );
        assert_eq!(
            clients, 1,
            "case {case:?}: the root service's callers stand in the graph as one client node, got \
             {services:?}"
        );
    }
}
