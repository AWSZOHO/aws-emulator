// SPDX-License-Identifier: CC0-1.0

//! The whole-second granularity a FUOTA task's `FragmentIntervalMS` is STORED at, end to
//! end over HTTP.
//!
//! Every case drives the real `restJson1` wire path — `MultiServiceRouter::dispatch` with a
//! signed `http::Request` — so what is asserted is what an SDK client sees, not a handler
//! return value.
//!
//! The rules under test, each asserted over a SET of inputs rather than one recorded
//! request:
//!
//! * `FragmentIntervalMS` is a fragment interval "in milliseconds, rounded to the nearest
//!   second" (`smithy_query(query="doc", shape="FragmentIntervalMS")`), so whichever
//!   operation writes it — the create or the update — stores the nearest whole second to the
//!   submitted interval and every reader of the task reports that quantised value, while the
//!   submitted value itself is ACCEPTED (201 on the create, 204 on the update);
//! * the stored interval never leaves the member's published `range min 1`, so an interval
//!   under half a second is stored as the one second nearest to it that the range admits;
//! * `RedundancyPercent` is published `range 0..100`, so a patch carrying a value above the
//!   ceiling is refused in this stack's constraint envelope and writes nothing — the step
//!   the quantisation defect used to hide.
//!
//! The wire harness is the one the sibling suites already have: `tests/all/*.rs` are modules
//! of ONE test target, so `call`, `error_code` and `router` are shared from there rather
//! than copied.

use http::{Method, StatusCode};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::destination_and_wireless_device_lifecycle::{call, error_code, router};

/// The two required members of a FUOTA task, reused by every case.
/// Source: `smithy_query(query="operation", operation="CreateFuotaTask")`.
const IMAGE: &str = "s3://fuota-images/fragment-interval.bin";
const ROLE: &str = "arn:aws:iam::000000000000:role/iotwireless-fuota";

/// `FragmentIntervalMS`'s published floor, and `RedundancyPercent`'s published ceiling.
/// Source: `smithy_query(query="operation", operation="CreateFuotaTask")` — `@range min 1`
/// and `@range 0..100`.
const FRAGMENT_INTERVAL_MS_MIN: i64 = 1;
const REDUNDANCY_PERCENT_MAX: i64 = 100;

/// The member a refusal this stack rendered reaches the caller in, with the submitted value
/// quoted: the FUOTA-task tree is fronted by the stack that keeps the framework's own
/// envelope (`tests/all/validation_refusal_envelopes.rs` owns that rule).
const RENDERED_MEMBER: &str = "message";

/// The whole second a submitted `FragmentIntervalMS` is stored at, computed here from the
/// rule rather than from the service, so the expectation is independent of the code under
/// test: the nearest whole second, halves rounding away from zero, and never below the one
/// second the member's published floor admits.
fn nearest_whole_second_ms(requested: i64) -> i64 {
    ((requested + 500) / 1_000 * 1_000).max(1_000)
}

/// What a fragmentation member the create or the patch PINNED reads back as — the interval
/// at the whole second it is stored at, every other member exactly as it was pinned.
///
/// Shared with the sibling FUOTA suites, whose round-trip cases pin intervals of their own,
/// so one rule decides the expectation in all three rather than each spelling it again.
pub(crate) fn stored_fragmentation_value(member: &str, requested: &Value) -> Value {
    match (member, requested.as_i64()) {
        ("FragmentIntervalMS", Some(ms)) => json!(nearest_whole_second_ms(ms)),
        _ => requested.clone(),
    }
}

async fn create_task(router: &MultiServiceRouter, body: Value) -> (StatusCode, Value) {
    call(router, Method::POST, "/fuota-tasks", Some(body)).await
}

async fn update_task(
    router: &MultiServiceRouter,
    id: &str,
    body: Value,
) -> (StatusCode, Value) {
    call(
        router,
        Method::PATCH,
        &format!("/fuota-tasks/{id}"),
        Some(body),
    )
    .await
}

async fn get_task(router: &MultiServiceRouter, id: &str) -> (StatusCode, Value) {
    call(router, Method::GET, &format!("/fuota-tasks/{id}"), None).await
}

