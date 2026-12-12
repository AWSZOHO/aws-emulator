// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for SageMaker's `ListContexts`.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.ListContexts`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, so
//! what these tests exercise is what a real SDK client gets. The harness (`Emulator`,
//! `error_code`, `str_field`) is the crate's own, shared from
//! `inference_deployment_lifecycle`.
//!
//! The tests assert RULES over a TABLE of inputs rather than one recorded call: every
//! member of the modelled `SortContextsBy` catalog crossed with every member of
//! `SortOrder`, each filter member at several selectivities and their conjunction, both
//! creation-time bounds, every page size from one entry to past the published
//! `MaxResults` bound and past the service's own ceiling, the per-Region scoping of the
//! result set, and the refusal of inputs outside the documented value sets. Each summary
//! is checked against what `DescribeContext` reads back, so the listing reports stored
//! state rather than anything the request carried.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::ops::types::{
    SORT_CONTEXTS_BY_VALUES, SORT_ORDER_VALUES,
};
use service_com_amazonaws_sagemaker_sagemaker::state::{self, MAX_PAGE_SIZE};

use crate::inference_deployment_lifecycle::{error_code, str_field, Emulator};

/// The service's own server-side page ceiling, read from the service rather than
/// restated, so changing it does not fail these tests for an unrelated reason.
const PAGE_CEILING: usize = MAX_PAGE_SIZE as usize;

/// `MaxResults`' documented default for `ListContexts` ("The maximum number of contexts to
/// return in the response. The default value is 10.").
const DOCUMENTED_DEFAULT_MAX_RESULTS: usize = 10;

/// The source URI two of the seeded contexts share, so a `SourceUri` filter that selects
/// more than one row is distinguishable from one that selects a single context.
const SHARED_URI: &str = "https://example.test/endpoints/shared";

/// The contexts the sort and filter tables range over: the `ContextName`, the
/// `ContextType`, the `SourceUri` of its `Source`, and the offset (in whole seconds from
/// the suite's base instant) of its `CreationTime`.
///
/// Rows differ along what the rules generalise over: the context type (two distinct types
/// plus the empty one `String256`'s `len 0..256` allows), whether two contexts share one
/// source URI, and the creation instant. The names are deliberately in neither creation
/// order nor its reverse, so a `Name` sort and a `CreationTime` sort cannot accidentally
/// agree.
const SEEDED: [(&str, &str, &str, u64); 4] = [
    ("ctxBeta", "Endpoint", "https://example.test/endpoints/1", 0),
    ("ctxDelta", "ModelDeployment", SHARED_URI, 10),
    ("ctxAlpha", "Endpoint", SHARED_URI, 20),
    ("ctxGamma", "", "https://example.test/endpoints/4", 30),
];

/// One seeded context as the store holds it: the name the create carried, the ARN the
/// service minted, and the two instants a reader reports for it in the epoch seconds the
/// wire carries.
struct Seeded {
    name: &'static str,
    arn: String,
    created_at: f64,
    modified_at: f64,
}

/// The `CreateContext` body for one [`SEEDED`] row.
fn create_body(name: &str, context_type: &str, source_uri: &str) -> Value {
    json!({
        "ContextName": name,
        "ContextType": context_type,
        "Source": { "SourceUri": source_uri, "SourceType": "Custom", "SourceId": name },
    })
}

/// An instant whose sub-second part is zero, so every timestamp these tests compare
/// against — stored, listed and sent as a filter bound — is exactly representable both as
/// the modelled `Timestamp` and as the JSON number the wire carries.
fn whole_second_base() -> SystemTime {
    let secs = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("the host clock is at or after the epoch")
        .as_secs();
    SystemTime::UNIX_EPOCH + Duration::from_secs(secs)
}

