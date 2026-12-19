// SPDX-License-Identifier: CC0-1.0

//! The REAL-TIME MESSAGE STREAMING of an Amazon Connect chat, across the services that own its
//! halves: Amazon Connect arms the contact with a streaming endpoint, the Connect Participant
//! Service appends the chat's items, Amazon SNS fans the published item out, and Amazon SQS
//! holds what arrived.
//!
//! RULE: **a chat contact armed with `StartContactStreaming` has every item appended to that
//! chat published to each Amazon SNS topic it is armed with, carrying the item as the chat
//! reports it — its `Type`, `Content`, `ContentType`, `ParticipantRole`, `ContactId` and its own
//! `Id` — so a queue subscribed to the topic receives one message per appended item; a
//! `StopContactStreaming` of one endpoint stops publishing to THAT topic and leaves the
//! contact's other endpoints delivering.**
//!
//! Four services have to agree for that to hold, and the publish Amazon Connect's participant
//! plane makes is an in-process call addressed the way a client's own `sns`-scoped call is
//! addressed, so WHICH mounted model claims it is only decidable with every service mounted:
//! this suite therefore drives the WHOLE assembled emulator and reads nothing of any emulator
//! internal — the topics are created and subscribed as a client does it, and what arrived is
//! read back through `ReceiveMessage`.
//!
//! What a start RECORDS and which requests it refuses is pinned over tables in the owning
//! crate's own suite
//! (`services/service-com-amazonaws-connect-amazonconnectservice/tests/all/contact_streaming.rs`);
//! what only this suite can reach is the delivery itself.

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudformation_apigatewayv2_resources::REGION;
use crate::cloudwatch_alarm_action_reaches_its_subscribed_queue::{
    drain_until, given_topic_with_subscriber, router as emulator, Grant,
};
use crate::connect_chat_message_processing::{connect, instance_with_a_flow, send_message, start_chat, Answered};

/// `StartContactStreaming` on one contact, arming it with `endpoint_arn`.
async fn start_streaming(
    router: &MultiServiceRouter,
    instance_id: &str,
    contact_id: &str,
    endpoint_arn: &str,
    client_token: &str,
) -> Answered {
    connect(
        router,
        "POST",
        "/contact/start-streaming",
        Some(serde_json::json!({
            "InstanceId": instance_id,
            "ContactId": contact_id,
            "ChatStreamingConfiguration": { "StreamingEndpointArn": endpoint_arn },
            "ClientToken": client_token,
        })),
    )
    .await
}

/// `StopContactStreaming` of one stream of one contact.
async fn stop_streaming(
    router: &MultiServiceRouter,
    instance_id: &str,
    contact_id: &str,
    streaming_id: &str,
) -> Answered {
    connect(
        router,
        "POST",
        "/contact/stop-streaming",
        Some(serde_json::json!({
            "InstanceId": instance_id,
            "ContactId": contact_id,
            "StreamingId": streaming_id,
        })),
    )
    .await
}

/// The `StreamingId` a served start answered.
fn streaming_id_of(case: &str, answered: &Answered) -> String {
    assert_eq!(
        answered.status, 200,
        "case {case:?}: StartContactStreaming got {} {}",
        answered.status, answered.body
    );
    answered.body["StreamingId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: StartContactStreaming answers a StreamingId, got {}",
                answered.body
            )
        })
        .to_string()
}

