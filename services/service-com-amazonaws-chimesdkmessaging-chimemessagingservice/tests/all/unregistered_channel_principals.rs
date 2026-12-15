// SPDX-License-Identifier: CC0-1.0

//! What `CreateChannelBan` persists for a member the family's identity directory resolves, and
//! what it persists for one it does not.
//!
//! The rule under test: a channel's ban set, like its membership and moderator sets, holds only
//! app instance identities this emulator HOLDS — a `MemberArn` inside the app-instance identity
//! grammar that names no `AppInstanceUser` or `AppInstanceBot` is refused with the modelled
//! `ForbiddenException` (HTTP 403, `Code` `Forbidden`, "An invalid app instance user ARN was
//! supplied for the input parameter.") and nothing is recorded, while the same ban of a
//! REGISTERED identity is served and READ BACK: `ListChannelBans` pages it and
//! `DescribeChannelBan` answers 200 with the identity it bans and the moderator that created it.
//!
//! What is pinned HERE is that ROUND TRIP beside the refusal, so a ban reported as created is
//! one the store holds and a ban refused is one no later read reports. The sibling suites own
//! the other halves of the same rule: `unregistered_channel_moderators.rs` reads it over the
//! moderator writers and the ban, and `unregistered_channel_members.rs` over the writers of the
//! membership set.
//!
//! The rule is not about one member or one channel, so the case drives a TABLE spanning what it
//! generalises over: both identity kinds a banned member can be (`/user/<id>` and `/bot/<id>`),
//! an identity that was created and then DELETED, and both `ChannelMode` values.
//!
//! Every row drives real HTTP through the production router and checks each answer against the
//! persisted ban set, so a response that reports a ban the store does not hold cannot pass. The
//! identities that DO exist are registered in the family's shared identity directory the way
//! Chime SDK Identity registers them
//! ([`crate::channel_membership::Emulator::publish_identity`]).

use serde_json::json;

use crate::channel_membership::{Emulator, Reply, APP_INSTANCE, CREATOR};
use crate::channel_messaging::encode;

/// The sentence an ARN that names no app instance identity is refused with. Fixed text: neither
/// the ARN nor the channel nor the member is interpolated into it.
const INVALID_APP_INSTANCE_USER_ARN: &str =
    "An invalid app instance user ARN was supplied for the input parameter.";

/// The ARN of an identity this emulator never created, numbered so a case can name as many
/// distinct ones as its table needs. `kind` is the identity segment an app instance's identities
/// are written under — `user` for an `AppInstanceUser`, `bot` for an `AppInstanceBot`
/// (`smithy_query(query="shape", shape="ChimeArn")` admits both).
fn unregistered(kind: &str, index: usize) -> String {
    format!("{APP_INSTANCE}/{kind}/phantom-{index}")
}

/// The ARN of an identity the case REGISTERS before using it, of either identity kind.
fn registered(emulator: &Emulator, kind: &str, index: usize) -> String {
    let arn = format!("{APP_INSTANCE}/{kind}/present-{index}");
    emulator.publish_identity(&arn);
    arn
}

/// `CreateChannelBan` on `channel` as `bearer`, for `who`. Nothing here registers an identity:
/// whether the banned member exists is what the row decides.
async fn ban(emulator: &Emulator, bearer: &str, channel: &str, who: &str) -> Reply {
    emulator
        .call(
            bearer,
            "POST",
            &format!("/channels/{}/bans", encode(channel)),
            Some(&json!({ "MemberArn": who })),
        )
        .await
}

/// The member ARNs `ListChannelBans` reports for `channel`, sorted so a row compares SETS rather
/// than one listing order.
async fn listed_bans(emulator: &Emulator, channel: &str, case: &str) -> Vec<String> {
    let reply = emulator
        .call(
            CREATOR,
            "GET",
            &format!("/channels/{}/bans", encode(channel)),
            None,
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: ListChannelBans must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    let mut arns: Vec<String> = reply.body["ChannelBans"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: ListChannelBans must carry ChannelBans, got {:?}",
                reply.body
            )
        })
        .iter()
        .map(|row| row["Member"]["Arn"].as_str().unwrap_or_default().to_string())
        .collect();
    arns.sort();
    arns
}

/// `DescribeChannelBan` for `member` on `channel`, read as the channel's creator.
async fn describe_ban(emulator: &Emulator, channel: &str, member: &str) -> Reply {
    emulator
        .call(
            CREATOR,
            "GET",
            &format!("/channels/{}/bans/{}", encode(channel), encode(member)),
            None,
        )
        .await
}

