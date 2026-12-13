// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for SageMaker's `ListExperiments`.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.ListExperiments`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, so what
//! these tests exercise is what a real SDK client gets. The harness is reused from
//! `inference_deployment_lifecycle`.
//!
//! The tests assert RULES over a TABLE of inputs rather than one recorded call: every member
//! of the modelled `SortExperimentsBy` × `SortOrder` grid and both documented defaults, both
//! creation-time bounds (including on a stored instant and outside the whole result set),
//! every page size from one entry to past the published `MaxResults` bound and past the
//! service's own ceiling, and the refusal of inputs outside the documented value sets. Each
//! summary is checked against what `DescribeExperiment` reads back, so the listing reports
//! stored state rather than anything the request carried.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::ops::types::{
    SORT_EXPERIMENTS_BY_VALUES, SORT_ORDER_VALUES,
};
use service_com_amazonaws_sagemaker_sagemaker::state::{entity_key, MAX_PAGE_SIZE};
use service_com_amazonaws_sagemaker_sagemaker::ComAmazonawsSagemakerSagemakerState;

use crate::inference_deployment_lifecycle::{error_code, str_field, Emulator};

/// The service's own server-side page ceiling, read from the service rather than restated,
/// so changing it does not fail this test for an unrelated reason.
const PAGE_CEILING: usize = MAX_PAGE_SIZE as usize;

/// `MaxResults`' documented default for `ListExperiments` ("The maximum number of
/// experiments to return in the response. The default value is 10.", smithy_query
/// operation=ListExperiments).
const DOCUMENTED_DEFAULT_MAX_RESULTS: usize = 10;

/// A whole second the seeded instants are spaced from: the `awsJson1_1` epoch-seconds
/// `Timestamp` represents a whole second exactly, so a bound placed ON a stored instant is a
/// value a client really reads back.
const BASE_SECOND: u64 = 1_700_000_000;

/// How far apart the seeded creation instants are placed.
const SPACING: u64 = 60;

/// One seeded experiment: the case it stands for, its name, the ARN the create minted, the
/// creation instant the store was pinned to and the display name the service resolved.
struct Seeded {
    case: &'static str,
    name: String,
    arn: String,
    created: f64,
    /// The display name the service resolves for this row: the one the create carried, or
    /// the experiment's own name where it carried none.
    display_name: String,
}

/// The experiments the sort, window and paging tables range over, in creation order.
///
/// The names are deliberately NOT in creation order, so a `Name` sort and a `CreationTime`
/// sort are distinguishable. Rows differ along whether `DisplayName`, `Description` and
/// `Tags` are sent, and the case the name is written in.
fn seed_bodies() -> Vec<(&'static str, Value)> {
    vec![
        ("bare", json!({ "ExperimentName": "exp-gamma" })),
        (
            "display-name",
            json!({ "ExperimentName": "exp-alpha", "DisplayName": "AlphaDisplayed" }),
        ),
        (
            "description-and-tags",
            json!({
                "ExperimentName": "Exp-Delta",
                "Description": "the delta experiment",
                "Tags": [{ "Key": "team", "Value": "research" }],
            }),
        ),
        ("another-bare", json!({ "ExperimentName": "exp-beta" })),
    ]
}

/// A numeric member of a response body.
fn number(body: &Value, member: &str) -> f64 {
    body.get(member)
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("expected a numeric {member} in {body}"))
}

/// The `ExperimentName`s a `ListExperiments` response lists, in response order.
fn listed_names(body: &Value) -> Vec<String> {
    body.get("ExperimentSummaries")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected an ExperimentSummaries list in {body}"))
        .iter()
        .map(|summary| str_field(summary, "ExperimentName"))
        .collect()
}

