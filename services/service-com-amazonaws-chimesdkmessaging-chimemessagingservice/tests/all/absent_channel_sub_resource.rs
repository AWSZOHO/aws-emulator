// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the answer the sub-resource READS of a channel owe an app
//! instance user the channel does not hold in the role the read asks about.
//!
//! RULE under test: once the channel has been resolved for the bearer and the bearer may
//! read it, WHICH sub-resource's absence this service discloses is what decides the answer.
//! A BAN and a MODERATOR the channel does not hold are reported ABSENT with the
//! `NotFoundException` those reads declare (`GET /channels/{ChannelArn}/bans/{MemberArn}`,
//! `/moderators/{ChannelModeratorArn}`): HTTP 404, `Code` `NotFound`, `x-amzn-errortype`
//! `NotFoundException`, and the fixed sentence this service words for that role, which
//! carries no value from the request. A MEMBERSHIP is not disclosed that way: an app
//! instance user the resolved channel holds no membership for is refused as ACCESS — HTTP
//! 403, `Code` `Forbidden` and this service's one access sentence — the same verdict a
//! `MessageId` the channel holds nothing for earns, so a caller learns nothing about an
//! identity it was not shown. `DescribeChannelMembership` declares both
//! `ForbiddenException` and `NotFoundException`
//! (`smithy_query(query="operation", operation="DescribeChannelMembership,DescribeChannelBan,DescribeChannelModerator")`),
//! so the model bounds neither branch and the recorded answers settle which each read gives.
//!
//! Every case drives real HTTP through the production router — restJson1 both ways — and
//! the table spans what the rule generalises over: the sub-resource the read addresses
//! (membership, ban, moderator), the role the bearer holds on the channel (the
//! creator-moderator, a plain member, an outsider reading a PUBLIC channel), the channel's
//! privacy, and which app instance user the read asks about (an identity in no channel, a
//! bot, a numbered user, and one that IS a member but holds no other role).

use serde_json::json;

// ONE bearer-aware harness and ONE percent-encoder per test binary: this suite drives
// `channel_membership.rs`'s `Emulator` and `channel_messaging.rs`'s `@httpLabel` encoder
// rather than copying either.
use crate::channel_membership::{
    Emulator, APP_INSTANCE, BOT, CREATOR, INSUFFICIENT_ACCESS, MEMBER, OUTSIDER,
};
use crate::channel_messaging::encode;

/// The `Message` a read of a BAN the channel does not hold carries, stated here
/// independently of the service's own constant so a changed sentence cannot pass unnoticed.
const NOT_BANNED: &str = "App instance user is not banned from the specified Channel.";
/// The same sentence for a MODERATOR the channel does not hold.
const NOT_A_MODERATOR: &str = "App instance user is not a moderator of the specified Channel.";

/// One row: who asks, on which channel, for which sub-resource of which identity, and the
/// sentence the absence is reported with.
struct Absent {
    label: &'static str,
    bearer: &'static str,
    /// `memberships`, `bans` or `moderators` — the path segment the read addresses.
    sub_resource: &'static str,
    /// Which seeded channel the read is made on: `true` for the PRIVATE one.
    private_channel: bool,
    target: String,
    message: &'static str,
}