/// Create a task carrying `body`, asserting the 201, and hand back its minted `Id`.
async fn seed_task(case: &str, router: &MultiServiceRouter, body: Value) -> String {
    let (status, created) = create_task(router, body).await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "case {case:?}: expected 201 from the create, got {status} {created}"
    );
    created["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no Id in {created}"))
        .to_string()
}

/// The intervals the end-to-end cases span: the published floor, both sides of a half
/// second, the exact half second, a value that rounds up, a value that rounds down, the
/// exact halfway point of a later second, a value already on a whole second, and a large
/// one. The expectation on each row is written out rather than computed, so the rule and
/// its arithmetic are both pinned.
const INTERVAL_CASES: &[(&str, i64, i64)] = &[
    ("the published floor", FRAGMENT_INTERVAL_MS_MIN, 1_000),
    ("just under half a second", 499, 1_000),
    ("exactly half a second", 500, 1_000),
    ("just over half a second", 501, 1_000),
    ("rounds up to two seconds", 1_700, 2_000),
    ("rounds down to three seconds", 3_400, 3_000),
    ("a halfway point rounds away from zero", 2_500, 3_000),
    ("already a whole second", 5_000, 5_000),
    ("a long interval, rounding down", 59_499, 59_000),
    ("a long interval, rounding up", 59_500, 60_000),
];

/// RULE: a create's `FragmentIntervalMS` is accepted and stored at the nearest whole second,
/// so the task's reader reports the quantised interval.
#[tokio::test]
async fn a_created_task_stores_its_fragment_interval_at_a_whole_second() {
    let router = router();

    for (case, requested, expected) in INTERVAL_CASES {
        assert_eq!(
            nearest_whole_second_ms(*requested),
            *expected,
            "case {case:?}: the suite's own rounding disagrees with the row"
        );

        let id = seed_task(
            case,
            &router,
            json!({
                "Name": "FuotaTask-interval",
                "FirmwareUpdateImage": IMAGE,
                "FirmwareUpdateRole": ROLE,
                "RedundancyPercent": 20,
                "FragmentSizeBytes": 40,
                "FragmentIntervalMS": requested,
            }),
        )
        .await;

        let (status, fetched) = get_task(&router, &id).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "case {case:?}: expected 200 from the read, got {status} {fetched}"
        );
        assert_eq!(
            fetched.get("FragmentIntervalMS"),
            Some(&json!(expected)),
            "case {case:?}: expected FragmentIntervalMS {expected} for a request of \
             {requested}, got {:?}",
            fetched.get("FragmentIntervalMS")
        );
        // The members beside it are stored as they were submitted: only the interval is
        // quantised.
        assert_eq!(
            fetched.get("RedundancyPercent"),
            Some(&json!(20)),
            "case {case:?}: expected RedundancyPercent 20, got {:?}",
            fetched.get("RedundancyPercent")
        );
        assert_eq!(
            fetched.get("FragmentSizeBytes"),
            Some(&json!(40)),
            "case {case:?}: expected FragmentSizeBytes 40, got {:?}",
            fetched.get("FragmentSizeBytes")
        );
    }
}

/// RULE: an update's `FragmentIntervalMS` is quantised the same way, so a task patched with
/// a sub-second-precision interval reads back at a whole second — and the patch itself is
/// accepted.
#[tokio::test]
async fn a_patched_fragment_interval_is_stored_at_a_whole_second() {
    let router = router();

    for (case, requested, expected) in INTERVAL_CASES {
        let id = seed_task(
            case,
            &router,
            json!({
                "Name": "FuotaTask-patched-interval",
                "FirmwareUpdateImage": IMAGE,
                "FirmwareUpdateRole": ROLE,
                "FragmentIntervalMS": 10_000,
            }),
        )
        .await;

        let (status, answered) =
            update_task(&router, &id, json!({ "FragmentIntervalMS": requested })).await;
        assert_eq!(
            status,
            StatusCode::NO_CONTENT,
            "case {case:?}: expected 204 from the patch, got {status} {answered}"
        );

        let (status, fetched) = get_task(&router, &id).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "case {case:?}: expected 200 from the read, got {status} {fetched}"
        );
        assert_eq!(
            fetched.get("FragmentIntervalMS"),
            Some(&json!(expected)),
            "case {case:?}: expected FragmentIntervalMS {expected} after patching with \
             {requested}, got {:?}",
            fetched.get("FragmentIntervalMS")
        );
    }
}

