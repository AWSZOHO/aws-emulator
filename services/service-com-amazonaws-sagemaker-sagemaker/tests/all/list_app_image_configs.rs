// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for SageMaker AI's `ListAppImageConfigs`.
//!
//! Every case goes over the wire (`POST /` with
//! `X-Amz-Target: SageMaker.ListAppImageConfigs`, `awsJson1_1`) through the same
//! `MultiServiceRouter` the production router uses, so what these tests exercise is what a
//! real SDK client gets. The harness is the shared one from
//! `inference_deployment_lifecycle`.
//!
//! The tests assert RULES over TABLES of inputs rather than one recorded call: every
//! documented `SortBy`/`SortOrder` pair and the documented defaults, the name-substring
//! filter, both sides and both inclusive bounds of all four time ranges, the page sizes
//! from one entry to past the published `MaxResults` bound, the members each listed entry
//! replays, and the refusal of a name sort combined with a name filter.
//!
//! The records are created through `CreateAppImageConfig`, and the two timestamps of the
//! seeded records are then restamped to instants this suite CHOSE (see [`stamp_times`]),
//! so the ordering and bound rows are decided by those instants rather than by how fast
//! the host ran the creates — no case waits for the clock.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::ops::types::{
    APP_IMAGE_CONFIG_SORT_KEY_VALUES, SORT_ORDER_VALUES,
};
use service_com_amazonaws_sagemaker_sagemaker::state::{MAX_PAGE_SIZE, STALE_PAGE_TOKEN};
use service_com_amazonaws_sagemaker_sagemaker::ComAmazonawsSagemakerSagemakerState;

use crate::inference_deployment_lifecycle::{
    error_code, f64_field, message, str_field, Emulator,
};

/// The instant the seeded records' stamped timestamps are measured from: a fixed point,
/// so every expectation below is the same on every host and in every run. Whole seconds,
/// which the epoch-seconds `Timestamp` of the awsJson protocols carries without loss, so a
/// bound sent back as a stored instant compares equal to it.
const BASE_EPOCH_SECONDS: u64 = 1_767_225_600;

/// The seeded configurations: name, `CreationTime` offset and `LastModifiedTime` offset in
/// seconds from [`BASE_EPOCH_SECONDS`].
///
/// The three orders the model's `AppImageConfigSortKey` names are deliberately all
/// DIFFERENT here — the names are not in creation order and the modification order is a
/// third permutation — so a sort cannot pass by accidentally agreeing with another key.
const SEEDED: [(&str, u64, u64); 5] = [
    ("mango", 0, 0),
    ("apple", 60, 420),
    ("cherry", 120, 120),
    ("banana", 180, 300),
    ("date-fruit", 240, 240),
];

/// The service's own server-side page ceiling, read from the service rather than restated,
/// so changing it does not fail this test for an unrelated reason.
const PAGE_CEILING: usize = MAX_PAGE_SIZE as usize;

/// `MaxResults`' documented default for this operation ("The default value is 10." — its
/// own member doc, `smithy_query` operation=ListAppImageConfigs).
const DOCUMENTED_DEFAULT_MAX_RESULTS: usize = 10;

/// The sentence AWS refuses a `Name` sort combined with a name filter with.
const NAME_SORT_WITH_NAME_FILTER: &str = "Name cannot be used both as a SortBy and as a filter";

/// `BASE_EPOCH_SECONDS` plus `offset` seconds, as an instant and as the epoch-seconds
/// number the wire carries.
fn at(offset: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(BASE_EPOCH_SECONDS + offset)
}

/// See [`at`].
fn wire_instant(offset: u64) -> f64 {
    (BASE_EPOCH_SECONDS + offset) as f64
}

/// `KernelSpecs` is `len 1..5` (`smithy_query` shape=KernelSpecs), so `count` stays inside
/// the published bounds.
fn kernel_gateway(count: usize) -> Value {
    let specs: Vec<Value> = (0..count)
        .map(|index| json!({ "Name": format!("kernel{index}"), "DisplayName": format!("K{index}") }))
        .collect();
    json!({
        "KernelSpecs": specs,
        "FileSystemConfig": { "MountPath": "/home/sagemaker-user", "DefaultUid": 1000, "DefaultGid": 100 },
    })
}