/// Pin the stored creation instant of the experiment `name` to `at`, on the ONE shared store
/// the handler reads through `state::service_state`.
///
/// The emulator's clock picks the nanoseconds of a create, and the `awsJson1_1`
/// epoch-seconds `Timestamp` an f64 carries cannot name a nanosecond instant without
/// rounding — so the ordering and the bounds below are asserted against instants the wire
/// represents exactly, rather than against whatever nanosecond the host happened to be at.
fn pin_creation_instant(emulator: &Emulator, name: &str, at: SystemTime) {
    let state = emulator
        .engine
        .state::<ComAmazonawsSagemakerSagemakerState>();
    let mut store = state.lock();
    let experiment = store
        .experiments
        .get_mut(&entity_key(name))
        .unwrap_or_else(|| panic!("no stored experiment named {name}"));
    experiment.creation_time = at;
    experiment.last_modified_time = at;
}

/// Create [`seed_bodies`]' experiments, pinning each creation instant a minute apart so the
/// `CreationTime` order of the result set is unambiguous without the test depending on how
/// fast the host runs.
async fn seed(emulator: &Emulator) -> Vec<Seeded> {
    let mut seeded = Vec::new();
    for (index, (case, body)) in seed_bodies().into_iter().enumerate() {
        let created = emulator.ok("CreateExperiment", &body).await;
        let name = str_field(&body, "ExperimentName");
        let second = BASE_SECOND + SPACING * index as u64;
        pin_creation_instant(
            emulator,
            &name,
            SystemTime::UNIX_EPOCH + Duration::from_secs(second),
        );
        seeded.push(Seeded {
            case,
            display_name: body
                .get("DisplayName")
                .and_then(Value::as_str)
                .map_or_else(|| name.clone(), str::to_string),
            name,
            arn: str_field(&created, "ExperimentArn"),
            created: second as f64,
        });
    }
    seeded
}

/// The names of the seeded experiments named by `cases`, in that order.
fn names_of(seeded: &[Seeded], cases: &[&str]) -> Vec<String> {
    cases
        .iter()
        .map(|wanted| {
            seeded
                .iter()
                .find(|entry| entry.case == *wanted)
                .unwrap_or_else(|| panic!("no seeded experiment for case {wanted}"))
                .name
                .clone()
        })
        .collect()
}

/// RULE: `ListExperiments` returns the account's stored experiments ordered by
/// `SortBy`/`SortOrder` — defaulting to `CreationTime` / `Descending` as both members' model
/// docs state — with `ExperimentName` as the tie-break.
#[tokio::test]
async fn list_experiments_honours_every_documented_sort() {
    let emulator = Emulator::new();
    let seeded = seed(&emulator).await;

    let oldest_first = ["bare", "display-name", "description-and-tags", "another-bare"];
    let newest_first = {
        let mut reversed = oldest_first;
        reversed.reverse();
        reversed
    };
    // The seeded names, sorted: Exp-Delta, exp-alpha, exp-beta, exp-gamma — the sort is over
    // the stored spelling, so the upper-case name sorts first.
    let by_name = ["description-and-tags", "display-name", "another-bare", "bare"];
    let by_name_descending = {
        let mut reversed = by_name;
        reversed.reverse();
        reversed
    };

    // Rows differ along which sort members the request carries, so each documented default
    // is exercised on its own as well as with the other member set explicitly.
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
            by_name.to_vec(),
        ),
        (
            "name-descending",
            json!({ "SortBy": "Name", "SortOrder": "Descending" }),
            by_name_descending.to_vec(),
        ),
        (
            "sort-by-alone-keeps-the-default-sort-order",
            json!({ "SortBy": "Name" }),
            by_name_descending.to_vec(),
        ),
        (
            "sort-order-alone-keeps-the-default-sort-by",
            json!({ "SortOrder": "Ascending" }),
            oldest_first.to_vec(),
        ),
    ];

    for (case, body, expected) in &cases {
        let listed = emulator.ok("ListExperiments", body).await;
        assert_eq!(
            listed_names(&listed),
            names_of(&seeded, expected),
            "case {case}: ListExperiments order, got {listed:?}"
        );
        assert!(
            listed.get("NextToken").is_none(),
            "case {case}: a complete page must carry no NextToken, got {listed:?}"
        );
    }

    // The whole modelled grid is accepted and each cell answers the full result set in the
    // order its two members name. The catalogs are the generated
    // `SORT_EXPERIMENTS_BY_VALUES` / `SORT_ORDER_VALUES`, i.e. the modelled
    // `SortExperimentsBy` and `SortOrder` members.
    for sort_by in SORT_EXPERIMENTS_BY_VALUES {
        for sort_order in SORT_ORDER_VALUES {
            let case = format!("SortBy={sort_by}/SortOrder={sort_order}");
            let listed = emulator
                .ok(
                    "ListExperiments",
                    &json!({ "SortBy": sort_by, "SortOrder": sort_order }),
                )
                .await;
            let ascending = *sort_order == "Ascending";
            let expected = match (*sort_by, ascending) {
                ("Name", true) => by_name,
                ("Name", false) => by_name_descending,
                (_, true) => oldest_first,
                (_, false) => newest_first,
            };
            assert_eq!(
                listed_names(&listed),
                names_of(&seeded, &expected),
                "case {case}: ListExperiments order, got {listed:?}"
            );
        }
    }
}

