// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for SageMaker's `ListActions`.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.ListActions`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, so
//! what these tests exercise is what a real SDK client gets. The harness (`Emulator`,
//! `error_code`, `str_field`) is the crate's own, shared from
//! `inference_deployment_lifecycle`.
//!
//! The tests assert RULES over a TABLE of inputs rather than one recorded call: every
//! member of the modelled `SortActionsBy` catalog crossed with every member of
//! `SortOrder`, each value filter at several selectivities and the refusal of the two
//! together, both creation-time bounds, every page size from one entry to past the published
//! `MaxResults` bound and past the service's own ceiling, the per-Region scoping of the
//! result set, and the refusal of inputs outside the documented value sets. Each summary
//! is checked against what `DescribeAction` reads back, so the listing reports stored
//! state rather than anything the request carried.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::ops::types::{
    SORT_ACTIONS_BY_VALUES, SORT_ORDER_VALUES,
};
use service_com_amazonaws_sagemaker_sagemaker::state::{self, MAX_PAGE_SIZE};

use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator};

/// The service's own server-side page ceiling, read from the service rather than
/// restated, so changing it does not fail these tests for an unrelated reason.
const PAGE_CEILING: usize = MAX_PAGE_SIZE as usize;

/// `MaxResults`' documented default for `ListActions` ("The maximum number of actions to
/// return in the response. The default value is 10.").
const DOCUMENTED_DEFAULT_MAX_RESULTS: usize = 10;

/// The source URI two of the seeded actions share, so a `SourceUri` filter that selects
/// more than one row is distinguishable from one that selects a single action.
const SHARED_URI: &str = "https://example.test/deployments/shared";

/// The actions the sort and filter tables range over: the `ActionName`, the `ActionType`,
/// the `SourceUri` of its `Source`, and the offset (in whole seconds from the suite's base
/// instant) of its `CreationTime`.
///
/// Rows differ along what the rules generalise over: the action type (two distinct types
/// plus the empty one `String256` allows for the FILTER member), whether two actions share
/// one source URI, and the creation instant. The names are deliberately in neither
/// creation order nor its reverse, so a `Name` sort and a `CreationTime` sort cannot
/// accidentally agree.
const SEEDED: [(&str, &str, &str, u64); 4] = [
    ("actBeta", "ModelDeployment", "https://example.test/deployments/1", 0),
    ("actDelta", "Approval", SHARED_URI, 10),
    ("actAlpha", "ModelDeployment", SHARED_URI, 20),
    ("actGamma", "", "https://example.test/deployments/4", 30),
];

/// One seeded action as the store holds it: the name the create carried, the ARN the
/// service minted, and the two instants a reader reports for it in the epoch seconds the
/// wire carries.
struct Seeded {
    name: &'static str,
    arn: String,
    created_at: f64,
    modified_at: f64,
}