/// Create [`SEEDED`] over the wire, then set each context's stored creation instant to its
/// row's offset, and answer what `DescribeContext` replays for each one, in creation order.
///
/// The instants are written straight into the ONE shared store the handlers reach through
/// `state::service_state`, so the time ordering is exact and the suite never waits on a
/// clock to separate two creates.
async fn seed(emulator: &Emulator) -> Vec<Seeded> {
    let mut arns = Vec::new();
    for (name, context_type, source_uri, _) in SEEDED {
        let created = emulator
            .ok("CreateContext", &create_body(name, context_type, source_uri))
            .await;
        arns.push(str_field(&created, "ContextArn"));
    }

    let base = whole_second_base();
    {
        let store = state::service_state(&*emulator.engine)
            .expect("the service is mounted on the shared in-memory engine");
        let mut guard = store.lock();
        for (arn, (name, _, _, created)) in arns.iter().zip(SEEDED) {
            let context = guard
                .contexts
                .get_mut(arn)
                .unwrap_or_else(|| panic!("the create stored a context named {name}"));
            context.creation_time = base + Duration::from_secs(created);
        }
    }

    let mut seeded = Vec::new();
    for (arn, (name, _, _, _)) in arns.iter().zip(SEEDED) {
        let described = emulator
            .ok("DescribeContext", &json!({ "ContextName": name }))
            .await;
        seeded.push(Seeded {
            name,
            arn: arn.clone(),
            created_at: number(&described, "CreationTime"),
            modified_at: number(&described, "LastModifiedTime"),
        });
    }
    seeded
}

/// A numeric member of a response body.
fn number(body: &Value, member: &str) -> f64 {
    body.get(member)
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("expected a numeric {member} in {body}"))
}

/// The `ContextArn`s a `ListContexts` response lists, in response order.
fn listed_arns(body: &Value) -> Vec<String> {
    body.get("ContextSummaries")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected a ContextSummaries list in {body}"))
        .iter()
        .map(|summary| str_field(summary, "ContextArn"))
        .collect()
}

/// The ARNs of the seeded contexts named by `names`, in that order.
fn arns_of(seeded: &[Seeded], names: &[&str]) -> Vec<String> {
    names
        .iter()
        .map(|wanted| {
            seeded
                .iter()
                .find(|entry| entry.name == *wanted)
                .unwrap_or_else(|| panic!("no seeded context named {wanted}"))
                .arn
                .clone()
        })
        .collect()
}

