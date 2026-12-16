// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `Metadata` a channel message's `Type` admits.
//!
//! Every case drives real HTTP through the production router — restJson1 request on the wire
//! in, restJson1 response out — so nothing here can pass by reading a handler's Rust types
//! directly.
//!
//! RULE under test: a channel message's `Type` decides whether it carries `Metadata` at all
//! — a `STANDARD` message's metadata is arbitrary and bounded only by the modelled
//! `Metadata` length, a `CONTROL` message carries none
//! (`smithy_query(query="doc", shape="SendChannelMessageRequest", member="Type")`) — so a
//! write that would store `Metadata` on a `CONTROL` message is refused with HTTP 400
//! `BadRequestException` and nothing is written, and no reader ever reports a `Metadata`
//! member on a `CONTROL` message.
//!
//! The tables span what the rule generalises over: both `ChannelMessageType` wire values,
//! the member absent, empty, carrying a value and at the modelled `Metadata` maximum, and
//! both write paths that store a message's metadata — the send and the edit.

use serde_json::{json, Value};

// The restJson1 label encoder, the reply type and the one-service router this test binary
// already states: one copy for the whole target, so two suites cannot encode an ARN or read
// a reply differently.
use super::channel_messaging::{encode, Emulator, Reply};

/// The `AppInstanceArn` these cases create their channels under: the app instance of the
/// `x-amz-chime-bearer` identity the harness makes every request as, which is therefore the
/// creator — and so a moderator — of each channel, and may send to it and edit its own
/// messages.
const APP_INSTANCE: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1";

/// The `Message` a `CONTROL` message carrying `Metadata` is refused with.
///
/// Stated here independently of the service's own constant, on purpose: the sentence is what
/// the service owes its callers, so a suite that read it from the implementation could not
/// tell a changed sentence from an unchanged one. `pub(crate)` because the callback path is
/// held to the same rule, and this ONE test binary states a sentence once so two suites
/// cannot expect it differently.
pub(crate) const CONTROL_METADATA_REFUSAL: &str = "Control Messages do not contain metadata.";

/// `Metadata`'s modelled maximum length, so a row can sit exactly at it
/// (`smithy_query(query="shape", shape="Metadata")`: `len 0..1024`).
const MAX_METADATA_LENGTH: usize = 1024;

/// A `CONTROL` body short enough for the control-message content ceiling, so no row of
/// these tables can be refused for its size instead of for its metadata.
const CONTROL_CONTENT: &str = "ping";
/// The `Content` a `STANDARD` row sends.
const STANDARD_CONTENT: &str = "hello";

/// The `Message` a reply carries, under either spelling the error shapes use.
fn message_of(reply: &Reply) -> &str {
    reply
        .body
        .get("Message")
        .or_else(|| reply.body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or("<no Message>")
}

/// The modelled error code, from the restJson1 `__type` discriminator.
fn error_code_of(reply: &Reply) -> &str {
    reply
        .body
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
}

/// One row: a message type, the `Metadata` the request carries and whether the type admits
/// it.
#[derive(Debug)]
struct MetadataCase {
    label: String,
    kind: &'static str,
    /// The `Metadata` member the request carries, or `None` when it carries none.
    metadata: Option<String>,
}

impl MetadataCase {
    /// Whether the message type this row addresses carries `Metadata` at all: only a
    /// `CONTROL` message does not, and only when the request supplies the member.
    fn refused(&self) -> bool {
        self.kind == "CONTROL" && self.metadata.is_some()
    }

    /// The `Content` the row sends, inside its type's content ceiling.
    fn content(&self) -> &'static str {
        match self.kind {
            "CONTROL" => CONTROL_CONTENT,
            _ => STANDARD_CONTENT,
        }
    }
}

/// Every combination of message type and `Metadata` the rule generalises over: the member
/// absent, empty (which `Metadata`'s `len 0..1024` allows), carrying a value, and at the
/// modelled maximum length.
fn cases() -> Vec<MetadataCase> {
    let metadata_values: [(&str, Option<String>); 4] = [
        ("no Metadata member", None),
        ("an empty Metadata", Some(String::new())),
        ("a Metadata value", Some("{\"kind\":\"ping\"}".to_string())),
        (
            "a Metadata at the modelled maximum length",
            Some("m".repeat(MAX_METADATA_LENGTH)),
        ),
    ];
    let mut rows = Vec::new();
    for kind in ["CONTROL", "STANDARD"] {
        for (what, metadata) in &metadata_values {
            rows.push(MetadataCase {
                label: format!("a {kind} message with {what}"),
                kind,
                metadata: metadata.clone(),
            });
        }
    }
    rows
}