#[tokio::test]
async fn a_sub_resource_a_resolved_channel_does_not_hold_is_reported_absent() {
    let emulator = Emulator::new();
    // A numbered identity the shared harness registers, so a case can name a third
    // existing app instance user that belongs to nothing.
    let numbered = format!("{APP_INSTANCE}/user/member1");

    // A PUBLIC channel an outsider may read, and a PRIVATE one only its members may: both
    // hold the creator (its first member and moderator) and one plain member, so every
    // case below asks about a role the channel genuinely does not hold.
    let public = emulator
        .channel("absent-public", "absent-public-token", "RESTRICTED", "PUBLIC")
        .await;
    let private = emulator
        .channel(
            "absent-private",
            "absent-private-token",
            "UNRESTRICTED",
            "PRIVATE",
        )
        .await;
    for channel in [&public, &private] {
        let added = emulator.add_member(CREATOR, channel, MEMBER, "DEFAULT").await;
        assert_eq!(
            added.status, 201,
            "seeding the member of {channel:?} must answer 201, got {} {:?}",
            added.status, added.body
        );
    }

    let cases = vec![
        Absent {
            label: "moderator of a numbered user, asked by the creator-moderator",
            bearer: CREATOR,
            sub_resource: "moderators",
            private_channel: false,
            target: numbered.clone(),
            message: NOT_A_MODERATOR,
        },
        Absent {
            label: "moderator that is a MEMBER but moderates nothing, asked by that member",
            bearer: MEMBER,
            sub_resource: "moderators",
            private_channel: false,
            target: MEMBER.to_string(),
            message: NOT_A_MODERATOR,
        },
        Absent {
            label: "moderator of an identity in no channel, asked by an outsider",
            bearer: OUTSIDER,
            sub_resource: "moderators",
            private_channel: false,
            target: OUTSIDER.to_string(),
            message: NOT_A_MODERATOR,
        },
        Absent {
            label: "ban of a MEMBER on a PRIVATE channel, asked by the creator-moderator",
            bearer: CREATOR,
            sub_resource: "bans",
            private_channel: true,
            target: MEMBER.to_string(),
            message: NOT_BANNED,
        },
        Absent {
            label: "ban of a BOT, asked by an outsider on a PUBLIC channel",
            bearer: OUTSIDER,
            sub_resource: "bans",
            private_channel: false,
            target: BOT.to_string(),
            message: NOT_BANNED,
        },
    ];

    for case in &cases {
        let channel = if case.private_channel {
            &private
        } else {
            &public
        };
        let reply = emulator
            .call(
                case.bearer,
                "GET",
                &format!(
                    "/channels/{}/{}/{}",
                    encode(channel),
                    case.sub_resource,
                    encode(&case.target)
                ),
                None,
            )
            .await;
        let label = case.label;
        assert_eq!(
            reply.status, 404,
            "case {label:?}: expected status 404, got {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error_type, "NotFoundException",
            "case {label:?}: expected x-amzn-errortype \"NotFoundException\", got {:?}",
            reply.error_type
        );
        assert_eq!(
            reply.body["Code"].as_str(),
            Some("NotFound"),
            "case {label:?}: expected Code \"NotFound\", got {:?}",
            reply.body["Code"]
        );
        assert_eq!(
            reply.body["Message"].as_str(),
            Some(case.message),
            "case {label:?}: expected Message {:?}, got {:?}",
            case.message,
            reply.body["Message"]
        );
    }
}

/// The rule's other side: absence is reported only for a sub-resource the channel does NOT
/// hold, so each of the three reads still serves the one it does — the 404 above is a
/// decision computed from the store, not a blanket answer for the path.
#[tokio::test]
async fn a_sub_resource_the_resolved_channel_holds_is_still_served() {
    let emulator = Emulator::new();
    let channel = emulator
        .channel("held", "held-token", "RESTRICTED", "PUBLIC")
        .await;
    let added = emulator
        .add_member(CREATOR, &channel, MEMBER, "DEFAULT")
        .await;
    assert_eq!(
        added.status, 201,
        "seeding the member must answer 201, got {} {:?}",
        added.status, added.body
    );
    let banned = emulator
        .call(
            CREATOR,
            "POST",
            &format!("/channels/{}/bans", encode(&channel)),
            Some(&json!({ "MemberArn": OUTSIDER })),
        )
        .await;
    assert_eq!(
        banned.status, 201,
        "seeding the ban must answer 201, got {} {:?}",
        banned.status, banned.body
    );

    // Each read, asked for the sub-resource the channel holds, and the output member its
    // answer carries.
    for (label, uri, member) in [
        (
            "DescribeChannelMembership of the seeded member",
            format!(
                "/channels/{}/memberships/{}",
                encode(&channel),
                encode(MEMBER)
            ),
            "ChannelMembership",
        ),
        (
            "DescribeChannelModerator of the creator",
            format!(
                "/channels/{}/moderators/{}",
                encode(&channel),
                encode(CREATOR)
            ),
            "ChannelModerator",
        ),
        (
            "DescribeChannelBan of the banned outsider",
            format!("/channels/{}/bans/{}", encode(&channel), encode(OUTSIDER)),
            "ChannelBan",
        ),
    ] {
        let reply = emulator.call(CREATOR, "GET", &uri, None).await;
        assert_eq!(
            reply.status, 200,
            "case {label:?}: expected status 200, got {} {:?}",
            reply.status, reply.body
        );
        assert!(
            reply.body[member].is_object(),
            "case {label:?}: expected a {member} object, got {:?}",
            reply.body
        );
    }
}

