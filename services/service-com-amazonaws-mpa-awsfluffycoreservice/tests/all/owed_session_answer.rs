// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ONE decision the clock makes about the approvers' answer owed
//! in a session, whichever handshake a team's approvers were asked to answer in it.
//!
//! The rule under test: the approvers' answer owed in a session is decided the same way
//! for every handshake put to a team in one — a session still outstanding when the answer
//! came due carries that answer, stamped with the instant it was DUE rather than with the
//! instant of the call that materialises it; a session that already carries the answer is
//! read back under the same `due <= now` gate and keeps the instant it was recorded with;
//! an answer not yet due is owed nothing; and a session that ended before any answer was
//! owed in it is a handshake the team never approved. Only what the team RECORDS afterwards
//! is the handshake's own.
//!
//! The table spans the class the rule generalises over: which handshake the session
//! carries (a requested change, a requested deletion) against each state the one decision
//! distinguishes (the answer not due yet, due against an outstanding session, due again
//! against a session that already carries it, a session cancelled first, a session that ran
//! out first).
//!
//! Every request goes over the wire through the `MultiServiceRouter` the harness in
//! `approval_team_lifecycle.rs` mounts, so the routes, the URI labels, the JSON envelope
//! and the HTTP status are all exercised.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use service_com_amazonaws_mpa_awsfluffycoreservice::state;

use crate::approval_sessions::{create_described_team, expire_session, get_session};
use crate::approval_team_lifecycle::{encode_label, instant, text, Harness};

/// How far apart two instants this service computed from the same due instant may sit on
/// the wire, in seconds.
const INSTANT_SLACK: f64 = 0.05;

/// How far into the future a due instant a row holds OFF is pushed, so it cannot come due
/// while the test runs.
const HELD_OFF: Duration = Duration::from_secs(3600);

/// `PUT /sessions/{SessionArn}` — `CancelSession`.
async fn cancel_session(harness: &Harness, session_arn: &str) -> (u16, Value) {
    harness
        .call("PUT", &format!("/sessions/{}", encode_label(session_arn)), None)
        .await
}

/// Pull every outstanding invitation response into the past, so the team reaches `ACTIVE`
/// on the service's own transition at the next call rather than on a wait. Only the DUE
/// INSTANTS are moved.
fn mature_invitations(harness: &Harness, team_arn: &str) {
    let store = state::service_state(&*harness.engine).expect("the service store");
    let mut guard = store.lock();
    let team = guard.team_mut(team_arn).expect("a stored team to arrange");
    let elapsed = SystemTime::now() - Duration::from_secs(1);
    for approver in team.approver_records_mut() {
        if approver.invitation_response_due.is_some() {
            approver.invitation_response_due = Some(elapsed);
        }
    }
}

/// An ACTIVE team the handshakes below are asked of, with no wait: the invitation
/// responses the clock owes are materialised by the read.
async fn active_team(harness: &Harness, name: &str, approvers: usize, min_approvals: i64) -> String {
    let (status, created) =
        create_described_team(harness, name, approvers, min_approvals, "owed answer table").await;
    assert_eq!(
        status, 200,
        "case {name}: create returned {status} with {created:?}"
    );
    let arn = text(&created, "Arn");
    mature_invitations(harness, &arn);
    let (status, team) = harness.get(&arn).await;
    assert_eq!(
        status, 200,
        "case {name}: get returned {status} with {team:?}"
    );
    assert_eq!(
        text(&team, "Status"),
        state::TeamStatus::Active.as_wire(),
        "case {name}: expected an ACTIVE team to ask, got {team:?}"
    );
    arn
}

/// The session the team's outstanding handshake was put to its approvers in. Read out of
/// the store because it is only an address: what the session REPORTS is read over the wire
/// through `GetSession`.
fn handshake_session_arn(harness: &Harness, team_arn: &str) -> String {
    let store = state::service_state(&*harness.engine).expect("the service store");
    let guard = store.lock();
    let team = guard.team(team_arn).expect("a stored team to read");
    team.pending_update
        .as_ref()
        .map(|update| update.update_session_arn.clone())
        .or_else(|| {
            team.pending_deletion
                .as_ref()
                .map(|deletion| deletion.session_arn.clone())
        })
        .expect("a requested handshake to read")
}