/// Restamp one stored configuration's two timestamps to the chosen instants.
///
/// The record itself is created through `CreateAppImageConfig`; only the instants the
/// SERVICE assigns — the one part of a record no request can choose — are replaced, which
/// is what lets the ordering and bound rows below be exact instead of racing the clock.
fn stamp_times(emulator: &Emulator, name: &str, created: SystemTime, modified: SystemTime) {
    let state = emulator
        .engine
        .state::<ComAmazonawsSagemakerSagemakerState>();
    let mut store = state.lock();
    let config = store
        .app_image_configs
        .get_mut(name)
        .unwrap_or_else(|| panic!("expected a stored AppImageConfig named {name}"));
    config.creation_time = created;
    config.last_modified_time = modified;
}

/// Create one configuration per [`SEEDED`] row and stamp its instants.
async fn seed(emulator: &Emulator) {
    for (index, (name, created, modified)) in SEEDED.iter().enumerate() {
        emulator
            .ok(
                "CreateAppImageConfig",
                &json!({
                    "AppImageConfigName": name,
                    "KernelGatewayImageConfig": kernel_gateway(index % 4 + 1),
                }),
            )
            .await;
        stamp_times(emulator, name, at(*created), at(*modified));
    }
}

/// The `AppImageConfigName`s a response lists, in response order.
fn listed_names(body: &Value) -> Vec<String> {
    body.get("AppImageConfigs")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected an AppImageConfigs list in {body}"))
        .iter()
        .map(|config| str_field(config, "AppImageConfigName"))
        .collect()
}

/// The order [`SEEDED`] takes under `sort_by` ascending. No two records share a sort key,
/// so the descending order is this one reversed and the name tie-break never decides a
/// row here ([`list_app_image_configs_ties_are_broken_by_name_in_both_directions`] covers
/// the tie).
fn ascending_order(sort_by: &str) -> Vec<&'static str> {
    match sort_by {
        "Name" => vec!["apple", "banana", "cherry", "date-fruit", "mango"],
        "LastModifiedTime" => vec!["mango", "cherry", "date-fruit", "banana", "apple"],
        // The remaining member is `CreationTime`, this listing's documented default.
        _ => vec!["mango", "apple", "cherry", "banana", "date-fruit"],
    }
}

/// See [`ascending_order`].
fn expected_order(sort_by: &str, sort_order: &str) -> Vec<String> {
    let mut order: Vec<String> = ascending_order(sort_by)
        .into_iter()
        .map(str::to_string)
        .collect();
    if sort_order == "Descending" {
        order.reverse();
    }
    order
}

/// RULE: `ListAppImageConfigs` reports the stored configurations ordered by the requested
/// `SortBy` key in the requested `SortOrder`, defaulting to `CreationTime` / `Descending`
/// as both members' model docs state.
#[tokio::test]
async fn list_app_image_configs_honours_every_documented_sort_key_and_order() {
    let emulator = Emulator::new();
    seed(&emulator).await;

    // Rows: every pair of the two modelled enums (`APP_IMAGE_CONFIG_SORT_KEY_VALUES` x
    // `SORT_ORDER_VALUES`, the generated member lists), so no documented value is untested.
    for sort_by in APP_IMAGE_CONFIG_SORT_KEY_VALUES {
        for sort_order in SORT_ORDER_VALUES {
            let case = format!("SortBy={sort_by} SortOrder={sort_order}");
            let listed = emulator
                .ok(
                    "ListAppImageConfigs",
                    &json!({ "SortBy": sort_by, "SortOrder": sort_order }),
                )
                .await;
            assert_eq!(
                listed_names(&listed),
                expected_order(sort_by, sort_order),
                "case {case}: listed order, got {listed:?}"
            );
            assert!(
                listed.get("NextToken").is_none(),
                "case {case}: a complete page must carry no NextToken, got {listed:?}"
            );
        }
    }

    // Rows: each member sent alone, so each default is observed where the other is
    // explicit, and both absent.
    let defaults: Vec<(&str, Value, Vec<String>)> = vec![
        (
            "both-absent",
            json!({}),
            expected_order("CreationTime", "Descending"),
        ),
        (
            "sort-by-absent",
            json!({ "SortOrder": "Ascending" }),
            expected_order("CreationTime", "Ascending"),
        ),
        (
            "sort-order-absent",
            json!({ "SortBy": "Name" }),
            expected_order("Name", "Descending"),
        ),
    ];
    for (case, body, expected) in defaults {
        let listed = emulator.ok("ListAppImageConfigs", &body).await;
        assert_eq!(
            listed_names(&listed),
            expected,
            "case {case}: the documented default must apply, got {listed:?}"
        );
    }
}

