// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the last-message instant a channel reports once a message LEAVES it.
//!
//! RULE under test: a channel's last-message instant is the `CreatedTimestamp` of the newest
//! persistent message the channel still HOLDS, and no instant at all while it holds none, so
//! every way a message leaves a channel moves the instant back to the newest message that
//! remains. The `Channel` shape words the member as "The time at which a member sent the last
//! message in the channel" (`smithy_query(query="shape", shape="Channel")`) and the
//! `ChannelSummary` as "The time at which the last persistent message visible to the caller
//! in a channel was sent" (`smithy_query(query="shape", shape="ChannelSummary")`) — neither
//! is an instant of a message the channel no longer has, so a channel left holding none
//! reports the same nothing a channel that never held one reports.
//!
//! Every case drives real HTTP through the production router — restJson1 both ways — and the
//! table spans what the rule generalises over: how many persistent messages the channel held
//! (one, two, three), WHICH of them left (the only one, the newest, the oldest, the middle,
//! several, all of them, none at all) and HOW it left — an `AppInstanceAdmin`'s
//! `DeleteChannelMessage`, which makes a message "inaccessible immediately", and a channel
//! flow's denial through `ChannelFlowCallback` with `DeleteResource`, after which "we don't
//! store them once the processor denies them"
//! (`smithy_query(query="doc", shape="GetChannelMessageStatus")`). Each row is asserted
//! against what the channel's own message readers answer the same caller, through
//! `DescribeChannel` and through every operation of this service that projects a
//! `ChannelSummary`.

use serde_json::{json, Value};

// ONE bearer-aware harness, ONE percent-encoder and ONE set of summary projections per test
// binary: this suite drives `channel_membership.rs`'s `Emulator`/`Reply`,
// `channel_messaging.rs`'s `@httpLabel` encoder and
// `channel_summary_visible_last_message.rs`'s readers of the member rather than copying any
// of them.
use crate::channel_membership::{Emulator, APP_INSTANCE, CREATOR};
use crate::channel_messaging::encode;
use crate::channel_summary_visible_last_message::{
    describe_channel, projected_timestamps, sent_at, Viewer,
};

/// An identity of [`APP_INSTANCE`] the cases record as an ADMINISTRATOR of it: the model
/// reserves `DeleteChannelMessage` to that role, so it is the only bearer that can take a
/// message out of a channel.
const ADMIN: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/olga";

/// A processor Lambda ARN inside the modelled `LambdaFunctionArn` pattern.
const PROCESSOR_LAMBDA: &str = "arn:aws:lambda:us-east-1:111122223333:function:redact-profanity";

/// How a message leaves the channel in a row of the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Removal {
    /// `DeleteChannelMessage`, made by an administrator of the channel's app instance.
    AdminDelete,
    /// `ChannelFlowCallback` with `DeleteResource` true: the processor DENIED the message.
    FlowDenial,
}

/// One row: the messages the channel is sent, which of them leave it and how.
#[derive(Debug)]
struct Case {
    label: &'static str,
    /// How many PERSISTENT messages the channel is sent, oldest first.
    sends: usize,
    /// The indices of the sends whose messages leave the channel, in the order they go.
    removed: &'static [usize],
    removal: Removal,
}

/// Create a channel flow whose single processor declares `CONTINUE` — so a message no
/// processor answers for is delivered rather than stopped — and associate it with `channel`,
/// which is what puts the channel's messages through the flow.
async fn associate_flow(emulator: &Emulator, case: &str, channel: &str, token: &str) {
    let created = emulator
        .call(
            CREATOR,
            "POST",
            "/channel-flows",
            Some(&json!({
                "AppInstanceArn": APP_INSTANCE,
                "Name": format!("flow-{token}"),
                "ClientRequestToken": format!("flow-{token}"),
                "Processors": [{
                    "Name": "processor-1",
                    "ExecutionOrder": 1,
                    "FallbackAction": "CONTINUE",
                    "Configuration": {
                        "Lambda": { "ResourceArn": PROCESSOR_LAMBDA, "InvocationType": "ASYNC" }
                    },
                }],
            })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: CreateChannelFlow must answer 201, got {} {:?}",
        created.status, created.body
    );
    let flow = created.body["ChannelFlowArn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: CreateChannelFlow must return a ChannelFlowArn, got {:?}", created.body)
        })
        .to_string();
    let associated = emulator
        .call(
            CREATOR,
            "PUT",
            &format!("/channels/{}/channel-flow", encode(channel)),
            Some(&json!({ "ChannelFlowArn": flow })),
        )
        .await;
    assert_eq!(
        associated.status, 200,
        "case {case:?}: AssociateChannelFlow must answer 200, got {} {:?}",
        associated.status, associated.body
    );
}