/// The instant the team RECORDED its approval of the outstanding handshake at, if it has
/// recorded one.
fn recorded_approval(harness: &Harness, team_arn: &str) -> Option<SystemTime> {
    let store = state::service_state(&*harness.engine).expect("the service store");
    let guard = store.lock();
    let team = guard.team(team_arn).expect("a stored team to read");
    team.pending_update
        .as_ref()
        .and_then(|update| update.approval_time)
        .or_else(|| {
            team.pending_deletion
                .as_ref()
                .and_then(|deletion| deletion.approval_time)
        })
}

/// Put the instant the approvers' answer is owed at where a row needs it, whichever
/// handshake is waiting on it, and leave the team side with no answer recorded. An
/// approved CHANGE also owes an activation, which is held off so every row reads the
/// answer itself rather than what the answer owes next. Only DUE INSTANTS are moved; every
/// transition stays the service's own.
fn arrange_answer_due(harness: &Harness, team_arn: &str, due: SystemTime) {
    let store = state::service_state(&*harness.engine).expect("the service store");
    let mut guard = store.lock();
    let team = guard.team_mut(team_arn).expect("a stored team to arrange");
    if let Some(update) = team.pending_update.as_mut() {
        update.approval_due = Some(due);
        update.approval_time = None;
        update.activation_time = SystemTime::now() + HELD_OFF;
    }
    if let Some(deletion) = team.pending_deletion.as_mut() {
        deletion.approval_due = Some(due);
        deletion.approval_time = None;
    }
}

/// How many of a session's approvers answered `APPROVED`.
fn approvals(session: &Value) -> usize {
    session["ApproverResponses"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter(|response| text(response, "Response") == state::SessionResponse::Approved.as_wire())
        .count()
}

/// `at` as epoch seconds, the unit the wire readers answer a timestamp in.
fn epoch_seconds(at: SystemTime) -> f64 {
    at.duration_since(UNIX_EPOCH)
        .expect("an instant after the epoch")
        .as_secs_f64()
}

/// Which handshake a team's approvers were asked to answer in the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Handshake {
    /// `UpdateApprovalTeam` — a requested change to the team's configuration.
    Update,
    /// `StartActiveApprovalTeamDeletion` — a requested deletion of the team.
    Deletion,
}

impl Handshake {
    /// Put this handshake's request to the team's approvers.
    async fn request(self, harness: &Harness, team_arn: &str, label: &str) {
        let (status, body) = match self {
            Self::Update => {
                harness
                    .update(team_arn, &json!({ "Description": "the change under test" }))
                    .await
            }
            Self::Deletion => {
                harness
                    .start_deletion(team_arn, Some(json!({ "PendingWindowDays": 7 })))
                    .await
            }
        };
        assert_eq!(
            status, 200,
            "case {label}: the request must be put to the team's approvers, got {status} \
             with {body:?}"
        );
    }

    /// `(Status, StatusCode)` the team reports once the one decision answered `outcome`,
    /// which is the only part of it this handshake records for itself.
    fn reports(self, outcome: Outcome) -> (&'static str, Option<&'static str>) {
        match (self, outcome) {
            (Self::Update, Outcome::NothingYet) => (
                state::TeamStatus::Pending.as_wire(),
                Some(state::TeamStatusCode::UpdatePendingApproval.as_wire()),
            ),
            (Self::Update, Outcome::Approved) => (
                state::TeamStatus::Pending.as_wire(),
                Some(state::TeamStatusCode::UpdatePendingActivation.as_wire()),
            ),
            (Self::Update, Outcome::NeverApproved) => (
                state::TeamStatus::Active.as_wire(),
                Some(state::TeamStatusCode::UpdateFailedApproval.as_wire()),
            ),
            (Self::Deletion, Outcome::NothingYet) => (
                state::TeamStatus::Deleting.as_wire(),
                Some(state::TeamStatusCode::DeletePendingApproval.as_wire()),
            ),
            (Self::Deletion, Outcome::Approved) => {
                (state::TeamStatus::Deleting.as_wire(), None)
            }
            (Self::Deletion, Outcome::NeverApproved) => (
                state::TeamStatus::Active.as_wire(),
                Some(state::TeamStatusCode::DeleteFailedApproval.as_wire()),
            ),
        }
    }
}