/// The other half of the rule: every operation addressed at a MEMBERSHIP the resolved
/// channel does not hold — the read of the membership itself among them — answers this
/// service's one access refusal: HTTP 403, `Code` `Forbidden`.
#[tokio::test]
async fn a_membership_a_resolved_channel_does_not_hold_is_refused_as_access() {
    let emulator = Emulator::new();
    let channel = emulator
        .channel("bounded", "bounded-token", "RESTRICTED", "PUBLIC")
        .await;
    let private = emulator
        .channel(
            "bounded-private",
            "bounded-private-token",
            "UNRESTRICTED",
            "PRIVATE",
        )
        .await;
    let added = emulator
        .add_member(CREATOR, &private, MEMBER, "DEFAULT")
        .await;
    assert_eq!(
        added.status, 201,
        "seeding the member of the private channel must answer 201, got {} {:?}",
        added.status, added.body
    );
    // A numbered identity the shared harness registers: a third existing app instance user
    // that belongs to nothing.
    let numbered = format!("{APP_INSTANCE}/user/member1");

    // The rows span the identity asked about (an outsider, a bot, a numbered user), the
    // bearer's role (the creator-moderator, a plain member, an outsider reading a PUBLIC
    // channel), the channel's privacy, and then the other operations addressed at the same
    // absent membership.
    let cases = vec![
        (
            "DescribeChannelMembership of an identity in no channel, asked by the creator",
            CREATOR,
            "GET",
            format!(
                "/channels/{}/memberships/{}",
                encode(&channel),
                encode(OUTSIDER)
            ),
        ),
        (
            "DescribeChannelMembership of a BOT, asked by an outsider on a PUBLIC channel",
            OUTSIDER,
            "GET",
            format!("/channels/{}/memberships/{}", encode(&channel), encode(BOT)),
        ),
        (
            "DescribeChannelMembership of a numbered user on a PRIVATE channel, asked by its \
             member",
            MEMBER,
            "GET",
            format!(
                "/channels/{}/memberships/{}",
                encode(&private),
                encode(&numbered)
            ),
        ),
        (
            "DeleteChannelMembership",
            CREATOR,
            "DELETE",
            format!(
                "/channels/{}/memberships/{}",
                encode(&channel),
                encode(OUTSIDER)
            ),
        ),
        (
            "GetChannelMembershipPreferences",
            OUTSIDER,
            "GET",
            format!(
                "/channels/{}/memberships/{}/preferences",
                encode(&channel),
                encode(OUTSIDER)
            ),
        ),
        (
            "DescribeChannelMembershipForAppInstanceUser",
            CREATOR,
            "GET",
            format!(
                "/channels/{}?scope=app-instance-user-membership&app-instance-user-arn={}",
                encode(&channel),
                encode(OUTSIDER)
            ),
        ),
    ];

    for (label, bearer, method, uri) in &cases {
        let reply = emulator.call(bearer, method, uri, None).await;
        assert_eq!(
            reply.status, 403,
            "case {label:?}: expected status 403, got {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error_type, "ForbiddenException",
            "case {label:?}: expected x-amzn-errortype \"ForbiddenException\", got {:?}",
            reply.error_type
        );
        assert_eq!(
            reply.body["Code"].as_str(),
            Some("Forbidden"),
            "case {label:?}: expected Code \"Forbidden\", got {:?}",
            reply.body["Code"]
        );
        assert_eq!(
            reply.body["Message"].as_str(),
            Some(INSUFFICIENT_ACCESS),
            "case {label:?}: expected Message {INSUFFICIENT_ACCESS:?}, got {:?}",
            reply.body["Message"]
        );
    }
}