/// RULE: the sort key alone is reversed by `SortOrder`; configurations sharing a sort key
/// keep one order — their name ascending — whichever way the page is sorted.
#[tokio::test]
async fn list_app_image_configs_ties_are_broken_by_name_in_both_directions() {
    let emulator = Emulator::new();
    seed(&emulator).await;
    // Three records share one creation instant, the other two keep their own, so the tie
    // is decided inside a larger ordered result rather than on its own.
    for name in ["cherry", "mango", "banana"] {
        stamp_times(&emulator, name, at(120), at(120));
    }

    let cases: Vec<(&str, Vec<&str>)> = vec![
        // Ascending: the shared instant sits between `apple` (60) and `date-fruit` (240),
        // and inside it the three names run ascending.
        (
            "Ascending",
            vec!["apple", "banana", "cherry", "mango", "date-fruit"],
        ),
        // Descending: the groups reverse, the names inside the tie do NOT.
        (
            "Descending",
            vec!["date-fruit", "banana", "cherry", "mango", "apple"],
        ),
    ];
    for (sort_order, expected) in cases {
        let listed = emulator
            .ok(
                "ListAppImageConfigs",
                &json!({ "SortBy": "CreationTime", "SortOrder": sort_order }),
            )
            .await;
        assert_eq!(
            listed_names(&listed),
            expected,
            "case SortOrder={sort_order}: the tie-break must stay the name ascending, got {listed:?}"
        );
    }
}

/// RULE: `NameContains` selects the configurations whose name CONTAINS the value, matched
/// anywhere in the name and byte for byte.
#[tokio::test]
async fn list_app_image_configs_filters_on_a_name_substring() {
    let emulator = Emulator::new();
    seed(&emulator).await;

    // Rows differ along where the needle matches (whole name, prefix, infix, suffix), how
    // many it selects, its case, and whether it selects nothing at all.
    let cases: Vec<(&str, Vec<&str>)> = vec![
        ("an", vec!["mango", "banana"]),
        ("mango", vec!["mango"]),
        ("a", vec!["mango", "apple", "banana", "date-fruit"]),
        ("fruit", vec!["date-fruit"]),
        ("e", vec!["apple", "cherry", "date-fruit"]),
        ("Mango", vec![]),
        ("nosuchthing", vec![]),
    ];
    for (needle, expected) in cases {
        let listed = emulator
            .ok(
                "ListAppImageConfigs",
                &json!({ "NameContains": needle, "SortBy": "CreationTime", "SortOrder": "Ascending" }),
            )
            .await;
        let expected: Vec<String> = ascending_order("CreationTime")
            .into_iter()
            .filter(|name| expected.contains(name))
            .map(str::to_string)
            .collect();
        assert_eq!(
            listed_names(&listed),
            expected,
            "case NameContains={needle}: selection, got {listed:?}"
        );
    }
}

