// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for SageMaker's `ListNotebookInstances`.
//!
//! Every case goes over the wire (`POST /` with
//! `X-Amz-Target: SageMaker.ListNotebookInstances`, `awsJson1_1`) through the same
//! `MultiServiceRouter` the production router uses, so what these tests exercise is what a
//! real SDK client gets. The harness (`Emulator`, `error_code`, `str_field`) is the
//! crate's one wire harness, shared from `inference_deployment_lifecycle`; the
//! notebook-instance create helpers come from `notebook_instance_lifecycle`.
//!
//! The tests assert RULES over a TABLE of inputs rather than one recorded call: every
//! member of the modelled `NotebookInstanceSortKey` catalog crossed with every member of
//! `NotebookInstanceSortOrder`, each filter member of the input and each of its bounds,
//! every page size from one entry to past the published `MaxResults` maximum, and the
//! summary each entry carries compared against what `DescribeNotebookInstance` replays for
//! the same instance.

use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::ops::types::{
    NOTEBOOK_INSTANCE_SORT_KEY_VALUES, NOTEBOOK_INSTANCE_SORT_ORDER_VALUES,
};
use service_com_amazonaws_sagemaker_sagemaker::state::{self, MAX_PAGE_SIZE};

use super::inference_deployment_lifecycle::{error_code, str_field, Emulator, ACCOUNT};
use super::notebook_instance_lifecycle::create_body;

/// The ARN resource type SageMaker gives a notebook instance
/// (`crate::state::NOTEBOOK_INSTANCE_ARN_KIND`, as `NotebookInstanceArn`'s documented
/// `notebook-instance/<name>` form spells it).
const ARN_KIND: &str = "notebook-instance";

/// The service's own server-side page ceiling, read from the service rather than
/// restated, so changing it does not fail these tests for an unrelated reason.
const PAGE_CEILING: usize = MAX_PAGE_SIZE as usize;

/// How long a poll loop waits for a transition the clock owes before giving up. Generous
/// against the 300 ms span `state::NOTEBOOK_INSTANCE_IN_SERVICE_AFTER` sets, so a loaded
/// host does not fail the test; the loop stops as soon as the condition holds.
const SETTLE_DEADLINE: Duration = Duration::from_secs(30);

/// How long the poll loop pauses between looks.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The instances the sort and filter tables range over: the name, the offset (in whole
/// seconds from the suite's base instant) of its `CreationTime`, the offset of its
/// `LastModifiedTime`, and the `NotebookInstanceStatus` the store holds for it.
///
/// The orders the rows produce are deliberately all different — names are not in creation
/// order, last-modified order is the reverse of creation order, and two rows share a
/// status — so a sort on one key cannot accidentally agree with a sort on another.
///
/// Every status here is a settled one (from the modelled `NotebookInstanceStatus` enum),
/// so no transition the clock owes moves a row while the table is being read.
const SEEDED: [(&str, u64, u64, &str); 4] = [
    ("alpha-one", 0, 40, "InService"),
    ("beta-two", 10, 30, "Stopped"),
    ("demo-three", 20, 20, "Failed"),
    ("demo-four", 30, 10, "InService"),
];

