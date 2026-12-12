// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHERE `UpdateApprovalTeam` decides a refusal its request settles
//! on its own.
//!
//! The rule under test, which this crate states once for every write path: a refusal whose
//! every operand is read off the REQUEST is decided before the store is reached, so one and
//! the same bad request earns the same status, code and sentence whatever the store holds —
//! it is never classified by a store fact it does not depend on. The M-of-N comparison is
//! measured against the approver set the update PRODUCES, so a request that names BOTH
//! `ApprovalStrategy` and `Approvers` brings M and N with it and settles the comparison
//! alone; one that names only ONE of them takes its other operand off the stored team, and
//! that comparison is the store's to decide, with the store's other refusals.
//!
//! The tables span that class along what the rule generalises over: what the store holds
//! under the ARN (an ACTIVE team with nothing pending, a team waiting on its approvers'
//! answer, a team waiting on the activation they approved, a team being deleted, and an ARN
//! no team is stored under — the four store facts that would otherwise classify the
//! request), how far M is above N, where in the `Approvers` length the list sits, and which
//! further members the request names beside the two.
//!
//! Every request goes over the wire through the `MultiServiceRouter` the harness in
//! `approval_team_lifecycle.rs` mounts, so the routes, the URI label, the JSON envelope and
//! the HTTP status are all exercised.

use serde_json::{json, Value};
use service_com_amazonaws_mpa_awsfluffycoreservice::state;

use crate::approval_sessions::{create_described_team, message, MAX_APPROVERS};
use crate::approval_team_lifecycle::{error_code, expected_arn, text, Harness};
use crate::identity_source_in_use_by_pending_update::wait_until_team_is_active;
use crate::pending_team_update::approver_member;
use crate::update_while_a_version_is_outstanding::{team_with_an_outstanding_version, Stage};

/// How many approvers every team these tables arrange carries, and the `MofN` it runs with:
/// a combination the team satisfies, so a request is refused for what IT names and for
/// nothing else.
const TEAM_APPROVERS: usize = 2;
const TEAM_MIN_APPROVALS: i64 = 1;

/// The `Description` a team these tables create carries.
const TEAM_DESCRIPTION: &str = "the store a request is classified against";

/// What the store holds under the ARN the request addresses. Every one of these but the
/// first carries a refusal of its own — two `ConflictException` (409) and one
/// `ResourceNotFoundException` (404) — so a request classified by the store would earn a
/// different answer under each.
#[derive(Clone, Copy, Debug)]
enum Store {
    /// An ACTIVE team with nothing pending: no store refusal to compete with.
    ActiveWithNothingPending,
    /// A team with a version awaiting its approvers' approval (409).
    AwaitingTheTeamsApproval,
    /// A team whose approved version is awaiting its activation (409).
    AwaitingTheActivation,
    /// A team whose deletion was started (409).
    BeingDeleted,
    /// A well-formed ARN in the caller's own account that no stored team carries (404).
    NoTeamStored,
}

impl Store {
    fn all() -> Vec<Self> {
        vec![
            Self::ActiveWithNothingPending,
            Self::AwaitingTheTeamsApproval,
            Self::AwaitingTheActivation,
            Self::BeingDeleted,
            Self::NoTeamStored,
        ]
    }

    /// A team name no other row uses, so each row reads its own team.
    fn team_name(self, prefix: &str) -> String {
        format!("{prefix}-{}", match self {
            Self::ActiveWithNothingPending => "active",
            Self::AwaitingTheTeamsApproval => "awaiting-approval",
            Self::AwaitingTheActivation => "awaiting-activation",
            Self::BeingDeleted => "deleting",
            Self::NoTeamStored => "never-created",
        })
    }
}

/// A team arranged in one store state: the ARN a request addresses, what a read reported
/// before the table ran (`None` when no team is stored under it) and the version the team is
/// waiting on, where it waits on one.
struct Arranged {
    arn: String,
    before: Option<Value>,
    outstanding_version: Option<String>,
}

/// An ACTIVE team of [`TEAM_APPROVERS`] approvers, waited for by LOOKING AGAIN until the
/// clock-owed invitation responses have been materialised rather than by sleeping a span.
async fn active_team_of_two(harness: &Harness, name: &str) -> String {
    let (status, created) = create_described_team(
        harness,
        name,
        TEAM_APPROVERS,
        TEAM_MIN_APPROVALS,
        TEAM_DESCRIPTION,
    )
    .await;
    assert_eq!(status, 200, "case {name}: create returned {created:?}");
    let arn = text(&created, "Arn");
    wait_until_team_is_active(harness, &arn).await;
    arn
}

