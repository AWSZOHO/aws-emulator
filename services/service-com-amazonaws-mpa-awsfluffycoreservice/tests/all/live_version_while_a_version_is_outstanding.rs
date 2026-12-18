// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the live version id and `LastUpdateTime` of a team that is served
//! a request WHILE it is still moving to a version its approvers were asked to approve.
//!
//! The rule under test: while a team has a requested version outstanding, its live
//! configuration is one its approvers approved, so the live version id and
//! `LastUpdateTime` stay where those approvers left them — a request served in that state
//! applies what it asks for, mints no version of its own and answers with the version id
//! the team already carries, and the live version moves only forward, to the requested
//! version at that version's activation. A version id is never reused, so the next change
//! the team is asked to approve carries a higher one than anything minted before it.
//!
//! The tables span that class along what the rule generalises over: how far the
//! outstanding version has got (waiting on the approvers, waiting on the activation they
//! approved), how many approvers the team has (1 and 2), the form of the served request
//! (the one modelled update action, the action repeated, an empty `UpdateActions`, no
//! member at all) and how many such requests the team is served in a row.
//!
//! The other side of the same rule — a team with NOTHING outstanding takes an applied
//! action in place and announces the new live version — is pinned by
//! `handshake_live_version_identity.rs`.
//!
//! Every request goes over the wire through the `MultiServiceRouter` the harness in
//! `approval_team_lifecycle.rs` mounts, so the routes, the URI label, the JSON envelope
//! and the HTTP status are all exercised.

use serde_json::{json, Value};
use service_com_amazonaws_mpa_awsfluffycoreservice::state;

use crate::approval_team_lifecycle::{text, Harness};
use crate::pending_team_update::{make_activation_due, make_approval_due};
use crate::update_while_a_version_is_outstanding::{team_with_an_outstanding_version, Stage};

/// The `LastUpdateTime` a read reports, or `None` when it reports none: a team whose live
/// configuration has never been changed carries no update time at all, so the member's
/// ABSENCE is as much a value this rule has to keep as any instant.
fn last_update_time(team: &Value) -> Option<Value> {
    team.get("LastUpdateTime").cloned()
}

/// A reported version id as the number it renders: the live version is compared with the
/// ones calls announced, so this test reads them as the ordered values they are.
fn version_number(label: &str, version_id: &str) -> u64 {
    version_id
        .parse()
        .unwrap_or_else(|_| panic!("case {label}: expected a numeric VersionId, got {version_id}"))
}

/// The forms a request that names no configuration member can take. `UpdateActions` is
/// `length(min: 0, max: 100)` and `UpdateAction` declares the single token
/// `SYNCHRONIZE_MFA_DEVICES`, so these are all of them.
fn served_forms() -> Vec<(&'static str, Value)> {
    vec![
        (
            "the action once",
            json!({ "UpdateActions": [state::SYNCHRONIZE_MFA_DEVICES_ACTION] }),
        ),
        (
            "the action repeated",
            json!({
                "UpdateActions": [
                    state::SYNCHRONIZE_MFA_DEVICES_ACTION,
                    state::SYNCHRONIZE_MFA_DEVICES_ACTION,
                ],
            }),
        ),
        ("an empty UpdateActions", json!({ "UpdateActions": [] })),
        ("no member at all", json!({})),
    ]
}

/// Every served form, at both stages of the handshake and on teams of both sizes, leaves
/// the live version id and `LastUpdateTime` exactly as the team's approvers left them, and
/// is answered with the version id the team already carries.
#[tokio::test]
async fn a_request_served_while_a_version_waits_mints_no_live_version() {
    for stage in [Stage::AwaitingApproval, Stage::AwaitingActivation] {
        for approvers in [1, 2] {
            let harness = Harness::new();
            let outstanding = team_with_an_outstanding_version(
                &harness,
                &format!("live-version-{}-{approvers}", stage.status_code()),
                approvers,
                stage,
            )
            .await;

            let (status, before) = harness.get(&outstanding.arn).await;
            assert_eq!(status, 200, "case {stage:?}: get returned {before:?}");
            let live_update_time = last_update_time(&before);

            // Several such requests in a row: none of them moves the live version, so the
            // rule holds for the second and the third as much as for the first.
            for (form, patch) in served_forms() {
                let label = format!("{stage:?}, {approvers} approvers, {form}");
                let (status, updated) = harness.update(&outstanding.arn, &patch).await;
                assert_eq!(
                    status, 200,
                    "case {label}: a request that asks the approvers nothing must be served, \
                     got {updated:?}"
                );
                assert_eq!(
                    text(&updated, "VersionId"),
                    outstanding.live_version,
                    "case {label}: expected the call to answer with the version the team \
                     carries ({}), got {:?}",
                    outstanding.live_version,
                    text(&updated, "VersionId")
                );

                let (status, after) = harness.get(&outstanding.arn).await;
                assert_eq!(status, 200, "case {label}: get returned {after:?}");
                assert_eq!(
                    text(&after, "VersionId"),
                    outstanding.live_version,
                    "case {label}: expected the live VersionId to stay {:?}, got {after:?}",
                    outstanding.live_version
                );
                assert_eq!(
                    last_update_time(&after),
                    live_update_time,
                    "case {label}: expected the live LastUpdateTime to stay \
                     {live_update_time:?}, got {:?}",
                    last_update_time(&after)
                );
                assert_eq!(
                    text(&after["PendingUpdate"], "VersionId"),
                    outstanding.requested_version,
                    "case {label}: the version the team is waiting on moved: {after:?}"
                );
                assert_eq!(
                    text(&after, "Status"),
                    state::TeamStatus::Pending.as_wire(),
                    "case {label}: the team is still moving to the outstanding version: \
                     {after:?}"
                );
                assert_eq!(
                    text(&after, "StatusCode"),
                    stage.status_code(),
                    "case {label}: wrong StatusCode after the served request: {after:?}"
                );
            }
        }
    }
}

