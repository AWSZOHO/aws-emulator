// SPDX-License-Identifier: CC0-1.0

//! What an Event API's real-time channel does with an operation id past the bound the
//! protocol states for one, and with a client that CLOSES the socket.
//!
//! The rules these cases assert, each one level above the call that showed it:
//!
//! > * An operation id carried on the real-time channel is at most
//! >   [`MAX_OPERATION_ID_CHARACTERS`] characters; a message carrying a longer one addresses
//! >   no operation the channel serves, so the channel refuses the MESSAGE — one `error`
//! >   frame naming `UnsupportedOperation` and stating
//! >   [`OPERATION_NOT_SUPPORTED`], with no `id` of its own — instead of acting on it, and an
//! >   id at the bound is served.
//! > * A client Close frame is answered with the server's own Close frame (RFC 6455 §5.5.1),
//! >   echoing a status the protocol carries on the wire and answering one it keeps off the
//! >   wire with the protocol error (1002) it is — never by dropping the socket, which a
//! >   client cannot tell from a network fault.
//!
//! The rows span what each rule generalises over: the LENGTH of the id (one character, the
//! bound itself, one past it, well past it), WHICH message carries it (`subscribe`,
//! `unsubscribe`, `publish`), and the close status the client states (the normal closure, a
//! status it may state, and one RFC 6455 keeps off the wire).

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::Message;

use crate::event_api_data_plane::{
    connected, create_event_api, create_namespace, emulator, exchange, quiet, ClientSocket,
};

/// The bound the real-time channel states for one operation id; the service's own copy is
/// `service::event_api::realtime::MAX_OPERATION_ID_CHARACTERS`.
const MAX_OPERATION_ID_CHARACTERS: usize = 128;

/// How a message carrying an id past that bound is refused: the class the channel names, and
/// its fixed sentence (`service::event_api::realtime::OPERATION_NOT_SUPPORTED`).
const UNSUPPORTED_OPERATION: &str = "UnsupportedOperation";
const OPERATION_NOT_SUPPORTED: &str = "Operation not supported through the realtime channel";

/// The close statuses RFC 6455 §7.4.1 names: the normal closure, "going away", and the
/// protocol error a status the RFC keeps off the wire is answered with.
const NORMAL_CLOSURE: u16 = 1000;
const GOING_AWAY: u16 = 1001;
const PROTOCOL_ERROR: u16 = 1002;

/// A status RFC 6455 §7.4.1 reserves and "MUST NOT be set as a status code in a Close control
/// frame by an endpoint": "No Status Rcvd".
const NO_STATUS_RECEIVED: u16 = 1005;

/// How a client Close carrying such a status is answered.
const INVALID_CLOSE_CODE: &str = "invalid close code";

/// How long a case waits for one frame: generous for a loaded test machine, and bounded so a
/// case that will never be answered fails instead of hanging.
const FRAME_DEADLINE: std::time::Duration = std::time::Duration::from_secs(10);

/// An id of `characters` characters — the seam every row of the id rule is written around.
fn operation_id(characters: usize) -> String {
    "i".repeat(characters)
}

#[tokio::test]
async fn an_operation_id_past_the_channels_bound_refuses_the_message_it_was_carried_on() {
    let router = emulator();
    let api = create_event_api(&router, "Events").await;
    create_namespace(&router, &api.api_id, "ns", None).await;
    let channel = "/ns/room";

    // The rows span the LENGTH of the id against the bound, and WHICH message carries it: a
    // `subscribe` the channel would serve, an `unsubscribe` it answers from what the
    // connection holds, and a `publish` it would take in.
    let rows: &[(&str, usize, bool)] = &[
        ("one character", 1, true),
        ("the bound itself", MAX_OPERATION_ID_CHARACTERS, true),
        ("one past the bound", MAX_OPERATION_ID_CHARACTERS + 1, false),
        ("well past the bound", MAX_OPERATION_ID_CHARACTERS * 4, false),
    ];
    for (row, characters, served) in rows {
        let id = operation_id(*characters);
        for kind in ["subscribe", "unsubscribe", "publish"] {
            let case = format!("{kind} under an id of {row}");
            let mut socket = connected(&case, &api).await;
            let message = match kind {
                "publish" => json!({
                    "type": kind,
                    "id": id,
                    "channel": channel,
                    "events": [json!({"m": "a"}).to_string()],
                }),
                _ => json!({"type": kind, "id": id, "channel": channel}),
            };
            let frame = exchange(&case, &mut socket, &message)
                .await
                .unwrap_or_else(|| panic!("case {case:?}: the message must be answered"));
            if *served {
                assert_ne!(
                    frame["type"].as_str(),
                    Some("error"),
                    "case {case:?}: an id inside the bound addresses an operation, got {frame}"
                );
                assert_eq!(
                    frame["id"].as_str(),
                    Some(id.as_str()),
                    "case {case:?}: the answer must be made under the id the client chose, got \
                     {frame}"
                );
                continue;
            }
            assert_eq!(
                (
                    frame["type"].as_str(),
                    frame.pointer("/errors/0/errorType").and_then(Value::as_str),
                    frame.pointer("/errors/0/message").and_then(Value::as_str),
                    frame.get("id"),
                ),
                (
                    Some("error"),
                    Some(UNSUPPORTED_OPERATION),
                    Some(OPERATION_NOT_SUPPORTED),
                    None,
                ),
                "case {case:?}: expected the channel's own refusal of the message, got {frame}"
            );
            quiet(&case, "nothing more after the refusal", &mut socket).await;
        }
    }
}