/// RULE: `ListContexts` returns the stored contexts of the caller's Region, keeping only
/// those whose `SourceUri` and `ContextType` equal the filters the request carries, and
/// orders them by `SortBy`/`SortOrder` — defaulting to `CreationTime` / `Descending` as
/// both members' model docs state — with the `ContextArn` as the tie-break.
#[tokio::test]
async fn list_contexts_honours_every_documented_sort_and_filter() {
    let emulator = Emulator::new();
    let seeded = seed(&emulator).await;

    let oldest_first = ["ctxBeta", "ctxDelta", "ctxAlpha", "ctxGamma"];
    let newest_first = {
        let mut reversed = oldest_first;
        reversed.reverse();
        reversed
    };
    let name_ascending = ["ctxAlpha", "ctxBeta", "ctxDelta", "ctxGamma"];
    let name_descending = {
        let mut reversed = name_ascending;
        reversed.reverse();
        reversed
    };

    // Rows differ along which sort members are sent, which filter member is used and how
    // selective it is, and whether the filters compose.
    let cases: Vec<(&str, Value, Vec<&str>)> = vec![
        ("documented-defaults", json!({}), newest_first.to_vec()),
        (
            "creation-time-ascending",
            json!({ "SortBy": "CreationTime", "SortOrder": "Ascending" }),
            oldest_first.to_vec(),
        ),
        (
            "creation-time-descending",
            json!({ "SortBy": "CreationTime", "SortOrder": "Descending" }),
            newest_first.to_vec(),
        ),
        (
            "name-ascending",
            json!({ "SortBy": "Name", "SortOrder": "Ascending" }),
            name_ascending.to_vec(),
        ),
        (
            "name-descending",
            json!({ "SortBy": "Name", "SortOrder": "Descending" }),
            name_descending.to_vec(),
        ),
        (
            "sort-order-alone-keeps-the-default-sort-by",
            json!({ "SortOrder": "Ascending" }),
            oldest_first.to_vec(),
        ),
        (
            "sort-by-alone-keeps-the-default-sort-order",
            json!({ "SortBy": "Name" }),
            name_descending.to_vec(),
        ),
        (
            "source-uri-shared-by-two",
            json!({ "SourceUri": SHARED_URI, "SortOrder": "Ascending" }),
            vec!["ctxDelta", "ctxAlpha"],
        ),
        (
            "source-uri-of-one",
            json!({ "SourceUri": "https://example.test/endpoints/1" }),
            vec!["ctxBeta"],
        ),
        (
            "source-uri-is-an-equality-filter-not-a-prefix",
            json!({ "SourceUri": "https://example.test/endpoints/" }),
            vec![],
        ),
        (
            "source-uri-nothing-matches",
            json!({ "SourceUri": "https://example.test/endpoints/absent" }),
            vec![],
        ),
        (
            "context-type-of-two",
            json!({ "ContextType": "Endpoint", "SortOrder": "Ascending" }),
            vec!["ctxBeta", "ctxAlpha"],
        ),
        (
            "context-type-of-one",
            json!({ "ContextType": "ModelDeployment" }),
            vec!["ctxDelta"],
        ),
        (
            // `String256` is `len 0..256`, so the empty string is a legal type and a
            // legal filter: it selects the contexts stored with the empty type.
            "context-type-empty-string",
            json!({ "ContextType": "" }),
            vec!["ctxGamma"],
        ),
        (
            "context-type-nothing-matches",
            json!({ "ContextType": "Nothing" }),
            vec![],
        ),
        (
            "both-filters-compose",
            json!({ "SourceUri": SHARED_URI, "ContextType": "Endpoint" }),
            vec!["ctxAlpha"],
        ),
        (
            "both-filters-compose-to-nothing",
            json!({
                "SourceUri": "https://example.test/endpoints/1",
                "ContextType": "ModelDeployment",
            }),
            vec![],
        ),
    ];

    for (case, body, expected) in &cases {
        let listed = emulator.ok("ListContexts", body).await;
        assert_eq!(
            listed_arns(&listed),
            arns_of(&seeded, expected),
            "case {case}: ListContexts selection and order, got {listed:?}"
        );
        assert!(
            listed.get("NextToken").is_none(),
            "case {case}: a complete page must carry no NextToken, got {listed:?}"
        );
    }

    // The whole modelled grid of sort members is accepted, and each answers the full
    // result set in one of the orders above. The catalogs are the generated
    // `SORT_CONTEXTS_BY_VALUES` / `SORT_ORDER_VALUES`, i.e. the modelled `SortContextsBy`
    // and `SortOrder` members.
    for sort_by in SORT_CONTEXTS_BY_VALUES {
        for sort_order in SORT_ORDER_VALUES {
            let case = format!("SortBy={sort_by}/SortOrder={sort_order}");
            let listed = emulator
                .ok(
                    "ListContexts",
                    &json!({ "SortBy": sort_by, "SortOrder": sort_order }),
                )
                .await;
            let ascending = *sort_order == "Ascending";
            let expected = match (*sort_by, ascending) {
                ("Name", true) => name_ascending,
                ("Name", false) => name_descending,
                (_, true) => oldest_first,
                (_, false) => newest_first,
            };
            assert_eq!(
                listed_arns(&listed),
                arns_of(&seeded, &expected),
                "case {case}: ListContexts order, got {listed:?}"
            );
        }
    }
}

