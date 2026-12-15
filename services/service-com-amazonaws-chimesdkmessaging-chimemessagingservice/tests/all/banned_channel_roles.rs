// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a BAN does to the roles a channel holds for the banned
//! identity.
//!
//! RULE: an identity a channel bans is out of that channel for as long as the ban stands,
//! which is every role the channel confers at once — `CreateChannelBan` takes the banned
//! identity's membership AND its moderation off the channel, no banned identity can be
//! given either role back while the ban stands, and no action the model reserves to the
//! channel's moderators is served to a caller the channel bans. The model states it on
//! `CreateChannelBan`: the ban is permanent, an identity that is banned "is automatically
//! kicked from the channel", and undoing a ban is `DeleteChannelBan` followed by
//! `CreateChannelMembership` — a moderator's action taken on the banned party, which a ban
//! that left its moderation in place would let the banned party take on itself.
//!
//! Every case drives real HTTP through the production router, so nothing here passes by
//! reading a handler's Rust types, and every verdict is computed from the one persisted
//! channel store: what `CreateChannelBan` wrote is what `ListChannelModerators`,
//! `DescribeChannelModerator`, `ListChannelMemberships`, `DescribeChannelBan` and every
//! role gate report.

use serde_json::{json, Value};

use crate::channel_membership::{
    Emulator, Reply, BANNED, CREATOR, INSUFFICIENT_ACCESS, MEMBER, OUTSIDER,
};
use crate::channel_messaging::encode;

/// The identity the creator promotes and then bans: the caller whose capabilities every
/// case below is about.
const MODERATOR: &str = MEMBER;

/// A second member of every channel here, so a moderator-gated action has someone other
/// than the caller to be taken against (banning, promoting, removing). An identity of the
/// app instance the shared harness publishes (`crate::channel_membership::APP_INSTANCE`),
/// registered by [`emulator`].
const VICTIM: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/erin";

/// An identity with no role on these channels, added by the membership case.
const JOINER: &str = OUTSIDER;

/// One value `ExpirationCriterion` accepts on the wire, from
/// `smithy_query(query="shape", shape="ExpirationCriterion")`.
const EXPIRATION_CRITERION: &str = "CREATED_TIMESTAMP";

/// The `Name` every channel below is created with, so a refused `UpdateChannel` is visible
/// as the name the channel still carries.
const ORIGINAL_NAME: &str = "banned-roles";

/// An emulator with this suite's own identity ([`VICTIM`]) registered beside the ones the
/// shared harness publishes.
fn emulator() -> Emulator {
    let emulator = Emulator::new();
    emulator.publish_identity(VICTIM);
    emulator
}

/// `POST /channels/{channel}/moderators`, promoting `moderator` as `bearer`.
async fn promote(emulator: &Emulator, bearer: &str, channel: &str, moderator: &str) -> Reply {
    emulator
        .call(
            bearer,
            "POST",
            &format!("/channels/{}/moderators", encode(channel)),
            Some(&json!({ "ChannelModeratorArn": moderator })),
        )
        .await
}

/// `GET /channels/{channel}/moderators/{moderator}`, read as `bearer`.
async fn describe_moderator(
    emulator: &Emulator,
    bearer: &str,
    channel: &str,
    moderator: &str,
) -> Reply {
    emulator
        .call(
            bearer,
            "GET",
            &format!(
                "/channels/{}/moderators/{}",
                encode(channel),
                encode(moderator)
            ),
            None,
        )
        .await
}