/// What the one decision answers for the state a row arranges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// Nothing is owed yet.
    NothingYet,
    /// The team approved, at the instant the answer was owed at.
    Approved,
    /// The handshake ended without an approval.
    NeverApproved,
}

/// The state of the session the answer is decided against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Arrangement {
    /// The answer has not come due, and the session is still outstanding.
    NotOwedYet,
    /// The answer came due while the session was still outstanding.
    OwedWhileOutstanding,
    /// The answer came due again against a session that already carries it.
    OwedAgainstTheRecordedAnswer,
    /// The session was cancelled before any answer was owed in it.
    CancelledFirst,
    /// The session ran out before any answer was owed in it.
    RanOutFirst,
}

impl Arrangement {
    /// What the one decision owes in this state.
    fn outcome(self) -> Outcome {
        match self {
            Self::NotOwedYet => Outcome::NothingYet,
            Self::OwedWhileOutstanding | Self::OwedAgainstTheRecordedAnswer => Outcome::Approved,
            Self::CancelledFirst | Self::RanOutFirst => Outcome::NeverApproved,
        }
    }
}

/// The rule, over every handshake against every state the one decision distinguishes.
#[tokio::test]
async fn the_answer_owed_in_a_session_is_decided_the_same_way_for_every_handshake() {
    let arrangements = [
        Arrangement::NotOwedYet,
        Arrangement::OwedWhileOutstanding,
        Arrangement::OwedAgainstTheRecordedAnswer,
        Arrangement::CancelledFirst,
        Arrangement::RanOutFirst,
    ];
    // Rows differ along the handshake, the state of the session the answer is decided
    // against, and the team the handshake is asked of (its approver count and how many
    // approvals its strategy requires).
    let teams: &[(usize, i64)] = &[(3, 2), (1, 1), (2, 2), (3, 1), (2, 1)];

    for (handshake_index, handshake) in [Handshake::Update, Handshake::Deletion]
        .into_iter()
        .enumerate()
    {
        for (index, arrangement) in arrangements.into_iter().enumerate() {
            let (approvers, min_approvals) = teams[index % teams.len()];
            let label = format!("{handshake:?}, {arrangement:?}, {approvers} approvers");
            let harness = Harness::new();
            let team_arn = active_team(
                &harness,
                &format!("owed-answer-{handshake_index}-{index}"),
                approvers,
                min_approvals,
            )
            .await;
            handshake.request(&harness, &team_arn, &label).await;
            let session_arn = handshake_session_arn(&harness, &team_arn);

            // The instant the answer is owed at, and the LATER instant the row that
            // re-asks the question holds it at: an answer the session already carries is
            // read back from the session, so it keeps the first.
            let owed_at = SystemTime::now() - Duration::from_secs(10);
            let asked_again_at = owed_at + Duration::from_secs(1);

            match arrangement {
                Arrangement::NotOwedYet => {
                    arrange_answer_due(&harness, &team_arn, SystemTime::now() + HELD_OFF);
                }
                Arrangement::OwedWhileOutstanding => {
                    arrange_answer_due(&harness, &team_arn, owed_at);
                }
                Arrangement::OwedAgainstTheRecordedAnswer => {
                    arrange_answer_due(&harness, &team_arn, owed_at);
                    let (status, answered) = harness.get(&team_arn).await;
                    assert_eq!(
                        status, 200,
                        "case {label}: get returned {status} with {answered:?}"
                    );
                    // The question is put again, later, against the answer the session
                    // already carries.
                    arrange_answer_due(&harness, &team_arn, asked_again_at);
                }
                Arrangement::CancelledFirst => {
                    arrange_answer_due(&harness, &team_arn, SystemTime::now() + HELD_OFF);
                    let (status, cancelled) = cancel_session(&harness, &session_arn).await;
                    assert_eq!(
                        status, 200,
                        "case {label}: cancel session returned {status} with {cancelled:?}"
                    );
                    arrange_answer_due(&harness, &team_arn, owed_at);
                }
                Arrangement::RanOutFirst => {
                    arrange_answer_due(&harness, &team_arn, owed_at);
                    expire_session(&harness, &session_arn, owed_at - Duration::from_secs(5));
                }
            }

            let outcome = arrangement.outcome();
            let (expected_status, expected_code) = handshake.reports(outcome);

            // Twice, because what the clock owed is materialised once and does not move
            // between reads.
            for read in 1..=2 {
                let (status, team) = harness.get(&team_arn).await;
                assert_eq!(
                    status, 200,
                    "case {label}, read {read}: get returned {status} with {team:?}"
                );
                assert_eq!(
                    text(&team, "Status"),
                    expected_status,
                    "case {label}, read {read}: expected Status {expected_status}, got \
                     {team:?}"
                );
                match expected_code {
                    Some(code) => assert_eq!(
                        text(&team, "StatusCode"),
                        code,
                        "case {label}, read {read}: expected StatusCode {code}, got {team:?}"
                    ),
                    None => assert!(
                        team.get("StatusCode").is_none_or(Value::is_null),
                        "case {label}, read {read}: expected no StatusCode, got {team:?}"
                    ),
                }
            }

            let (status, session) = get_session(&harness, &session_arn).await;
            assert_eq!(
                status, 200,
                "case {label}: get session returned {status} with {session:?}"
            );
            let approved = state::SessionStatus::Approved.as_wire();
            match outcome {
                Outcome::Approved => {
                    assert_eq!(
                        text(&session, "Status"),
                        approved,
                        "case {label}: the session must carry the answer that came due, got \
                         {session:?}"
                    );
                    assert_eq!(
                        approvals(&session),
                        usize::try_from(min_approvals).expect("a positive threshold"),
                        "case {label}: the session records the approvals its strategy \
                         requires, no more, got {session:?}"
                    );
                    // Stamped with the instant the answer was DUE, never with the instant
                    // of the call that materialised it — and an answer the session already
                    // carries keeps that first instant however much later it is asked for
                    // again.
                    let completed = instant(&session, "CompletionTime");
                    assert!(
                        (completed - epoch_seconds(owed_at)).abs() < INSTANT_SLACK,
                        "case {label}: expected the session completed at {}, got {completed}",
                        epoch_seconds(owed_at)
                    );
                    assert_eq!(
                        recorded_approval(&harness, &team_arn),
                        Some(owed_at),
                        "case {label}: the approval must be recorded at the instant the \
                         session carries, never at the instant the call was made or the \
                         instant the answer was asked for again"
                    );
                }
                Outcome::NothingYet => {
                    assert!(
                        text(&session, "Status") != approved,
                        "case {label}: an answer that has not come due approves nothing, got \
                         {session:?}"
                    );
                    assert_eq!(
                        approvals(&session),
                        0,
                        "case {label}: nobody answered a session whose answer is not owed \
                         yet, got {session:?}"
                    );
                    assert_eq!(
                        recorded_approval(&harness, &team_arn),
                        None,
                        "case {label}: nothing is recorded before the answer comes due"
                    );
                }
                Outcome::NeverApproved => {
                    assert!(
                        text(&session, "Status") != approved,
                        "case {label}: a session that ended before any answer was owed in it \
                         carries no approval, got {session:?}"
                    );
                    assert_eq!(
                        approvals(&session),
                        0,
                        "case {label}: nobody answered a session that ended unanswered, got \
                         {session:?}"
                    );
                }
            }
        }
    }
}