/// RULE: every `ExperimentSummary` replays the stored experiment — the ARN the create
/// minted, the display name it stored and the instants it recorded — agreeing member for
/// member with `DescribeExperiment`, and a listing changes nothing a later caller sees.
#[tokio::test]
async fn list_experiment_summaries_replay_the_stored_experiment() {
    let emulator = Emulator::new();
    let seeded = seed(&emulator).await;

    let listed = emulator
        .ok(
            "ListExperiments",
            &json!({ "SortBy": "CreationTime", "SortOrder": "Ascending" }),
        )
        .await;
    let summaries = listed
        .get("ExperimentSummaries")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected an ExperimentSummaries list in {listed}"))
        .clone();
    assert_eq!(
        summaries.len(),
        seeded.len(),
        "every stored experiment must be listed, got {listed:?}"
    );

    for (index, entry) in seeded.iter().enumerate() {
        let case = entry.case;
        let summary = &summaries[index];
        assert_eq!(
            str_field(summary, "ExperimentArn"),
            entry.arn,
            "case {case}: ExperimentArn in the summary, got {summary:?}"
        );
        assert_eq!(
            number(summary, "CreationTime"),
            entry.created,
            "case {case}: the reported CreationTime must be the stored instant, got {summary:?}"
        );
        // `ExperimentSummary$DisplayName`'s model doc: "The name of the experiment as
        // displayed. If DisplayName isn't specified, ExperimentName is displayed." — so an
        // experiment created without one is displayed under its own name.
        assert_eq!(
            str_field(summary, "DisplayName"),
            entry.display_name,
            "case {case}: DisplayName in the summary, got {summary:?}"
        );
        // Every member the summary and the reader share reports the same stored value, so
        // the listing is the store rather than an echo of the listing request.
        let described = emulator
            .ok(
                "DescribeExperiment",
                &json!({ "ExperimentName": entry.name }),
            )
            .await;
        for member in [
            "ExperimentName",
            "ExperimentArn",
            "DisplayName",
            "CreationTime",
            "LastModifiedTime",
        ] {
            assert_eq!(
                summary.get(member),
                described.get(member),
                "case {case}: {member} must agree with DescribeExperiment, got {summary:?}"
            );
        }
        // An experiment created through this API was created by no other SageMaker resource,
        // so no summary carries an `ExperimentSource` — the member the reader also leaves
        // absent (as `Source`).
        assert!(
            summary.get("ExperimentSource").is_none(),
            "case {case}: an experiment created from no source carries no ExperimentSource, \
             got {summary:?}"
        );
        assert!(
            described.get("Source").is_none(),
            "case {case}: DescribeExperiment must agree there is no source, got {described:?}"
        );
    }

    // A read changes nothing a later caller sees: the second listing is identical.
    let again = emulator
        .ok(
            "ListExperiments",
            &json!({ "SortBy": "CreationTime", "SortOrder": "Ascending" }),
        )
        .await;
    assert_eq!(
        again, listed,
        "ListExperiments must be stable across reads, got {again:?}"
    );
}