/// The moderator ARNs `ListChannelModerators` reports for `channel`, sorted.
async fn listed_moderators(emulator: &Emulator, bearer: &str, channel: &str) -> Vec<String> {
    let reply = emulator
        .call(
            bearer,
            "GET",
            &format!("/channels/{}/moderators", encode(channel)),
            None,
        )
        .await;
    let mut moderators: Vec<String> = reply.body["ChannelModerators"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|entry| entry["Moderator"]["Arn"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    moderators.sort();
    moderators
}

/// The member ARNs `ListChannelMemberships` reports for `channel`, sorted.
async fn listed_members(emulator: &Emulator, bearer: &str, channel: &str) -> Vec<String> {
    let reply = emulator
        .call(
            bearer,
            "GET",
            &format!("/channels/{}/memberships", encode(channel)),
            None,
        )
        .await;
    let mut members: Vec<String> = reply.body["ChannelMemberships"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|entry| entry["Member"]["Arn"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    members.sort();
    members
}

/// The ban ARNs `ListChannelBans` reports for `channel`, sorted.
async fn listed_bans(emulator: &Emulator, bearer: &str, channel: &str) -> Vec<String> {
    let reply = emulator
        .call(
            bearer,
            "GET",
            &format!("/channels/{}/bans", encode(channel)),
            None,
        )
        .await;
    let mut bans: Vec<String> = reply.body["ChannelBans"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|entry| entry["Member"]["Arn"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    bans.sort();
    bans
}

/// `GET /channels/{channel}/bans/{member}`, read as `bearer`.
async fn describe_ban(emulator: &Emulator, bearer: &str, channel: &str, member: &str) -> Reply {
    emulator
        .call(
            bearer,
            "GET",
            &format!("/channels/{}/bans/{}", encode(channel), encode(member)),
            None,
        )
        .await
}

/// `GET /channels/{channel}/memberships/{member}`, read as `bearer`.
async fn describe_membership(
    emulator: &Emulator,
    bearer: &str,
    channel: &str,
    member: &str,
) -> Reply {
    emulator
        .call(
            bearer,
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

/// Send one message as [`CREATOR`] and answer its `MessageId`, so a case has a message of
/// someone else's for the redaction row to address.
async fn seed_message(emulator: &Emulator, case: &str, channel: &str, token: &str) -> String {
    let reply = emulator
        .call(
            CREATOR,
            "POST",
            &format!("/channels/{}/messages", encode(channel)),
            Some(&json!({
                "Content": "a message of the creator's",
                "Type": "STANDARD",
                "Persistence": "PERSISTENT",
                "ClientRequestToken": token,
            })),
        )
        .await;
    assert_eq!(
        reply.status, 201,
        "case {case:?}: seeding a message must answer 201, got {} {:?}",
        reply.status, reply.body
    );
    reply.body["MessageId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: SendChannelMessage must return a MessageId"))
        .to_string()
}

/// One moderator-gated action, stated so the same row can be driven by a moderator the
/// channel does NOT ban (where it must be served) and by the same moderator once the
/// channel bans it (where it must not).
struct Action {
    /// The operation the row drives.
    label: &'static str,
    method: &'static str,
    /// The request URI, built from the channel's ARN and the id of the message the channel
    /// was seeded with.
    uri: fn(&str, &str) -> String,
    /// The request body, or `None` for an operation that takes none.
    body: fn() -> Option<Value>,
    /// The status the operation answers a moderator the channel does not ban — its
    /// modelled success code.
    allowed_status: u16,
    /// The `Message` the refusal of a banned caller carries. A role gate words it as this
    /// service words every access refusal; a write of the channel's MESSAGES is gated on
    /// belonging to the channel at all, which is where the crate names the ban (the sentence
    /// `SendChannelMessage` already answers a banned sender with).
    refusal_message: &'static str,
}

/// Every action this crate reserves to a channel's moderators, each with the success it
/// owes a moderator and the URI it is addressed at. The success codes are the ones the
/// model states (`smithy_query(query="operation", operation="…")`).
fn moderator_actions() -> Vec<Action> {
    vec![
        Action {
            label: "UpdateChannel",
            method: "PUT",
            uri: |channel, _| format!("/channels/{}", encode(channel)),
            body: || Some(json!({ "Name": "renamed" })),
            allowed_status: 200,
            refusal_message: INSUFFICIENT_ACCESS,
        },
        Action {
            label: "PutChannelExpirationSettings",
            method: "PUT",
            uri: |channel, _| format!("/channels/{}/expiration-settings", encode(channel)),
            body: || {
                Some(json!({
                    "ExpirationSettings": {
                        "ExpirationDays": 7,
                        "ExpirationCriterion": EXPIRATION_CRITERION,
                    }
                }))
            },
            allowed_status: 200,
            refusal_message: INSUFFICIENT_ACCESS,
        },
        Action {
            label: "CreateChannelBan",
            method: "POST",
            uri: |channel, _| format!("/channels/{}/bans", encode(channel)),
            body: || Some(json!({ "MemberArn": VICTIM })),
            allowed_status: 201,
            refusal_message: INSUFFICIENT_ACCESS,
        },
        Action {
            label: "CreateChannelModerator",
            method: "POST",
            uri: |channel, _| format!("/channels/{}/moderators", encode(channel)),
            body: || Some(json!({ "ChannelModeratorArn": VICTIM })),
            allowed_status: 201,
            refusal_message: INSUFFICIENT_ACCESS,
        },
        Action {
            label: "DeleteChannelModerator",
            method: "DELETE",
            uri: |channel, _| {
                format!(
                    "/channels/{}/moderators/{}",
                    encode(channel),
                    encode(CREATOR)
                )
            },
            body: || None,
            allowed_status: 204,
            refusal_message: INSUFFICIENT_ACCESS,
        },
        Action {
            label: "CreateChannelMembership",
            method: "POST",
            uri: |channel, _| format!("/channels/{}/memberships", encode(channel)),
            body: || Some(json!({ "MemberArn": JOINER, "Type": "DEFAULT" })),
            allowed_status: 201,
            refusal_message: INSUFFICIENT_ACCESS,
        },
        Action {
            label: "DeleteChannelMembership",
            method: "DELETE",
            uri: |channel, _| {
                format!(
                    "/channels/{}/memberships/{}",
                    encode(channel),
                    encode(VICTIM)
                )
            },
            body: || None,
            allowed_status: 204,
            refusal_message: INSUFFICIENT_ACCESS,
        },
        Action {
            label: "RedactChannelMessage",
            method: "POST",
            uri: |channel, message| {
                format!(
                    "/channels/{}/messages/{}?operation=redact",
                    encode(channel),
                    encode(message)
                )
            },
            body: || Some(json!({})),
            allowed_status: 200,
            // A write of the channel's MESSAGES is gated on belonging to the channel at
            // all, which is the refusal the crate words for the ban itself — the sentence
            // `SendChannelMessage` answers a banned sender with.
            refusal_message: BANNED,
        },
        Action {
            label: "DeleteChannel",
            method: "DELETE",
            uri: |channel, _| format!("/channels/{}", encode(channel)),
            body: || None,
            allowed_status: 204,
            refusal_message: INSUFFICIENT_ACCESS,
        },
    ]
}

/// RULE: a ban takes EVERY role the channel holds for the banned identity — its membership
/// and its moderation alike — so the moderator set and the membership set a later reader
/// pages both stop reporting it, and while the ban stands neither role can be written back.
#[tokio::test]
async fn a_ban_takes_the_banned_identitys_moderation_with_its_membership() {
    let emulator = emulator();
    // (case, Mode, Privacy, promoted to moderator before the ban, a member before the ban)
    // — the rows differ along the role the ban lands on and the shape of the channel it
    // lands on, spanning both modelled `ChannelMode` and both `ChannelPrivacy` values.
    let cases: [(&str, &str, &str, bool, bool); 4] = [
        (
            "a moderator that is also a member, unrestricted public",
            "UNRESTRICTED",
            "PUBLIC",
            true,
            true,
        ),
        (
            "a moderator holding no membership, restricted private",
            "RESTRICTED",
            "PRIVATE",
            true,
            false,
        ),
        (
            "a plain member, restricted public",
            "RESTRICTED",
            "PUBLIC",
            false,
            true,
        ),
        (
            "an identity with no role on the channel, unrestricted private",
            "UNRESTRICTED",
            "PRIVATE",
            false,
            false,
        ),
    ];

    for (index, (case, mode, privacy, promoted, member)) in cases.into_iter().enumerate() {
        let channel = emulator
            .channel(ORIGINAL_NAME, &format!("ban-roles-{index}"), mode, privacy)
            .await;
        if member {
            let added = emulator
                .add_member(CREATOR, &channel, MODERATOR, "DEFAULT")
                .await;
            assert_eq!(
                added.status, 201,
                "case {case:?}: seeding the membership must answer 201, got {} {:?}",
                added.status, added.body
            );
        }
        if promoted {
            let granted = promote(&emulator, CREATOR, &channel, MODERATOR).await;
            assert_eq!(
                granted.status, 201,
                "case {case:?}: seeding the moderation must answer 201, got {} {:?}",
                granted.status, granted.body
            );
        }

        let banned = emulator.ban(CREATOR, &channel, MODERATOR).await;
        assert_eq!(
            banned.status, 201,
            "case {case:?}: CreateChannelBan must answer 201, got {} {:?}",
            banned.status, banned.body
        );

        // The ban is the only record the channel now holds for the banned identity.
        assert_eq!(
            listed_bans(&emulator, CREATOR, &channel).await,
            vec![MODERATOR.to_string()],
            "case {case:?}: the ban must be the channel's one ban"
        );
        assert_eq!(
            listed_moderators(&emulator, CREATOR, &channel).await,
            vec![CREATOR.to_string()],
            "case {case:?}: the ban must take the banned identity's moderation with it"
        );
        let moderator_read = describe_moderator(&emulator, CREATOR, &channel, MODERATOR).await;
        assert_eq!(
            moderator_read.status, 404,
            "case {case:?}: DescribeChannelModerator must report the moderation gone, \
             got {} {:?}",
            moderator_read.status, moderator_read.body
        );
        assert_eq!(
            listed_members(&emulator, CREATOR, &channel).await,
            vec![CREATOR.to_string()],
            "case {case:?}: the ban must take the banned identity's membership with it"
        );
        let membership_read = describe_membership(&emulator, CREATOR, &channel, MODERATOR).await;
        assert_eq!(
            membership_read.status, 403,
            "case {case:?}: DescribeChannelMembership must report the membership gone, \
             got {} {:?}",
            membership_read.status, membership_read.body
        );

        // While the ban stands neither role can be written back: the ban is undone by
        // `DeleteChannelBan`, not by handing the banned identity a role again.
        let repromoted = promote(&emulator, CREATOR, &channel, MODERATOR).await;
        assert_eq!(
            (
                repromoted.status,
                repromoted.error_code(),
                repromoted.error_message()
            ),
            (403, "ForbiddenException", BANNED),
            "case {case:?}: promoting a banned identity must be refused for the ban, \
             got {} {:?}",
            repromoted.status,
            repromoted.body
        );
        let rejoined = emulator
            .add_member(CREATOR, &channel, MODERATOR, "DEFAULT")
            .await;
        assert_eq!(
            (rejoined.status, rejoined.error_message()),
            (403, BANNED),
            "case {case:?}: adding a banned identity must be refused for the ban, got {} {:?}",
            rejoined.status,
            rejoined.body
        );
        assert_eq!(
            listed_moderators(&emulator, CREATOR, &channel).await,
            vec![CREATOR.to_string()],
            "case {case:?}: a refused promotion must write no moderator record"
        );

        // Deleting the ban lets the identity back in — as a member a moderator adds, which
        // is the undo the model states; the moderation the ban withdrew does not come back
        // with it, and has to be granted again.
        let unbanned = emulator
            .call(
                CREATOR,
                "DELETE",
                &format!(
                    "/channels/{}/bans/{}",
                    encode(&channel),
                    encode(MODERATOR)
                ),
                None,
            )
            .await;
        assert_eq!(
            unbanned.status, 204,
            "case {case:?}: DeleteChannelBan must answer 204, got {} {:?}",
            unbanned.status, unbanned.body
        );
        assert_eq!(
            listed_moderators(&emulator, CREATOR, &channel).await,
            vec![CREATOR.to_string()],
            "case {case:?}: deleting the ban must not restore the withdrawn moderation"
        );
        let readded = emulator
            .add_member(CREATOR, &channel, MODERATOR, "DEFAULT")
            .await;
        assert_eq!(
            readded.status, 201,
            "case {case:?}: an unbanned identity must be addable again, got {} {:?}",
            readded.status, readded.body
        );
        let regranted = promote(&emulator, CREATOR, &channel, MODERATOR).await;
        assert_eq!(
            regranted.status, 201,
            "case {case:?}: an unbanned identity must be promotable again, got {} {:?}",
            regranted.status, regranted.body
        );
        assert_eq!(
            listed_moderators(&emulator, CREATOR, &channel).await,
            {
                let mut expected = vec![CREATOR.to_string(), MODERATOR.to_string()];
                expected.sort();
                expected
            },
            "case {case:?}: the regranted moderation must be reported"
        );
    }
}

/// RULE: every action the model reserves to a channel's moderators is refused to a caller
/// the channel bans — the same refusal any caller whose role does not carry the action
/// earns — and the refused request writes nothing.
///
/// Each row is driven twice on channels of the same shape: once by a moderator the channel
/// does NOT ban, where the action must be served, and once by the same moderator after the
/// channel banned it, where it must not. So the row proves the capability exists and that
/// the ban is what withdraws it.
#[tokio::test]
async fn a_banned_moderator_holds_no_moderator_capability() {
    let emulator = emulator();
    // Both modelled `ChannelMode` values beside both `ChannelPrivacy` values, so no row's
    // verdict depends on the shape of the channel it is taken on.
    let shapes: [(&str, &str, &str); 2] = [
        ("unrestricted public", "UNRESTRICTED", "PUBLIC"),
        ("restricted private", "RESTRICTED", "PRIVATE"),
    ];

    for (action_index, action) in moderator_actions().into_iter().enumerate() {
        for (shape_index, (shape, mode, privacy)) in shapes.into_iter().enumerate() {
            for banned in [false, true] {
                let case = format!(
                    "{}, on a {shape} channel, caller {}",
                    action.label,
                    if banned {
                        "banned from it"
                    } else {
                        "moderating it"
                    }
                );
                let token = format!("mod-cap-{action_index}-{shape_index}-{banned}");
                // Each run gets its own channel carrying the same roles, so no run depends
                // on what another left behind.
                let channel = emulator.channel(ORIGINAL_NAME, &token, mode, privacy).await;
                for member in [MODERATOR, VICTIM] {
                    let added = emulator
                        .add_member(CREATOR, &channel, member, "DEFAULT")
                        .await;
                    assert_eq!(
                        added.status, 201,
                        "case {case:?}: seeding {member} must answer 201, got {} {:?}",
                        added.status, added.body
                    );
                }
                let granted = promote(&emulator, CREATOR, &channel, MODERATOR).await;
                assert_eq!(
                    granted.status, 201,
                    "case {case:?}: seeding the moderation must answer 201, got {} {:?}",
                    granted.status, granted.body
                );
                let message = seed_message(&emulator, &case, &channel, &token).await;
                if banned {
                    let ban = emulator.ban(CREATOR, &channel, MODERATOR).await;
                    assert_eq!(
                        ban.status, 201,
                        "case {case:?}: banning the moderator must answer 201, got {} {:?}",
                        ban.status, ban.body
                    );
                }

                let reply = emulator
                    .call(
                        MODERATOR,
                        action.method,
                        &(action.uri)(&channel, &message),
                        (action.body)().as_ref(),
                    )
                    .await;

                if !banned {
                    assert_eq!(
                        reply.status,
                        action.allowed_status,
                        "case {case:?}: expected {}, got {} {:?}",
                        action.allowed_status,
                        reply.status,
                        reply.body
                    );
                    continue;
                }

                assert_eq!(
                    (reply.status, reply.error_code(), reply.error_message()),
                    (403, "ForbiddenException", action.refusal_message),
                    "case {case:?}: expected HTTP 403 ForbiddenException {:?}, got {} {:?}",
                    action.refusal_message,
                    reply.status,
                    reply.body
                );
                // The refused action wrote nothing: the channel, its roles and its ban set
                // are exactly what they were before the call.
                let described = emulator
                    .call(
                        CREATOR,
                        "GET",
                        &format!("/channels/{}", encode(&channel)),
                        None,
                    )
                    .await;
                assert_eq!(
                    (described.status, described.body["Channel"]["Name"].as_str()),
                    (200, Some(ORIGINAL_NAME)),
                    "case {case:?}: the channel must be unchanged, got {} {:?}",
                    described.status,
                    described.body
                );
                assert_eq!(
                    listed_moderators(&emulator, CREATOR, &channel).await,
                    vec![CREATOR.to_string()],
                    "case {case:?}: the moderator set must be unchanged"
                );
                assert_eq!(
                    listed_members(&emulator, CREATOR, &channel).await,
                    {
                        let mut expected = vec![CREATOR.to_string(), VICTIM.to_string()];
                        expected.sort();
                        expected
                    },
                    "case {case:?}: the membership set must be unchanged"
                );
                assert_eq!(
                    listed_bans(&emulator, CREATOR, &channel).await,
                    vec![MODERATOR.to_string()],
                    "case {case:?}: the ban set must be unchanged"
                );
            }
        }
    }
}

/// RULE: a ban is permanent until a MODERATOR of the channel deletes it, so the banned
/// identity cannot delete its own ban however the channel came to ban it — the one thing a
/// ban that left the banned identity moderating would let it do.
#[tokio::test]
async fn a_banned_identity_cannot_delete_its_own_ban() {
    let emulator = emulator();
    // (case, Mode, Privacy, promoted to moderator before the ban) — the row that matters is
    // the moderator's, and the plain member's is the control the crate already served.
    let cases: [(&str, &str, &str, bool); 2] = [
        (
            "a moderator banned from the channel",
            "UNRESTRICTED",
            "PUBLIC",
            true,
        ),
        (
            "a plain member banned from the channel",
            "RESTRICTED",
            "PRIVATE",
            false,
        ),
    ];

    for (index, (case, mode, privacy, promoted)) in cases.into_iter().enumerate() {
        let channel = emulator
            .channel(ORIGINAL_NAME, &format!("self-unban-{index}"), mode, privacy)
            .await;
        let added = emulator
            .add_member(CREATOR, &channel, MODERATOR, "DEFAULT")
            .await;
        assert_eq!(
            added.status, 201,
            "case {case:?}: seeding the membership must answer 201, got {} {:?}",
            added.status, added.body
        );
        if promoted {
            let granted = promote(&emulator, CREATOR, &channel, MODERATOR).await;
            assert_eq!(
                granted.status, 201,
                "case {case:?}: seeding the moderation must answer 201, got {} {:?}",
                granted.status, granted.body
            );
        }
        let ban = emulator.ban(CREATOR, &channel, MODERATOR).await;
        assert_eq!(
            ban.status, 201,
            "case {case:?}: CreateChannelBan must answer 201, got {} {:?}",
            ban.status, ban.body
        );

        let own_unban = emulator
            .call(
                MODERATOR,
                "DELETE",
                &format!(
                    "/channels/{}/bans/{}",
                    encode(&channel),
                    encode(MODERATOR)
                ),
                None,
            )
            .await;
        assert_eq!(
            (
                own_unban.status,
                own_unban.error_code(),
                own_unban.error_message()
            ),
            (403, "ForbiddenException", INSUFFICIENT_ACCESS),
            "case {case:?}: a banned identity must not delete its own ban, got {} {:?}",
            own_unban.status,
            own_unban.body
        );
        // The ban still stands, and still names who made it.
        let still_banned = describe_ban(&emulator, CREATOR, &channel, MODERATOR).await;
        assert_eq!(
            (
                still_banned.status,
                still_banned.body["ChannelBan"]["CreatedBy"]["Arn"].as_str()
            ),
            (200, Some(CREATOR)),
            "case {case:?}: the ban must still stand, got {} {:?}",
            still_banned.status,
            still_banned.body
        );

        // A moderator of the channel is who lifts it.
        let moderator_unban = emulator
            .call(
                CREATOR,
                "DELETE",
                &format!(
                    "/channels/{}/bans/{}",
                    encode(&channel),
                    encode(MODERATOR)
                ),
                None,
            )
            .await;
        assert_eq!(
            moderator_unban.status, 204,
            "case {case:?}: a moderator must be able to delete the ban, got {} {:?}",
            moderator_unban.status, moderator_unban.body
        );
        assert!(
            listed_bans(&emulator, CREATOR, &channel).await.is_empty(),
            "case {case:?}: the deleted ban must be gone, got {:?}",
            listed_bans(&emulator, CREATOR, &channel).await
        );
    }
}