async fn arrange(harness: &Harness, store: Store, prefix: &str) -> Arranged {
    let name = store.team_name(prefix);
    match store {
        Store::NoTeamStored => Arranged {
            arn: expected_arn(&name),
            before: None,
            outstanding_version: None,
        },
        Store::ActiveWithNothingPending => {
            let arn = active_team_of_two(harness, &name).await;
            let (status, before) = harness.get(&arn).await;
            assert_eq!(status, 200, "case {name}: get returned {before:?}");
            Arranged {
                arn,
                before: Some(before),
                outstanding_version: None,
            }
        }
        Store::BeingDeleted => {
            let arn = active_team_of_two(harness, &name).await;
            let (status, started) = harness.start_deletion(&arn, None).await;
            assert_eq!(status, 200, "case {name}: the deletion returned {started:?}");
            let (status, before) = harness.get(&arn).await;
            assert_eq!(status, 200, "case {name}: get returned {before:?}");
            assert_eq!(
                text(&before, "Status"),
                state::TeamStatus::Deleting.as_wire(),
                "case {name}: expected a team being deleted, got {before:?}"
            );
            Arranged {
                arn,
                before: Some(before),
                outstanding_version: None,
            }
        }
        Store::AwaitingTheTeamsApproval | Store::AwaitingTheActivation => {
            let stage = if matches!(store, Store::AwaitingTheTeamsApproval) {
                Stage::AwaitingApproval
            } else {
                Stage::AwaitingActivation
            };
            let outstanding =
                team_with_an_outstanding_version(harness, &name, TEAM_APPROVERS, stage).await;
            let (status, before) = harness.get(&outstanding.arn).await;
            assert_eq!(status, 200, "case {name}: get returned {before:?}");
            Arranged {
                arn: outstanding.arn,
                before: Some(before),
                outstanding_version: Some(outstanding.requested_version),
            }
        }
    }
}

/// The `ApproverId`s a team read reports, in the order it reports them: what a refused
/// request must leave exactly as it found — it mints no approver id.
fn approver_ids(team: &Value) -> Vec<String> {
    team["Approvers"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|approver| text(approver, "ApproverId"))
        .collect()
}

/// Every refused request above left the store exactly as it found it.
async fn assert_nothing_was_written(harness: &Harness, arranged: &Arranged, label: &str) {
    let (status, after) = harness.get(&arranged.arn).await;
    let Some(before) = arranged.before.as_ref() else {
        assert_eq!(
            status, 404,
            "case {label}: a refused request must store no team, got {status} with {after:?}"
        );
        return;
    };
    assert_eq!(status, 200, "case {label}: get returned {after:?}");
    for member in ["Status", "StatusCode", "VersionId", "Description"] {
        assert_eq!(
            text(&after, member),
            text(before, member),
            "case {label}: the refused requests moved {member}: {after:?}"
        );
    }
    assert_eq!(
        approver_ids(&after),
        approver_ids(before),
        "case {label}: the refused requests changed the team's approvers: {after:?}"
    );
    assert_eq!(
        text(&after["PendingUpdate"], "VersionId"),
        text(&before["PendingUpdate"], "VersionId"),
        "case {label}: the refused requests moved the version the team is waiting on: {after:?}"
    );
}

/// (M the request names, N the `Approvers` list it carries holds), every pair
/// unsatisfiable. `Approvers` is `length(min: 1, max: 20)` and
/// `MofNApprovalStrategy$MinApprovalsRequired` is `@range(min: 1)` with NO maximum
/// (`smithy_query(query="shape",shape="MofNApprovalStrategy,ApprovalTeamRequestApprovers")`),
/// so every M below is a value the model itself accepts and the handler has to refuse.
fn unsatisfiable_pairs() -> Vec<(i64, usize)> {
    let longest = i64::try_from(MAX_APPROVERS).expect("a small approver maximum");
    vec![
        // M one above N, on the shortest list the model allows.
        (2, 1),
        // M one above the count the team itself runs with, so the request is refusable only
        // for what it names.
        (3, TEAM_APPROVERS),
        // M far above N.
        (21, 1),
        // M far above any `Approvers` list the model allows.
        (1000, 1),
        // M one above the LONGEST list the model allows.
        (longest + 1, MAX_APPROVERS),
    ]
}

/// The further members a request can name beside the two that settle the comparison: a
/// request is refused for the rule it breaks whatever else it carries.
fn extra_members() -> Vec<(&'static str, Value)> {
    vec![
        ("the two members alone", json!({})),
        (
            "a Description beside them",
            json!({ "Description": "a change beside an unsatisfiable strategy" }),
        ),
        (
            "the update action beside them",
            json!({ "UpdateActions": [state::SYNCHRONIZE_MFA_DEVICES_ACTION] }),
        ),
    ]
}

/// The body: `MinApprovalsRequired` M over an `Approvers` list of N distinct identities,
/// each named the way a team these tables create records them, plus the row's further
/// members.
fn request_settled_patch(m: i64, n: usize, extra: &Value) -> Value {
    let mut body = json!({
        "ApprovalStrategy": { "MofN": { "MinApprovalsRequired": m } },
        "Approvers": (1..=n).map(approver_member).collect::<Vec<_>>(),
    });
    for (member, value) in extra.as_object().expect("an object of further members") {
        body[member.as_str()] = value.clone();
    }
    body
}