/// Across the whole handshake the team's live version only ever moves FORWARD, and every
/// live version it reports is one a call announced: the version the outstanding change
/// announced becomes live at its activation, and the next change the team is asked to
/// approve carries a version id higher than anything minted before it.
#[tokio::test]
async fn the_live_version_never_goes_backward_across_the_handshake() {
    let harness = Harness::new();
    let outstanding = team_with_an_outstanding_version(
        &harness,
        "live-version-monotonic",
        2,
        Stage::AwaitingApproval,
    )
    .await;
    let label = "the handshake";

    let mut announced = vec![
        version_number(label, &outstanding.live_version),
        version_number(label, &outstanding.requested_version),
    ];
    let mut live_versions = vec![version_number(label, &outstanding.live_version)];

    // The action-only request, served while the approvers are still deciding.
    let (status, updated) = harness
        .update(
            &outstanding.arn,
            &json!({ "UpdateActions": [state::SYNCHRONIZE_MFA_DEVICES_ACTION] }),
        )
        .await;
    assert_eq!(status, 200, "case {label}: the action returned {updated:?}");
    announced.push(version_number(label, &text(&updated, "VersionId")));

    let (status, waiting) = harness.get(&outstanding.arn).await;
    assert_eq!(status, 200, "case {label}: get returned {waiting:?}");
    live_versions.push(version_number(label, &text(&waiting, "VersionId")));

    // The approvers answer, and the change they approved is activated.
    make_approval_due(&harness, &outstanding.arn);
    let (status, approved) = harness.get(&outstanding.arn).await;
    assert_eq!(status, 200, "case {label}: get returned {approved:?}");
    live_versions.push(version_number(label, &text(&approved, "VersionId")));

    make_activation_due(&harness, &outstanding.arn);
    let (status, live) = harness.get(&outstanding.arn).await;
    assert_eq!(status, 200, "case {label}: get returned {live:?}");
    let activated = text(&live, "VersionId");
    live_versions.push(version_number(label, &activated));
    assert_eq!(
        activated, outstanding.requested_version,
        "case {label}: expected the activated version to be the announced {:?}, got \
         {activated:?}",
        outstanding.requested_version
    );
    assert_eq!(
        text(&live, "Status"),
        state::TeamStatus::Active.as_wire(),
        "case {label}: the team is ACTIVE again once the change is activated: {live:?}"
    );

    // No live version the team ever reported is lower than one it reported before it, and
    // none of them is a version no call announced.
    for pair in live_versions.windows(2) {
        assert!(
            pair[1] >= pair[0],
            "case {label}: the live version went backward, from {} to {}; reported \
             {live_versions:?}",
            pair[0],
            pair[1]
        );
    }
    for reported in &live_versions {
        assert!(
            announced.contains(reported),
            "case {label}: the team reported live version {reported} that no call announced; \
             announced {announced:?}"
        );
    }

    // A version id is never reused: the next change the team is asked to approve carries a
    // higher one than anything minted so far.
    let highest = announced.iter().copied().max().unwrap_or_default();
    let (status, next) = harness
        .update(
            &outstanding.arn,
            &json!({ "Description": "a change after the activation" }),
        )
        .await;
    assert_eq!(status, 200, "case {label}: the next change returned {next:?}");
    let next_version = version_number(label, &text(&next, "VersionId"));
    assert!(
        next_version > highest,
        "case {label}: expected a version id above every one minted so far ({highest}), got \
         {next_version}"
    );
}