/// One seeded instance as the store holds it: the two instants a
/// `DescribeNotebookInstance` reports, in epoch seconds off the wire, in [`SEEDED`]'s
/// order.
struct Seeded {
    created_at: f64,
    modified_at: f64,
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

/// Create [`SEEDED`] over the wire, then set each instance's stored instants and status to
/// its row's values, and answer what `DescribeNotebookInstance` replays for each one, in
/// the table's order.
///
/// The instants are written straight into the ONE shared store the handlers reach through
/// `state::service_state`, so the time ordering is exact and the suite never waits on a
/// clock to separate two creates.
async fn seed_instances(emulator: &Emulator) -> Vec<Seeded> {
    let base = whole_second_base();
    for (name, _, _, _) in SEEDED {
        emulator
            .ok("CreateNotebookInstance", &create_body(name, &json!({})))
            .await;
    }

    {
        let store = state::service_state(&*emulator.engine)
            .expect("the service is mounted on the shared in-memory engine");
        let mut guard = store.lock();
        for (name, created, modified, status) in SEEDED {
            let notebook = guard
                .notebook_instances
                .get_mut(name)
                .unwrap_or_else(|| panic!("the create stored a notebook instance named {name}"));
            notebook.creation_time = base + Duration::from_secs(created);
            notebook.last_modified_time = base + Duration::from_secs(modified);
            notebook.status = status.to_string();
            // An instance that reached `InService` has finished provisioning, so it has a
            // Jupyter endpoint to report; one that failed or was stopped before coming up
            // has none.
            notebook.provisioned = status == "InService";
        }
    }

    let mut seeded = Vec::new();
    for (name, _, _, _) in SEEDED {
        let described = emulator
            .ok(
                "DescribeNotebookInstance",
                &json!({ "NotebookInstanceName": name }),
            )
            .await;
        let number = |member: &str| {
            described
                .get(member)
                .and_then(Value::as_f64)
                .unwrap_or_else(|| panic!("expected a numeric {member} in {described}"))
        };
        seeded.push(Seeded {
            created_at: number("CreationTime"),
            modified_at: number("LastModifiedTime"),
        });
    }
    seeded
}

/// The `NotebookInstanceName`s a response lists, in response order.
fn listed_names(body: &Value) -> Vec<String> {
    body.get("NotebookInstances")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected a NotebookInstances array in {body}"))
        .iter()
        .map(|summary| str_field(summary, "NotebookInstanceName"))
        .collect()
}

/// The one summary a listing reports for `name`.
async fn summary_of(emulator: &Emulator, name: &str) -> Value {
    let listed = emulator
        .ok("ListNotebookInstances", &json!({ "NameContains": name }))
        .await;
    listed
        .get("NotebookInstances")
        .and_then(Value::as_array)
        .and_then(|summaries| summaries.first())
        .unwrap_or_else(|| panic!("expected one summary for {name} in {listed}"))
        .clone()
}

/// Look again until the listing reports `name` as `InService`, which the clock owes
/// `state::NOTEBOOK_INSTANCE_IN_SERVICE_AFTER` from the create. Polls for the CONDITION
/// rather than waiting a fixed time, so a fast host finishes immediately and a loaded one
/// still terminates.
async fn wait_until_in_service(emulator: &Emulator, name: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let summary = summary_of(emulator, name).await;
        if str_field(&summary, "NotebookInstanceStatus") == "InService" {
            return summary;
        }
        assert!(
            Instant::now() < deadline,
            "case {name}: the listing never reported InService, last summary {summary:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: the listing reports the stored notebook instances ordered by
/// `SortBy`/`SortOrder` — defaulting to `Name` as this operation's member doc states, and
/// to the service's `Descending` order, which this listing's `SortOrder` doc leaves
/// unstated — with the instance name as the tie-break.
#[tokio::test]
async fn honours_every_documented_sort() {
    let emulator = Emulator::new();
    seed_instances(&emulator).await;

    let by_name_ascending = vec!["alpha-one", "beta-two", "demo-four", "demo-three"];
    let by_name_descending = vec!["demo-three", "demo-four", "beta-two", "alpha-one"];
    let by_created_ascending = vec!["alpha-one", "beta-two", "demo-three", "demo-four"];
    let by_created_descending = vec!["demo-four", "demo-three", "beta-two", "alpha-one"];
    // `Failed` < `InService` < `Stopped`, with the name tie-break breaking the two rows
    // that share `InService`.
    let by_status_ascending = vec!["demo-three", "alpha-one", "demo-four", "beta-two"];
    let by_status_descending = vec!["beta-two", "alpha-one", "demo-four", "demo-three"];

    // Rows: the documented defaults, then EVERY member of the modelled
    // `NotebookInstanceSortKey` catalog crossed with every member of
    // `NotebookInstanceSortOrder` (both read from the generated value slices, not
    // hand-listed here).
    let mut cases: Vec<(String, Value, Vec<&str>)> = vec![(
        "documented-defaults".to_string(),
        json!({}),
        by_name_descending.clone(),
    )];
    for sort_by in NOTEBOOK_INSTANCE_SORT_KEY_VALUES {
        for sort_order in NOTEBOOK_INSTANCE_SORT_ORDER_VALUES {
            let expected = match (*sort_by, *sort_order) {
                ("Name", "Ascending") => by_name_ascending.clone(),
                ("Name", _) => by_name_descending.clone(),
                ("Status", "Ascending") => by_status_ascending.clone(),
                ("Status", _) => by_status_descending.clone(),
                (_, "Ascending") => by_created_ascending.clone(),
                (_, _) => by_created_descending.clone(),
            };
            cases.push((
                format!("{sort_by}-{sort_order}"),
                json!({ "SortBy": sort_by, "SortOrder": sort_order }),
                expected,
            ));
        }
    }
    // A sort order on its own takes the documented default sort field, and vice versa.
    cases.push((
        "sort-order-only".to_string(),
        json!({ "SortOrder": "Ascending" }),
        by_name_ascending.clone(),
    ));
    cases.push((
        "sort-by-only".to_string(),
        json!({ "SortBy": "CreationTime" }),
        by_created_descending.clone(),
    ));

    for (case, body, expected) in cases {
        let listed = emulator.ok("ListNotebookInstances", &body).await;
        assert_eq!(
            listed_names(&listed),
            expected,
            "case {case}: listing order, got {listed:?}"
        );
        assert!(
            listed.get("NextToken").is_none(),
            "case {case}: a complete page must carry no NextToken, got {listed:?}"
        );
    }
}

/// RULE: `SortOrder` reverses the sort key only — the instance name stays the ascending
/// tie-break — so instances sharing a sort key keep one order whichever way the page is
/// sorted.
#[tokio::test]
async fn equal_sort_keys_keep_one_order_in_both_directions() {
    let emulator = Emulator::new();
    // Rows differ only in name; every instance shares ONE creation instant and ONE status,
    // so the sort key never decides the order.
    let names = ["c-third", "a-first", "b-second"];
    for name in names {
        emulator
            .ok("CreateNotebookInstance", &create_body(name, &json!({})))
            .await;
    }
    let shared = whole_second_base();
    {
        let store = state::service_state(&*emulator.engine)
            .expect("the service is mounted on the shared in-memory engine");
        let mut guard = store.lock();
        for name in names {
            let notebook = guard
                .notebook_instances
                .get_mut(name)
                .unwrap_or_else(|| panic!("the create stored a notebook instance named {name}"));
            notebook.creation_time = shared;
            notebook.last_modified_time = shared;
            notebook.status = "Stopped".to_string();
        }
    }

    for sort_by in ["CreationTime", "Status"] {
        for sort_order in NOTEBOOK_INSTANCE_SORT_ORDER_VALUES {
            let case = format!("{sort_by}-{sort_order}");
            let listed = emulator
                .ok(
                    "ListNotebookInstances",
                    &json!({ "SortBy": sort_by, "SortOrder": sort_order }),
                )
                .await;
            assert_eq!(
                listed_names(&listed),
                vec!["a-first", "b-second", "c-third"],
                "case {case}: equal sort keys must keep the name tie-break ascending, \
                 got {listed:?}"
            );
        }
    }
}

/// RULE: `NameContains` selects exactly the instances whose name contains the substring,
/// and `StatusEquals` exactly those carrying that status; the two combine.
#[tokio::test]
async fn filters_on_name_contains_and_status_equals() {
    let emulator = Emulator::new();
    seed_instances(&emulator).await;

    // Rows differ along the filter's selectivity and the shape of the substring: a prefix,
    // an infix, a whole name, a hyphen, one nothing matches and one differing only in
    // case. The modelled `NotebookInstanceNameContains` is len 0..63,
    // pattern ^[a-zA-Z0-9-]+$ (smithy_query operation=ListNotebookInstances).
    let cases: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "prefix-two-matches",
            json!({ "NameContains": "demo" }),
            vec!["demo-four", "demo-three"],
        ),
        (
            "prefix-one-match",
            json!({ "NameContains": "alpha" }),
            vec!["alpha-one"],
        ),
        ("infix", json!({ "NameContains": "ta-tw" }), vec!["beta-two"]),
        (
            "whole-name",
            json!({ "NameContains": "demo-three" }),
            vec!["demo-three"],
        ),
        (
            "hyphen-matches-every-name",
            json!({ "NameContains": "-" }),
            vec!["alpha-one", "beta-two", "demo-four", "demo-three"],
        ),
        ("no-match", json!({ "NameContains": "nothing" }), vec![]),
        (
            "case-sensitive-no-match",
            json!({ "NameContains": "DEMO" }),
            vec![],
        ),
        // `StatusEquals` selects on one member of the modelled `NotebookInstanceStatus`
        // enum, including a member nothing in the store carries.
        (
            "status-shared-by-two",
            json!({ "StatusEquals": "InService" }),
            vec!["alpha-one", "demo-four"],
        ),
        (
            "status-held-by-one",
            json!({ "StatusEquals": "Failed" }),
            vec!["demo-three"],
        ),
        (
            "status-held-by-one-other",
            json!({ "StatusEquals": "Stopped" }),
            vec!["beta-two"],
        ),
        (
            "status-nothing-carries",
            json!({ "StatusEquals": "Pending" }),
            vec![],
        ),
        (
            "status-and-name-together",
            json!({ "StatusEquals": "InService", "NameContains": "demo" }),
            vec!["demo-four"],
        ),
    ];

    for (case, extra, expected) in cases {
        let mut body = json!({ "SortBy": "Name", "SortOrder": "Ascending" });
        for (key, value) in extra.as_object().expect("a JSON object of extra members") {
            body[key] = value.clone();
        }
        let listed = emulator.ok("ListNotebookInstances", &body).await;
        assert_eq!(
            listed_names(&listed),
            expected,
            "case {case}: selection for {extra}, got {listed:?}"
        );
    }
}

/// RULE: the lifecycle-configuration and default-repository filters select on a SUBSTRING
/// of the value the instance carries, `AdditionalCodeRepositoryEquals` selects on a WHOLE
/// entry of the instance's additional-repository list, and an instance carrying none of
/// the value a filter names is never selected by it.
#[tokio::test]
async fn filters_on_the_lifecycle_configuration_and_code_repositories() {
    let emulator = Emulator::new();
    // Rows differ along what each instance carries: both repositories and a configuration,
    // a different configuration with one shared additional repository, and an instance
    // carrying none of the three.
    let seeded: Vec<(&str, Value)> = vec![
        (
            "repo-alpha",
            json!({
                "LifecycleConfigName": "install-packages",
                "DefaultCodeRepository": "https://github.com/aws/amazon-sagemaker-examples",
                "AdditionalCodeRepositories": ["extra-one", "extra-two"],
            }),
        ),
        (
            "repo-beta",
            json!({
                "LifecycleConfigName": "bootstrap-conda",
                "DefaultCodeRepository": "team-notebooks",
                "AdditionalCodeRepositories": ["extra-two"],
            }),
        ),
        ("repo-plain", json!({})),
    ];
    for (name, extra) in &seeded {
        emulator
            .ok("CreateNotebookInstance", &create_body(name, extra))
            .await;
    }

    // Each needle satisfies its member's modelled pattern:
    // `NotebookInstanceLifecycleConfigName` and `CodeRepositoryContains` are
    // ^[a-zA-Z0-9-]+$, `CodeRepositoryNameOrUrl` is a name or an https URL
    // (smithy_query operation=ListNotebookInstances).
    let cases: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "lifecycle-config-prefix",
            json!({ "NotebookInstanceLifecycleConfigNameContains": "install" }),
            vec!["repo-alpha"],
        ),
        (
            "lifecycle-config-infix",
            json!({ "NotebookInstanceLifecycleConfigNameContains": "conda" }),
            vec!["repo-beta"],
        ),
        (
            "lifecycle-config-shared-letter-excludes-the-instance-without-one",
            json!({ "NotebookInstanceLifecycleConfigNameContains": "a" }),
            vec!["repo-alpha", "repo-beta"],
        ),
        (
            "lifecycle-config-no-match",
            json!({ "NotebookInstanceLifecycleConfigNameContains": "absent" }),
            vec![],
        ),
        (
            "default-repository-inside-a-url",
            json!({ "DefaultCodeRepositoryContains": "sagemaker" }),
            vec!["repo-alpha"],
        ),
        (
            "default-repository-inside-a-name",
            json!({ "DefaultCodeRepositoryContains": "team" }),
            vec!["repo-beta"],
        ),
        (
            "default-repository-suffix",
            json!({ "DefaultCodeRepositoryContains": "notebooks" }),
            vec!["repo-beta"],
        ),
        (
            "default-repository-no-match",
            json!({ "DefaultCodeRepositoryContains": "absent" }),
            vec![],
        ),
        (
            "additional-repository-shared-by-two",
            json!({ "AdditionalCodeRepositoryEquals": "extra-two" }),
            vec!["repo-alpha", "repo-beta"],
        ),
        (
            "additional-repository-held-by-one",
            json!({ "AdditionalCodeRepositoryEquals": "extra-one" }),
            vec!["repo-alpha"],
        ),
        (
            // Equality, not containment: a prefix of a stored entry selects nothing.
            "additional-repository-prefix-is-not-a-match",
            json!({ "AdditionalCodeRepositoryEquals": "extra" }),
            vec![],
        ),
        (
            "two-repository-filters-together",
            json!({
                "NotebookInstanceLifecycleConfigNameContains": "install",
                "AdditionalCodeRepositoryEquals": "extra-two",
            }),
            vec!["repo-alpha"],
        ),
        (
            "no-filter-lists-every-instance",
            json!({}),
            vec!["repo-alpha", "repo-beta", "repo-plain"],
        ),
    ];

    for (case, extra, expected) in cases {
        let mut body = json!({ "SortBy": "Name", "SortOrder": "Ascending" });
        for (key, value) in extra.as_object().expect("a JSON object of extra members") {
            body[key] = value.clone();
        }
        let listed = emulator.ok("ListNotebookInstances", &body).await;
        assert_eq!(
            listed_names(&listed),
            expected,
            "case {case}: selection for {extra}, got {listed:?}"
        );
    }
}

