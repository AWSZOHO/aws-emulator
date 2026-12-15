// SPDX-License-Identifier: CC0-1.0

//! What the ACCOUNT's own enrollment reports while the enrollment it asked for the
//! organization's member accounts is still reaching them, end to end over the wire.
//!
//! "The `Pending` and `Failed` options cannot be used to update the enrollment status of an
//! account. They are returned in the response of a request to update the enrollment status of
//! an account" (`UpdateEnrollmentStatusRequest$status`), and the status that is so returned is
//! the one both enrollment responses give the example for: "an account might show a status of
//! `Pending` because member accounts of an organization require more time to be enrolled in the
//! service" (`UpdateEnrollmentStatusResponse$statusReason`,
//! `GetEnrollmentStatusResponse$statusReason`). So the rule asserted here is: an account
//! reports `Pending`, with that reason, exactly while an enrollment it asked for the
//! organization's member accounts is still reaching one of them, and otherwise reports the
//! status its own last accepted call asked for.
//!
//! Which accounts an organization holds is AWS Organizations' record and no operation of THIS
//! API creates one, so the fixtures record the organization and the enrollment this API has
//! written for each member account into the two stores the way those services would
//! (`crate::harness::record_organization`), and then drive every operation over the wire.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizer_computeoptimizerservice::state::{
    enrollment_status_reason, now_secs, service_state, MemberAccountEnrollment,
    MEMBER_ENROLLMENT_DELAY, MEMBER_ENROLLMENT_PENDING_REASON, STATUS_PENDING,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, emulator, emulator_with_engine, record_organization};

/// The statuses a client may ask for — "The `Pending` and `Failed` options cannot be used to
/// update the enrollment status of an account" (`UpdateEnrollmentStatusRequest$status`), so
/// these two are the whole settable half of the model's `Status` enum
/// (`crate::ops::types::STATUS_VALUES`).
const SETTABLE_STATUSES: [&str; 2] = ["Active", "Inactive"];

/// How far ahead a SEEDED member account's enrollment is still reaching it, in the store's own
/// units ([`now_secs`]).
///
/// A store value, not a wait: nothing sleeps for it and no assertion below looks at the clock.
/// It is generous next to the span a live call opens ([`MEMBER_ENROLLMENT_DELAY`]) so that how
/// fast or loaded the host is cannot decide a case — the rows that seed it are still in flight
/// however long the calls take.
const IN_FLIGHT_HORIZON: Duration = Duration::from_secs(3_600);

/// The `lastUpdatedTimestamp` a seeded member account carries, in epoch seconds.
const RECORDED_AT_SECONDS: i64 = 1_761_000_000;

/// How often a wait below looks again at the condition it is waiting for.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// How long such a wait keeps looking before it fails the test. Generous next to the span it
/// waits out ([`MEMBER_ENROLLMENT_DELAY`]), so a slow or loaded host still reaches the
/// condition well inside it.
const POLL_DEADLINE: Duration = Duration::from_secs(30);

/// One member account of the organization whose enrollment is SETTLED at `status`: what AWS
/// Organizations plus an earlier, finished enrollment leaves in the store.
fn settled(account_id: &str, status: &str) -> MemberAccountEnrollment {
    let mut member = MemberAccountEnrollment::new(account_id);
    member.status = status.to_string();
    member.status_reason = Some(enrollment_status_reason(status));
    member.last_updated_timestamp = Some(::aws_smithy_types::DateTime::from_secs(
        RECORDED_AT_SECONDS,
    ));
    member
}

/// The same member account with the enrollment written for it still reaching it: its span ends
/// `ahead` from now, so a negative `ahead` is a span that has already passed.
fn reaching(account_id: &str, status: &str, ahead: f64) -> MemberAccountEnrollment {
    let mut member = settled(account_id, status);
    member.pending_until = Some(now_secs() + ahead);
    member
}

/// The account's own enrollment, as `GetEnrollmentStatus` reports it.
async fn get_enrollment(router: &MultiServiceRouter, case: &str) -> Value {
    let (status, body) = call(router, "GetEnrollmentStatus", json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: reading the enrollment back: got {status}: {body}"
    );
    body
}

/// Ask for `status`, optionally including the organization's member accounts, and return what
/// `UpdateEnrollmentStatus` answered.
async fn update_enrollment(
    router: &MultiServiceRouter,
    case: &str,
    status: &str,
    include_members: bool,
) -> Value {
    let (http_status, body) = call(
        router,
        "UpdateEnrollmentStatus",
        json!({"status": status, "includeMemberAccounts": include_members}),
    )
    .await;
    assert_eq!(
        http_status, 200,
        "case {case:?}: enrolling at {status} (includeMemberAccounts={include_members}): got \
         {http_status}: {body}"
    );
    body
}

