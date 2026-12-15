// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the gate EVERY write to a channel's messages passes: whether the
//! caller still belongs to the channel it is writing in.
//!
//! The model states the rule on `CreateChannelMembership`, which lists sending a message
//! and editing one's own among a channel MEMBER's capabilities: an identity BANNED from
//! the channel is out of it altogether — whatever it left behind there — and one that
//! neither belongs to the channel nor moderates it holds no capability on its messages at
//! all. So `SendChannelMessage`, `UpdateChannelMessage` and `RedactChannelMessage` all
//! refuse such a caller with the modelled `ForbiddenException`, the ban named as the ban,
//! before the caller's role on the MESSAGE (sender, moderator) is weighed.
//!
//! Every case drives real HTTP through the production router and reads the verdict back
//! through `GetChannelMessage`, so a refusal that nonetheless wrote is caught.

use crate::channel_membership::{
    Emulator, BANNED, CREATOR, INSUFFICIENT_ACCESS, MEMBER, OUTSIDER,
};

/// How the sender stopped belonging to the channel between sending its message and trying
/// to rewrite it.
#[derive(Clone, Copy, Debug)]
enum Departure {
    /// `CreateChannelBan`, which also drops the membership.
    Banned,
    /// `DeleteChannelMembership`, which leaves no ban behind.
    MembershipRemoved,
    /// Nothing: the sender is still a member.
    StillAMember,
}

/// One row of the table: a channel shape, how its sender left it, and the answer every
/// write by that sender then owes.
#[derive(Clone, Copy, Debug)]
struct Case {
    label: &'static str,
    mode: &'static str,
    privacy: &'static str,
    departure: Departure,
    /// The HTTP status every write by the sender answers with.
    status: u16,
    /// The `Message` a refusal carries, empty when the write is accepted.
    message: &'static str,
}

/// The `Content` an accepted edit stores.
const REWRITTEN: &str = "rewritten after the sender left";