/// RULE: each of the four time bounds selects the instances on its side of the bound, the
/// bound itself included, so a bound landing exactly on a stored instant still selects the
/// instance carrying it; the bounds combine with each other and with `NameContains`.
#[tokio::test]
async fn filters_on_the_time_bounds() {
    let emulator = Emulator::new();
    let seeded = seed_instances(&emulator).await;
    // A bound strictly between the second and third instance, so the split is
    // unambiguous, plus bounds one second to either side of a stored instant and bounds
    // exactly on one.
    let split = (seeded[1].created_at + seeded[2].created_at) / 2.0;
    let second_created = seeded[1].created_at;
    let second_modified = seeded[1].modified_at;
    let one_second = 1.0;

    let by_created = |extra: Value| {
        let mut body = json!({ "SortBy": "CreationTime", "SortOrder": "Ascending" });
        for (key, value) in extra.as_object().expect("a JSON object of extra members") {
            body[key] = value.clone();
        }
        body
    };

    let cases: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "creation-time-before-the-split",
            by_created(json!({ "CreationTimeBefore": split })),
            vec!["alpha-one", "beta-two"],
        ),
        (
            "creation-time-after-the-split",
            by_created(json!({ "CreationTimeAfter": split })),
            vec!["demo-three", "demo-four"],
        ),
        (
            "creation-time-after-exactly-a-stored-instant",
            by_created(json!({ "CreationTimeAfter": second_created })),
            vec!["beta-two", "demo-three", "demo-four"],
        ),
        (
            "creation-time-before-exactly-a-stored-instant",
            by_created(json!({ "CreationTimeBefore": second_created })),
            vec!["alpha-one", "beta-two"],
        ),
        (
            "creation-time-after-one-second-past-a-stored-instant",
            by_created(json!({ "CreationTimeAfter": second_created + one_second })),
            vec!["demo-three", "demo-four"],
        ),
        (
            "creation-time-before-one-second-short-of-a-stored-instant",
            by_created(json!({ "CreationTimeBefore": second_created - one_second })),
            vec!["alpha-one"],
        ),
        (
            "last-modified-time-before-exactly-a-stored-instant",
            by_created(json!({ "LastModifiedTimeBefore": second_modified })),
            vec!["beta-two", "demo-three", "demo-four"],
        ),
        (
            "last-modified-time-after-exactly-a-stored-instant",
            by_created(json!({ "LastModifiedTimeAfter": second_modified })),
            vec!["alpha-one", "beta-two"],
        ),
        (
            "both-creation-bounds-around-one-instance",
            by_created(json!({
                "CreationTimeAfter": split,
                "CreationTimeBefore": (seeded[2].created_at + seeded[3].created_at) / 2.0,
            })),
            vec!["demo-three"],
        ),
        (
            "a-creation-bound-and-a-last-modified-bound",
            by_created(json!({
                "CreationTimeAfter": split,
                "LastModifiedTimeBefore": (seeded[2].modified_at + seeded[3].modified_at) / 2.0,
            })),
            vec!["demo-four"],
        ),
        (
            "bounds-that-exclude-everything",
            by_created(json!({ "CreationTimeAfter": seeded[3].created_at + 3600.0 })),
            vec![],
        ),
        (
            "a-bound-combined-with-a-name-filter",
            json!({
                "CreationTimeAfter": split,
                "NameContains": "demo",
                "SortBy": "Name",
                "SortOrder": "Ascending",
            }),
            vec!["demo-four", "demo-three"],
        ),
    ];

    for (case, body, expected) in cases {
        let listed = emulator.ok("ListNotebookInstances", &body).await;
        assert_eq!(
            listed_names(&listed),
            expected,
            "case {case}: selection, got {listed:?}"
        );
    }
}