/// The status and reason a response carries, as the pair this suite asserts on.
fn reported(body: &Value) -> (String, String) {
    (
        body["status"].as_str().unwrap_or_default().to_string(),
        body["statusReason"].as_str().unwrap_or_default().to_string(),
    )
}

/// The pair an account reports while an enrollment it asked for its member accounts is still
/// reaching one of them.
fn pending_pair() -> (String, String) {
    (
        STATUS_PENDING.to_string(),
        MEMBER_ENROLLMENT_PENDING_REASON.to_string(),
    )
}

/// The pair it reports once nothing it asked for is in flight any more.
fn settled_pair(status: &str) -> (String, String) {
    (status.to_string(), enrollment_status_reason(status))
}

/// Everything the store holds about the enrollment of the account and of its organization, so
/// a test can prove a read moved none of it.
fn snapshot(engine: &Arc<engine::InMemoryEngine>) -> String {
    let state = service_state(&**engine).expect("the engine bears this service's state");
    let guard = state.lock();
    format!("{:?} {:?}", guard.enrollment, guard.organization_members)
}

/// The `Status` the account's own record HOLDS — the one its last accepted call asked for,
/// which is never the server-assigned `Pending` a response may report over it.
fn stored_status(engine: &Arc<engine::InMemoryEngine>) -> String {
    let state = service_state(&**engine).expect("the engine bears this service's state");
    let status = state.lock().enrollment.status.clone();
    status
}

/// A member account whose enrollment is still reaching it makes the ACCOUNT's own enrollment
/// report the transient `Pending` with the service's reason for it, on both the response that
/// asked for the enrollment and every read of it afterwards — whatever status was asked for and
/// whatever the rest of the organization holds. With nothing in flight, both report the status
/// that was asked for.
///
/// The in-flight span is SEEDED into the member account's record
/// ([`IN_FLIGHT_HORIZON`]), so each row's condition holds for the whole row however slow the
/// host is, and the account's enrollment is then asked for over the wire — without including
/// the member accounts, so the row's seeded condition is the only thing in flight.
#[tokio::test]
async fn an_account_reports_pending_exactly_while_a_member_enrollment_is_in_flight() {
    let horizon = IN_FLIGHT_HORIZON.as_secs_f64();
    // The rows differ in WHETHER an enrollment is still reaching a member account, and in how
    // the organization around it is shaped: how many member accounts it holds, which of them
    // the in-flight one is, and what the others hold.
    let shapes: Vec<(&str, Vec<MemberAccountEnrollment>, bool)> = vec![
        (
            "the organization's one member account is still being reached",
            vec![reaching("200000000001", "Active", horizon)],
            true,
        ),
        (
            "one of three member accounts is still being reached",
            vec![
                settled("200000000001", "Active"),
                reaching("200000000002", "Inactive", horizon),
                settled("200000000003", "Inactive"),
            ],
            true,
        ),
        (
            "the last of three member accounts is still being reached",
            vec![
                settled("200000000001", "Inactive"),
                settled("200000000002", "Active"),
                reaching("200000000003", "Active", horizon),
            ],
            true,
        ),
        (
            "every member account has been reached",
            vec![
                settled("200000000001", "Active"),
                settled("200000000002", "Inactive"),
            ],
            false,
        ),
        (
            "a member account whose span has already passed",
            vec![reaching("200000000001", "Active", -horizon)],
            false,
        ),
        (
            "no enrollment has been written for any member account",
            vec![
                MemberAccountEnrollment::new("200000000001"),
                MemberAccountEnrollment::new("200000000002"),
            ],
            false,
        ),
    ];

    for (shape, members, in_flight) in shapes {
        for status in SETTABLE_STATUSES {
            let case = format!("{shape} / status={status}");
            let (router, engine) = emulator_with_engine();
            record_organization(&engine, &members);

            let expected = if in_flight {
                pending_pair()
            } else {
                settled_pair(status)
            };

            let updated = update_enrollment(&router, &case, status, false).await;
            assert_eq!(
                reported(&updated),
                expected,
                "case {case:?}: expected the update to answer {expected:?}, got {updated}"
            );

            // The same rule answers the read-back, so the two operations cannot disagree about
            // one record.
            let before = snapshot(&engine);
            let read = get_enrollment(&router, &case).await;
            assert_eq!(
                reported(&read),
                expected,
                "case {case:?}: expected the read-back to report {expected:?}, got {read}"
            );
            assert_eq!(
                get_enrollment(&router, &case).await,
                read,
                "case {case:?}: two identical reads must answer identically, got {read}"
            );
            assert_eq!(
                snapshot(&engine),
                before,
                "case {case:?}: reporting the enrollment must not write to the store"
            );

            // `Pending` is reported OVER the record, never INTO it: the stored status stays the
            // one the call asked for, which is why the account settles at that status rather
            // than at `Pending`.
            assert_eq!(
                stored_status(&engine),
                status,
                "case {case:?}: the record holds the status the call asked for"
            );
        }
    }
}