/// RULE: every `ContextSummary` replays the stored context — its minted ARN, its name, the
/// source it holds, its type and the two instants the service recorded — and a listing
/// changes nothing a later caller sees.
#[tokio::test]
async fn list_contexts_summaries_replay_the_stored_context() {
    let emulator = Emulator::new();
    let seeded = seed(&emulator).await;

    let listed = emulator
        .ok(
            "ListContexts",
            &json!({ "SortBy": "CreationTime", "SortOrder": "Ascending" }),
        )
        .await;
    let summaries = listed
        .get("ContextSummaries")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected a ContextSummaries list in {listed}"))
        .clone();
    assert_eq!(
        summaries.len(),
        seeded.len(),
        "every stored context must be listed, got {listed:?}"
    );

    for (index, entry) in seeded.iter().enumerate() {
        let case = entry.name;
        let summary = &summaries[index];
        let (_, context_type, source_uri, _) = SEEDED
            .iter()
            .find(|(name, _, _, _)| *name == entry.name)
            .unwrap_or_else(|| panic!("case {case}: the row that was seeded"));
        assert_eq!(
            str_field(summary, "ContextArn"),
            entry.arn,
            "case {case}: ContextArn in the summary, got {summary:?}"
        );
        assert_eq!(
            str_field(summary, "ContextName"),
            entry.name,
            "case {case}: ContextName in the summary, got {summary:?}"
        );
        assert_eq!(
            summary.get("ContextType").and_then(Value::as_str),
            Some(*context_type),
            "case {case}: ContextType must replay what was stored, got {summary:?}"
        );
        assert_eq!(
            summary
                .get("Source")
                .and_then(|source| source.get("SourceUri"))
                .and_then(Value::as_str),
            Some(*source_uri),
            "case {case}: Source must replay what the context holds, got {summary:?}"
        );
        assert_eq!(
            summary.get("CreationTime").and_then(Value::as_f64),
            Some(entry.created_at),
            "case {case}: CreationTime must be the stored one, got {summary:?}"
        );
        assert_eq!(
            summary.get("LastModifiedTime").and_then(Value::as_f64),
            Some(entry.modified_at),
            "case {case}: LastModifiedTime must be the stored one, got {summary:?}"
        );
        // The listing and the reader agree on the same stored context.
        let described = emulator
            .ok("DescribeContext", &json!({ "ContextName": entry.arn }))
            .await;
        for member in [
            "ContextArn",
            "ContextName",
            "Source",
            "ContextType",
            "CreationTime",
            "LastModifiedTime",
        ] {
            assert_eq!(
                summary.get(member),
                described.get(member),
                "case {case}: {member} must agree with DescribeContext, got {summary:?}"
            );
        }
    }

    // A read changes nothing a later caller sees: the second listing is identical.
    let again = emulator
        .ok(
            "ListContexts",
            &json!({ "SortBy": "CreationTime", "SortOrder": "Ascending" }),
        )
        .await;
    assert_eq!(
        again, listed,
        "ListContexts must be stable across reads, got {again:?}"
    );
}