/// RULE: each of the four time bounds selects the configurations on its side of the
/// instant, every bound INCLUSIVE of a configuration carrying exactly that instant, and the
/// bounds compose with each other and with the name filter.
#[tokio::test]
async fn list_app_image_configs_filters_on_the_creation_and_modified_time_bounds() {
    let emulator = Emulator::new();
    seed(&emulator).await;

    // Rows differ along which bound is used, which side it selects, whether it sits
    // exactly on a stored instant (inclusive) or between two, how many bounds compose, and
    // whether the selection is everything or nothing.
    let cases: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "creation-after-on-a-stored-instant-is-inclusive",
            json!({ "CreationTimeAfter": wire_instant(120) }),
            vec!["cherry", "banana", "date-fruit"],
        ),
        (
            "creation-before-on-a-stored-instant-is-inclusive",
            json!({ "CreationTimeBefore": wire_instant(120) }),
            vec!["mango", "apple", "cherry"],
        ),
        (
            "creation-after-between-two-instants",
            json!({ "CreationTimeAfter": wire_instant(90) }),
            vec!["cherry", "banana", "date-fruit"],
        ),
        (
            "creation-bounds-around-one-configuration",
            json!({
                "CreationTimeAfter": wire_instant(90),
                "CreationTimeBefore": wire_instant(150),
            }),
            vec!["cherry"],
        ),
        (
            "creation-before-the-first-instant-selects-nothing",
            json!({ "CreationTimeBefore": wire_instant(0) - 1.0 }),
            vec![],
        ),
        (
            "creation-after-past-the-last-instant-selects-nothing",
            json!({ "CreationTimeAfter": wire_instant(240) + 1.0 }),
            vec![],
        ),
        (
            "creation-bounds-spanning-every-instant",
            json!({
                "CreationTimeAfter": wire_instant(0),
                "CreationTimeBefore": wire_instant(240),
            }),
            vec!["mango", "apple", "cherry", "banana", "date-fruit"],
        ),
        (
            "modified-after-on-a-stored-instant-is-inclusive",
            json!({ "ModifiedTimeAfter": wire_instant(240) }),
            vec!["banana", "date-fruit", "apple"],
        ),
        (
            "modified-before-on-a-stored-instant-is-inclusive",
            json!({ "ModifiedTimeBefore": wire_instant(240) }),
            vec!["mango", "cherry", "date-fruit"],
        ),
        (
            "modified-bounds-around-one-configuration",
            json!({
                "ModifiedTimeAfter": wire_instant(250),
                "ModifiedTimeBefore": wire_instant(350),
            }),
            vec!["banana"],
        ),
        (
            "a-creation-and-a-modified-bound-compose",
            json!({
                "CreationTimeAfter": wire_instant(60),
                "ModifiedTimeBefore": wire_instant(300),
            }),
            vec!["cherry", "banana", "date-fruit"],
        ),
        (
            "a-bound-composes-with-the-name-filter",
            json!({
                "CreationTimeAfter": wire_instant(60),
                "NameContains": "an",
            }),
            vec!["banana"],
        ),
    ];

    for (case, mut body, expected) in cases {
        body["SortBy"] = json!("CreationTime");
        body["SortOrder"] = json!("Ascending");
        let listed = emulator.ok("ListAppImageConfigs", &body).await;
        let expected: Vec<String> = ascending_order("CreationTime")
            .into_iter()
            .filter(|name| expected.contains(name))
            .map(str::to_string)
            .collect();
        assert_eq!(
            listed_names(&listed),
            expected,
            "case {case}: selection, got {listed:?}"
        );
    }
}