/// RULE: a write to a channel's messages takes an identity that still belongs to the
/// channel — refused with the ban's own sentence when it is banned, and with the service's
/// access refusal when it is neither a member nor a moderator — whatever role it holds on
/// the message itself.
///
/// The rows span both ways a sender stops belonging to the channel (a ban, a deleted
/// membership) against the control that nothing happened to it, each on both
/// `ChannelMode`/`ChannelPrivacy` shapes, since neither decides the gate; and each row
/// drives all three message writes.
#[tokio::test]
async fn a_message_write_takes_a_caller_that_still_belongs_to_the_channel() {
    let cases = [
        Case {
            label: "a banned sender, unrestricted public channel",
            mode: "UNRESTRICTED",
            privacy: "PUBLIC",
            departure: Departure::Banned,
            status: 403,
            message: BANNED,
        },
        Case {
            label: "a banned sender, restricted private channel",
            mode: "RESTRICTED",
            privacy: "PRIVATE",
            departure: Departure::Banned,
            status: 403,
            message: BANNED,
        },
        Case {
            label: "a sender whose membership was deleted, unrestricted public channel",
            mode: "UNRESTRICTED",
            privacy: "PUBLIC",
            departure: Departure::MembershipRemoved,
            status: 403,
            message: INSUFFICIENT_ACCESS,
        },
        Case {
            label: "a sender whose membership was deleted, restricted private channel",
            mode: "RESTRICTED",
            privacy: "PRIVATE",
            departure: Departure::MembershipRemoved,
            status: 403,
            message: INSUFFICIENT_ACCESS,
        },
        Case {
            label: "a sender that is still a member, unrestricted public channel",
            mode: "UNRESTRICTED",
            privacy: "PUBLIC",
            departure: Departure::StillAMember,
            status: 200,
            message: "",
        },
        Case {
            label: "a sender that is still a member, restricted private channel",
            mode: "RESTRICTED",
            privacy: "PRIVATE",
            departure: Departure::StillAMember,
            status: 200,
            message: "",
        },
    ];

    let emulator = Emulator::new();
    for (index, case) in cases.into_iter().enumerate() {
        let channel = emulator
            .channel(
                case.label,
                &format!("write-gate-chan-{index}"),
                case.mode,
                case.privacy,
            )
            .await;
        let seeded = emulator
            .add_member(CREATOR, &channel, MEMBER, "DEFAULT")
            .await;
        assert_eq!(
            seeded.status, 201,
            "case {:?}: seeding the member must answer 201, got {} {:?}",
            case.label, seeded.status, seeded.body
        );
        let sent = emulator
            .send(MEMBER, &channel, "hello", &format!("write-gate-msg-{index}"))
            .await;
        assert_eq!(
            sent.status, 201,
            "case {:?}: the member's own send must answer 201, got {} {:?}",
            case.label, sent.status, sent.body
        );
        let message_id = sent.body["MessageId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the send must return a MessageId, got {:?}",
                    case.label, sent.body
                )
            })
            .to_string();

        match case.departure {
            Departure::Banned => {
                let banned = emulator.ban(CREATOR, &channel, MEMBER).await;
                assert_eq!(
                    banned.status, 201,
                    "case {:?}: CreateChannelBan must answer 201, got {} {:?}",
                    case.label, banned.status, banned.body
                );
            }
            Departure::MembershipRemoved => {
                let removed = emulator.remove_member(CREATOR, &channel, MEMBER).await;
                assert_eq!(
                    removed.status, 204,
                    "case {:?}: DeleteChannelMembership must answer 204, got {} {:?}",
                    case.label, removed.status, removed.body
                );
            }
            Departure::StillAMember => {}
        }

        // The EDIT: accepted only while the sender belongs to the channel, and what every
        // later reader sees follows the verdict.
        let edited = emulator
            .update_message(MEMBER, &channel, &message_id, REWRITTEN)
            .await;
        assert_write(&case, "UpdateChannelMessage", &edited);
        let expected_content = if case.status == 200 { REWRITTEN } else { "hello" };
        let read_back = emulator.get_message(CREATOR, &channel, &message_id).await;
        assert_eq!(
            read_back.body["ChannelMessage"]["Content"].as_str(),
            Some(expected_content),
            "case {:?}: GetChannelMessage must report {expected_content:?} after the edit, got {:?}",
            case.label,
            read_back.body["ChannelMessage"]
        );

        // A fresh SEND is the sibling write the same gate decides.
        let resent = emulator
            .send(
                MEMBER,
                &channel,
                "and again",
                &format!("write-gate-resend-{index}"),
            )
            .await;
        let send_status = if case.status == 200 { 201 } else { case.status };
        assert_eq!(
            resent.status, send_status,
            "case {:?}: SendChannelMessage must answer {send_status}, got {} {:?}",
            case.label, resent.status, resent.body
        );
        if !case.message.is_empty() {
            assert_eq!(
                resent.error_message(),
                case.message,
                "case {:?}: SendChannelMessage must carry {:?}, got {:?}",
                case.label,
                case.message,
                resent.body
            );
        }

        // The REDACTION: the sender destroying its own message's content is a write too.
        let redacted = emulator.redact(MEMBER, &channel, &message_id).await;
        assert_write(&case, "RedactChannelMessage", &redacted);
        let after_redaction = emulator.get_message(CREATOR, &channel, &message_id).await;
        assert_eq!(
            after_redaction.body["ChannelMessage"]["Redacted"].as_bool(),
            Some(case.status == 200),
            "case {:?}: GetChannelMessage must report Redacted={} after the redaction, got {:?}",
            case.label,
            case.status == 200,
            after_redaction.body["ChannelMessage"]
        );
    }
}

