// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the collaboration metadata a membership reports.
//!
//! The rule under test: the two members of a membership that describe the COLLABORATION
//! rather than the membership — `collaborationName` and `collaborationCreatorDisplayName`
//! — are resolved against the collaboration the membership was joined with, so a read
//! reports the collaboration's CURRENT values while that collaboration still resolves for
//! the caller and reports both members EMPTY once it does not (it was deleted, or the
//! caller is no longer part of it). The collaboration's identifiers on the same membership
//! (`collaborationId`, `collaborationArn`, `collaborationCreatorAccountId`) are stored on
//! the membership record and never blank, and a listing reports exactly what a read does.
//!
//! The rows vary what the rule generalises over: which account created the collaboration,
//! the creator display name and the collaboration name it carries, whether that name was
//! edited after the membership was created, and WHY the collaboration stopped resolving
//! (deleted, or the caller removed from it) — including the rows where it never stopped.
//! Every request goes over the wire through the same `MultiServiceRouter` the production
//! router uses.

use serde_json::{json, Value};
use service_com_amazonaws_cleanrooms_awsbastioncontrolplaneservicelambda::state as cleanrooms_state;

use super::cleanrooms_collaboration_lifecycle::{
    account_id, collaboration_owned_elsewhere, minimal_collaboration, Emulator, ALL_LOG_STATUSES,
};

/// The creator display name `collaboration_owned_elsewhere` gives the collaboration it
/// re-owns, which is the display name a membership of it must report.
const OTHER_CREATOR_DISPLAY_NAME: &str = "other-creator";

/// What a membership's collaboration reports once it no longer resolves for the caller:
/// the empty string, for both human-readable members.
const BLANK: &str = "";

/// Which account the collaboration behind the membership belongs to.
enum Owner {
    /// The caller's own collaboration, created with this creator display name — the
    /// caller is its creator, so it may edit and delete it.
    Caller(&'static str),
    /// Another account's collaboration the caller is a declared member of, so the caller
    /// joins it but cannot edit it and can be removed from it.
    Elsewhere,
}

/// Why — if at all — the membership's collaboration stops resolving for the caller.
enum Leave {
    /// It does not: the collaboration is still there and the caller is still part of it.
    Stays,
    /// `DeleteCollaboration` took the collaboration away; the membership survives it.
    CollaborationDeleted,
    /// The collaboration's creator removed the caller from it with `DeleteMember`; the
    /// membership survives that too.
    CallerRemoved,
}

/// One row: a membership, and what became of the collaboration behind it.
struct Case {
    label: &'static str,
    owner: Owner,
    /// The name the collaboration is created with.
    name: &'static str,
    /// A rename applied to it before the read, for the rows whose collaboration the
    /// caller owns (only its creator may edit one).
    rename_to: Option<&'static str>,
    leave: Leave,
}

impl Case {
    /// The creator display name the collaboration carries.
    fn creator_display_name(&self) -> &'static str {
        match self.owner {
            Owner::Caller(display_name) => display_name,
            Owner::Elsewhere => OTHER_CREATOR_DISPLAY_NAME,
        }
    }

    /// Whether the collaboration still resolves for the caller at the point of the read.
    fn resolves(&self) -> bool {
        matches!(self.leave, Leave::Stays)
    }

    /// The `collaborationName` the read must report.
    fn expected_name(&self) -> &'static str {
        if self.resolves() {
            self.rename_to.unwrap_or(self.name)
        } else {
            BLANK
        }
    }

    /// The `collaborationCreatorDisplayName` the read must report.
    fn expected_creator_display_name(&self) -> &'static str {
        if self.resolves() {
            self.creator_display_name()
        } else {
            BLANK
        }
    }

    /// The `MembershipStatus` the read must report, from the model's `MembershipStatus`
    /// shape (ACTIVE | COLLABORATION_DELETED | REMOVED).
    fn expected_status(&self) -> &'static str {
        match self.leave {
            Leave::Stays => "ACTIVE",
            Leave::CollaborationDeleted => "COLLABORATION_DELETED",
            Leave::CallerRemoved => "REMOVED",
        }
    }
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "a membership of the caller's own live collaboration",
            owner: Owner::Caller("owner"),
            name: "metadata-live",
            rename_to: None,
            leave: Leave::Stays,
        },
        Case {
            label: "a membership of a live collaboration that was renamed",
            owner: Owner::Caller("data-provider"),
            name: "metadata-renamed-before",
            rename_to: Some("metadata-renamed-after"),
            leave: Leave::Stays,
        },
        Case {
            label: "a membership whose collaboration was deleted",
            owner: Owner::Caller("owner"),
            name: "metadata-deleted",
            rename_to: None,
            leave: Leave::CollaborationDeleted,
        },
        Case {
            label: "a membership whose renamed collaboration was then deleted",
            owner: Owner::Caller("a-very-long-creator-display-name"),
            name: "metadata-renamed-then-deleted",
            rename_to: Some("metadata-renamed-then-deleted-edited"),
            leave: Leave::CollaborationDeleted,
        },
        Case {
            label: "a participant's membership of a live collaboration owned elsewhere",
            owner: Owner::Elsewhere,
            name: "metadata-participant-live",
            rename_to: None,
            leave: Leave::Stays,
        },
        Case {
            label: "a participant's membership after the creator removed it",
            owner: Owner::Elsewhere,
            name: "metadata-participant-removed",
            rename_to: None,
            leave: Leave::CallerRemoved,
        },
    ]
}