/// RULE: a display name an update writes is what both the listing and the reader report
/// afterwards, so the summary follows the stored record rather than the create's input.
#[tokio::test]
async fn an_updated_experiment_display_name_reaches_the_listing() {
    let emulator = Emulator::new();
    let seeded = seed(&emulator).await;

    // Rows differ along whether the experiment was created WITH a display name, so the
    // update both sets one for the first time and replaces one.
    let cases = [("bare", "GammaRenamed"), ("display-name", "AlphaRenamed")];
    for (case, display_name) in cases {
        let name = names_of(&seeded, &[case]).remove(0);
        emulator
            .ok(
                "UpdateExperiment",
                &json!({ "ExperimentName": name, "DisplayName": display_name }),
            )
            .await;

        let described = emulator
            .ok("DescribeExperiment", &json!({ "ExperimentName": name }))
            .await;
        assert_eq!(
            str_field(&described, "DisplayName"),
            display_name,
            "case {case}: DescribeExperiment must report the updated display name, got \
             {described:?}"
        );

        let listed = emulator
            .ok("ListExperiments", &json!({ "SortBy": "Name" }))
            .await;
        let summary = listed
            .get("ExperimentSummaries")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("expected an ExperimentSummaries list in {listed}"))
            .iter()
            .find(|summary| str_field(summary, "ExperimentName") == name)
            .unwrap_or_else(|| panic!("case {case}: {name} must still be listed, got {listed}"))
            .clone();
        assert_eq!(
            str_field(&summary, "DisplayName"),
            display_name,
            "case {case}: the summary must report the updated display name, got {summary:?}"
        );
        assert_eq!(
            summary.get("LastModifiedTime"),
            described.get("LastModifiedTime"),
            "case {case}: LastModifiedTime must agree with DescribeExperiment, got {summary:?}"
        );
    }
}

/// RULE: `CreatedAfter` and `CreatedBefore` keep exactly the experiments on their side of
/// the instant, INCLUSIVE of it, and they compose with each other and with the sort.
#[tokio::test]
async fn list_experiments_filters_on_the_created_time_bounds() {
    let emulator = Emulator::new();
    let seeded = seed(&emulator).await;
    let split = (seeded[1].created + seeded[2].created) / 2.0;
    let upper_split = (seeded[2].created + seeded[3].created) / 2.0;

    // Rows differ along which bound is used, which side it selects, whether it falls ON a
    // stored instant or between two, how many bounds compose, and whether a bound falls
    // outside the whole result set.
    let cases: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "created-before-the-split",
            json!({ "CreatedBefore": split, "SortOrder": "Ascending" }),
            vec!["bare", "display-name"],
        ),
        (
            "created-after-the-split",
            json!({ "CreatedAfter": split, "SortOrder": "Ascending" }),
            vec!["description-and-tags", "another-bare"],
        ),
        (
            "both-bounds-around-one-experiment",
            json!({
                "CreatedAfter": split,
                "CreatedBefore": upper_split,
                "SortOrder": "Ascending",
            }),
            vec!["description-and-tags"],
        ),
        (
            // The bounds are inclusive of the instant they name.
            "created-after-on-a-stored-instant",
            json!({ "CreatedAfter": seeded[2].created, "SortOrder": "Ascending" }),
            vec!["description-and-tags", "another-bare"],
        ),
        (
            "created-before-on-a-stored-instant",
            json!({ "CreatedBefore": seeded[1].created, "SortOrder": "Ascending" }),
            vec!["bare", "display-name"],
        ),
        (
            "both-bounds-on-one-stored-instant",
            json!({
                "CreatedAfter": seeded[1].created,
                "CreatedBefore": seeded[1].created,
            }),
            vec!["display-name"],
        ),
        (
            "bound-one-second-before-the-oldest-instant-selects-nothing",
            json!({ "CreatedBefore": seeded[0].created - 1.0 }),
            vec![],
        ),
        (
            "bound-an-hour-past-the-newest-instant-selects-nothing",
            json!({ "CreatedAfter": seeded[3].created + 3600.0 }),
            vec![],
        ),
        (
            "bound-composed-with-a-name-sort",
            json!({
                "CreatedBefore": upper_split,
                "SortBy": "Name",
                "SortOrder": "Ascending",
            }),
            vec!["description-and-tags", "display-name", "bare"],
        ),
        (
            "no-bound-lists-the-whole-account",
            json!({ "SortOrder": "Ascending" }),
            vec!["bare", "display-name", "description-and-tags", "another-bare"],
        ),
    ];

    for (case, body, expected) in &cases {
        let listed = emulator.ok("ListExperiments", body).await;
        assert_eq!(
            listed_names(&listed),
            names_of(&seeded, expected),
            "case {case}: ListExperiments selection, got {listed:?}"
        );
    }
}

