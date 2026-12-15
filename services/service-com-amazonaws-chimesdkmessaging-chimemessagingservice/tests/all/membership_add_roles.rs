// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHO may add a member to a channel.
//!
//! RULE under test: the roles that may add a member to a channel are the ones the model
//! states on `CreateChannelRequest`'s `Mode`
//! (`smithy_query(query="doc",shape="CreateChannelRequest",member="Mode")`: "Administrators,
//! moderators, and channel members can add themselves and other members to unrestricted
//! channels. Only administrators and moderators can add members to restricted channels.") —
//! an administrator of the channel's OWN app instance, as the family's shared
//! `AppInstanceAdmin` directory records it, a moderator of the channel, and, on an
//! UNRESTRICTED channel only, a member of the channel; every other caller is refused the
//! modelled 403 `ForbiddenException` with this service's insufficient-access sentence.
//!
//! Every case drives real HTTP through the production router — restJson1 both ways — so
//! nothing here can pass by reading a handler's Rust types, and every answer is computed from
//! the persisted channel store plus that shared directory. The table spans what the rule
//! generalises over: both `ChannelMode` values, every role a caller can hold (administrator,
//! moderator, plain member, outsider), WHICH app instance a promotion was made over (the
//! channel's own, another one, none at all), and both wire shapes that write a membership
//! (`CreateChannelMembership` one member at a time and `BatchCreateChannelMembership` for a
//! whole list) — so an answer keyed to one call shape or one mode cannot pass.

use serde_json::json;

use crate::channel_membership::{
    Emulator, Reply, APP_INSTANCE, CREATOR, INSUFFICIENT_ACCESS, MEMBER, OUTSIDER,
};
use crate::channel_messaging::encode;

/// A second app instance, so a row can ask what a promotion over ANOTHER instance reaches.
const OTHER_APP_INSTANCE: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai2";

/// An identity of [`APP_INSTANCE`] that belongs to no channel — the one the cases promote in
/// the shared `AppInstanceAdmin` directory.
const ADMIN: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/grace";

/// The identity a single-member add puts in the channel.
fn single_target() -> String {
    format!("{APP_INSTANCE}/user/member0")
}

/// The identities a batch add puts in the channel — more than one, so the batch answers for a
/// LIST rather than for one member dressed as a list.
fn batch_targets() -> Vec<String> {
    vec![
        format!("{APP_INSTANCE}/user/member1"),
        format!("{APP_INSTANCE}/user/member2"),
    ]
}

/// `BatchCreateChannelMembership` on `channel` as `bearer`.
async fn batch_add(emulator: &Emulator, bearer: &str, channel: &str, members: &[String]) -> Reply {
    emulator
        .call(
            bearer,
            "POST",
            &format!(
                "/channels/{}/memberships?operation=batch-create",
                encode(channel)
            ),
            Some(&json!({ "MemberArns": members, "Type": "DEFAULT" })),
        )
        .await
}

/// `DescribeChannelMembership` as the channel's moderator, which is how every row checks
/// what the channel actually holds after the add.
async fn describe_membership(emulator: &Emulator, channel: &str, member: &str) -> Reply {
    emulator
        .call(
            CREATOR,
            "GET",
            &format!(
                "/channels/{}/memberships/{}",
                encode(channel),
                encode(member)
            ),
            None,
        )
        .await
}