/// The `CreateAction` body for one [`SEEDED`] row. `ActionName`, `ActionType` and `Source`
/// are the members the model marks required (smithy_query operation=CreateAction).
fn create_body(name: &str, action_type: &str, source_uri: &str) -> Value {
    json!({
        "ActionName": name,
        "ActionType": action_type,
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

/// Create [`SEEDED`] over the wire, then set each action's stored creation instant to its
/// row's offset, and answer what `DescribeAction` replays for each one, in creation order.
///
/// The instants are written straight into the ONE shared store the handlers reach through
/// `state::service_state`, so the time ordering is exact and the suite never waits on a
/// clock to separate two creates.
async fn seed(emulator: &Emulator) -> Vec<Seeded> {
    let mut arns = Vec::new();
    for (name, action_type, source_uri, _) in SEEDED {
        let created = emulator
            .ok("CreateAction", &create_body(name, action_type, source_uri))
            .await;
        arns.push(str_field(&created, "ActionArn"));
    }

    let base = whole_second_base();
    {
        let store = state::service_state(&*emulator.engine)
            .expect("the service is mounted on the shared in-memory engine");
        let mut guard = store.lock();
        for (arn, (name, _, _, created)) in arns.iter().zip(SEEDED) {
            let action = guard
                .actions
                .get_mut(arn)
                .unwrap_or_else(|| panic!("the create stored an action named {name}"));
            action.creation_time = base + Duration::from_secs(created);
        }
    }

    let mut seeded = Vec::new();
    for (arn, (name, _, _, _)) in arns.iter().zip(SEEDED) {
        let described = emulator
            .ok("DescribeAction", &json!({ "ActionName": name }))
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

/// The `ActionArn`s a `ListActions` response lists, in response order.
fn listed_arns(body: &Value) -> Vec<String> {
    body.get("ActionSummaries")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected an ActionSummaries list in {body}"))
        .iter()
        .map(|summary| str_field(summary, "ActionArn"))
        .collect()
}

/// The ARNs of the seeded actions named by `names`, in that order.
fn arns_of(seeded: &[Seeded], names: &[&str]) -> Vec<String> {
    names
        .iter()
        .map(|wanted| {
            seeded
                .iter()
                .find(|entry| entry.name == *wanted)
                .unwrap_or_else(|| panic!("no seeded action named {wanted}"))
                .arn
                .clone()
        })
        .collect()
}

/// RULE: `ListActions` returns the stored actions of the caller's Region, keeping only
/// those whose `SourceUri` or `ActionType` equals the value filter the request carries,
/// and orders them by `SortBy`/`SortOrder` — defaulting to `CreationTime` / `Descending`
/// as both members' model docs state — with the `ActionArn` as the tie-break.
#[tokio::test]
async fn list_actions_honours_every_documented_sort_and_filter() {
    let emulator = Emulator::new();
    let seeded = seed(&emulator).await;

    let oldest_first = ["actBeta", "actDelta", "actAlpha", "actGamma"];
    let newest_first = {
        let mut reversed = oldest_first;
        reversed.reverse();
        reversed
    };
    let name_ascending = ["actAlpha", "actBeta", "actDelta", "actGamma"];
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
            vec!["actDelta", "actAlpha"],
        ),
        (
            "source-uri-of-one",
            json!({ "SourceUri": "https://example.test/deployments/1" }),
            vec!["actBeta"],
        ),
        (
            "source-uri-is-an-equality-filter-not-a-prefix",
            json!({ "SourceUri": "https://example.test/deployments/" }),
            vec![],
        ),
        (
            "source-uri-nothing-matches",
            json!({ "SourceUri": "https://example.test/deployments/absent" }),
            vec![],
        ),
        (
            "action-type-of-two",
            json!({ "ActionType": "ModelDeployment", "SortOrder": "Ascending" }),
            vec!["actBeta", "actAlpha"],
        ),
        (
            "action-type-of-one",
            json!({ "ActionType": "Approval" }),
            vec!["actDelta"],
        ),
        (
            // `String256` is `len 0..256`, so the empty string is a legal filter value: it
            // selects the actions stored with the empty type.
            "action-type-empty-string",
            json!({ "ActionType": "" }),
            vec!["actGamma"],
        ),
        (
            // The two value filters are not composable: a request naming both is refused
            // (see `list_actions_refuses_both_value_filters_at_once`), so the table's rows
            // name at most one of them.
            "action-type-nothing-matches",
            json!({ "ActionType": "Nothing" }),
            vec![],
        ),
    ];

    for (case, body, expected) in &cases {
        let listed = emulator.ok("ListActions", body).await;
        assert_eq!(
            listed_arns(&listed),
            arns_of(&seeded, expected),
            "case {case}: ListActions selection and order, got {listed:?}"
        );
        assert!(
            listed.get("NextToken").is_none(),
            "case {case}: a complete page must carry no NextToken, got {listed:?}"
        );
    }

    // The whole modelled grid of sort members is accepted, and each answers the full
    // result set in one of the orders above. The catalogs are the generated
    // `SORT_ACTIONS_BY_VALUES` / `SORT_ORDER_VALUES`, i.e. the modelled `SortActionsBy`
    // and `SortOrder` members.
    for sort_by in SORT_ACTIONS_BY_VALUES {
        for sort_order in SORT_ORDER_VALUES {
            let case = format!("SortBy={sort_by}/SortOrder={sort_order}");
            let listed = emulator
                .ok(
                    "ListActions",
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
                "case {case}: ListActions order, got {listed:?}"
            );
        }
    }
}

/// RULE: every `ActionSummary` replays the stored action — its minted ARN, its name, the
/// source it holds, its type, its status where it carries one — and a listing changes
/// nothing a later caller sees.
#[tokio::test]
async fn list_actions_summaries_replay_the_stored_action() {
    let emulator = Emulator::new();
    let seeded = seed(&emulator).await;

    let listed = emulator
        .ok(
            "ListActions",
            &json!({ "SortBy": "CreationTime", "SortOrder": "Ascending" }),
        )
        .await;
    let summaries = listed
        .get("ActionSummaries")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected an ActionSummaries list in {listed}"))
        .clone();
    assert_eq!(
        summaries.len(),
        seeded.len(),
        "every stored action must be listed, got {listed:?}"
    );

    for (index, entry) in seeded.iter().enumerate() {
        let case = entry.name;
        let summary = &summaries[index];
        let (_, action_type, source_uri, _) = SEEDED
            .iter()
            .find(|(name, _, _, _)| *name == entry.name)
            .unwrap_or_else(|| panic!("case {case}: the row that was seeded"));
        assert_eq!(
            str_field(summary, "ActionArn"),
            entry.arn,
            "case {case}: ActionArn in the summary, got {summary:?}"
        );
        assert_eq!(
            str_field(summary, "ActionName"),
            entry.name,
            "case {case}: ActionName in the summary, got {summary:?}"
        );
        assert_eq!(
            summary.get("ActionType").and_then(Value::as_str),
            Some(*action_type),
            "case {case}: ActionType must replay what was stored, got {summary:?}"
        );
        assert_eq!(
            summary
                .get("Source")
                .and_then(|source| source.get("SourceUri"))
                .and_then(Value::as_str),
            Some(*source_uri),
            "case {case}: Source must replay what the action holds, got {summary:?}"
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
        // An action created with no `Status` carries none, so the summary reports none
        // rather than a status nothing set.
        assert!(
            summary.get("Status").is_none(),
            "case {case}: Status must be absent for an action stored without one, \
             got {summary:?}"
        );
        // The listing and the reader agree on the same stored action.
        let described = emulator
            .ok("DescribeAction", &json!({ "ActionName": entry.arn }))
            .await;
        for member in [
            "ActionArn",
            "ActionName",
            "Source",
            "ActionType",
            "Status",
            "CreationTime",
            "LastModifiedTime",
        ] {
            assert_eq!(
                summary.get(member),
                described.get(member),
                "case {case}: {member} must agree with DescribeAction, got {summary:?}"
            );
        }
    }

    // A read changes nothing a later caller sees: the second listing is identical.
    let again = emulator
        .ok(
            "ListActions",
            &json!({ "SortBy": "CreationTime", "SortOrder": "Ascending" }),
        )
        .await;
    assert_eq!(
        again, listed,
        "ListActions must be stable across reads, got {again:?}"
    );
}

/// RULE: a summary's `Status` is the status the action holds, for every member of the
/// modelled `ActionStatus` catalog.
#[tokio::test]
async fn list_actions_summaries_report_every_modelled_status() {
    let emulator = Emulator::new();
    // Rows: every member of the modelled `ActionStatus`
    // (smithy_query shape=ActionStatus, the generated `ACTION_STATUS_VALUES`).
    let statuses = service_com_amazonaws_sagemaker_sagemaker::ops::types::ACTION_STATUS_VALUES;
    for (index, status) in statuses.iter().enumerate() {
        let name = format!("status{index:02}");
        let mut body = create_body(&name, "ModelDeployment", "https://example.test/status");
        body["Status"] = Value::String((*status).to_string());
        emulator.ok("CreateAction", &body).await;
    }

    let listed = emulator
        .ok("ListActions", &json!({ "SortBy": "Name", "SortOrder": "Ascending", "MaxResults": 50 }))
        .await;
    let summaries = listed
        .get("ActionSummaries")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected an ActionSummaries list in {listed}"))
        .clone();
    assert_eq!(
        summaries.len(),
        statuses.len(),
        "every stored action must be listed, got {listed:?}"
    );
    for (summary, status) in summaries.iter().zip(statuses) {
        assert_eq!(
            summary.get("Status").and_then(Value::as_str),
            Some(*status),
            "case {status}: Status must replay what was stored, got {summary:?}"
        );
    }
}

/// RULE: `CreatedAfter` and `CreatedBefore` keep exactly the actions on their side of the
/// instant, inclusive of it, and they compose with each other and with the value filters.
#[tokio::test]
async fn list_actions_filters_on_the_created_time_bounds() {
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
            vec!["actBeta", "actDelta"],
        ),
        (
            "created-after-the-split",
            json!({ "CreatedAfter": split, "SortOrder": "Ascending" }),
            vec!["actAlpha", "actGamma"],
        ),
        (
            // "created on or after": the bound is inclusive, so a timestamp copied straight
            // out of a prior response's `CreationTime` still selects that action.
            "created-after-is-inclusive-of-the-instant",
            json!({ "CreatedAfter": seeded[2].created_at, "SortOrder": "Ascending" }),
            vec!["actAlpha", "actGamma"],
        ),
        (
            "created-before-is-inclusive-of-the-instant",
            json!({ "CreatedBefore": seeded[1].created_at, "SortOrder": "Ascending" }),
            vec!["actBeta", "actDelta"],
        ),
        (
            "both-bounds-around-one-action",
            json!({
                "CreatedAfter": split,
                "CreatedBefore": upper_split,
                "SortOrder": "Ascending",
            }),
            vec!["actAlpha"],
        ),
        (
            "bound-just-past-the-newest-instant-selects-every-action",
            json!({ "CreatedBefore": newest + 1.0, "SortOrder": "Ascending" }),
            vec!["actBeta", "actDelta", "actAlpha", "actGamma"],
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
            vec!["actAlpha"],
        ),
        (
            "bound-composed-with-an-action-type-filter",
            json!({
                "CreatedBefore": split,
                "ActionType": "ModelDeployment",
                "SortOrder": "Ascending",
            }),
            vec!["actBeta"],
        ),
    ];

    for (case, body, expected) in &cases {
        let listed = emulator.ok("ListActions", body).await;
        assert_eq!(
            listed_arns(&listed),
            arns_of(&seeded, expected),
            "case {case}: ListActions selection, got {listed:?}"
        );
    }
}

/// RULE: this listing narrows by ONE value filter, so a request naming both `SourceUri`
/// and `ActionType` is refused with HTTP 400 `ValidationException` instead of being
/// answered with their intersection — whatever the two values select on their own — and the
/// refusal states the one fixed sentence the service answers for that pair, so a client
/// matching on it tells this refusal from any other validation failure.
#[tokio::test]
async fn list_actions_refuses_both_value_filters_at_once() {
    let emulator = Emulator::new();
    let seeded = seed(&emulator).await;

    // Rows differ along what the pair would have selected had the filters composed: one
    // action, nothing at all, the empty type `String256` admits, and the pair sent beside a
    // creation bound, a sort and a page size.
    let cases: Vec<(&str, Value)> = vec![
        (
            "pair-that-would-select-one-action",
            json!({ "SourceUri": SHARED_URI, "ActionType": "ModelDeployment" }),
        ),
        (
            "pair-that-would-select-nothing",
            json!({
                "SourceUri": "https://example.test/deployments/1",
                "ActionType": "Approval",
            }),
        ),
        (
            "pair-whose-type-is-the-empty-string",
            json!({ "SourceUri": SHARED_URI, "ActionType": "" }),
        ),
        (
            "pair-whose-values-match-nothing-stored",
            json!({ "SourceUri": "https://example.test/absent", "ActionType": "Nothing" }),
        ),
        (
            "pair-beside-a-creation-bound-a-sort-and-a-page-size",
            json!({
                "SourceUri": SHARED_URI,
                "ActionType": "ModelDeployment",
                "CreatedBefore": seeded[3].created_at,
                "SortBy": "Name",
                "SortOrder": "Ascending",
                "MaxResults": 1,
            }),
        ),
    ];

    for (case, body) in &cases {
        let (status, parsed) = emulator.call("ListActions", body).await;
        assert_eq!(
            status, 400,
            "case {case}: both value filters must be refused, got {status} {parsed}"
        );
        assert_eq!(
            error_code(&parsed),
            "ValidationException",
            "case {case}: refusal code, got {parsed}"
        );
        // The sentence carries no value off the request: the two names in it are the
        // modelled member names.
        assert_eq!(
            message(&parsed),
            "Either SourceUri or ActionType can be given, but not both.",
            "case {case}: refusal sentence, got {parsed}"
        );
    }

    // Either filter ON ITS OWN, and each one beside a creation bound, a sort and a page
    // size, is still served: it is the pair that is refused, not the members.
    let served: Vec<(&str, Value)> = vec![
        ("source-uri-alone", json!({ "SourceUri": SHARED_URI })),
        ("action-type-alone", json!({ "ActionType": "ModelDeployment" })),
        (
            "source-uri-with-a-bound-a-sort-and-a-page-size",
            json!({
                "SourceUri": SHARED_URI,
                "CreatedBefore": seeded[3].created_at,
                "SortBy": "Name",
                "SortOrder": "Ascending",
                "MaxResults": 1,
            }),
        ),
        (
            "action-type-with-a-bound-a-sort-and-a-page-size",
            json!({
                "ActionType": "ModelDeployment",
                "CreatedAfter": seeded[0].created_at,
                "SortBy": "CreationTime",
                "SortOrder": "Descending",
                "MaxResults": 1,
            }),
        ),
    ];
    for (case, body) in &served {
        let (status, parsed) = emulator.call("ListActions", body).await;
        assert_eq!(
            status, 200,
            "case {case}: one value filter must be served, got {status} {parsed}"
        );
        assert!(
            !listed_arns(&parsed).is_empty(),
            "case {case}: the filter must still select the stored actions, got {parsed:?}"
        );
    }
}

/// RULE: paging walks the whole ordered result exactly once — each page holds at most the
/// effective page size, a `NextToken` is present only while more remain, and feeding it
/// back resumes immediately after the previous page. The effective size is `MaxResults`
/// where the caller sends one (capped by the service's own ceiling) and this operation's
/// documented default of 10 where it does not.
#[tokio::test]
async fn list_actions_paging_walks_the_whole_result_exactly_once() {
    let emulator = Emulator::new();
    // More actions than the documented default page, so a defaulted page and an explicitly
    // sized one are distinguishable. The zero-padded names make the `Name` order below the
    // creation order, without the suite waiting on a clock.
    let mut arns: Vec<String> = Vec::new();
    for index in 0..12 {
        let name = format!("page{index:02}");
        let created = emulator
            .ok(
                "CreateAction",
                &create_body(
                    &name,
                    "ModelDeployment",
                    &format!("https://example.test/{name}"),
                ),
            )
            .await;
        arns.push(str_field(&created, "ActionArn"));
    }

    // Rows: every page size from one entry up to past the end of the result set, plus
    // both published bounds of `MaxResults` (`range 1..100`, from
    // smithy_query(query="operation",operation="ListActions")).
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
            let listed = emulator.ok("ListActions", &body).await;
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
            "ListActions",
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
            "ListActions",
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
async fn the_action_page_is_capped_server_side_even_when_the_caller_asks_for_more() {
    let emulator = Emulator::new();
    // Seeded past the ceiling so a capped page and an uncapped one are distinguishable.
    let mut arns: Vec<String> = Vec::new();
    for index in 0..PAGE_CEILING + 3 {
        let name = format!("cap{index:03}");
        let created = emulator
            .ok(
                "CreateAction",
                &create_body(
                    &name,
                    "ModelDeployment",
                    &format!("https://example.test/{name}"),
                ),
            )
            .await;
        arns.push(str_field(&created, "ActionArn"));
    }

    let mut seen: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut body = json!({ "MaxResults": 100, "SortBy": "Name", "SortOrder": "Ascending" });
        if let Some(ref value) = token {
            body["NextToken"] = Value::String(value.clone());
        }
        let listed = emulator.ok("ListActions", &body).await;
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

/// RULE: an action belongs to the Region it was created in, so a listing reports the
/// actions of the Region the request signed for and never one whose ARN names another;
/// an unsigned request is served by the emulator's default Region.
#[tokio::test]
async fn actions_are_listed_only_in_the_region_they_were_created_in() {
    let emulator = Emulator::new();
    // Rows differ along the Region, including the emulator default an unsigned request
    // falls back to.
    let regions = ["us-east-1", "us-west-2", "eu-central-1"];
    let mut per_region: Vec<(&str, String)> = Vec::new();
    for region in regions {
        // One name per Region: `ActionName` is unique to the account in a Region, so the
        // same name in each Region is legal and keeps the rows identical apart from the
        // Region under test.
        let (status, created) = emulator
            .call_in(
                region,
                "CreateAction",
                &create_body(
                    "regional",
                    "ModelDeployment",
                    "https://example.test/regional",
                ),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {region}: CreateAction must succeed, got {status} with {created}"
        );
        per_region.push((region, str_field(&created, "ActionArn")));
    }

    for (region, arn) in &per_region {
        let (status, listed) = emulator.call_in(region, "ListActions", &json!({})).await;
        assert_eq!(
            status, 200,
            "case {region}: ListActions must succeed, got {status} with {listed}"
        );
        assert_eq!(
            listed_arns(&listed),
            vec![arn.clone()],
            "case {region}: only that Region's action is listed, got {listed:?}"
        );
    }

    // An unsigned request is served by the emulator's default Region (`us-east-1`), so it
    // sees that Region's action and no other.
    let (status, listed) = emulator.call_unsigned("ListActions", &json!({})).await;
    assert_eq!(
        status, 200,
        "case unsigned: ListActions must succeed, got {status} with {listed}"
    );
    assert_eq!(
        listed_arns(&listed),
        vec![per_region[0].1.clone()],
        "case unsigned: the default Region's action is listed, got {listed:?}"
    );
}

/// RULE: a `NextToken` names the boundary the page stopped at, so it resumes exactly after
/// it in a result set that still holds it, and is refused where that boundary is not in the
/// set the request computed — a narrowed selection, or another Region's actions.
#[tokio::test]
async fn an_action_page_token_names_a_boundary_of_the_result_set() {
    let emulator = Emulator::new();
    let seeded = seed(&emulator).await;

    // One entry to a page, oldest first, so the token's boundary is the oldest action.
    let minted_under =
        json!({ "MaxResults": 1, "SortBy": "CreationTime", "SortOrder": "Ascending" });
    let first = emulator.ok("ListActions", &minted_under).await;
    assert_eq!(
        listed_arns(&first),
        arns_of(&seeded, &["actBeta"]),
        "the minting page must be the oldest action, got {first:?}"
    );
    let token = first
        .get("NextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("expected a NextToken in {first}"))
        .to_string();

    // The boundary: the same walk resumes exactly after it.
    let mut resumed_body = minted_under.clone();
    resumed_body["NextToken"] = Value::String(token.clone());
    let resumed = emulator.ok("ListActions", &resumed_body).await;
    assert_eq!(
        listed_arns(&resumed),
        arns_of(&seeded, &["actDelta"]),
        "the token must resume after its boundary, got {resumed:?}"
    );

    // Rows differ along HOW the boundary leaves the result set: a value filter that
    // excludes it, a creation bound that excludes it, and another Region's set.
    let cases: Vec<(&str, Option<&str>, Value)> = vec![
        (
            "a-type-filter-the-boundary-does-not-carry",
            None,
            json!({ "MaxResults": 1, "ActionType": "Approval", "SortOrder": "Ascending" }),
        ),
        (
            "a-created-after-bound-past-the-boundary",
            None,
            json!({
                "MaxResults": 1,
                "CreatedAfter": seeded[2].created_at,
                "SortOrder": "Ascending",
            }),
        ),
        (
            "another-region-whose-set-holds-no-such-action",
            Some("eu-central-1"),
            minted_under.clone(),
        ),
    ];

    for (case, region, body) in &cases {
        let mut body = body.clone();
        body["NextToken"] = Value::String(token.clone());
        let (status, parsed) = match region {
            Some(region) => emulator.call_in(region, "ListActions", &body).await,
            None => emulator.call("ListActions", &body).await,
        };
        assert_eq!(
            status, 400,
            "case {case}: a token naming no boundary must be refused, got {status} {parsed}"
        );
        assert_eq!(
            error_code(&parsed),
            "ValidationException",
            "case {case}: refusal code, got {parsed}"
        );
    }
}

/// RULE: an input outside a documented value set is refused with HTTP 400
/// `ValidationException` rather than silently ignored, and the refusal changes nothing.
#[tokio::test]
async fn list_actions_refuses_inputs_outside_the_documented_value_sets() {
    let emulator = Emulator::new();
    let seeded = seed(&emulator).await;

    // Rows: one outside each documented value set — `SortActionsBy`, `SortOrder`,
    // `MaxResults` one past each published bound (`range 1..100`), `SourceUri` outside
    // `len 1..2048`, `ActionType` past `String256`'s 256, `NextToken` past 8192, and a
    // token that names no boundary of the result set.
    let token_of_a_shorter_result_set = {
        let page = emulator
            .ok(
                "ListActions",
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
            "action-type-one-past-the-maximum",
            json!({ "ActionType": "T".repeat(257) }),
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
            // A token minted against one result set names an action the filtered one does
            // not hold, so it is refused rather than silently restarting the walk.
            "next-token-of-another-result-set",
            json!({
                "NextToken": token_of_a_shorter_result_set,
                "ActionType": "Approval",
                "SortOrder": "Ascending",
            }),
        ),
    ];

    for (case, body) in &cases {
        let (status, parsed) = emulator.call("ListActions", body).await;
        assert_eq!(
            status, 400,
            "case {case}: ListActions must be refused, got {status} {parsed}"
        );
        assert_eq!(
            error_code(&parsed),
            "ValidationException",
            "case {case}: refusal code, got {parsed}"
        );
    }

    // Nothing above reached state: every seeded action is still listed, in order.
    let listed = emulator
        .ok(
            "ListActions",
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