/// RULE: a listed entry replays every member of the configuration the store holds — the
/// same ARN, name, instants and app configuration a `DescribeAppImageConfig` reports, after
/// an update as well as after the create.
#[tokio::test]
async fn each_listed_app_image_config_replays_what_the_store_holds() {
    let emulator = Emulator::new();
    seed(&emulator).await;

    // An update replaces one record's KernelGateway configuration whole, so the listing
    // has to report live state rather than a create-time snapshot.
    let replacement = json!({
        "KernelSpecs": [{ "Name": "replaced", "DisplayName": "Replaced" }],
        "FileSystemConfig": { "MountPath": "/mnt/new", "DefaultUid": 0, "DefaultGid": 0 },
    });
    emulator
        .ok(
            "UpdateAppImageConfig",
            &json!({
                "AppImageConfigName": "cherry",
                "KernelGatewayImageConfig": replacement,
                "CodeEditorAppImageConfig": { "ContainerConfig": { "ContainerEntrypoint": ["code"] } },
            }),
        )
        .await;

    let listed = emulator
        .ok(
            "ListAppImageConfigs",
            &json!({ "SortBy": "Name", "SortOrder": "Ascending" }),
        )
        .await;
    let entries = listed
        .get("AppImageConfigs")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected an AppImageConfigs list in {listed}"))
        .clone();
    assert_eq!(
        entries.len(),
        SEEDED.len(),
        "case every-record: the listing must report every stored configuration, got {listed:?}"
    );

    for entry in &entries {
        let name = str_field(entry, "AppImageConfigName");
        let described = emulator
            .ok(
                "DescribeAppImageConfig",
                &json!({ "AppImageConfigName": name }),
            )
            .await;
        for member in [
            "AppImageConfigArn",
            "AppImageConfigName",
            "KernelGatewayImageConfig",
            "JupyterLabAppImageConfig",
            "CodeEditorAppImageConfig",
        ] {
            assert_eq!(
                entry.get(member),
                described.get(member),
                "case {name}: listed {member} must be what the read reports, got {entry:?}"
            );
        }
        for member in ["CreationTime", "LastModifiedTime"] {
            assert_eq!(
                f64_field(entry, member),
                f64_field(&described, member),
                "case {name}: listed {member} must be what the read reports, got {entry:?}"
            );
        }
    }

    // The updated record carries the replacement, not what its create stored.
    let updated = entries
        .iter()
        .find(|entry| str_field(entry, "AppImageConfigName") == "cherry")
        .unwrap_or_else(|| panic!("case updated: expected cherry in {listed:?}"));
    assert_eq!(
        updated.get("KernelGatewayImageConfig"),
        Some(&replacement),
        "case updated: the listing must report the replaced configuration, got {updated:?}"
    );
}

