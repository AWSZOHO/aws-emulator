// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the AUDIENCE of `ChannelSummary.LastMessageTimestamp`.
//!
//! RULE under test: the summary member is "The time at which the last persistent message
//! visible to the caller in a channel was sent"
//! (`smithy_query(query="shape", shape="ChannelSummary")` → `LastMessageTimestamp`), so
//! every operation that projects a `ChannelSummary` reports the instant of the last message
//! of the channel THAT CALLER may see — the same narrowed view the channel's message
//! readers answer from — and reports none at all for a caller the channel holds no visible
//! message for. The member the `Channel` shape carries beside it is worded with no such
//! narrowing ("The time at which a member sent the last message in the channel",
//! `smithy_query(query="shape", shape="Channel")`), so it keeps the channel-wide instant.
//!
//! Every case drives real HTTP through the production router — restJson1 both ways — and
//! the table spans what the rule generalises over: how many messages the channel holds, the
//! order the targeted and untargeted ones were sent in, the kind of identity one `Target`
//! names (an `AppInstanceUser`, an `AppInstanceBot`), both
//! `ChannelMessagePersistenceType` values, and the role the reader holds on the channel (the
//! sender, a target, another member, a moderator, an outsider). Each case is asserted
//! through every operation of this service that projects a `ChannelSummary`, and against
//! what `ListChannelMessages` answers the same caller.

use serde_json::{json, Value};

// ONE bearer-aware harness, ONE percent-encoder and ONE moderator promotion per test
// binary: this suite drives `channel_membership.rs`'s `Emulator`/`Reply`,
// `channel_messaging.rs`'s `@httpLabel` encoder and
// `moderated_channels_for_app_instance_user.rs`'s promotion rather than copying any of them.
use crate::channel_membership::{Emulator, Reply, APP_INSTANCE, BOT, CREATOR, MEMBER, OUTSIDER};
use crate::channel_messaging::encode;
use crate::moderated_channels_for_app_instance_user::promote;

/// A third member of every channel below, so "another member the message was not addressed
/// at" is a reader each case can address; registered by the shared harness among its
/// numbered identities.
fn third_member() -> String {
    format!("{APP_INSTANCE}/user/member1")
}

/// One send a case makes: the identities its `Target` names (none for a message addressed at
/// the whole channel) and the `ChannelMessagePersistenceType` it carries.
struct Send {
    targets: Vec<String>,
    persistence: &'static str,
}

impl Send {
    /// A message addressed at the whole channel.
    fn open() -> Self {
        Self {
            targets: Vec::new(),
            persistence: "PERSISTENT",
        }
    }

    /// A message addressed at the identities `targets` names.
    fn targeted(targets: &[&str]) -> Self {
        Self {
            targets: targets.iter().map(|arn| (*arn).to_string()).collect(),
            persistence: "PERSISTENT",
        }
    }

    /// A message addressed at the whole channel that the channel does NOT keep.
    fn transient() -> Self {
        Self {
            targets: Vec::new(),
            persistence: "NON_PERSISTENT",
        }
    }

    /// Whether `viewer` may see the message this send produced: its sender and the
    /// identities its `Target` names see a targeted message, everyone who may read the
    /// channel sees an untargeted one, and nobody sees a message the channel never kept.
    fn visible_to(&self, sender: &str, viewer: &str) -> bool {
        self.persistence == "PERSISTENT"
            && (self.targets.is_empty()
                || sender == viewer
                || self.targets.iter().any(|target| target == viewer))
    }
}

/// One reader of a channel: the role it holds and what that role lets it ask.
///
/// `pub(crate)` for the reason [`projected_timestamps`] is: the sibling suite that pins what
/// a channel reports once a message LEAVES it reads the same summaries through this one
/// description of a reader rather than copying it.
pub(crate) struct Viewer {
    pub(crate) role: &'static str,
    pub(crate) arn: String,
    /// Whether the channel holds a membership of this identity — the scope
    /// `SearchChannels` and `ListChannelMembershipsForAppInstanceUser` answer within.
    pub(crate) member: bool,
    /// Whether the channel holds a moderator record of this identity — what
    /// `ListChannelsModeratedByAppInstanceUser` reports a channel for.
    pub(crate) moderator: bool,
}

