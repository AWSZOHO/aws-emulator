// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHO every reporting READ of a channel admits.
//!
//! RULE under test: a reporting read of a channel is served to a caller that holds a role
//! carrying it — a PUBLIC channel is read by any identity, a PRIVATE one by its members and
//! its moderators — and also to an identity the family's shared `AppInstanceAdmin` directory
//! records as an administrator of the channel's APP INSTANCE, because a promoted identity
//! holds the `ChannelModerator` actions across every channel of that instance
//! (`smithy_query(query="doc",shape="CreateAppInstanceAdmin",
//! model_path="services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/smithy-model/com-amazonaws-chimesdkidentity-chimeidentityservice.json")`:
//! "The promoted entity can perform the following actions. `ChannelModerator` actions across
//! all channels in the `AppInstance`."). The promotion is held over the app instance rather
//! than written on the channel, so nothing the channel records for the identity — a ban
//! included — withdraws it, and withdrawing the promotion itself takes the read away again.
//!
//! Every case drives real HTTP through the production router — restJson1 both ways — so
//! nothing here can pass by reading a handler's Rust types, and every answer is computed
//! from the persisted channel store plus the shared admin directory. The table spans what
//! the rule generalises over: every reporting read this crate serves over a channel (the
//! channel itself, a membership read two ways, a moderation read two ways, a ban, a message,
//! a message's status, and the four listings), the channel's privacy, the roles a bearer can
//! hold (creator, member, an identity with no role, a banned identity), and whether the
//! directory records a promotion and over WHICH app instance (none, another instance, the
//! channel's own, and one withdrawn again).

use serde_json::Value;
use service_common::chime_app_instance_admins::AppInstanceAdminDirectory;

// ONE bearer-aware harness and ONE percent-encoder per test binary: the suites in this test
// binary share `channel_membership.rs`'s `Emulator`/`Reply` and `channel_messaging.rs`'s
// `@httpLabel` encoder rather than copying either.
use crate::channel_membership::{
    Emulator, Reply, APP_INSTANCE, BANNED, CREATOR, INSUFFICIENT_ACCESS, MEMBER, OUTSIDER,
};
use crate::channel_messaging::encode;

/// An identity of [`APP_INSTANCE`] that holds no role on any channel — the one the cases
/// promote.
const ADMIN: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/grace";
/// An identity of [`APP_INSTANCE`] the channel BANS and the directory promotes, so a row can
/// ask whether a channel's own record withdraws a role held over the app instance.
const BANNED_ADMIN: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/frank";
/// An identity of [`APP_INSTANCE`] the channel BANS and the directory never promotes.
const BANNED_IDENTITY: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/erin";
/// A second app instance, so a row can ask what a promotion over ANOTHER instance reaches.
const OTHER_APP_INSTANCE: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai2";