/// RULE: `SendChannelMessage` refuses a `CONTROL` message that carries `Metadata` with HTTP
/// 400 `BadRequestException`, storing nothing, and accepts a `STANDARD` message's metadata,
/// which then round-trips through `GetChannelMessage`.
#[tokio::test]
async fn a_control_message_carrying_metadata_is_refused_by_the_send() {
    let emulator = Emulator::new();
    let channel = emulator
        .channel(APP_INSTANCE, "control-metadata-send", "cm-send")
        .await;

    // What the channel must hold afterwards: the accepted rows only, oldest first, each with
    // the `Metadata` it was sent with.
    let mut accepted: Vec<(String, Option<String>)> = Vec::new();
    for (index, case) in cases().iter().enumerate() {
        let mut request = json!({
            "Content": case.content(),
            "Type": case.kind,
            "Persistence": "PERSISTENT",
            "ClientRequestToken": format!("cm-send-{index}"),
        });
        if let Some(metadata) = &case.metadata {
            request["Metadata"] = json!(metadata);
        }
        let reply = emulator.send_message(&channel, &request).await;

        if case.refused() {
            assert_eq!(
                (reply.status, error_code_of(&reply), message_of(&reply)),
                (400, "BadRequestException", CONTROL_METADATA_REFUSAL),
                "case {:?}: expected HTTP 400 BadRequestException {CONTROL_METADATA_REFUSAL:?}, \
                 got {} {:?}",
                case.label,
                reply.status,
                reply.body
            );
            continue;
        }

        assert_eq!(
            (reply.status, error_code_of(&reply)),
            (201, "<no __type>"),
            "case {:?}: expected HTTP 201, got {} {:?}",
            case.label,
            reply.status,
            reply.body
        );
        let message_id = reply.body["MessageId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: no MessageId in {:?}", case.label, reply.body))
            .to_string();
        let read_back = emulator.get_message(&channel, &message_id).await;
        assert_eq!(
            read_back.status, 200,
            "case {:?}: GetChannelMessage must answer 200, got {} {:?}",
            case.label, read_back.status, read_back.body
        );
        let stored = read_back.body["ChannelMessage"]
            .get("Metadata")
            .and_then(Value::as_str)
            .map(str::to_string);
        assert_eq!(
            stored,
            case.metadata.clone(),
            "case {:?}: the stored Metadata must be the one the send carried, got {:?}",
            case.label,
            read_back.body["ChannelMessage"].get("Metadata")
        );
        accepted.push((case.content().to_string(), case.metadata.clone()));
    }

    // Only the accepted rows are in the channel's history, so no refused send left a
    // message behind — and no CONTROL message in it reports a `Metadata` member.
    let listed = emulator
        .call(
            "GET",
            &format!(
                "/channels/{}/messages?sort-order=ASCENDING&max-results=50",
                encode(&channel)
            ),
            None,
        )
        .await;
    assert_eq!(
        listed.status, 200,
        "case \"the channel's history\": ListChannelMessages must answer 200, got {} {:?}",
        listed.status, listed.body
    );
    let summaries = listed.body["ChannelMessages"]
        .as_array()
        .unwrap_or_else(|| panic!("ChannelMessages must be a list, got {:?}", listed.body))
        .clone();
    let history: Vec<(String, Option<String>)> = summaries
        .iter()
        .map(|summary| {
            (
                summary["Content"]
                    .as_str()
                    .unwrap_or("<no Content>")
                    .to_string(),
                summary.get("Metadata").and_then(Value::as_str).map(str::to_string),
            )
        })
        .collect();
    assert_eq!(
        history, accepted,
        "case \"the channel's history\": only the accepted messages may be stored, and each \
         with the Metadata it was sent with"
    );
}

/// RULE: `UpdateChannelMessage` is held to the same rule against the type the message was
/// sent as — an edit that would put `Metadata` on a `CONTROL` message is refused HTTP 400
/// `BadRequestException` with nothing written, an edit that carries no metadata is accepted,
/// and a `STANDARD` message's edited metadata round-trips.
#[tokio::test]
async fn a_control_message_carrying_metadata_is_refused_by_the_edit() {
    let emulator = Emulator::new();
    let channel = emulator
        .channel(APP_INSTANCE, "control-metadata-edit", "cm-edit")
        .await;

    for (index, case) in cases().iter().enumerate() {
        // The message an edit is tried on is sent WITHOUT metadata, so every row starts from
        // a message both types admit.
        let sent = emulator
            .send_message(
                &channel,
                &json!({
                    "Content": case.content(),
                    "Type": case.kind,
                    "Persistence": "PERSISTENT",
                    "ClientRequestToken": format!("cm-edit-{index}"),
                }),
            )
            .await;
        assert_eq!(
            sent.status, 201,
            "case {:?}: the message to edit must be accepted, got {} {:?}",
            case.label, sent.status, sent.body
        );
        let message_id = sent.body["MessageId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: no MessageId in {:?}", case.label, sent.body))
            .to_string();

        let edited_content = format!("edited {index}");
        let mut edit = json!({ "Content": edited_content });
        if let Some(metadata) = &case.metadata {
            edit["Metadata"] = json!(metadata);
        }
        let reply = emulator
            .call(
                "PUT",
                &format!(
                    "/channels/{}/messages/{}",
                    encode(&channel),
                    encode(&message_id)
                ),
                Some(&edit),
            )
            .await;
        let read_back = emulator.get_message(&channel, &message_id).await;
        let stored = &read_back.body["ChannelMessage"];

        if case.refused() {
            assert_eq!(
                (reply.status, error_code_of(&reply), message_of(&reply)),
                (400, "BadRequestException", CONTROL_METADATA_REFUSAL),
                "case {:?}: expected HTTP 400 BadRequestException {CONTROL_METADATA_REFUSAL:?} \
                 for the edit, got {} {:?}",
                case.label,
                reply.status,
                reply.body
            );
            assert_eq!(
                (
                    stored["Content"].as_str(),
                    stored.get("Metadata").and_then(Value::as_str)
                ),
                (Some(case.content()), None),
                "case {:?}: a refused edit must write nothing, got {:?}",
                case.label,
                stored
            );
            continue;
        }

        assert_eq!(
            reply.status, 200,
            "case {:?}: expected HTTP 200 for the edit, got {} {:?}",
            case.label, reply.status, reply.body
        );
        assert_eq!(
            (
                stored["Content"].as_str(),
                stored.get("Metadata").and_then(Value::as_str)
            ),
            (
                Some(edited_content.as_str()),
                case.metadata.as_deref()
            ),
            "case {:?}: the edited Content and Metadata must be readable back, got {:?}",
            case.label,
            stored
        );
    }
}