/// RULE: every listed summary carries exactly what the store holds for that instance — the
/// name, the minted ARN, the status, the Jupyter URL, the instance type, both stored
/// instants, the lifecycle configuration and the code repositories — the same values
/// `DescribeNotebookInstance` replays, and listing changes nothing a later caller sees.
#[tokio::test]
async fn every_summary_replays_the_stored_instance() {
    let emulator = Emulator::new();
    // Rows differ along the optional members a summary reports: an instance carrying every
    // one of them, and one carrying none.
    let cases: Vec<(&str, Value)> = vec![
        (
            "every-summary-member",
            json!({
                "LifecycleConfigName": "install-packages",
                "DefaultCodeRepository": "https://github.com/aws/amazon-sagemaker-examples",
                "AdditionalCodeRepositories": ["extra-one", "extra-two"],
            }),
        ),
        ("required-members-only", json!({})),
    ];
    for (name, extra) in &cases {
        emulator
            .ok("CreateNotebookInstance", &create_body(name, extra))
            .await;
    }

    // The members the summary and the reader share, by their modelled member names
    // (smithy_query shape=NotebookInstanceSummary).
    let shared = [
        "NotebookInstanceArn",
        "NotebookInstanceStatus",
        "Url",
        "InstanceType",
        "CreationTime",
        "LastModifiedTime",
        "NotebookInstanceLifecycleConfigName",
        "DefaultCodeRepository",
        "AdditionalCodeRepositories",
    ];

    for (name, extra) in &cases {
        // Wait out the transition the clock owes, so the instance has a Jupyter endpoint
        // to report and the comparison covers `Url`.
        let summary = wait_until_in_service(&emulator, name).await;
        let described = emulator
            .ok(
                "DescribeNotebookInstance",
                &json!({ "NotebookInstanceName": name }),
            )
            .await;

        assert_eq!(
            str_field(&summary, "NotebookInstanceArn"),
            format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:{ARN_KIND}/{name}"),
            "case {name}: NotebookInstanceArn, got {summary:?}"
        );
        for member in shared {
            assert_eq!(
                summary.get(member),
                described.get(member),
                "case {name}: {member} in the summary must be what the reader replays, \
                 got {summary:?} against {described:?}"
            );
        }
        // A member the create never carried is absent from the summary rather than
        // reported empty.
        if extra.as_object().expect("a JSON object").is_empty() {
            for absent in [
                "NotebookInstanceLifecycleConfigName",
                "DefaultCodeRepository",
                "AdditionalCodeRepositories",
            ] {
                assert!(
                    summary.get(absent).is_none(),
                    "case {name}: {absent} must be omitted when the create carried none, \
                     got {summary:?}"
                );
            }
        }

        // A listing is a read: it changes nothing a later caller sees.
        let again = summary_of(&emulator, name).await;
        assert_eq!(
            again, summary,
            "case {name}: listing twice must report the same summary"
        );
        let described_again = emulator
            .ok(
                "DescribeNotebookInstance",
                &json!({ "NotebookInstanceName": name }),
            )
            .await;
        assert_eq!(
            described_again, described,
            "case {name}: a listing must not change what the reader replays"
        );
    }
}