/// What a row expects of every read in the table.
#[derive(Clone, Copy, Debug)]
enum Expected {
    /// HTTP 200 carrying the member the read reports.
    Served,
    /// The modelled `ForbiddenException` — HTTP 403, `Code` `Forbidden` — carrying this
    /// sentence.
    Refused(&'static str),
}

/// One reporting read of a channel: the request that drives it, and the output member its
/// answer carries.
struct Read {
    label: &'static str,
    uri: String,
    /// The top-level output member the 200 reports, so a served read is asserted on what it
    /// REPORTED rather than on its status alone.
    reports: &'static str,
}

/// Every reporting read this crate serves over a channel, against the seeded channel.
///
/// The URIs are the `@http` bindings the model declares
/// (`smithy_query(query="digest")`), with each ARN percent-encoded into one segment.
fn reads(channel: &str, message_id: &str) -> Vec<Read> {
    let encoded = encode(channel);
    vec![
        Read {
            label: "DescribeChannel",
            uri: format!("/channels/{encoded}"),
            reports: "Channel",
        },
        Read {
            label: "DescribeChannelBan",
            uri: format!("/channels/{encoded}/bans/{}", encode(BANNED_IDENTITY)),
            reports: "ChannelBan",
        },
        Read {
            label: "DescribeChannelMembership",
            uri: format!("/channels/{encoded}/memberships/{}", encode(MEMBER)),
            reports: "ChannelMembership",
        },
        Read {
            label: "DescribeChannelMembershipForAppInstanceUser",
            uri: format!(
                "/channels/{encoded}?scope=app-instance-user-membership&app-instance-user-arn={}",
                encode(MEMBER)
            ),
            reports: "ChannelMembership",
        },
        Read {
            label: "DescribeChannelModeratedByAppInstanceUser",
            uri: format!(
                "/channels/{encoded}?scope=app-instance-user-moderated-channel\
                 &app-instance-user-arn={}",
                encode(CREATOR)
            ),
            reports: "Channel",
        },
        Read {
            label: "DescribeChannelModerator",
            uri: format!("/channels/{encoded}/moderators/{}", encode(CREATOR)),
            reports: "ChannelModerator",
        },
        Read {
            label: "GetChannelMessage",
            uri: format!("/channels/{encoded}/messages/{}", encode(message_id)),
            reports: "ChannelMessage",
        },
        Read {
            label: "GetChannelMessageStatus",
            uri: format!(
                "/channels/{encoded}/messages/{}?scope=message-status",
                encode(message_id)
            ),
            reports: "Status",
        },
        Read {
            label: "ListChannelBans",
            uri: format!("/channels/{encoded}/bans"),
            reports: "ChannelBans",
        },
        Read {
            label: "ListChannelMemberships",
            uri: format!("/channels/{encoded}/memberships"),
            reports: "ChannelMemberships",
        },
        Read {
            label: "ListChannelMessages",
            uri: format!("/channels/{encoded}/messages"),
            reports: "ChannelMessages",
        },
        Read {
            label: "ListChannelModerators",
            uri: format!("/channels/{encoded}/moderators"),
            reports: "ChannelModerators",
        },
    ]
}

/// The channel every case reads, with the sub-resources the reads address.
struct Seeded {
    channel: String,
    message_id: String,
}

/// Create a channel of `privacy` under [`APP_INSTANCE`], add [`MEMBER`] to it, ban
/// [`BANNED_IDENTITY`] and [`BANNED_ADMIN`] from it and send one message — so every read in
/// [`reads`] addresses a sub-resource the channel HOLDS and a refusal can only come from the
/// channel gate.
async fn seeded(emulator: &Emulator, label: &str, privacy: &str) -> Seeded {
    let channel = emulator
        .channel(label, &format!("{label}-token"), "RESTRICTED", privacy)
        .await;
    let added = emulator.add_member(CREATOR, &channel, MEMBER, "DEFAULT").await;
    assert_eq!(
        added.status, 201,
        "seeding {label:?}: CreateChannelMembership must answer 201, got {} {:?}",
        added.status, added.body
    );
    for banned in [BANNED_IDENTITY, BANNED_ADMIN] {
        let ban = emulator.ban(CREATOR, &channel, banned).await;
        assert_eq!(
            ban.status, 201,
            "seeding {label:?}: CreateChannelBan on {banned} must answer 201, got {} {:?}",
            ban.status, ban.body
        );
    }
    let sent = emulator
        .send(CREATOR, &channel, "a message to read", &format!("{label}-message"))
        .await;
    assert_eq!(
        sent.status, 201,
        "seeding {label:?}: SendChannelMessage must answer 201, got {} {:?}",
        sent.status, sent.body
    );
    let message_id = sent.body["MessageId"]
        .as_str()
        .unwrap_or_else(|| panic!("seeding {label:?}: expected a MessageId, got {:?}", sent.body))
        .to_string();
    Seeded {
        channel,
        message_id,
    }
}

/// Register the identities this suite names, beyond the ones the shared harness publishes,
/// and the second app instance a promotion can be scoped to.
fn emulator() -> Emulator {
    let emulator = Emulator::new();
    for identity in [ADMIN, BANNED_ADMIN, BANNED_IDENTITY] {
        emulator.publish_identity(identity);
    }
    emulator.publish_app_instance(OTHER_APP_INSTANCE);
    emulator
}

/// Withdraw `identity`'s promotion over `app_instance` — what Chime SDK Identity writes on
/// `DeleteAppInstanceAdmin`, the other half of the hand-off this crate's suites reach
/// through the shared directory.
fn withdraw_administrator(emulator: &Emulator, app_instance: &str, identity: &str) {
    let withdrawn = emulator
        .engine()
        .state::<AppInstanceAdminDirectory>()
        .lock()
        .demote(app_instance, identity);
    assert!(
        withdrawn,
        "seeding the withdrawal: {identity} must have administered {app_instance}"
    );
}

/// Assert one read's answer against `expected`.
fn assert_read(case: &str, read: &Read, reply: &Reply, expected: Expected) {
    let label = read.label;
    match expected {
        Expected::Served => {
            assert_eq!(
                reply.status, 200,
                "case {case:?}, {label}: expected status 200, got {} {:?}",
                reply.status, reply.body
            );
            assert!(
                reply.body.get(read.reports).is_some_and(|member| !member.is_null()),
                "case {case:?}, {label}: expected the answer to report {:?}, got {:?}",
                read.reports,
                reply.body
            );
        }
        Expected::Refused(message) => {
            assert_eq!(
                reply.status, 403,
                "case {case:?}, {label}: expected status 403, got {} {:?}",
                reply.status, reply.body
            );
            assert_eq!(
                reply.error_type, "ForbiddenException",
                "case {case:?}, {label}: expected x-amzn-errortype \"ForbiddenException\", got {:?}",
                reply.error_type
            );
            assert_eq!(
                reply.body["Code"].as_str(),
                Some("Forbidden"),
                "case {case:?}, {label}: expected Code \"Forbidden\", got {:?}",
                reply.body["Code"]
            );
            assert_eq!(
                reply.body["Message"].as_str(),
                Some(message),
                "case {case:?}, {label}: expected Message {message:?}, got {:?}",
                reply.body["Message"]
            );
        }
    }
}

/// Drive every read in the table as `bearer` and assert each answer against `expected`.
async fn expect_reads(
    emulator: &Emulator,
    case: &str,
    bearer: &str,
    seeded: &Seeded,
    expected: Expected,
) {
    for read in reads(&seeded.channel, &seeded.message_id) {
        // `GetChannelMessageStatus` carries a rule of its own on top of the channel gate —
        // "Only the message sender can invoke this API"
        // (`smithy_query(query="doc",shape="GetChannelMessageStatus")`) — weighed AFTER it,
        // so a caller the gate admits that did not send the message is still refused the
        // service's one access sentence, while a caller the gate refuses never reaches it.
        let expected = match (expected, read.label) {
            (Expected::Served, "GetChannelMessageStatus") if bearer != CREATOR => {
                Expected::Refused(INSUFFICIENT_ACCESS)
            }
            (expected, _) => expected,
        };
        let reply = emulator.call(bearer, "GET", &read.uri, None).await;
        assert_read(case, &read, &reply, expected);
    }
}

/// An administrator of the channel's app instance reads a PRIVATE channel through every
/// reporting read, holding no membership and no moderation of it; an identity the directory
/// holds no promotion for, and one promoted over ANOTHER app instance, are refused.
#[tokio::test]
async fn an_administrator_of_the_app_instance_reads_every_private_channel_of_it() {
    let emulator = emulator();
    let seeded = seeded(&emulator, "admin-read-private", "PRIVATE").await;

    // Before any promotion the identity holds no role at all: the PRIVATE channel is
    // unreadable to it, which is what the gate answered for every caller before the
    // administrator was weighed.
    expect_reads(
        &emulator,
        "an identity with no role and no promotion",
        ADMIN,
        &seeded,
        Expected::Refused(INSUFFICIENT_ACCESS),
    )
    .await;

    // A promotion over ANOTHER app instance reaches that instance's channels only.
    emulator.record_administrator(OTHER_APP_INSTANCE, ADMIN);
    expect_reads(
        &emulator,
        "promoted over another app instance",
        ADMIN,
        &seeded,
        Expected::Refused(INSUFFICIENT_ACCESS),
    )
    .await;

    // Promoted over the channel's OWN app instance, every read is served.
    emulator.record_administrator(APP_INSTANCE, ADMIN);
    expect_reads(
        &emulator,
        "an administrator of the channel's app instance",
        ADMIN,
        &seeded,
        Expected::Served,
    )
    .await;

    // The roles the CHANNEL confers are unchanged by anyone's promotion, and so is the
    // refusal an identity with neither role earns.
    for (case, bearer, expected) in [
        (
            "the creator, a member and the first moderator",
            CREATOR,
            Expected::Served,
        ),
        ("an added member", MEMBER, Expected::Served),
        (
            "an identity with no role while another one administers the instance",
            OUTSIDER,
            Expected::Refused(INSUFFICIENT_ACCESS),
        ),
    ] {
        expect_reads(&emulator, case, bearer, &seeded, expected).await;
    }

    // The read follows the DIRECTORY: withdrawing the promotion leaves the identity with the
    // roles the channel holds for it, which are none.
    withdraw_administrator(&emulator, APP_INSTANCE, ADMIN);
    expect_reads(
        &emulator,
        "the withdrawn administrator",
        ADMIN,
        &seeded,
        Expected::Refused(INSUFFICIENT_ACCESS),
    )
    .await;
}

/// A PUBLIC channel is read by any identity of the app instance, promotion or no promotion —
/// the privacy leg of the same gate, unchanged.
#[tokio::test]
async fn a_public_channel_is_read_without_a_role_and_by_its_administrator_alike() {
    let emulator = emulator();
    let seeded = seeded(&emulator, "admin-read-public", "PUBLIC").await;

    for (case, bearer) in [
        ("an identity with no role on a PUBLIC channel", OUTSIDER),
        ("an unpromoted identity on a PUBLIC channel", ADMIN),
    ] {
        expect_reads(&emulator, case, bearer, &seeded, Expected::Served).await;
    }

    emulator.record_administrator(APP_INSTANCE, ADMIN);
    expect_reads(
        &emulator,
        "an administrator on a PUBLIC channel",
        ADMIN,
        &seeded,
        Expected::Served,
    )
    .await;
}

/// A BAN is a record of the CHANNEL, so it keeps the banned identity out of every read of
/// it — unless that identity administers the app instance, a role the channel holds no
/// record of and cannot withdraw, exactly as `DeleteChannel` weighs the two.
#[tokio::test]
async fn a_ban_keeps_an_identity_out_of_every_read_unless_it_administers_the_app_instance() {
    let emulator = emulator();
    let seeded = seeded(&emulator, "admin-read-banned", "PUBLIC").await;

    // Banned and unpromoted: out of the channel altogether, whatever its privacy.
    expect_reads(
        &emulator,
        "a banned identity with no promotion",
        BANNED_IDENTITY,
        &seeded,
        Expected::Refused(BANNED),
    )
    .await;
    expect_reads(
        &emulator,
        "a banned identity before its promotion",
        BANNED_ADMIN,
        &seeded,
        Expected::Refused(BANNED),
    )
    .await;

    // Promoted over the channel's app instance, the same banned identity reads it.
    emulator.record_administrator(APP_INSTANCE, BANNED_ADMIN);
    expect_reads(
        &emulator,
        "a banned identity that administers the app instance",
        BANNED_ADMIN,
        &seeded,
        Expected::Served,
    )
    .await;

    // The ban still stands: the channel reports it, and the other banned identity is still
    // out of the channel.
    let ban = emulator
        .call(
            BANNED_ADMIN,
            "GET",
            &format!(
                "/channels/{}/bans/{}",
                encode(&seeded.channel),
                encode(BANNED_ADMIN)
            ),
            None,
        )
        .await;
    assert_eq!(
        ban.status, 200,
        "case {:?}: the ban on the administrator must still be reported, got {} {:?}",
        "a banned identity that administers the app instance", ban.status, ban.body
    );
    assert_eq!(
        ban.body["ChannelBan"]["Member"]["Arn"].as_str(),
        Some(BANNED_ADMIN),
        "case {:?}: expected the ban to name {BANNED_ADMIN}, got {:?}",
        "a banned identity that administers the app instance",
        ban.body["ChannelBan"]
    );
    expect_reads(
        &emulator,
        "a banned identity with no promotion, while another banned one administers",
        BANNED_IDENTITY,
        &seeded,
        Expected::Refused(BANNED),
    )
    .await;
}

/// The membership a read reports is the stored one, whoever reads it: the administrator and
/// the member see the same `ChannelMembership` for the same channel.
#[tokio::test]
async fn an_administrator_and_a_member_read_the_same_stored_membership() {
    let emulator = emulator();
    let seeded = seeded(&emulator, "admin-read-roundtrip", "PRIVATE").await;
    emulator.record_administrator(APP_INSTANCE, ADMIN);

    let as_member = emulator.describe_membership(MEMBER, &seeded.channel, MEMBER).await;
    let as_admin = emulator.describe_membership(ADMIN, &seeded.channel, MEMBER).await;
    for (case, reply) in [("the member itself", &as_member), ("the administrator", &as_admin)] {
        assert_eq!(
            reply.status, 200,
            "case {case:?}: DescribeChannelMembership must answer 200, got {} {:?}",
            reply.status, reply.body
        );
    }
    let membership_of = |reply: &Reply| -> Value { reply.body["ChannelMembership"].clone() };
    assert_eq!(
        membership_of(&as_admin),
        membership_of(&as_member),
        "case {:?}: expected the administrator to read the stored membership the member \
         reads, got {:?} against {:?}",
        "the same membership read by two callers",
        membership_of(&as_admin),
        membership_of(&as_member)
    );
}