/// RULE: paging walks the whole ordered result exactly once — each page holds at most the
/// effective page size, a `NextToken` is present only while more remain, and feeding it back
/// resumes immediately after the previous page. The effective size is `MaxResults` where the
/// caller sends one (capped by the service's own ceiling) and this operation's documented
/// default of 10 where it does not.
#[tokio::test]
async fn list_experiments_paging_walks_the_whole_result_exactly_once() {
    let emulator = Emulator::new();
    // More experiments than the documented default page, so a defaulted page and an
    // explicitly sized one are distinguishable. The names sort in creation order, and each
    // creation instant is pinned, so neither the `Name` nor the `CreationTime` walk depends
    // on the host's clock.
    let mut names: Vec<String> = Vec::new();
    for index in 0..12_u64 {
        let name = format!("page-{index:02}");
        emulator
            .ok("CreateExperiment", &json!({ "ExperimentName": name }))
            .await;
        pin_creation_instant(
            &emulator,
            &name,
            SystemTime::UNIX_EPOCH + Duration::from_secs(BASE_SECOND + index * SPACING),
        );
        names.push(name);
    }

    // Rows: every page size from one entry up to past the end of the result set, plus both
    // published bounds of `MaxResults` (`range 1..100`, from
    // smithy_query(query="operation",operation="ListExperiments")).
    for page_size in [1_usize, 2, 5, 11, 12, 13, 100] {
        let case = format!("MaxResults={page_size}");
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0;
        loop {
            let mut body = json!({ "MaxResults": page_size, "SortOrder": "Ascending" });
            if let Some(ref value) = token {
                body["NextToken"] = Value::String(value.clone());
            }
            let listed = emulator.ok("ListExperiments", &body).await;
            let page = listed_names(&listed);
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
                pages <= names.len() + 1,
                "case {case}: paging must terminate, got {seen:?}"
            );
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            seen, names,
            "case {case}: paging must walk the whole ordered result exactly once"
        );
    }

    // No `MaxResults`: the page is this operation's documented default of 10, and the token
    // still walks the rest.
    let first = emulator
        .ok("ListExperiments", &json!({ "SortOrder": "Ascending" }))
        .await;
    assert_eq!(
        listed_names(&first).len(),
        DOCUMENTED_DEFAULT_MAX_RESULTS,
        "case documented-default: the page size must default to 10, got {first:?}"
    );
    let token = str_field(&first, "NextToken");
    let second = emulator
        .ok(
            "ListExperiments",
            &json!({ "NextToken": token, "SortOrder": "Ascending" }),
        )
        .await;
    assert_eq!(
        listed_names(&second),
        names[DOCUMENTED_DEFAULT_MAX_RESULTS..].to_vec(),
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
async fn the_experiment_page_is_capped_server_side_even_when_the_caller_asks_for_more() {
    let emulator = Emulator::new();
    // Seeded past the ceiling so a capped page and an uncapped one are distinguishable. The
    // walk below is over the `Name` sort, so it does not depend on the creation instants.
    let mut names: Vec<String> = Vec::new();
    for index in 0..PAGE_CEILING + 3 {
        let name = format!("cap-{index:03}");
        emulator
            .ok("CreateExperiment", &json!({ "ExperimentName": name }))
            .await;
        names.push(name);
    }

    let mut seen: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut body = json!({ "MaxResults": 100, "SortBy": "Name", "SortOrder": "Ascending" });
        if let Some(ref value) = token {
            body["NextToken"] = Value::String(value.clone());
        }
        let listed = emulator.ok("ListExperiments", &body).await;
        let page = listed_names(&listed);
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
    names.sort();
    assert_eq!(
        seen, names,
        "case ceiling: the resume token must walk the whole result exactly once"
    );
}

/// RULE: an input outside a documented value set is refused with HTTP 400
/// `ValidationException` rather than silently ignored, and the refusal changes nothing.
#[tokio::test]
async fn list_experiments_refuses_inputs_outside_the_documented_value_sets() {
    let emulator = Emulator::new();
    let seeded = seed(&emulator).await;

    let token_of_the_whole_result_set = {
        let page = emulator
            .ok(
                "ListExperiments",
                &json!({ "MaxResults": 1, "SortBy": "Name", "SortOrder": "Ascending" }),
            )
            .await;
        str_field(&page, "NextToken")
    };
    // Rows: one outside each documented value set — `SortExperimentsBy`, `SortOrder`,
    // `MaxResults` one past each published bound (`range 1..100`), `NextToken` past its
    // published maximum of 8192, a token that names no boundary of the result set, and a
    // token of a LONGER result set fed to a windowed one.
    let cases: Vec<(&str, Value)> = vec![
        ("sort-by-outside-the-enum", json!({ "SortBy": "Status" })),
        (
            "sort-order-outside-the-enum",
            json!({ "SortOrder": "Sideways" }),
        ),
        ("max-results-below-1", json!({ "MaxResults": 0 })),
        ("max-results-above-100", json!({ "MaxResults": 101 })),
        (
            "next-token-one-past-the-maximum",
            json!({ "NextToken": "a".repeat(8193) }),
        ),
        (
            "next-token-that-names-no-boundary",
            json!({ "NextToken": "not-a-token" }),
        ),
        (
            // A token minted against the whole result set names an experiment the windowed
            // one does not hold, so it is refused rather than silently restarting the walk.
            "next-token-of-another-result-set",
            json!({
                "NextToken": token_of_the_whole_result_set,
                "CreatedAfter": seeded[3].created,
                "SortBy": "Name",
                "SortOrder": "Ascending",
            }),
        ),
    ];

    for (case, body) in &cases {
        let (status, parsed) = emulator.call("ListExperiments", body).await;
        assert_eq!(
            status, 400,
            "case {case}: ListExperiments must be refused, got {status} {parsed}"
        );
        assert_eq!(
            error_code(&parsed),
            "ValidationException",
            "case {case}: refusal code, got {parsed}"
        );
    }

    // Nothing above reached state: every seeded experiment is still listed, in order.
    let listed = emulator
        .ok(
            "ListExperiments",
            &json!({ "SortBy": "CreationTime", "SortOrder": "Ascending" }),
        )
        .await;
    assert_eq!(
        listed_names(&listed),
        seeded
            .iter()
            .map(|entry| entry.name.clone())
            .collect::<Vec<String>>(),
        "a refused request must change nothing, got {listed:?}"
    );
}

/// RULE: the listing reports what the store holds, so an experiment `DeleteExperiment`
/// removes stops being listed while every other one stays.
#[tokio::test]
async fn a_deleted_experiment_leaves_the_listing() {
    let emulator = Emulator::new();
    let seeded = seed(&emulator).await;

    // Rows differ along which row of the seed is removed: one created bare and one created
    // with a display name, a description and tags.
    for case in ["bare", "description-and-tags"] {
        let name = names_of(&seeded, &[case]).remove(0);
        emulator
            .ok("DeleteExperiment", &json!({ "ExperimentName": name }))
            .await;
        let listed = emulator
            .ok("ListExperiments", &json!({ "SortOrder": "Ascending" }))
            .await;
        assert!(
            !listed_names(&listed).contains(&name),
            "case {case}: a deleted experiment must stop being listed, got {listed:?}"
        );
    }

    let listed = emulator
        .ok(
            "ListExperiments",
            &json!({ "SortBy": "CreationTime", "SortOrder": "Ascending" }),
        )
        .await;
    assert_eq!(
        listed_names(&listed),
        names_of(&seeded, &["display-name", "another-bare"]),
        "the experiments nothing deleted must still be listed, got {listed:?}"
    );
}