/// RULE: `CreatedAfter` and `CreatedBefore` keep exactly the contexts on their side of the
/// instant, inclusive of it, and they compose with each other and with the value filters.
#[tokio::test]
async fn list_contexts_filters_on_the_created_time_bounds() {
    let emulator = Emulator::new();
    let seeded = seed(&emulator).await;
    let oldest = seeded[0].created_at;
    let newest = seeded[3].created_at;
    let split = (seeded[1].created_at + seeded[2].created_at) / 2.0;
    let upper_split = (seeded[2].created_at + seeded[3].created_at) / 2.0;

    // Rows differ along which bound is used, which side it selects, whether it falls ON a
    // stored instant, how many bounds compose, and whether a bound falls outside the whole
    // result set.
    let cases: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "created-before-the-split",
            json!({ "CreatedBefore": split, "SortOrder": "Ascending" }),
            vec!["ctxBeta", "ctxDelta"],
        ),
        (
            "created-after-the-split",
            json!({ "CreatedAfter": split, "SortOrder": "Ascending" }),
            vec!["ctxAlpha", "ctxGamma"],
        ),
        (
            // "created on or after": the bound is inclusive, so a timestamp copied straight
            // out of a prior response's `CreationTime` still selects that context.
            "created-after-is-inclusive-of-the-instant",
            json!({ "CreatedAfter": seeded[2].created_at, "SortOrder": "Ascending" }),
            vec!["ctxAlpha", "ctxGamma"],
        ),
        (
            "created-before-is-inclusive-of-the-instant",
            json!({ "CreatedBefore": seeded[1].created_at, "SortOrder": "Ascending" }),
            vec!["ctxBeta", "ctxDelta"],
        ),
        (
            "both-bounds-around-one-context",
            json!({
                "CreatedAfter": split,
                "CreatedBefore": upper_split,
                "SortOrder": "Ascending",
            }),
            vec!["ctxAlpha"],
        ),
        (
            "bound-just-past-the-newest-instant-selects-every-context",
            json!({ "CreatedBefore": newest + 1.0, "SortOrder": "Ascending" }),
            vec!["ctxBeta", "ctxDelta", "ctxAlpha", "ctxGamma"],
        ),
        (
            "bound-just-before-the-oldest-instant-selects-nothing",
            json!({ "CreatedBefore": oldest - 1.0 }),
            vec![],
        ),
        (
            "bound-an-hour-past-the-newest-instant-selects-nothing",
            json!({ "CreatedAfter": newest + 3600.0 }),
            vec![],
        ),
        (
            "bound-composed-with-a-source-uri-filter",
            json!({
                "CreatedAfter": split,
                "SourceUri": SHARED_URI,
                "SortOrder": "Ascending",
            }),
            vec!["ctxAlpha"],
        ),
        (
            "bound-composed-with-a-context-type-filter",
            json!({
                "CreatedBefore": split,
                "ContextType": "Endpoint",
                "SortOrder": "Ascending",
            }),
            vec!["ctxBeta"],
        ),
    ];

    for (case, body, expected) in &cases {
        let listed = emulator.ok("ListContexts", body).await;
        assert_eq!(
            listed_arns(&listed),
            arns_of(&seeded, expected),
            "case {case}: ListContexts selection, got {listed:?}"
        );
    }
}

/// RULE: paging walks the whole ordered result exactly once — each page holds at most the
/// effective page size, a `NextToken` is present only while more remain, and feeding it
/// back resumes immediately after the previous page. The effective size is `MaxResults`
/// where the caller sends one (capped by the service's own ceiling) and this operation's
/// documented default of 10 where it does not.
#[tokio::test]
async fn list_contexts_paging_walks_the_whole_result_exactly_once() {
    let emulator = Emulator::new();
    // More contexts than the documented default page, so a defaulted page and an
    // explicitly sized one are distinguishable. The zero-padded names make the `Name`
    // order below the creation order, without the suite waiting on a clock.
    let mut arns: Vec<String> = Vec::new();
    for index in 0..12 {
        let name = format!("page{index:02}");
        let created = emulator
            .ok(
                "CreateContext",
                &create_body(&name, "Endpoint", &format!("https://example.test/{name}")),
            )
            .await;
        arns.push(str_field(&created, "ContextArn"));
    }

    // Rows: every page size from one entry up to past the end of the result set, plus
    // both published bounds of `MaxResults` (`range 1..100`, from
    // smithy_query(query="operation",operation="ListContexts")).
    for page_size in [1_usize, 2, 5, 11, 12, 13, 100] {
        let case = format!("MaxResults={page_size}");
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0;
        loop {
            let mut body = json!({
                "MaxResults": page_size,
                "SortBy": "Name",
                "SortOrder": "Ascending",
            });
            if let Some(ref value) = token {
                body["NextToken"] = Value::String(value.clone());
            }
            let listed = emulator.ok("ListContexts", &body).await;
            let page = listed_arns(&listed);
            let cap = page_size.min(PAGE_CEILING);
            assert!(
                page.len() <= cap,
                "case {case}: a page must hold at most {cap} entries, got {page:?}"
            );
            seen.extend(page);
            token = listed
                .get("NextToken")
                .and_then(Value::as_str)
                .map(str::to_string);
            pages += 1;
            assert!(
                pages <= arns.len() + 1,
                "case {case}: paging must terminate, got {seen:?}"
            );
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            seen, arns,
            "case {case}: paging must walk the whole ordered result exactly once"
        );
    }

    // No `MaxResults`: the page is this operation's documented default of 10, and the
    // token still walks the rest.
    let first = emulator
        .ok(
            "ListContexts",
            &json!({ "SortBy": "Name", "SortOrder": "Ascending" }),
        )
        .await;
    assert_eq!(
        listed_arns(&first).len(),
        DOCUMENTED_DEFAULT_MAX_RESULTS,
        "case documented-default: the page size must default to 10, got {first:?}"
    );
    let token = first
        .get("NextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case documented-default: expected a NextToken in {first}"))
        .to_string();
    let second = emulator
        .ok(
            "ListContexts",
            &json!({ "NextToken": token, "SortBy": "Name", "SortOrder": "Ascending" }),
        )
        .await;
    assert_eq!(
        listed_arns(&second),
        arns[DOCUMENTED_DEFAULT_MAX_RESULTS..].to_vec(),
        "case documented-default: the token must resume after the first page, got {second:?}"
    );
    assert!(
        second.get("NextToken").is_none(),
        "case documented-default: the last page must carry no NextToken, got {second:?}"
    );
}