/// RULE: every item of an armed chat reaches each topic the contact is armed with, and a stop of
/// one endpoint leaves the other delivering.
#[tokio::test]
async fn a_chats_items_reach_every_streaming_endpoint_its_contact_is_armed_with() {
    let case = "two streaming endpoints on one chat";
    let router = emulator();
    // Two topics, each with its own subscribed queue, so a delivery made to one is told from a
    // delivery made to both.
    let (first_topic, first_queue) =
        given_topic_with_subscriber(&router, case, REGION, "chat-stream-one", Grant::Unscoped).await;
    let (second_topic, second_queue) = given_topic_with_subscriber(
        &router,
        case,
        REGION,
        "chat-stream-two",
        Grant::ScopedToTopic,
    )
    .await;

    let (instance_id, flow_id) = instance_with_a_flow(&router, "chat-message-streaming").await;
    let (contact_id, connection_token) = start_chat(&router, &instance_id, &flow_id).await;

    let first_stream = streaming_id_of(
        "the first endpoint",
        &start_streaming(&router, &instance_id, &contact_id, &first_topic, "stream-one").await,
    );
    let second = start_streaming(&router, &instance_id, &contact_id, &second_topic, "stream-two").await;
    let second_stream = streaming_id_of("the second endpoint", &second);
    assert_ne!(
        first_stream, second_stream,
        "each armed endpoint is its own stream, got {first_stream:?} twice"
    );

    // One message sent by the chat's participant: both topics are published it.
    let content = "hello over the stream";
    let sent = send_message(&router, &connection_token, content).await;
    assert_eq!(
        sent.status, 200,
        "SendMessage got {} {}",
        sent.status, sent.body
    );
    let item_id = sent.body["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a sent message is answered with its Id, got {}", sent.body))
        .to_string();

    for (queue_case, url) in [("the first topic's queue", &first_queue), ("the second topic's queue", &second_queue)] {
        let delivered = drain_until(&router, queue_case, REGION, url, 1).await;
        assert_eq!(
            delivered.len(),
            1,
            "case {queue_case:?}: the appended item must reach the subscribed queue once, got \
             {delivered:?}"
        );
        let item = &delivered[0];
        // (the member, what the chat reports for it)
        let members: [(&str, &str); 6] = [
            ("Type", "MESSAGE"),
            ("Content", content),
            ("ContentType", "text/plain"),
            ("ParticipantRole", "CUSTOMER"),
            ("ContactId", contact_id.as_str()),
            ("Id", item_id.as_str()),
        ];
        for (member, expected) in members {
            assert_eq!(
                item[member].as_str(),
                Some(expected),
                "case {queue_case:?}: expected {member} {expected:?} on the streamed item, got \
                 {item}"
            );
        }
    }

    // Ending ONE stream stops that topic and leaves the other delivering.
    let stopped = stop_streaming(&router, &instance_id, &contact_id, &first_stream).await;
    assert_eq!(
        stopped.status, 200,
        "StopContactStreaming got {} {}",
        stopped.status, stopped.body
    );
    let after = send_message(&router, &connection_token, "after the stop").await;
    assert_eq!(
        after.status, 200,
        "SendMessage after the stop got {} {}",
        after.status, after.body
    );
    let still_streaming = drain_until(&router, "the still-armed topic's queue", REGION, &second_queue, 1).await;
    assert_eq!(
        still_streaming.len(),
        1,
        "the endpoint that was not stopped must still be published, got {still_streaming:?}"
    );
    assert_eq!(
        still_streaming[0]["Content"].as_str(),
        Some("after the stop"),
        "and it carries the item appended after the stop, got {}",
        still_streaming[0]
    );
    let stopped_stream: Vec<Value> =
        drain_until(&router, "the stopped topic's queue", REGION, &first_queue, 1).await;
    assert!(
        stopped_stream.is_empty(),
        "the stopped endpoint must be published nothing further, got {stopped_stream:?}"
    );
}

/// RULE (the other end of the lifecycle): a chat NOBODY armed publishes nothing, so a topic that
/// was never named by a start receives none of that chat's items.
#[tokio::test]
async fn an_unarmed_chat_publishes_nothing() {
    let case = "a chat nobody armed";
    let router = emulator();
    let (topic, queue) =
        given_topic_with_subscriber(&router, case, REGION, "chat-stream-unarmed", Grant::Unscoped)
            .await;
    let (instance_id, flow_id) = instance_with_a_flow(&router, "chat-message-streaming-off").await;
    let (contact_id, connection_token) = start_chat(&router, &instance_id, &flow_id).await;

    let sent = send_message(&router, &connection_token, "nobody is listening").await;
    assert_eq!(
        sent.status, 200,
        "SendMessage got {} {}",
        sent.status, sent.body
    );
    let delivered = drain_until(&router, case, REGION, &queue, 1).await;
    assert!(
        delivered.is_empty(),
        "case {case:?}: an unarmed chat publishes nothing, got {delivered:?}"
    );

    // And arming the contact afterwards is what starts the delivery: the item appended next
    // reaches the topic, while the one sent before the start is not published late.
    let armed = start_streaming(&router, &instance_id, &contact_id, &topic, "armed-later").await;
    streaming_id_of("armed after the first message", &armed);
    let later = send_message(&router, &connection_token, "now somebody is").await;
    assert_eq!(
        later.status, 200,
        "SendMessage after the start got {} {}",
        later.status, later.body
    );
    let delivered = drain_until(&router, case, REGION, &queue, 1).await;
    assert_eq!(
        delivered.len(),
        1,
        "case {case:?}: only the item appended after the start is published, got {delivered:?}"
    );
    assert_eq!(
        delivered[0]["Content"].as_str(),
        Some("now somebody is"),
        "case {case:?}: and it is that item, got {}",
        delivered[0]
    );
}