/// The live path: a call that asks for the organization's member accounts opens the span
/// itself, so its own answer is the transient `Pending`, and once the clock has made that
/// enrollment due the account reports the status the call asked for — the same status every
/// member account then reports.
#[tokio::test]
async fn enrolling_the_member_accounts_reports_pending_until_the_clock_makes_it_due() {
    // The rows differ in the status asked for and in how many member accounts the organization
    // holds, which is what the span is opened over.
    for members in [1_usize, 3] {
        for status in SETTABLE_STATUSES {
            let case = format!("{members} member accounts / status={status}");
            let (router, engine) = emulator_with_engine();
            let recorded: Vec<MemberAccountEnrollment> = (1..=members)
                .map(|nth| settled(&format!("20000000000{nth}"), "Inactive"))
                .collect();
            record_organization(&engine, &recorded);

            let updated = update_enrollment(&router, &case, status, true).await;
            assert_eq!(
                reported(&updated),
                pending_pair(),
                "case {case:?}: the call that opens the span answers the transient status, got \
                 {updated}"
            );
            assert_eq!(
                reported(&get_enrollment(&router, &case).await),
                reported(&updated),
                "case {case:?}: the read-back reports what the update answered"
            );
            assert_eq!(
                stored_status(&engine),
                status,
                "case {case:?}: the record holds the status the call asked for"
            );

            // Wait for the CONDITION — the enrollment reaching every member account — by
            // looking again until the account reports the status it asked for, rather than by
            // waiting a fixed time.
            let polls = POLL_DEADLINE.as_millis() / POLL_INTERVAL.as_millis();
            let mut settled_read = None;
            for _ in 0..polls {
                let read = get_enrollment(&router, &case).await;
                if read["status"].as_str() != Some(STATUS_PENDING) {
                    settled_read = Some(read);
                    break;
                }
                tokio::time::sleep(POLL_INTERVAL).await;
            }
            let read = settled_read.unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the account never left {STATUS_PENDING} within \
                     {POLL_DEADLINE:?}, far past the {MEMBER_ENROLLMENT_DELAY:?} an enrollment \
                     takes to reach a member account"
                )
            });
            assert_eq!(
                reported(&read),
                settled_pair(status),
                "case {case:?}: once the enrollment is due the account reports what it asked \
                 for, got {read}"
            );

            // And it agrees with the member accounts it was derived from.
            let (http_status, rows) = call(
                &router,
                "GetEnrollmentStatusesForOrganization",
                json!({"maxResults": 100}),
            )
            .await;
            assert_eq!(
                http_status, 200,
                "case {case:?}: reading the organization: got {http_status}: {rows}"
            );
            let reported_statuses: Vec<&str> = rows["accountEnrollmentStatuses"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: expected rows, got {rows}"))
                .iter()
                .map(|row| row["status"].as_str().unwrap_or_default())
                .collect();
            assert_eq!(
                reported_statuses,
                vec![status; members],
                "case {case:?}: every member account reports the status asked for, got {rows}"
            );
        }
    }
}

/// An account that manages no organization holds no member account, so nothing can ever be in
/// flight for it: both operations report the status it asked for straight away.
#[tokio::test]
async fn a_standalone_account_never_reports_pending() {
    let router = emulator();

    for status in SETTABLE_STATUSES {
        let case = format!("standalone / status={status}");
        let updated = update_enrollment(&router, &case, status, false).await;
        assert_eq!(
            reported(&updated),
            settled_pair(status),
            "case {case:?}: expected the status asked for, got {updated}"
        );
        let read = get_enrollment(&router, &case).await;
        assert_eq!(
            reported(&read),
            settled_pair(status),
            "case {case:?}: expected the read-back to report the status asked for, got {read}"
        );
    }
}