/// RULE: `CreateChannelBan` records a ban only for a member the family's identity directory
/// resolves — an ARN it resolves nothing for is refused with the modelled 403 and the fixed
/// sentence and leaves the ban set untouched, while a registered identity's ban is persisted and
/// read back by both readers of that set.
///
/// The rows span both identity kinds, an identity whose registration was deleted and both
/// `ChannelMode` values, because the verdict depends on whether the banned member exists and on
/// nothing else about the request.
#[tokio::test]
async fn a_ban_is_recorded_and_read_back_only_for_a_registered_identity() {
    let emulator = Emulator::new();
    // An identity that existed and was DELETED, which leaves nothing to resolve it by — the same
    // answer as one that never existed.
    let deleted = registered(&emulator, "user", 90);
    emulator.forget_identity(&deleted);

    // (case, the member, whether the ban is recorded, the channel mode)
    let rows: [(&str, String, bool, &str); 6] = [
        (
            "an AppInstanceUser nothing registered",
            unregistered("user", 1),
            false,
            "RESTRICTED",
        ),
        (
            "an AppInstanceBot nothing registered",
            unregistered("bot", 2),
            false,
            "UNRESTRICTED",
        ),
        (
            "an identity whose registration was deleted",
            deleted.clone(),
            false,
            "RESTRICTED",
        ),
        (
            "a registered AppInstanceUser",
            registered(&emulator, "user", 1),
            true,
            "RESTRICTED",
        ),
        (
            "a registered AppInstanceBot",
            registered(&emulator, "bot", 2),
            true,
            "UNRESTRICTED",
        ),
        (
            "a second registered AppInstanceUser",
            registered(&emulator, "user", 3),
            true,
            "UNRESTRICTED",
        ),
    ];

    for (index, (case, member, recorded, mode)) in rows.iter().enumerate() {
        let channel_arn = emulator
            .channel(
                &format!("ban-{index}"),
                &format!("ban-token-{index}"),
                mode,
                "PRIVATE",
            )
            .await;

        let reply = ban(&emulator, CREATOR, &channel_arn, member).await;
        if *recorded {
            assert_eq!(
                reply.status, 201,
                "case {case:?}: CreateChannelBan must answer 201, got {} {:?}",
                reply.status, reply.body
            );
            let reported = reply.body["Member"]["Arn"].as_str().unwrap_or_default();
            assert_eq!(
                reported,
                member.as_str(),
                "case {case:?}: expected the ban to report the banned identity, got {reported:?} \
                 ({:?})",
                reply.body
            );
        } else {
            let actual = (reply.status, reply.error_code(), reply.error_message());
            let expected = (403, "ForbiddenException", INVALID_APP_INSTANCE_USER_ARN);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected (status, code, message) = {expected:?}, got {actual:?}"
            );
        }

        // The ban set is what `ListChannelBans`, `DescribeChannelBan` and the channel's own read
        // and send gates are computed against: the refused member is absent from it, and the
        // recorded one is in it.
        let bans = listed_bans(&emulator, &channel_arn, case).await;
        let holds = bans.contains(member);
        assert_eq!(
            holds, *recorded,
            "case {case:?}: expected the ban set to hold the member = {recorded}, got {holds} \
             (ban listing {bans:?})"
        );

        // The per-ban read agrees with the listing: the ban that was recorded is read back whole,
        // and the member no ban was recorded for is answered with the service's own "not banned"
        // refusal.
        let described = describe_ban(&emulator, &channel_arn, member).await;
        let expected_status = if *recorded { 200 } else { 404 };
        assert_eq!(
            described.status, expected_status,
            "case {case:?}: expected DescribeChannelBan to answer {expected_status}, got {} {:?}",
            described.status, described.body
        );
        if *recorded {
            let read = (
                described.body["ChannelBan"]["Member"]["Arn"]
                    .as_str()
                    .unwrap_or_default(),
                described.body["ChannelBan"]["CreatedBy"]["Arn"]
                    .as_str()
                    .unwrap_or_default(),
            );
            assert_eq!(
                read,
                (member.as_str(), CREATOR),
                "case {case:?}: expected the ban to be read back for its member and creator, got \
                 {read:?} ({:?})",
                described.body
            );
        }
    }
}