#[tokio::test]
async fn a_subscribe_past_the_bound_records_no_subscription() {
    // The refusal is of the MESSAGE: nothing of it reaches the connection's subscriptions,
    // so an `unsubscribe` under the same id finds nothing to forget — which is what a
    // `subscribe_success` would have left behind.
    let router = emulator();
    let api = create_event_api(&router, "Events").await;
    create_namespace(&router, &api.api_id, "ns", None).await;
    let case = "an oversized subscribe leaves no subscription behind";
    let mut socket = connected(case, &api).await;
    let id = operation_id(MAX_OPERATION_ID_CHARACTERS + 1);
    let refused = exchange(
        case,
        &mut socket,
        &json!({"type": "subscribe", "id": id, "channel": "/ns/room"}),
    )
    .await
    .unwrap_or_else(|| panic!("case {case:?}: the subscribe must be answered"));
    assert_eq!(
        refused["type"].as_str(),
        Some("error"),
        "case {case:?}: expected the refusal of the message, got {refused}"
    );
    let inside = operation_id(MAX_OPERATION_ID_CHARACTERS);
    let unknown = exchange(
        case,
        &mut socket,
        &json!({"type": "unsubscribe", "id": inside}),
    )
    .await
    .unwrap_or_else(|| panic!("case {case:?}: the unsubscribe must be answered"));
    assert_eq!(
        unknown["type"].as_str(),
        Some("unsubscribe_error"),
        "case {case:?}: the connection holds no subscription at all, got {unknown}"
    );
}

#[tokio::test]
async fn a_client_close_is_answered_with_the_servers_own_close() {
    let router = emulator();
    let api = create_event_api(&router, "Events").await;

    // The rows span the status the client states: the normal closure, another status RFC
    // 6455 lets an endpoint state, and one it keeps off the wire — which is answered with
    // the protocol error rather than echoed.
    let rows: &[(&str, u16, &str, u16, &str)] = &[
        (
            "the normal closure",
            NORMAL_CLOSURE,
            "",
            NORMAL_CLOSURE,
            "",
        ),
        ("going away", GOING_AWAY, "", GOING_AWAY, ""),
        (
            "a status the protocol keeps off the wire",
            NO_STATUS_RECEIVED,
            "",
            PROTOCOL_ERROR,
            INVALID_CLOSE_CODE,
        ),
    ];
    for (case, stated, stated_reason, answered, answered_reason) in rows {
        let mut socket = connected(case, &api).await;
        socket
            .send(Message::Close(Some(CloseFrame {
                code: CloseCode::from(*stated),
                reason: (*stated_reason).into(),
            })))
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the close must be sent, got {error}"));
        let (code, reason) = close_answer(case, &mut socket).await;
        assert_eq!(
            (code, reason.as_str()),
            (*answered, *answered_reason),
            "case {case:?}: expected the server's own close, got ({code}, {reason:?})"
        );
    }
}

/// The close the endpoint answered with: its status and its reason phrase.
async fn close_answer(case: &str, socket: &mut ClientSocket) -> (u16, String) {
    match tokio::time::timeout(FRAME_DEADLINE, socket.next()).await {
        Ok(Some(Ok(Message::Close(Some(frame))))) => (
            u16::from(frame.code),
            frame.reason.as_str().to_string(),
        ),
        Ok(other) => panic!("case {case:?}: expected a close frame, got {other:?}"),
        Err(_elapsed) => panic!("case {case:?}: the endpoint must answer the close"),
    }
}