/// RULE: the page is capped server-side, so no single call serialises the whole store
/// however large `MaxResults` is — and the resume token still walks the full set.
#[tokio::test]
async fn the_context_page_is_capped_server_side_even_when_the_caller_asks_for_more() {
    let emulator = Emulator::new();
    // Seeded past the ceiling so a capped page and an uncapped one are distinguishable.
    let mut arns: Vec<String> = Vec::new();
    for index in 0..PAGE_CEILING + 3 {
        let name = format!("cap{index:03}");
        let created = emulator
            .ok(
                "CreateContext",
                &create_body(&name, "Endpoint", &format!("https://example.test/{name}")),
            )
            .await;
        arns.push(str_field(&created, "ContextArn"));
    }

    let mut seen: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut body = json!({ "MaxResults": 100, "SortBy": "Name", "SortOrder": "Ascending" });
        if let Some(ref value) = token {
            body["NextToken"] = Value::String(value.clone());
        }
        let listed = emulator.ok("ListContexts", &body).await;
        let page = listed_arns(&listed);
        assert!(
            page.len() <= PAGE_CEILING,
            "case ceiling: a page must hold at most {PAGE_CEILING} entries, got {}",
            page.len()
        );
        seen.extend(page);
        token = listed
            .get("NextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if token.is_none() {
            break;
        }
    }
    assert_eq!(
        seen, arns,
        "case ceiling: the resume token must still walk the whole result exactly once"
    );
}

/// RULE: a context belongs to the Region it was created in, so a listing reports the
/// contexts of the Region the request signed for and never one whose ARN names another;
/// an unsigned request is served by the emulator's default Region.
#[tokio::test]
async fn contexts_are_listed_only_in_the_region_they_were_created_in() {
    let emulator = Emulator::new();
    // Rows differ along the Region, including the emulator default an unsigned request
    // falls back to.
    let regions = ["us-east-1", "us-west-2", "eu-central-1"];
    let mut per_region: Vec<(&str, String)> = Vec::new();
    for region in regions {
        // One name per Region: `ContextName` is unique to the account in a Region, so the
        // same name in each Region is legal and keeps the rows identical apart from the
        // Region under test.
        let (status, created) = emulator
            .call_in(
                region,
                "CreateContext",
                &create_body("regional", "Endpoint", "https://example.test/regional"),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {region}: CreateContext must succeed, got {status} with {created}"
        );
        per_region.push((region, str_field(&created, "ContextArn")));
    }

    for (region, arn) in &per_region {
        let (status, listed) = emulator.call_in(region, "ListContexts", &json!({})).await;
        assert_eq!(
            status, 200,
            "case {region}: ListContexts must succeed, got {status} with {listed}"
        );
        assert_eq!(
            listed_arns(&listed),
            vec![arn.clone()],
            "case {region}: only that Region's context is listed, got {listed:?}"
        );
    }

    // An unsigned request is served by the emulator's default Region (`us-east-1`), so it
    // sees that Region's context and no other.
    let (status, listed) = emulator.call_unsigned("ListContexts", &json!({})).await;
    assert_eq!(
        status, 200,
        "case unsigned: ListContexts must succeed, got {status} with {listed}"
    );
    assert_eq!(
        listed_arns(&listed),
        vec![per_region[0].1.clone()],
        "case unsigned: the default Region's context is listed, got {listed:?}"
    );
}