/// RULE: the stored interval is idempotent — reading a task back and patching it with the
/// value it reported leaves that value standing, because a whole second quantises to itself.
#[tokio::test]
async fn re_patching_the_reported_interval_leaves_it_standing() {
    let router = router();

    for (case, requested, expected) in INTERVAL_CASES {
        let id = seed_task(
            case,
            &router,
            json!({
                "FirmwareUpdateImage": IMAGE,
                "FirmwareUpdateRole": ROLE,
                "FragmentIntervalMS": requested,
            }),
        )
        .await;

        let (_, fetched) = get_task(&router, &id).await;
        let reported = fetched["FragmentIntervalMS"].clone();
        let (status, answered) =
            update_task(&router, &id, json!({ "FragmentIntervalMS": reported })).await;
        assert_eq!(
            status,
            StatusCode::NO_CONTENT,
            "case {case:?}: expected 204 from the re-patch, got {status} {answered}"
        );

        let (_, refetched) = get_task(&router, &id).await;
        assert_eq!(
            refetched.get("FragmentIntervalMS"),
            Some(&json!(expected)),
            "case {case:?}: re-patching the reported interval must leave {expected} \
             standing, got {:?}",
            refetched.get("FragmentIntervalMS")
        );
    }
}

/// RULE: `RedundancyPercent` is published `range 0..100`, so a patch carrying a value above
/// the ceiling is refused in this stack's envelope — the submitted value quoted, the text in
/// the member the framework's renderer writes — and the stored task is untouched. The rows
/// span the first value past the ceiling and values well past it.
#[tokio::test]
async fn a_patch_above_the_redundancy_ceiling_is_refused_and_writes_nothing() {
    let router = router();

    for rejected in [
        REDUNDANCY_PERCENT_MAX + 1,
        REDUNDANCY_PERCENT_MAX + 11,
        1_000,
    ] {
        let case = format!("RedundancyPercent={rejected}");
        let id = seed_task(
            &case,
            &router,
            json!({
                "Name": "FuotaTask-redundancy",
                "FirmwareUpdateImage": IMAGE,
                "FirmwareUpdateRole": ROLE,
                "RedundancyPercent": 20,
                "FragmentSizeBytes": 40,
                "FragmentIntervalMS": 1_700,
            }),
        )
        .await;

        let (status, answered) =
            update_task(&router, &id, json!({ "RedundancyPercent": rejected })).await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "case {case:?}: expected 400 from the patch, got {status} {answered}"
        );
        assert_eq!(
            error_code(&answered),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {answered}"
        );
        let expected = format!(
            "1 validation error detected: Value '{rejected}' at 'redundancyPercent' failed \
             to satisfy constraint: Member must have value less than or equal to \
             {REDUNDANCY_PERCENT_MAX}"
        );
        assert_eq!(
            answered.get(RENDERED_MEMBER).and_then(Value::as_str),
            Some(expected.as_str()),
            "case {case:?}: expected the constraint envelope {expected:?}, got {answered}"
        );

        // A refused patch writes nothing: the task keeps the plan the create stored, the
        // quantised interval included.
        let (status, fetched) = get_task(&router, &id).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "case {case:?}: the task must still resolve, got {status} {fetched}"
        );
        assert_eq!(
            fetched.get("RedundancyPercent"),
            Some(&json!(20)),
            "case {case:?}: a refused patch must leave RedundancyPercent standing, got {:?}",
            fetched.get("RedundancyPercent")
        );
        assert_eq!(
            fetched.get("FragmentIntervalMS"),
            Some(&json!(2_000)),
            "case {case:?}: a refused patch must leave the stored interval standing, got \
             {:?}",
            fetched.get("FragmentIntervalMS")
        );
    }

    // The ceiling itself is inside the range, so a patch carrying it is accepted.
    let id = seed_task(
        "at the ceiling",
        &router,
        json!({ "FirmwareUpdateImage": IMAGE, "FirmwareUpdateRole": ROLE }),
    )
    .await;
    let (status, answered) = update_task(
        &router,
        &id,
        json!({ "RedundancyPercent": REDUNDANCY_PERCENT_MAX }),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NO_CONTENT,
        "the published ceiling must be accepted, got {status} {answered}"
    );
}