/// Take the message `message_id` names out of `channel` the way `removal` names, and assert
/// the service accepted it.
async fn remove(
    emulator: &Emulator,
    case: &str,
    removal: Removal,
    channel: &str,
    message_id: &str,
    token: &str,
) {
    match removal {
        Removal::AdminDelete => {
            let deleted = emulator
                .call(
                    ADMIN,
                    "DELETE",
                    &format!(
                        "/channels/{}/messages/{}",
                        encode(channel),
                        encode(message_id)
                    ),
                    None,
                )
                .await;
            assert_eq!(
                deleted.status, 204,
                "case {case:?}: DeleteChannelMessage must answer 204, got {} {:?}",
                deleted.status, deleted.body
            );
        }
        Removal::FlowDenial => {
            // A `CallbackId` of the modelled length (`CallbackIdType`, `len 32..64`), padded
            // out from this row's own token so each answer carries its own.
            let mut callback_id = format!("callback-{token}");
            while callback_id.len() < 32 {
                callback_id.push('0');
            }
            let denied = emulator
                .call(
                    CREATOR,
                    "POST",
                    &format!(
                        "/channels/{}?operation=channel-flow-callback",
                        encode(channel)
                    ),
                    Some(&json!({
                        "CallbackId": callback_id,
                        "DeleteResource": true,
                        "ChannelMessage": { "MessageId": message_id },
                    })),
                )
                .await;
            assert_eq!(
                denied.status, 200,
                "case {case:?}: the denying ChannelFlowCallback must answer 200, got {} {:?}",
                denied.status, denied.body
            );
        }
    }
}