/// `POST /channels/{ChannelArn}/messages` as `sender`, carrying what `send` describes.
async fn post_message(
    emulator: &Emulator,
    sender: &str,
    channel: &str,
    token: &str,
    send: &Send,
) -> Reply {
    let mut request = json!({
        "Content": format!("message {token}"),
        "Type": "STANDARD",
        "Persistence": send.persistence,
        "ClientRequestToken": token,
    });
    if !send.targets.is_empty() {
        let targets: Vec<Value> = send
            .targets
            .iter()
            .map(|member_arn| json!({ "MemberArn": member_arn }))
            .collect();
        request
            .as_object_mut()
            .expect("the request is an object")
            .insert("Target".to_string(), Value::Array(targets));
    }
    emulator
        .call(
            sender,
            "POST",
            &format!("/channels/{}/messages", encode(channel)),
            Some(&request),
        )
        .await
}

/// `GET /channels/{ChannelArn}/messages` as `bearer`, newest first — this operation's own
/// default order.
async fn list_messages(emulator: &Emulator, bearer: &str, channel: &str) -> Reply {
    emulator
        .call(
            bearer,
            "GET",
            &format!("/channels/{}/messages", encode(channel)),
            None,
        )
        .await
}

/// `GET /channels/{ChannelArn}` as `bearer`, the read that answers with the `Channel` shape.
///
/// `pub(crate)` for the reason [`projected_timestamps`] is: the sibling suite that pins what
/// a channel reports once a message leaves it reads the channel-wide member through this one
/// call.
pub(crate) async fn describe_channel(emulator: &Emulator, bearer: &str, channel: &str) -> Reply {
    emulator
        .call(
            bearer,
            "GET",
            &format!("/channels/{}", encode(channel)),
            None,
        )
        .await
}