/// The one sentence this service refuses an unsatisfiable `MofN` with, naming the M and the
/// N of the request that earned it.
fn unsatisfiable_sentence(m: i64, n: usize) -> String {
    format!(
        "ApprovalStrategy.MofN.MinApprovalsRequired ({m}) must not exceed the number of \
         Approvers ({n})."
    )
}

/// A request that names BOTH `ApprovalStrategy` and `Approvers` settles the M-of-N
/// comparison from its own content, so it earns the SAME 400 `ValidationException` and the
/// same sentence against every store state — including the three that carry a refusal of
/// their own — and writes nothing.
#[tokio::test]
async fn an_unsatisfiable_m_of_n_the_request_settles_is_refused_the_same_way_whatever_the_store_holds(
) {
    for store in Store::all() {
        // A refused request writes nothing, so every row of this table runs against one
        // arrangement of the store.
        let harness = Harness::new();
        let arranged = arrange(&harness, store, "settled").await;

        for (m, n) in unsatisfiable_pairs() {
            for (extra_label, extra) in extra_members() {
                let label = format!("{store:?}, {m} of {n}, {extra_label}");
                let patch = request_settled_patch(m, n, &extra);
                let (status, body) = harness.update(&arranged.arn, &patch).await;
                assert_eq!(
                    status, 400,
                    "case {label}: a request that settles the comparison on its own must be \
                     refused for it, got {status} with {body:?}"
                );
                assert_eq!(
                    error_code(&body),
                    "ValidationException",
                    "case {label}: wrong error code: {body:?}"
                );
                assert_eq!(
                    message(&body),
                    unsatisfiable_sentence(m, n),
                    "case {label}: the refusal is worded differently: {body:?}"
                );
            }
        }

        assert_nothing_was_written(&harness, &arranged, &format!("{store:?}")).await;
    }
}

/// The other side of the same rule: a request that names only ONE of the two members takes
/// its other operand off the STORED team, so the comparison needs the store and the store's
/// own refusals are decided first — the 409 of a team with a version outstanding, the 409 of
/// a team being deleted, and the 404 of an ARN no team is stored under.
#[tokio::test]
async fn a_comparison_the_stored_team_feeds_is_still_decided_with_the_store() {
    // M above the count the arranged team runs with, with `Approvers` ABSENT: N is the
    // stored team's own.
    let m = i64::try_from(TEAM_APPROVERS).expect("a small approver count") + 1;
    let patch = json!({ "ApprovalStrategy": { "MofN": { "MinApprovalsRequired": m } } });

    for store in Store::all() {
        let harness = Harness::new();
        let arranged = arrange(&harness, store, "stored").await;
        let label = format!("{store:?}, M {m} over the team's own N");

        let (status, body) = harness.update(&arranged.arn, &patch).await;
        let (expected_status, expected_code) = match store {
            Store::ActiveWithNothingPending => (400, "ValidationException"),
            Store::AwaitingTheTeamsApproval | Store::AwaitingTheActivation => {
                (409, "ConflictException")
            }
            Store::BeingDeleted => (409, "ConflictException"),
            Store::NoTeamStored => (404, "ResourceNotFoundException"),
        };
        assert_eq!(
            status, expected_status,
            "case {label}: expected {expected_status}, got {status} with {body:?}"
        );
        assert_eq!(
            error_code(&body),
            expected_code,
            "case {label}: wrong error code: {body:?}"
        );

        let refusal = message(&body);
        match store {
            Store::ActiveWithNothingPending => assert_eq!(
                refusal,
                unsatisfiable_sentence(m, TEAM_APPROVERS),
                "case {label}: the strategy refusal is worded differently"
            ),
            Store::AwaitingTheTeamsApproval | Store::AwaitingTheActivation => {
                let outstanding = arranged
                    .outstanding_version
                    .as_deref()
                    .expect("a version the team is waiting on");
                assert!(
                    refusal.contains(outstanding) && refusal.contains(&arranged.arn),
                    "case {label}: the refusal must name the team and the version its \
                     approvers are deciding, got {refusal:?}"
                );
            }
            Store::BeingDeleted => assert_eq!(
                refusal,
                format!(
                    "Approval team '{}' is being deleted and cannot be updated.",
                    arranged.arn
                ),
                "case {label}: the deletion refusal is worded differently"
            ),
            Store::NoTeamStored => assert_eq!(
                refusal,
                state::RESOURCE_NOT_FOUND_MESSAGE,
                "case {label}: the not-found refusal is worded differently"
            ),
        }

        assert_nothing_was_written(&harness, &arranged, &label).await;
    }
}