/// RULE: paging walks the whole ordered result exactly once — each page holds at most the
/// effective page size, a `NextToken` is present only while more remain, and feeding it
/// back resumes immediately after the previous page. The effective size is `MaxResults`
/// where the caller sends one (capped by the service's own ceiling) and this operation's
/// documented default of 10 where it does not.
#[tokio::test]
async fn list_app_image_configs_paging_walks_the_whole_result_exactly_once() {
    let emulator = Emulator::new();
    // More configurations than the documented default page, so a defaulted page and an
    // explicitly sized one are distinguishable.
    let names: Vec<String> = (0..12).map(|index| format!("cfg-{index:02}")).collect();
    for name in &names {
        emulator
            .ok(
                "CreateAppImageConfig",
                &json!({ "AppImageConfigName": name }),
            )
            .await;
    }

    // Rows: every page size from one entry up to past the end of the result set, plus both
    // published bounds of `MaxResults` (`range 1..100`, from
    // smithy_query(query="operation",operation="ListAppImageConfigs")).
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
            let listed = emulator.ok("ListAppImageConfigs", &body).await;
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
        .ok(
            "ListAppImageConfigs",
            &json!({ "SortBy": "Name", "SortOrder": "Ascending" }),
        )
        .await;
    assert_eq!(
        listed_names(&first).len(),
        DOCUMENTED_DEFAULT_MAX_RESULTS,
        "case documented-default: the page size must default to 10, got {first:?}"
    );
    let token = str_field(&first, "NextToken");
    let second = emulator
        .ok(
            "ListAppImageConfigs",
            &json!({ "NextToken": token, "SortBy": "Name", "SortOrder": "Ascending" }),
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

/// RULE: a `NextToken` this listing cannot resolve against the current result set — one it
/// never issued, and one whose boundary the set no longer holds — is refused with HTTP 400
/// `ValidationException` rather than silently restarting the walk.
#[tokio::test]
async fn list_app_image_configs_refuses_a_page_token_it_cannot_resolve() {
    let emulator = Emulator::new();
    seed(&emulator).await;

    let first = emulator
        .ok(
            "ListAppImageConfigs",
            &json!({ "MaxResults": 2, "SortBy": "Name", "SortOrder": "Ascending" }),
        )
        .await;
    let token = str_field(&first, "NextToken");
    // The boundary the token names is removed, so the token no longer resolves.
    emulator
        .ok(
            "DeleteAppImageConfig",
            &json!({ "AppImageConfigName": "banana" }),
        )
        .await;

    // Rows: a token this service never minted, a hex token naming no stored record, and a
    // token it DID mint whose boundary has since been deleted.
    for (case, value) in [
        ("never-minted", "not-a-token".to_string()),
        ("names-no-record", hex::encode("absent")),
        ("boundary-deleted", token),
    ] {
        let (status, refusal) = emulator
            .call(
                "ListAppImageConfigs",
                &json!({ "NextToken": value, "SortBy": "Name", "SortOrder": "Ascending" }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400 for an unusable NextToken, got {status} with {refusal}"
        );
        assert_eq!(
            error_code(&refusal),
            "ValidationException",
            "case {case}: expected a ValidationException, got {refusal:?}"
        );
        assert_eq!(
            message(&refusal),
            STALE_PAGE_TOKEN,
            "case {case}: refusal message, got {refusal:?}"
        );
    }
}

/// RULE: the name is either the sort key or the filter and never both in one call, so a
/// request carrying `SortBy` `Name` together with `NameContains` is refused with HTTP 400
/// `ValidationException` and the sentence AWS states that fact with — while either member
/// on its own is served.
#[tokio::test]
async fn a_name_sort_with_a_name_filter_is_refused() {
    let emulator = Emulator::new();
    seed(&emulator).await;

    // Rows differ along the needle (one that selects several, one that selects one, one
    // that selects nothing), the sort order sent beside it, and what else the request
    // carries — a page size, a time bound, a page token: none of it changes the refusal.
    let cases: Vec<(&str, Value)> = vec![
        ("needle-selecting-several", json!({ "NameContains": "an" })),
        (
            "needle-selecting-one",
            json!({ "NameContains": "fruit", "SortOrder": "Ascending" }),
        ),
        (
            "needle-selecting-nothing",
            json!({ "NameContains": "nosuchthing", "SortOrder": "Descending" }),
        ),
        (
            "with-a-page-size",
            json!({ "NameContains": "a", "MaxResults": 1 }),
        ),
        (
            "with-a-time-bound",
            json!({ "NameContains": "a", "CreationTimeAfter": wire_instant(0) }),
        ),
    ];

    let before = emulator
        .ok(
            "ListAppImageConfigs",
            &json!({ "SortBy": "Name", "SortOrder": "Ascending" }),
        )
        .await;

    for (case, mut body) in cases {
        body["SortBy"] = json!("Name");
        let (status, refusal) = emulator.call("ListAppImageConfigs", &body).await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400 for a Name sort with a name filter, got {status} with {refusal}"
        );
        assert_eq!(
            error_code(&refusal),
            "ValidationException",
            "case {case}: expected a ValidationException, got {refusal:?}"
        );
        assert_eq!(
            message(&refusal),
            NAME_SORT_WITH_NAME_FILTER,
            "case {case}: refusal message, got {refusal:?}"
        );
    }

    // Either member alone is served, so the refusal is about the COMBINATION.
    let sorted = emulator
        .ok(
            "ListAppImageConfigs",
            &json!({ "SortBy": "Name", "SortOrder": "Ascending" }),
        )
        .await;
    assert_eq!(
        listed_names(&sorted),
        expected_order("Name", "Ascending"),
        "case sort-alone: a Name sort without a filter is served, got {sorted:?}"
    );
    for sort_by in ["CreationTime", "LastModifiedTime"] {
        let filtered = emulator
            .ok(
                "ListAppImageConfigs",
                &json!({ "NameContains": "an", "SortBy": sort_by, "SortOrder": "Ascending" }),
            )
            .await;
        assert_eq!(
            listed_names(&filtered).len(),
            2,
            "case filter-with-{sort_by}: a name filter beside another sort key is served, got {filtered:?}"
        );
    }

    // The refusals wrote nothing: the store reports exactly what it did before them.
    assert_eq!(
        sorted, before,
        "case unchanged: a refused listing must change nothing a later caller sees, got {sorted:?}"
    );
}

/// RULE: a value outside a documented value set is refused with HTTP 400 rather than
/// silently ignored, and the published bounds themselves are accepted.
#[tokio::test]
async fn list_app_image_configs_refuses_inputs_outside_the_documented_value_sets() {
    let emulator = Emulator::new();
    seed(&emulator).await;

    // Rows: one outside each documented set — `AppImageConfigSortKey`, `SortOrder`, each
    // in the wrong case, `MaxResults` one past each published bound (`range 1..100`), and
    // `NameContains` outside `^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$` / len 0..63.
    let too_long = "a".repeat(64);
    let cases: Vec<(&str, Value)> = vec![
        ("sort-by-outside-the-enum", json!({ "SortBy": "Nope" })),
        (
            "sort-by-in-the-wrong-case",
            json!({ "SortBy": "CREATION_TIME" }),
        ),
        ("sort-order-outside-the-enum", json!({ "SortOrder": "Up" })),
        (
            "sort-order-in-the-wrong-case",
            json!({ "SortOrder": "ASCENDING" }),
        ),
        ("max-results-below-1", json!({ "MaxResults": 0 })),
        ("max-results-above-100", json!({ "MaxResults": 101 })),
        (
            "name-contains-with-an-illegal-character",
            json!({ "NameContains": "bad name" }),
        ),
        (
            "name-contains-past-63",
            json!({ "NameContains": too_long.clone() }),
        ),
    ];

    for (case, body) in cases {
        let (status, refusal) = emulator.call("ListAppImageConfigs", &body).await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} with {refusal}"
        );
    }

    // Both published `MaxResults` bounds are accepted, and the store is unchanged by every
    // refusal above.
    for bound in [1, 100] {
        let listed = emulator
            .ok(
                "ListAppImageConfigs",
                &json!({ "MaxResults": bound, "SortBy": "Name", "SortOrder": "Ascending" }),
            )
            .await;
        let expected: Vec<String> = expected_order("Name", "Ascending")
            .into_iter()
            .take((bound as usize).min(SEEDED.len()))
            .collect();
        assert_eq!(
            listed_names(&listed),
            expected,
            "case MaxResults={bound}: a published bound is accepted, got {listed:?}"
        );
    }
}