/// The collaboration a row starts from, created over the wire.
async fn collaboration_of(emulator: &Emulator, case: &Case) -> String {
    match case.owner {
        Owner::Caller(display_name) => {
            let mut body = minimal_collaboration(case.name);
            body["creatorDisplayName"] = json!(display_name);
            let (status, created) = emulator.create_collaboration(body).await;
            assert_eq!(
                status, 200,
                "case {:?}: expected CreateCollaboration 200, got {status} with {created}",
                case.label
            );
            created["collaboration"]["id"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?}: the created collaboration carries an id, got {created}",
                        case.label
                    )
                })
                .to_string()
        }
        Owner::Elsewhere => {
            collaboration_owned_elsewhere(emulator, case.name, Some(&["CAN_QUERY"])).await
        }
    }
}

/// The `membershipSummaries` row a listing reports for `membership_id`.
async fn listed(emulator: &Emulator, label: &str, membership_id: &str) -> Value {
    let (status, body) = emulator.call("GET", "/memberships", None).await;
    assert_eq!(
        status, 200,
        "case {label:?}: expected ListMemberships 200, got {status} with {body}"
    );
    body["membershipSummaries"]
        .as_array()
        .unwrap_or_else(|| panic!("case {label:?}: expected membershipSummaries, got {body}"))
        .iter()
        .find(|summary| summary["id"].as_str() == Some(membership_id))
        .unwrap_or_else(|| panic!("case {label:?}: expected {membership_id} to be listed, got {body}"))
        .clone()
}

#[tokio::test]
async fn a_membership_reports_its_collaboration_metadata_only_while_that_collaboration_resolves() {
    for case in cases() {
        let label = case.label;
        let emulator = Emulator::new();
        let collaboration_id = collaboration_of(&emulator, &case).await;

        let (status, joined) = emulator
            .create_membership(json!({
                "collaborationIdentifier": collaboration_id,
                "queryLogStatus": ALL_LOG_STATUSES[0],
            }))
            .await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected CreateMembership 200, got {status} with {joined}"
        );
        let created = joined["membership"].clone();
        let membership_id = created["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {label:?}: the created membership carries an id"))
            .to_string();

        if let Some(new_name) = case.rename_to {
            let (status, updated) = emulator
                .call(
                    "PATCH",
                    &format!("/collaborations/{collaboration_id}"),
                    Some(json!({ "name": new_name })),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {label:?}: expected UpdateCollaboration 200, got {status} with {updated}"
            );
        }

        match case.leave {
            Leave::Stays => {}
            Leave::CollaborationDeleted => {
                let (status, body) = emulator.delete_collaboration(&collaboration_id).await;
                assert_eq!(
                    status, 204,
                    "case {label:?}: expected DeleteCollaboration 204, got {status} with {body}"
                );
            }
            Leave::CallerRemoved => {
                // Only the collaboration's creator may remove a party and every emulated
                // caller presents one account, so the creator's `DeleteMember` is applied
                // through the store call that operation makes.
                let store = emulator.store();
                let removed = store.lock().remove_member(
                    &collaboration_id,
                    account_id(),
                    cleanrooms_state::now(),
                );
                assert!(
                    removed,
                    "case {label:?}: the caller must be a party {collaboration_id} can remove"
                );
            }
        }

        let (status, read) = emulator.get_membership(&membership_id).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected GetMembership 200, got {status} with {read}"
        );
        let membership = read["membership"].clone();

        let listed_summary = listed(&emulator, label, &membership_id).await;

        // The two collaboration-describing members, on both paths.
        for (source, reported) in [("GetMembership", &membership), ("ListMemberships", &listed_summary)] {
            for (member, expected) in [
                ("collaborationName", case.expected_name()),
                (
                    "collaborationCreatorDisplayName",
                    case.expected_creator_display_name(),
                ),
            ] {
                let actual = reported[member].as_str();
                assert_eq!(
                    actual,
                    Some(expected),
                    "case {label:?}: expected {source} to report {member} as {expected:?}, \
                     got {actual:?} in {reported}"
                );
            }

            // The identifiers are the membership's own and never blank, whatever became
            // of the collaboration.
            for member in [
                "id",
                "arn",
                "collaborationId",
                "collaborationArn",
                "collaborationCreatorAccountId",
                "createTime",
            ] {
                assert_eq!(
                    reported[member], created[member],
                    "case {label:?}: expected {source} to keep {member} as created ({:?}), \
                     got {:?}",
                    created[member], reported[member]
                );
            }

            let status_reported = reported["status"].as_str();
            assert_eq!(
                status_reported,
                Some(case.expected_status()),
                "case {label:?}: expected {source} to report status {:?}, got {status_reported:?}",
                case.expected_status()
            );
        }
    }
}