/// RULE: the listing reflects the store as it is at the call, so an instance appears once
/// it is created, reports the status and instants a transition the clock owed recorded,
/// and is gone after a delete.
#[tokio::test]
async fn the_listing_reflects_every_create_transition_and_delete() {
    let emulator = Emulator::new();
    let empty = emulator.ok("ListNotebookInstances", &json!({})).await;
    assert_eq!(
        listed_names(&empty),
        Vec::<String>::new(),
        "case empty-store: an empty store lists nothing, got {empty:?}"
    );
    assert!(
        empty.get("NextToken").is_none(),
        "case empty-store: no NextToken on an empty result, got {empty:?}"
    );

    // Rows differ in count: the expected listing grows by one with every create.
    let mut expected: Vec<String> = Vec::new();
    for (name, _, _, _) in SEEDED {
        emulator
            .ok("CreateNotebookInstance", &create_body(name, &json!({})))
            .await;
        expected.push(name.to_string());
        expected.sort();
        let listed = emulator
            .ok(
                "ListNotebookInstances",
                &json!({ "SortBy": "Name", "SortOrder": "Ascending" }),
            )
            .await;
        assert_eq!(
            listed_names(&listed),
            expected,
            "case after-creating-{name}: the listing must reflect the create, got {listed:?}"
        );
    }

    // A fresh instance is still provisioning, so the listing reports `Pending` and no
    // Jupyter URL — the same answer the reader gives for it.
    let fresh = summary_of(&emulator, "alpha-one").await;
    if str_field(&fresh, "NotebookInstanceStatus") == "Pending" {
        assert!(
            fresh.get("Url").is_none(),
            "case still-provisioning: a Pending instance has no Jupyter endpoint to \
             report, got {fresh:?}"
        );
    }

    // Once the span the clock owes has passed, every instance reports `InService` and its
    // Jupyter URL, and `StatusEquals` selects on the status the reader now reports.
    for (name, _, _, _) in SEEDED {
        let settled = wait_until_in_service(&emulator, name).await;
        assert_eq!(
            str_field(&settled, "Url"),
            format!("{name}.notebook.us-east-1.sagemaker.aws"),
            "case settled-{name}: Url, got {settled:?}"
        );
    }
    let in_service = emulator
        .ok(
            "ListNotebookInstances",
            &json!({ "StatusEquals": "InService", "SortBy": "Name", "SortOrder": "Ascending" }),
        )
        .await;
    assert_eq!(
        listed_names(&in_service),
        expected,
        "case after-the-transition: StatusEquals must select on the settled status, \
         got {in_service:?}"
    );

    // A stop moves the instance out of `InService`, and the listing reports where it is.
    emulator
        .ok(
            "StopNotebookInstance",
            &json!({ "NotebookInstanceName": "beta-two" }),
        )
        .await;
    let stopping = summary_of(&emulator, "beta-two").await;
    let described = emulator
        .ok(
            "DescribeNotebookInstance",
            &json!({ "NotebookInstanceName": "beta-two" }),
        )
        .await;
    assert_eq!(
        stopping.get("NotebookInstanceStatus"),
        described.get("NotebookInstanceStatus"),
        "case after-stop: the listed status must be the stored one, got {stopping:?} \
         against {described:?}"
    );

    // Rows differ in count again: the expected listing shrinks by one with every delete.
    // A delete needs a settled, stopped instance, so each one is stopped and polled first.
    for (name, _, _, _) in SEEDED {
        if name != "beta-two" {
            emulator
                .ok(
                    "StopNotebookInstance",
                    &json!({ "NotebookInstanceName": name }),
                )
                .await;
        }
        let deadline = Instant::now() + SETTLE_DEADLINE;
        loop {
            let summary = summary_of(&emulator, name).await;
            if str_field(&summary, "NotebookInstanceStatus") == "Stopped" {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case before-deleting-{name}: the listing never reported Stopped, \
                 last summary {summary:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
        emulator
            .ok(
                "DeleteNotebookInstance",
                &json!({ "NotebookInstanceName": name }),
            )
            .await;
        expected.retain(|stored| stored.as_str() != name);
        let listed = emulator
            .ok(
                "ListNotebookInstances",
                &json!({ "SortBy": "Name", "SortOrder": "Ascending" }),
            )
            .await;
        assert_eq!(
            listed_names(&listed),
            expected,
            "case after-deleting-{name}: the listing must reflect the delete, got {listed:?}"
        );
    }
}

/// RULE: paging with `MaxResults` walks the whole ordered result exactly once — each page
/// holds at most `MaxResults` entries, a `NextToken` is present only while more remain (so
/// a page that exactly exhausts the result carries none), and feeding the token back
/// resumes immediately after the previous page.
#[tokio::test]
async fn paging_with_max_results_walks_the_whole_result_exactly_once() {
    let emulator = Emulator::new();
    seed_instances(&emulator).await;
    let ordered = vec!["alpha-one", "beta-two", "demo-four", "demo-three"];

    // Rows: every page size from one entry up to past the end of the result set,
    // including the page size that exactly fits it (4) and the published maximum of
    // `MaxResults` (range 1..100 — smithy_query operation=ListNotebookInstances).
    for page_size in [1_i64, 2, 3, 4, 5, 100] {
        let case = format!("MaxResults={page_size}");
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0;

        loop {
            let mut body = json!({
                "SortBy": "Name",
                "SortOrder": "Ascending",
                "MaxResults": page_size,
            });
            if let Some(ref value) = token {
                body["NextToken"] = Value::String(value.clone());
            }
            let listed = emulator.ok("ListNotebookInstances", &body).await;
            let names = listed_names(&listed);
            assert!(
                names.len() as i64 <= page_size,
                "case {case}: a page must hold at most {page_size} entries, got {names:?}"
            );
            seen.extend(names);
            pages += 1;
            assert!(
                pages <= ordered.len() + 1,
                "case {case}: paging did not terminate, saw {seen:?}"
            );
            match listed.get("NextToken").and_then(Value::as_str) {
                Some(next) => {
                    assert!(
                        seen.len() < ordered.len(),
                        "case {case}: a page that exhausted the result must carry no \
                         NextToken, saw {seen:?}"
                    );
                    token = Some(next.to_string());
                }
                None => break,
            }
        }

        assert_eq!(
            seen, ordered,
            "case {case}: paging must yield the whole ordered result exactly once"
        );
        assert_eq!(
            pages,
            ordered.len().div_ceil(page_size as usize),
            "case {case}: page count, saw {seen:?}"
        );
    }

    // The same walk under a time sort, so the resume boundary is not tied to the name sort
    // it happens to share a tie-break with.
    let mut seen: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut body = json!({
            "SortBy": "CreationTime",
            "SortOrder": "Descending",
            "MaxResults": 2,
        });
        if let Some(ref value) = token {
            body["NextToken"] = Value::String(value.clone());
        }
        let listed = emulator.ok("ListNotebookInstances", &body).await;
        seen.extend(listed_names(&listed));
        assert!(
            seen.len() <= ordered.len(),
            "case time-sorted-walk: paging did not terminate, saw {seen:?}"
        );
        match listed.get("NextToken").and_then(Value::as_str) {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
    }
    assert_eq!(
        seen,
        vec!["demo-four", "demo-three", "beta-two", "alpha-one"],
        "case time-sorted-walk: the pages must cover the whole ordered result once"
    );
}

/// RULE: the page is capped server-side, so no single call serialises the whole store
/// however large `MaxResults` is or whether the caller sends it at all — and the resume
/// token still walks the full set.
#[tokio::test]
async fn the_page_is_capped_server_side_even_when_the_caller_asks_for_more() {
    // The store is seeded past the service's own ceiling, so a capped page and an
    // uncapped one are distinguishable.
    let stored = PAGE_CEILING + 7;

    let emulator = Emulator::new();
    for index in 0..stored {
        emulator
            .ok(
                "CreateNotebookInstance",
                &create_body(&format!("n{index:03}"), &json!({})),
            )
            .await;
    }

    // Rows: no `MaxResults` at all, the modelled maximum (above the ceiling), and a value
    // below the ceiling, which still wins because it is the smaller cap.
    let cases: Vec<(&str, Value, usize)> = vec![
        ("max-results-absent", json!({}), PAGE_CEILING),
        (
            "max-results-at-the-modelled-maximum",
            json!({ "MaxResults": 100 }),
            PAGE_CEILING,
        ),
        ("max-results-below-the-ceiling", json!({ "MaxResults": 10 }), 10),
    ];

    for (case, extra, expected_page) in cases {
        let mut body = json!({ "SortBy": "Name", "SortOrder": "Ascending" });
        for (key, value) in extra.as_object().expect("a JSON object of extra members") {
            body[key] = value.clone();
        }
        let listed = emulator.ok("ListNotebookInstances", &body).await;
        assert_eq!(
            listed_names(&listed).len(),
            expected_page,
            "case {case}: page size, got {listed:?}"
        );
        assert!(
            listed.get("NextToken").is_some(),
            "case {case}: more instances remain, so a NextToken is required, got {listed:?}"
        );
    }

    // And the capped pages still walk the whole store exactly once.
    let mut seen: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut body = json!({ "SortBy": "Name", "SortOrder": "Ascending" });
        if let Some(ref value) = token {
            body["NextToken"] = Value::String(value.clone());
        }
        let listed = emulator.ok("ListNotebookInstances", &body).await;
        let names = listed_names(&listed);
        assert!(
            names.len() <= PAGE_CEILING,
            "case capped-walk: a page must never exceed the ceiling, got {} entries",
            names.len()
        );
        seen.extend(names);
        assert!(
            seen.len() <= stored,
            "case capped-walk: paging did not terminate, saw {} entries",
            seen.len()
        );
        match listed.get("NextToken").and_then(Value::as_str) {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
    }
    let expected: Vec<String> = (0..stored).map(|index| format!("n{index:03}")).collect();
    assert_eq!(
        seen, expected,
        "case capped-walk: the capped pages must cover the whole store exactly once"
    );
}

/// RULE: a request this operation cannot serve is refused with HTTP 400
/// `ValidationException` — a `SortBy`, `SortOrder` or `StatusEquals` outside the modelled
/// enum, a `NextToken` that names no boundary of the result set, and anything past a
/// member's modelled constraint — never a 200 and never a 501.
#[tokio::test]
async fn requests_this_listing_cannot_serve_are_refused() {
    let emulator = Emulator::new();
    seed_instances(&emulator).await;

    // Rows: a value outside each modelled enum (including one that is a valid member of
    // another listing's enum, and ones differing only in case), a token the service did
    // not mint, and a token that is well-formed hex but names no listed instance.
    let hex_of_absent_name = "61626f7665"; // "above", a name nothing created
    let refused_by_the_handler: Vec<(&str, Value)> = vec![
        ("sort-by-not-in-the-enum", json!({ "SortBy": "LastModifiedTime" })),
        ("sort-by-wrong-case", json!({ "SortBy": "name" })),
        ("sort-by-empty", json!({ "SortBy": "" })),
        ("sort-order-not-in-the-enum", json!({ "SortOrder": "Sideways" })),
        ("sort-order-wrong-case", json!({ "SortOrder": "ascending" })),
        ("status-equals-not-in-the-enum", json!({ "StatusEquals": "Creating" })),
        ("status-equals-wrong-case", json!({ "StatusEquals": "inservice" })),
        ("next-token-not-minted-here", json!({ "NextToken": "not-a-token" })),
        (
            "next-token-naming-no-listed-instance",
            json!({ "NextToken": hex_of_absent_name }),
        ),
    ];

    for (case, body) in refused_by_the_handler {
        let (status, parsed) = emulator.call("ListNotebookInstances", &body).await;
        assert_eq!(
            status, 400,
            "case {case}: the request must be refused, got {status} {parsed}"
        );
        assert_eq!(
            error_code(&parsed),
            "ValidationException",
            "case {case}: error code, got {parsed:?}"
        );
    }

    // One past each published bound of `MaxResults` (range 1..100), `NameContains`
    // (len 0..63, pattern ^[a-zA-Z0-9-]+$) and `DefaultCodeRepositoryContains`
    // (len 0..1024, pattern ^[a-zA-Z0-9-]+$) is refused by the modelled constraint, before
    // the handler runs.
    let too_long_needle = "a".repeat(64);
    let outside_the_modelled_constraints: Vec<(&str, Value)> = vec![
        ("max-results-below-the-minimum", json!({ "MaxResults": 0 })),
        ("max-results-one-past-the-maximum", json!({ "MaxResults": 101 })),
        (
            "name-contains-one-past-the-63-character-maximum",
            json!({ "NameContains": too_long_needle }),
        ),
        (
            "name-contains-outside-the-modelled-pattern",
            json!({ "NameContains": "under_score" }),
        ),
        (
            "default-code-repository-contains-outside-the-modelled-pattern",
            json!({ "DefaultCodeRepositoryContains": "under_score" }),
        ),
    ];

    for (case, body) in outside_the_modelled_constraints {
        let (status, parsed) = emulator.call("ListNotebookInstances", &body).await;
        assert_eq!(
            status, 400,
            "case {case}: the request must be refused, got {status} {parsed}"
        );
    }

    // ON each published bound the request is served.
    let on_the_bounds: Vec<(&str, Value)> = vec![
        ("max-results-at-the-minimum", json!({ "MaxResults": 1 })),
        ("max-results-at-the-maximum", json!({ "MaxResults": 100 })),
        (
            "name-contains-at-the-63-character-maximum",
            json!({ "NameContains": "a".repeat(63) }),
        ),
    ];
    for (case, body) in on_the_bounds {
        let (status, parsed) = emulator.call("ListNotebookInstances", &body).await;
        assert_eq!(
            status, 200,
            "case {case}: a request on the bound must be served, got {status} {parsed}"
        );
    }

    // Every refusal above left the store intact.
    let listed = emulator
        .ok(
            "ListNotebookInstances",
            &json!({ "SortBy": "Name", "SortOrder": "Ascending" }),
        )
        .await;
    assert_eq!(
        listed_names(&listed),
        vec!["alpha-one", "beta-two", "demo-four", "demo-three"],
        "a refused listing must leave the store intact, got {listed:?}"
    );
}