/// The `CreatedTimestamp` of the message `message_id` names, read as the SENDER — the one
/// identity every message of a channel is visible to.
///
/// `pub(crate)` for the reason [`projected_timestamps`] is: the instant a case compares a
/// reported one against is read back off the message itself, through this one call.
pub(crate) async fn sent_at(
    emulator: &Emulator,
    sender: &str,
    channel: &str,
    message_id: &str,
) -> Value {
    let reply = emulator
        .call(
            sender,
            "GET",
            &format!(
                "/channels/{}/messages/{}",
                encode(channel),
                encode(message_id)
            ),
            None,
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "reading back message {message_id} must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    let timestamp = reply.body["ChannelMessage"]["CreatedTimestamp"].clone();
    assert!(
        timestamp.is_number(),
        "message {message_id} must carry a CreatedTimestamp, got {timestamp:?}"
    );
    timestamp
}

/// The `LastMessageTimestamp` of `channel`'s summary in one reply, or `None` when the reply
/// carries no summary of that channel at all.
///
/// `rows` is the output member the summaries arrive in and `nested` the member each row
/// carries the summary under, for the shapes that wrap it beside a membership or a
/// moderation.
fn summary_timestamp(
    reply: &Reply,
    rows: &str,
    nested: Option<&str>,
    channel: &str,
) -> Option<Value> {
    let rows = reply.body[rows].as_array().cloned().unwrap_or_default();
    rows.iter()
        .map(|row| match nested {
            Some(member) => &row[member],
            None => row,
        })
        .find(|summary| summary["ChannelArn"].as_str() == Some(channel))
        .map(|summary| summary["LastMessageTimestamp"].clone())
}

/// The `LastMessageTimestamp` of `channel`'s summary in a reply that carries exactly one.
fn single_summary_timestamp(reply: &Reply, path: &[&str], channel: &str) -> Option<Value> {
    let mut summary = &reply.body;
    for member in path {
        summary = &summary[*member];
    }
    (summary["ChannelArn"].as_str() == Some(channel))
        .then(|| summary["LastMessageTimestamp"].clone())
}

/// Every `ChannelSummary` of `channel` this service projects for `viewer`, as
/// `(operation, LastMessageTimestamp)` — `Value::Null` for a summary that carries none.
///
/// An operation whose own scope excludes this reader (the search and the membership listing
/// answer within the caller's memberships; the moderated listing reports the channels the
/// caller moderates) is left out of that reader's set rather than asserted on an answer it
/// cannot get.
///
/// ONE projection of the summary member per test binary: `pub(crate)` so the sibling suite
/// that pins what a channel reports once a message leaves it asserts every summary reader
/// through this set rather than listing the operations again.
pub(crate) async fn projected_timestamps(
    emulator: &Emulator,
    viewer: &Viewer,
    channel: &str,
) -> Vec<(&'static str, Value)> {
    let mut projections: Vec<(&'static str, Value)> = Vec::new();

    let listed = emulator
        .call(
            &viewer.arn,
            "GET",
            &format!(
                "/channels?app-instance-arn={}&privacy=PUBLIC&max-results=50",
                encode(APP_INSTANCE)
            ),
            None,
        )
        .await;
    assert_eq!(
        listed.status, 200,
        "reader {:?}: ListChannels must answer 200, got {} {:?}",
        viewer.role, listed.status, listed.body
    );
    projections.push((
        "ListChannels",
        summary_timestamp(&listed, "Channels", None, channel).unwrap_or_else(|| {
            panic!(
                "reader {:?}: ListChannels must report the channel, got {:?}",
                viewer.role, listed.body
            )
        }),
    ));

    if viewer.member {
        let searched = emulator
            .call(
                &viewer.arn,
                "POST",
                "/channels?operation=search",
                Some(&json!({
                    "Fields": [{
                        "Key": "MEMBERS",
                        "Values": [viewer.arn],
                        "Operator": "INCLUDES",
                    }],
                })),
            )
            .await;
        assert_eq!(
            searched.status, 200,
            "reader {:?}: SearchChannels must answer 200, got {} {:?}",
            viewer.role, searched.status, searched.body
        );
        projections.push((
            "SearchChannels",
            summary_timestamp(&searched, "Channels", None, channel).unwrap_or_else(|| {
                panic!(
                    "reader {:?}: SearchChannels must report the channel, got {:?}",
                    viewer.role, searched.body
                )
            }),
        ));

        let memberships = emulator
            .call(
                &viewer.arn,
                "GET",
                "/channels?scope=app-instance-user-memberships",
                None,
            )
            .await;
        assert_eq!(
            memberships.status, 200,
            "reader {:?}: ListChannelMembershipsForAppInstanceUser must answer 200, got {} {:?}",
            viewer.role, memberships.status, memberships.body
        );
        projections.push((
            "ListChannelMembershipsForAppInstanceUser",
            summary_timestamp(
                &memberships,
                "ChannelMemberships",
                Some("ChannelSummary"),
                channel,
            )
            .unwrap_or_else(|| {
                panic!(
                    "reader {:?}: ListChannelMembershipsForAppInstanceUser must report the \
                     channel, got {:?}",
                    viewer.role, memberships.body
                )
            }),
        ));
    }

    if viewer.moderator {
        let moderated = emulator
            .call(
                &viewer.arn,
                "GET",
                "/channels?scope=app-instance-user-moderated-channels",
                None,
            )
            .await;
        assert_eq!(
            moderated.status, 200,
            "reader {:?}: ListChannelsModeratedByAppInstanceUser must answer 200, got {} {:?}",
            viewer.role, moderated.status, moderated.body
        );
        projections.push((
            "ListChannelsModeratedByAppInstanceUser",
            summary_timestamp(&moderated, "Channels", Some("ChannelSummary"), channel)
                .unwrap_or_else(|| {
                    panic!(
                        "reader {:?}: ListChannelsModeratedByAppInstanceUser must report the \
                         channel, got {:?}",
                        viewer.role, moderated.body
                    )
                }),
        ));
    }

    // The two single-channel reads are answered for any caller that may read the channel,
    // and they name ANOTHER identity's moderation and membership: what the summary is
    // narrowed to is the CALLER, never the identity the request names.
    let moderation = emulator
        .call(
            &viewer.arn,
            "GET",
            &format!(
                "/channels/{}?scope=app-instance-user-moderated-channel&app-instance-user-arn={}",
                encode(channel),
                encode(CREATOR)
            ),
            None,
        )
        .await;
    assert_eq!(
        moderation.status, 200,
        "reader {:?}: DescribeChannelModeratedByAppInstanceUser must answer 200, got {} {:?}",
        viewer.role, moderation.status, moderation.body
    );
    projections.push((
        "DescribeChannelModeratedByAppInstanceUser",
        single_summary_timestamp(&moderation, &["Channel", "ChannelSummary"], channel)
            .unwrap_or_else(|| {
                panic!(
                    "reader {:?}: DescribeChannelModeratedByAppInstanceUser must report the \
                     channel, got {:?}",
                    viewer.role, moderation.body
                )
            }),
    ));

    let membership = emulator
        .call(
            &viewer.arn,
            "GET",
            &format!(
                "/channels/{}?scope=app-instance-user-membership&app-instance-user-arn={}",
                encode(channel),
                encode(CREATOR)
            ),
            None,
        )
        .await;
    assert_eq!(
        membership.status, 200,
        "reader {:?}: DescribeChannelMembershipForAppInstanceUser must answer 200, got {} {:?}",
        viewer.role, membership.status, membership.body
    );
    projections.push((
        "DescribeChannelMembershipForAppInstanceUser",
        single_summary_timestamp(&membership, &["ChannelMembership", "ChannelSummary"], channel)
            .unwrap_or_else(|| {
                panic!(
                    "reader {:?}: DescribeChannelMembershipForAppInstanceUser must report the \
                     channel, got {:?}",
                    viewer.role, membership.body
                )
            }),
    ));

    projections
}

/// Seed one PUBLIC channel with the three members and the second moderator every case reads
/// as, and answer its ARN.
async fn seeded_channel(emulator: &Emulator, case: &str, token: &str) -> String {
    let channel = emulator
        .channel(case, token, "UNRESTRICTED", "PUBLIC")
        .await;
    // Everyone a case reads as — bar the outsider — belongs to the channel, because a
    // `Target` "must be a member of the channel".
    for member in [MEMBER.to_string(), BOT.to_string(), third_member()] {
        let added = emulator
            .add_member(CREATOR, &channel, &member, "DEFAULT")
            .await;
        assert_eq!(
            added.status, 201,
            "case {case:?}: seeding member {member} must answer 201, got {} {:?}",
            added.status, added.body
        );
    }
    // A moderator that is NOT the channel's creator, so the moderated listing is read by a
    // reader whose own view of the messages is narrowed.
    promote(emulator, case, &channel, MEMBER).await;
    channel
}

/// The readers every case is asserted for, with what each role may ask of the channel.
fn viewers() -> Vec<Viewer> {
    vec![
        Viewer {
            role: "the sender, the creator-moderator",
            arn: CREATOR.to_string(),
            member: true,
            moderator: true,
        },
        Viewer {
            role: "a member that also moderates",
            arn: MEMBER.to_string(),
            member: true,
            moderator: true,
        },
        Viewer {
            role: "an AppInstanceBot member",
            arn: BOT.to_string(),
            member: true,
            moderator: false,
        },
        Viewer {
            role: "another member",
            arn: third_member(),
            member: true,
            moderator: false,
        },
        Viewer {
            role: "an outsider reading a public channel",
            arn: OUTSIDER.to_string(),
            member: false,
            moderator: false,
        },
    ]
}

/// RULE: every operation that projects a `ChannelSummary` reports, as
/// `LastMessageTimestamp`, the instant the last persistent message of the channel VISIBLE TO
/// THE CALLER was sent — and no instant at all for a caller the channel holds no visible
/// message for — so the summary can never name an instant at which the same caller's
/// `ListChannelMessages` reports no message.
///
/// Every message below is sent by the channel's creator, so each row differs only in what
/// its sends were addressed at and in what the channel kept.
#[tokio::test]
async fn a_channel_summary_reports_the_last_message_instant_the_caller_can_see() {
    struct Case {
        label: &'static str,
        sends: Vec<Send>,
    }

    let cases = vec![
        Case {
            label: "no message at all",
            sends: Vec::new(),
        },
        Case {
            label: "one message addressed at the whole channel",
            sends: vec![Send::open()],
        },
        Case {
            label: "one message targeted at a single member",
            sends: vec![Send::targeted(&[MEMBER])],
        },
        Case {
            label: "one message targeted at an AppInstanceBot",
            sends: vec![Send::targeted(&[BOT])],
        },
        Case {
            label: "one message targeted at a member that moderates nothing",
            sends: vec![Send::targeted(&[&third_member()])],
        },
        Case {
            label: "an open message, then one targeted at a single member",
            sends: vec![Send::open(), Send::targeted(&[MEMBER])],
        },
        Case {
            label: "a targeted message, then one addressed at the whole channel",
            sends: vec![Send::targeted(&[MEMBER]), Send::open()],
        },
        Case {
            label: "messages targeted at two different members in turn",
            sends: vec![Send::targeted(&[MEMBER]), Send::targeted(&[BOT])],
        },
        Case {
            label: "a NON_PERSISTENT message the channel never kept",
            sends: vec![Send::transient()],
        },
        Case {
            label: "a targeted message, then a NON_PERSISTENT one",
            sends: vec![Send::targeted(&[MEMBER]), Send::transient()],
        },
    ];

    let emulator = Emulator::new();
    for (index, case) in cases.iter().enumerate() {
        let channel = seeded_channel(&emulator, case.label, &format!("visible-last-{index}")).await;

        // The instant each send produced, read back as the SENDER, and `Value::Null` for a
        // message the channel did not keep: nothing here reads the host clock, so a case
        // asserts the instants the store itself holds.
        let mut sent_at_instants: Vec<Value> = Vec::new();
        for (step, send) in case.sends.iter().enumerate() {
            let reply = post_message(
                &emulator,
                CREATOR,
                &channel,
                &format!("visible-last-{index}-{step}"),
                send,
            )
            .await;
            assert_eq!(
                reply.status, 201,
                "case {:?}: send {step} must answer 201, got {} {:?}",
                case.label, reply.status, reply.body
            );
            let message_id = reply.body["MessageId"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?}: send {step} must return a MessageId, got {:?}",
                        case.label, reply.body
                    )
                })
                .to_string();
            let instant = if send.persistence == "PERSISTENT" {
                sent_at(&emulator, CREATOR, &channel, &message_id).await
            } else {
                Value::Null
            };
            sent_at_instants.push(instant);
        }

        for viewer in viewers() {
            let label = format!("{} read by {}", case.label, viewer.role);
            // What the rule owes this reader: the instant of the LAST send of the case it
            // may see, and no instant at all when it may see none.
            let expected = case
                .sends
                .iter()
                .enumerate()
                .filter(|(_, send)| send.visible_to(CREATOR, &viewer.arn))
                .map(|(step, _)| sent_at_instants[step].clone())
                .next_back()
                .unwrap_or(Value::Null);

            // The same reader's message listing must agree: the summary's instant is the
            // one its own newest visible message carries.
            let listed = list_messages(&emulator, &viewer.arn, &channel).await;
            assert_eq!(
                listed.status, 200,
                "case {label:?}: ListChannelMessages must answer 200, got {} {:?}",
                listed.status, listed.body
            );
            let newest_visible = listed.body["ChannelMessages"]
                .as_array()
                .and_then(|messages| messages.first())
                .map(|message| message["CreatedTimestamp"].clone())
                .unwrap_or(Value::Null);
            assert_eq!(
                newest_visible, expected,
                "case {label:?}: the reader's newest visible message must be the one the rule \
                 names, got {newest_visible:?}"
            );

            for (operation, reported) in projected_timestamps(&emulator, &viewer, &channel).await {
                assert_eq!(
                    reported, expected,
                    "case {label:?}: {operation} must report LastMessageTimestamp {expected:?}, \
                     got {reported:?}"
                );
            }
        }
    }
}