/// The member ARNs a batch answer reports as added, sorted.
fn batch_added(reply: &Reply) -> Vec<String> {
    let mut members: Vec<String> = reply.body["BatchChannelMemberships"]["Members"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|entry| entry["Arn"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    members.sort();
    members
}

/// One row of the table: the channel's mode, the caller, the app instance (if any) the caller
/// was promoted over before the call, and whether the channel must take the members.
struct Case {
    label: &'static str,
    mode: &'static str,
    caller: &'static str,
    /// The app instance the caller administers when the row starts, as Chime SDK Identity
    /// would have recorded it; `None` for a caller that administers nothing.
    administers: Option<&'static str>,
    admitted: bool,
}

/// Assert the single-member add and the batch add agree with `case`, both on the wire answer
/// and on what the channel holds afterwards.
async fn assert_case(case: &Case) {
    let emulator = Emulator::new();
    emulator.publish_identity(ADMIN);
    emulator.publish_app_instance(OTHER_APP_INSTANCE);
    if let Some(app_instance) = case.administers {
        emulator.record_administrator(app_instance, ADMIN);
    }

    for (shape, token) in [("single", "role-single"), ("batch", "role-batch")] {
        let label = format!("{} [{shape}]", case.label);
        let channel = emulator
            .channel(&label, token, case.mode, "PUBLIC")
            .await;
        // `MEMBER` holds a plain membership of every channel in this table, so the row whose
        // caller is a plain member has one to call with, whatever the mode.
        let seeded = emulator
            .add_member(CREATOR, &channel, MEMBER, "DEFAULT")
            .await;
        assert_eq!(
            seeded.status, 201,
            "case {label:?}: seeding the plain member must answer 201, got {} {:?}",
            seeded.status, seeded.body
        );

        let targets = if shape == "single" {
            vec![single_target()]
        } else {
            batch_targets()
        };
        let reply = if shape == "single" {
            emulator
                .add_member(case.caller, &channel, &targets[0], "DEFAULT")
                .await
        } else {
            batch_add(&emulator, case.caller, &channel, &targets).await
        };

        let expected_status = match (case.admitted, shape) {
            (false, _) => 403,
            (true, "single") => 201,
            (true, _) => 200,
        };
        assert_eq!(
            reply.status, expected_status,
            "case {label:?}: expected {expected_status}, got {} {:?}",
            reply.status, reply.body
        );
        if case.admitted {
            if shape == "batch" {
                let mut expected = targets.clone();
                expected.sort();
                assert_eq!(
                    batch_added(&reply),
                    expected,
                    "case {label:?}: wrong members reported as added, body {:?}",
                    reply.body
                );
                assert_eq!(
                    reply.body["Errors"].as_array().map_or(0, Vec::len),
                    0,
                    "case {label:?}: no member may be reported in Errors, body {:?}",
                    reply.body
                );
            }
        } else {
            assert_eq!(
                reply.error_code(),
                "ForbiddenException",
                "case {label:?}: wrong error code, body {:?}",
                reply.body
            );
            assert_eq!(
                reply.error_message(),
                INSUFFICIENT_ACCESS,
                "case {label:?}: wrong refusal message, body {:?}",
                reply.body
            );
        }

        // What the wire answered is what the store holds: an admitted add is readable back
        // through `DescribeChannelMembership`, and a refused one left the roster alone — a
        // membership the channel does not hold is refused as access, the way
        // `absent_channel_sub_resource.rs` pins.
        for target in &targets {
            let described = describe_membership(&emulator, &channel, target).await;
            let expected_read = if case.admitted { 200 } else { 403 };
            assert_eq!(
                described.status, expected_read,
                "case {label:?}: reading back {target} expected {expected_read}, got {} {:?}",
                described.status, described.body
            );
            if case.admitted {
                assert_eq!(
                    described.body["ChannelMembership"]["Member"]["Arn"].as_str(),
                    Some(target.as_str()),
                    "case {label:?}: wrong member read back, body {:?}",
                    described.body
                );
                assert_eq!(
                    described.body["ChannelMembership"]["InvitedBy"]["Arn"].as_str(),
                    Some(case.caller),
                    "case {label:?}: InvitedBy must be the caller that added the member, body {:?}",
                    described.body
                );
            }
        }
    }
}

/// RULE: an administrator of the channel's app instance adds members whatever the channel's
/// `Mode`, which is the first of the three roles the model's `Mode` documentation names.
#[tokio::test]
async fn an_app_instance_administrator_adds_members_to_either_mode() {
    for case in [
        Case {
            label: "restricted, added by an administrator of the channel's app instance",
            mode: "RESTRICTED",
            caller: ADMIN,
            administers: Some(APP_INSTANCE),
            admitted: true,
        },
        Case {
            label: "unrestricted, added by an administrator of the channel's app instance",
            mode: "UNRESTRICTED",
            caller: ADMIN,
            administers: Some(APP_INSTANCE),
            admitted: true,
        },
    ] {
        assert_case(&case).await;
    }
}

/// RULE: the administrator role is read for the channel's OWN app instance, so a promotion
/// over another app instance — and no promotion at all — carries nothing on this channel.
#[tokio::test]
async fn a_promotion_over_another_app_instance_adds_no_member() {
    for case in [
        Case {
            label: "restricted, added by an administrator of another app instance",
            mode: "RESTRICTED",
            caller: ADMIN,
            administers: Some(OTHER_APP_INSTANCE),
            admitted: false,
        },
        Case {
            label: "unrestricted, added by an administrator of another app instance",
            mode: "UNRESTRICTED",
            caller: ADMIN,
            administers: Some(OTHER_APP_INSTANCE),
            admitted: false,
        },
        Case {
            label: "restricted, added by an unpromoted outsider",
            mode: "RESTRICTED",
            caller: OUTSIDER,
            administers: None,
            admitted: false,
        },
        Case {
            label: "unrestricted, added by an unpromoted outsider",
            mode: "UNRESTRICTED",
            caller: OUTSIDER,
            administers: None,
            admitted: false,
        },
    ] {
        assert_case(&case).await;
    }
}

/// RULE: the other two roles the model's `Mode` documentation names are unchanged by the
/// administrator branch — a moderator adds members in either mode, and a plain member only on
/// an UNRESTRICTED channel.
#[tokio::test]
async fn moderators_and_members_keep_the_mode_rule() {
    for case in [
        Case {
            label: "restricted, added by a moderator",
            mode: "RESTRICTED",
            caller: CREATOR,
            administers: None,
            admitted: true,
        },
        Case {
            label: "unrestricted, added by a moderator",
            mode: "UNRESTRICTED",
            caller: CREATOR,
            administers: None,
            admitted: true,
        },
        Case {
            label: "restricted, added by a plain member",
            mode: "RESTRICTED",
            caller: MEMBER,
            administers: None,
            admitted: false,
        },
        Case {
            label: "unrestricted, added by a plain member",
            mode: "UNRESTRICTED",
            caller: MEMBER,
            administers: None,
            admitted: true,
        },
    ] {
        assert_case(&case).await;
    }
}