/// RULE: an input outside a documented value set is refused with HTTP 400
/// `ValidationException` rather than silently ignored, and the refusal changes nothing.
#[tokio::test]
async fn list_contexts_refuses_inputs_outside_the_documented_value_sets() {
    let emulator = Emulator::new();
    let seeded = seed(&emulator).await;

    // Rows: one outside each documented value set — `SortContextsBy`, `SortOrder`,
    // `MaxResults` one past each published bound (`range 1..100`), `SourceUri` outside
    // `len 1..2048`, `ContextType` past `String256`'s 256, `NextToken` past 8192, and a
    // token that names no boundary of the result set.
    let token_of_a_shorter_result_set = {
        let page = emulator
            .ok(
                "ListContexts",
                &json!({ "MaxResults": 1, "SortOrder": "Ascending" }),
            )
            .await;
        page.get("NextToken")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("expected a NextToken in {page}"))
            .to_string()
    };
    let cases: Vec<(&str, Value)> = vec![
        ("sort-by-outside-the-enum", json!({ "SortBy": "Source" })),
        (
            "sort-order-outside-the-enum",
            json!({ "SortOrder": "Sideways" }),
        ),
        ("max-results-below-1", json!({ "MaxResults": 0 })),
        ("max-results-above-100", json!({ "MaxResults": 101 })),
        ("source-uri-empty", json!({ "SourceUri": "" })),
        (
            "source-uri-one-past-the-maximum",
            json!({ "SourceUri": "u".repeat(2049) }),
        ),
        (
            "context-type-one-past-the-maximum",
            json!({ "ContextType": "T".repeat(257) }),
        ),
        (
            "next-token-one-past-the-maximum",
            json!({ "NextToken": "a".repeat(8193) }),
        ),
        (
            "next-token-that-names-no-boundary",
            json!({ "NextToken": "not-a-token" }),
        ),
        (
            // A token minted against one result set names a context the filtered one does
            // not hold, so it is refused rather than silently restarting the walk.
            "next-token-of-another-result-set",
            json!({
                "NextToken": token_of_a_shorter_result_set,
                "ContextType": "ModelDeployment",
                "SortOrder": "Ascending",
            }),
        ),
    ];

    for (case, body) in &cases {
        let (status, parsed) = emulator.call("ListContexts", body).await;
        assert_eq!(
            status, 400,
            "case {case}: ListContexts must be refused, got {status} {parsed}"
        );
        assert_eq!(
            error_code(&parsed),
            "ValidationException",
            "case {case}: refusal code, got {parsed}"
        );
    }

    // Nothing above reached state: every seeded context is still listed, in order.
    let listed = emulator
        .ok(
            "ListContexts",
            &json!({ "SortBy": "CreationTime", "SortOrder": "Ascending" }),
        )
        .await;
    assert_eq!(
        listed_arns(&listed),
        seeded
            .iter()
            .map(|entry| entry.arn.clone())
            .collect::<Vec<String>>(),
        "a refused request must change nothing, got {listed:?}"
    );
}