/// RULE: the channel-level gate is weighed BEFORE the message the request addresses is
/// looked up, so a caller that may not write the channel's messages at all learns why it
/// was refused rather than anything about the message id it named.
#[tokio::test]
async fn the_channel_gate_is_weighed_before_the_message_is_looked_up() {
    let emulator = Emulator::new();
    let channel = emulator
        .channel("gate order", "write-gate-order", "UNRESTRICTED", "PUBLIC")
        .await;
    let seeded = emulator
        .add_member(CREATOR, &channel, MEMBER, "DEFAULT")
        .await;
    assert_eq!(
        seeded.status, 201,
        "seeding the member must answer 201, got {} {:?}",
        seeded.status, seeded.body
    );
    let banned = emulator.ban(CREATOR, &channel, MEMBER).await;
    assert_eq!(
        banned.status, 201,
        "CreateChannelBan must answer 201, got {} {:?}",
        banned.status, banned.body
    );

    // A message id the channel holds nothing for: the banned caller is still told about
    // the ban, and the outsider gets the service's access refusal.
    for (label, caller, expected) in [
        ("a banned identity", MEMBER, BANNED),
        ("an outsider", OUTSIDER, INSUFFICIENT_ACCESS),
    ] {
        for (what, reply) in [
            (
                "UpdateChannelMessage",
                emulator
                    .update_message(caller, &channel, "no-such-message", REWRITTEN)
                    .await,
            ),
            (
                "RedactChannelMessage",
                emulator.redact(caller, &channel, "no-such-message").await,
            ),
        ] {
            assert_eq!(
                reply.status, 403,
                "case {label:?}: {what} must answer 403, got {} {:?}",
                reply.status, reply.body
            );
            assert_eq!(
                reply.error_message(),
                expected,
                "case {label:?}: {what} must carry {expected:?}, got {:?}",
                reply.body
            );
        }
    }
}

/// RULE: a MODERATOR of the channel writes its messages the way a member does — including
/// redacting a message somebody else sent — so the membership gate does not take that
/// capability away.
#[tokio::test]
async fn a_moderator_still_redacts_a_message_it_did_not_send() {
    let emulator = Emulator::new();
    let channel = emulator
        .channel(
            "moderator redaction",
            "write-gate-moderator",
            "UNRESTRICTED",
            "PUBLIC",
        )
        .await;
    let seeded = emulator
        .add_member(CREATOR, &channel, MEMBER, "DEFAULT")
        .await;
    assert_eq!(
        seeded.status, 201,
        "seeding the member must answer 201, got {} {:?}",
        seeded.status, seeded.body
    );
    let sent = emulator
        .send(MEMBER, &channel, "hello", "write-gate-moderator-msg")
        .await;
    assert_eq!(
        sent.status, 201,
        "the member's send must answer 201, got {} {:?}",
        sent.status, sent.body
    );
    let message_id = sent.body["MessageId"]
        .as_str()
        .expect("the send returns a MessageId")
        .to_string();

    let redacted = emulator.redact(CREATOR, &channel, &message_id).await;
    assert_eq!(
        redacted.status, 200,
        "case \"redacted by a moderator that did not send it\": expected HTTP 200, got {} {:?}",
        redacted.status, redacted.body
    );
    let read_back = emulator.get_message(CREATOR, &channel, &message_id).await;
    assert_eq!(
        read_back.body["ChannelMessage"]["Redacted"].as_bool(),
        Some(true),
        "case \"redacted by a moderator that did not send it\": the message must report \
         Redacted=true, got {:?}",
        read_back.body["ChannelMessage"]
    );
}

/// Assert one write's status and refusal sentence, so every row words its failure the same
/// way.
fn assert_write(case: &Case, what: &str, reply: &crate::channel_membership::Reply) {
    assert_eq!(
        reply.status, case.status,
        "case {:?}: {what} must answer {}, got {} {:?}",
        case.label, case.status, reply.status, reply.body
    );
    if case.message.is_empty() {
        return;
    }
    assert_eq!(
        reply.error_message(),
        case.message,
        "case {:?}: {what} must carry {:?}, got {:?}",
        case.label,
        case.message,
        reply.body
    );
    assert_eq!(
        reply.error_code(),
        "ForbiddenException",
        "case {:?}: {what} must be refused as ForbiddenException, got {:?}",
        case.label,
        reply.body
    );
}