/// RULE: the narrowing belongs to the SUMMARY member, whose doc states it; the
/// `LastMessageTimestamp` the `Channel` shape carries is worded as the instant a member sent
/// the channel's last message, with no caller in it, so `DescribeChannel` keeps reporting
/// the channel-wide instant to every caller that may read the channel.
#[tokio::test]
async fn describe_channel_keeps_the_channel_wide_last_message_instant() {
    let emulator = Emulator::new();
    let channel = seeded_channel(&emulator, "channel-wide instant", "channel-wide-instant").await;
    let sent = post_message(
        &emulator,
        CREATOR,
        &channel,
        "channel-wide-instant-msg",
        &Send::targeted(&[MEMBER]),
    )
    .await;
    assert_eq!(
        sent.status, 201,
        "the targeted send must answer 201, got {} {:?}",
        sent.status, sent.body
    );
    let message_id = sent.body["MessageId"]
        .as_str()
        .expect("the send returns a MessageId")
        .to_string();
    let instant = sent_at(&emulator, CREATOR, &channel, &message_id).await;

    // A member the message was NOT addressed at: its channel summary carries no instant,
    // while the channel it reads with `DescribeChannel` carries the one the send wrote.
    let reader = third_member();
    let described = describe_channel(&emulator, &reader, &channel).await;
    assert_eq!(
        described.status, 200,
        "DescribeChannel must answer 200, got {} {:?}",
        described.status, described.body
    );
    assert_eq!(
        described.body["Channel"]["LastMessageTimestamp"], instant,
        "case \"a member the message was not addressed at\": DescribeChannel must report the \
         channel-wide instant {instant:?}, got {:?}",
        described.body["Channel"]["LastMessageTimestamp"]
    );

    let summaries = projected_timestamps(
        &emulator,
        &Viewer {
            role: "another member",
            arn: reader,
            member: true,
            moderator: false,
        },
        &channel,
    )
    .await;
    for (operation, reported) in summaries {
        assert_eq!(
            reported,
            Value::Null,
            "case \"a member the message was not addressed at\": {operation} must report no \
             LastMessageTimestamp, got {reported:?}"
        );
    }
}