/// RULE: the listing reports what the store holds at the moment it is called — a deleted
/// configuration stops being listed, and only that one — and reading changes nothing a
/// later caller sees, including on an empty store.
#[tokio::test]
async fn the_listing_follows_the_store_and_changes_nothing() {
    let emulator = Emulator::new();

    // An empty store lists the EMPTY list rather than a missing member, and no token.
    for (case, body) in [
        ("empty-store-defaults", json!({})),
        (
            "empty-store-filtered",
            json!({ "NameContains": "a", "MaxResults": 5, "SortBy": "CreationTime" }),
        ),
    ] {
        let listed = emulator.ok("ListAppImageConfigs", &body).await;
        assert_eq!(
            listed_names(&listed),
            Vec::<String>::new(),
            "case {case}: an empty store lists nothing, got {listed:?}"
        );
        assert!(
            listed.get("NextToken").is_none(),
            "case {case}: an empty page must carry no NextToken, got {listed:?}"
        );
    }

    seed(&emulator).await;
    let sorted = json!({ "SortBy": "Name", "SortOrder": "Ascending" });
    let listed = emulator.ok("ListAppImageConfigs", &sorted).await;
    let again = emulator.ok("ListAppImageConfigs", &sorted).await;
    assert_eq!(
        again, listed,
        "case repeat: a second listing must report the same records, got {again:?}"
    );

    // Each delete removes exactly its own record from the listing.
    let mut remaining = expected_order("Name", "Ascending");
    for name in ["cherry", "apple", "mango", "banana", "date-fruit"] {
        emulator
            .ok(
                "DeleteAppImageConfig",
                &json!({ "AppImageConfigName": name }),
            )
            .await;
        remaining.retain(|remaining| remaining.as_str() != name);
        let listed = emulator.ok("ListAppImageConfigs", &sorted).await;
        assert_eq!(
            listed_names(&listed),
            remaining,
            "case deleted={name}: a deleted configuration must not be listed, got {listed:?}"
        );
    }
}