/// The `MessageId`s `ListChannelMessages` reports for `channel`, newest first — this
/// operation's own default order.
async fn listed(emulator: &Emulator, case: &str, channel: &str) -> Vec<String> {
    let reply = emulator
        .call(
            CREATOR,
            "GET",
            &format!("/channels/{}/messages", encode(channel)),
            None,
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: ListChannelMessages must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply.body["ChannelMessages"]
        .as_array()
        .map(|messages| {
            messages
                .iter()
                .filter_map(|message| message["MessageId"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: the last-message instant a channel reports is the one its newest SURVIVING
/// persistent message was sent at — and none at all once the channel holds no message —
/// whichever message left, however many left and whichever of the two ways took it out.
#[tokio::test]
async fn a_channel_reports_the_instant_of_the_newest_message_it_still_holds() {
    let cases = [
        Case {
            label: "nothing removed at all: three messages still held",
            sends: 3,
            removed: &[],
            removal: Removal::AdminDelete,
        },
        Case {
            label: "the channel's only message, deleted by an administrator",
            sends: 1,
            removed: &[0],
            removal: Removal::AdminDelete,
        },
        Case {
            label: "the newest of two messages, deleted by an administrator",
            sends: 2,
            removed: &[1],
            removal: Removal::AdminDelete,
        },
        Case {
            label: "the oldest of two messages, deleted by an administrator",
            sends: 2,
            removed: &[0],
            removal: Removal::AdminDelete,
        },
        Case {
            label: "the middle of three messages, deleted by an administrator",
            sends: 3,
            removed: &[1],
            removal: Removal::AdminDelete,
        },
        Case {
            label: "the two newest of three messages, deleted by an administrator",
            sends: 3,
            removed: &[2, 1],
            removal: Removal::AdminDelete,
        },
        Case {
            label: "every message of the channel, deleted by an administrator",
            sends: 2,
            removed: &[0, 1],
            removal: Removal::AdminDelete,
        },
        Case {
            label: "the channel's only message, denied by a channel flow",
            sends: 1,
            removed: &[0],
            removal: Removal::FlowDenial,
        },
        Case {
            label: "the newest of two messages, denied by a channel flow",
            sends: 2,
            removed: &[1],
            removal: Removal::FlowDenial,
        },
        Case {
            label: "every message of the channel, denied by a channel flow",
            sends: 2,
            removed: &[0, 1],
            removal: Removal::FlowDenial,
        },
    ];

    let emulator = Emulator::new();
    emulator.publish_identity(ADMIN);
    emulator.record_administrator(APP_INSTANCE, ADMIN);

    for (index, case) in cases.iter().enumerate() {
        let token = format!("last-message-{index}");
        // PUBLIC, because the summary readers below are asserted for a caller reading the
        // channel listing of the whole app instance.
        let channel = emulator
            .channel(case.label, &token, "UNRESTRICTED", "PUBLIC")
            .await;
        if case.removal == Removal::FlowDenial {
            associate_flow(&emulator, case.label, &channel, &token).await;
        }

        let mut message_ids: Vec<String> = Vec::new();
        for step in 0..case.sends {
            let sent = emulator
                .send(
                    CREATOR,
                    &channel,
                    &format!("message {step}"),
                    &format!("{token}-{step}"),
                )
                .await;
            assert_eq!(
                sent.status, 201,
                "case {:?}: send {step} must answer 201, got {} {:?}",
                case.label, sent.status, sent.body
            );
            message_ids.push(
                sent.body["MessageId"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!(
                            "case {:?}: send {step} must return a MessageId, got {:?}",
                            case.label, sent.body
                        )
                    })
                    .to_string(),
            );
        }

        // The removals come straight after the sends, because a channel flow answers a
        // message only while the flow is still processing it.
        for step in case.removed {
            remove(
                &emulator,
                case.label,
                case.removal,
                &channel,
                &message_ids[*step],
                &format!("{token}-{step}"),
            )
            .await;
        }

        // What the rule owes this channel: the instant of the newest send whose message the
        // channel still holds, read back off that message itself, and no instant at all when
        // every message has left.
        let surviving: Vec<(usize, String)> = message_ids
            .iter()
            .enumerate()
            .filter(|(step, _)| !case.removed.contains(step))
            .map(|(step, id)| (step, id.clone()))
            .collect();
        let expected = match surviving.last() {
            Some((_, newest)) => sent_at(&emulator, CREATOR, &channel, newest).await,
            None => Value::Null,
        };

        // The channel's own message reader must agree: the instant reported is the one the
        // newest message a caller can still read carries.
        let listed_ids = listed(&emulator, case.label, &channel).await;
        let mut expected_ids: Vec<String> = surviving.iter().map(|(_, id)| id.clone()).collect();
        expected_ids.reverse();
        assert_eq!(
            listed_ids, expected_ids,
            "case {:?}: ListChannelMessages must report exactly the surviving messages, \
             newest first, got {listed_ids:?}",
            case.label
        );

        let described = describe_channel(&emulator, CREATOR, &channel).await;
        assert_eq!(
            described.status, 200,
            "case {:?}: DescribeChannel must answer 200, got {} {:?}",
            case.label, described.status, described.body
        );
        assert_eq!(
            described.body["Channel"]["LastMessageTimestamp"], expected,
            "case {:?}: DescribeChannel must report LastMessageTimestamp {expected:?}, got {:?}",
            case.label, described.body["Channel"]["LastMessageTimestamp"]
        );

        // And every operation that projects a `ChannelSummary` reports the same instant for
        // the channel's creator, who may see every message of it.
        let viewer = Viewer {
            role: "the sender, the creator-moderator",
            arn: CREATOR.to_string(),
            member: true,
            moderator: true,
        };
        for (operation, reported) in projected_timestamps(&emulator, &viewer, &channel).await {
            assert_eq!(
                reported, expected,
                "case {:?}: {operation} must report LastMessageTimestamp {expected:?}, got \
                 {reported:?}",
                case.label
            );
        }
    }
}
