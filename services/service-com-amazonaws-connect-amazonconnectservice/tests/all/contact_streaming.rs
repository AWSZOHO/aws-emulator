// SPDX-License-Identifier: CC0-1.0

//! The real-time MESSAGE STREAMING `StartContactStreaming` arms one chat contact with, and
//! `StopContactStreaming` ends again.
//!
//! RULE: a start RECORDS the standard Amazon SNS topic it was called with on the contact its
//! members resolve to, answers the `StreamingId` it minted for it, and PUBLISHES the endpoint
//! onto the chat session the Connect Participant Service serves — which is where the calls that
//! APPEND an item of that chat read it — while a stop withdraws that one endpoint again; a
//! contact already streaming to as many endpoints as it may hold is refused with the modelled
//! `LimitExceededException` and armed with nothing, a repeat of one request answers the
//! `StreamingId` it already minted, and a request whose contact cannot be resolved, or whose
//! endpoint names no standard Amazon SNS topic, arms nothing at all.
//!
//! The rows span what the rule generalises over: three forms of topic ARN (one of the request's
//! own Region, one of another Region, one whose ARN names no Region), each count of endpoints up
//! to and one past the bound, both identifier members resolving to nothing, and the ARN forms
//! that name no standard topic.
//!
//! What a chat then DOES with a streaming endpoint belongs to the service that appends an item,
//! so the delivery itself is proved where every service is mounted together
//! (`core/router/tests/all/connect_chat_message_streaming.rs`).

use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::state as connect_state;

use super::contact_media_processing::instance_with_a_chat;
use super::harness::{looks_like_a_uuid, Answer, Connect};

/// The Region every request of this suite is signed for, as [`Connect::new`] signs them.
const REGION: &str = "us-east-1";

/// The account id every emulated ARN carries (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = "000000000000";

/// An identifier of the form this service mints that names nothing, so a row can address a
/// resource that was never stored.
const ABSENT_ID: &str = "11111111-2222-3333-4444-555555555555";

/// The sentence this service's `ResourceNotFoundException` carries, written out here rather than
/// read off the implementation so the suite pins the text itself.
const RESOURCE_NOT_FOUND: &str = "Resource not found";

/// How many streaming endpoints one contact holds at once, read from the service's own bound so
/// the rows below walk up to it and one past it rather than restating the figure.
const QUOTA: usize = connect_state::STREAMING_ENDPOINTS_PER_CONTACT_QUOTA;

impl Connect {
    /// `StartContactStreaming`: `POST /contact/start-streaming`.
    async fn start_streaming(&self, body: Value) -> Answer {
        self.send_answer("POST", "/contact/start-streaming", Some(body))
            .await
    }

    /// `StopContactStreaming`: `POST /contact/stop-streaming`.
    async fn stop_streaming(&self, instance_id: &str, contact_id: &str, streaming_id: &str) -> Answer {
        self.send_answer(
            "POST",
            "/contact/stop-streaming",
            Some(json!({
                "InstanceId": instance_id,
                "ContactId": contact_id,
                "StreamingId": streaming_id,
            })),
        )
        .await
    }
}

/// A `StartContactStreaming` body naming `endpoint_arn` under `client_token`.
fn start_body(
    instance_id: &str,
    contact_id: &str,
    endpoint_arn: &str,
    client_token: &str,
) -> Value {
    json!({
        "InstanceId": instance_id,
        "ContactId": contact_id,
        "ChatStreamingConfiguration": { "StreamingEndpointArn": endpoint_arn },
        "ClientToken": client_token,
    })
}

/// A standard Amazon SNS topic ARN of `name` in `region` (empty for an ARN that names no
/// Region).
fn topic_arn(region: &str, name: &str) -> String {
    format!("arn:aws:sns:{region}:{ACCOUNT}:{name}")
}

/// What the Amazon Connect store records as `contact_id`'s streaming, as `(StreamingId, the
/// endpoint it publishes to, the Region it publishes in)` per stream, in the order the contact
/// was armed with them — read out of the same shared engine the handlers write.
fn recorded_streaming(
    connect: &Connect,
    instance_id: &str,
    contact_id: &str,
) -> Vec<(String, String, String)> {
    let state = connect_state::service_state(connect.engine())
        .expect("the shared in-memory engine carries this service's store");
    let store = state.lock();
    let contact = store
        .instances
        .get(instance_id)
        .and_then(|instance| instance.chat_contacts.get(contact_id))
        .unwrap_or_else(|| panic!("the store holds the contact {contact_id}"));
    contact
        .streaming
        .iter()
        .map(|streaming| {
            (
                streaming.id.clone(),
                streaming.streaming_endpoint_arn.clone(),
                streaming.region.clone(),
            )
        })
        .collect()
}

/// The endpoints PUBLISHED onto the chat session the Connect Participant Service serves for
/// `contact_id`, as `(the topic, the Region it is published in)` — which is what the calls that
/// append an item of that chat read.
fn published_endpoints(connect: &Connect, contact_id: &str) -> Vec<(String, String)> {
    let sessions = connect_state::chat_session_state(connect.engine())
        .expect("the shared in-memory engine carries the chat-session store");
    let store = sessions.lock();
    let session = store
        .sessions
        .get(contact_id)
        .unwrap_or_else(|| panic!("the chat-session store holds the session of {contact_id}"));
    session
        .streaming
        .iter()
        .map(|stream| (stream.endpoint_arn.clone(), stream.region.clone()))
        .collect()
}

/// The `StreamingId` a served start answered.
fn streaming_id_of(case: &str, answer: &Answer) -> String {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: StartContactStreaming got {} {}",
        answer.status, answer.body
    );
    let streaming_id = answer.body["StreamingId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: StartContactStreaming answers a StreamingId, got {}",
                answer.body
            )
        })
        .to_string();
    assert!(
        looks_like_a_uuid(&streaming_id),
        "case {case:?}: expected a minted StreamingId, got {streaming_id:?}"
    );
    streaming_id
}

/// RULE: a served start records the endpoint it was called with on the contact and publishes it
/// onto the session the participant service serves, whatever form the topic's ARN takes — and
/// the Region the items are published in is the Region that ARN names, or the request's own
/// where it names none.
#[tokio::test]
async fn a_start_records_its_endpoint_and_publishes_it_to_the_chat_session() {
    // (case, the StreamingEndpointArn, the Region that endpoint is published in)
    let rows = [
        (
            "a topic of the request's own Region",
            topic_arn(REGION, "chat-transcripts"),
            REGION.to_string(),
        ),
        (
            "a topic of another Region",
            topic_arn("eu-west-2", "chat-transcripts"),
            "eu-west-2".to_string(),
        ),
        (
            "a topic whose ARN names no Region",
            topic_arn("", "chat-transcripts"),
            REGION.to_string(),
        ),
    ];
    for (index, (case, endpoint_arn, region)) in rows.iter().enumerate() {
        // One chat per row, so what each row's contact streams to is that row's own doing.
        let connect = Connect::new();
        let (instance_id, contact_id) =
            instance_with_a_chat(&connect, &format!("contact-streaming-{index}")).await;
        assert!(
            recorded_streaming(&connect, &instance_id, &contact_id).is_empty(),
            "case {case:?}: a chat nobody armed streams to nothing"
        );
        assert!(
            published_endpoints(&connect, &contact_id).is_empty(),
            "case {case:?}: and its session is handed no endpoint"
        );

        let answer = connect
            .start_streaming(start_body(
                &instance_id,
                &contact_id,
                endpoint_arn,
                &format!("token-{index}"),
            ))
            .await;
        let streaming_id = streaming_id_of(case, &answer);

        let recorded = recorded_streaming(&connect, &instance_id, &contact_id);
        let expected = vec![(streaming_id, endpoint_arn.clone(), region.clone())];
        assert_eq!(
            recorded, expected,
            "case {case:?}: expected the contact to record {expected:?}, got {recorded:?}"
        );
        let published = published_endpoints(&connect, &contact_id);
        let expected = vec![(endpoint_arn.clone(), region.clone())];
        assert_eq!(
            published, expected,
            "case {case:?}: expected the chat session to be handed {expected:?}, got {published:?}"
        );

        // A second chat of the same instance is a chat of its own: arming one leaves the other
        // streaming to nothing.
        let (_, other_contact) =
            instance_with_a_chat(&connect, &format!("contact-streaming-other-{index}")).await;
        assert!(
            published_endpoints(&connect, &other_contact).is_empty(),
            "case {case:?}: another chat's session is handed no endpoint"
        );
    }
}

/// RULE: a contact is armed with as many endpoints as it may hold and no more — the one past
/// that bound is refused with the modelled `LimitExceededException` (HTTP 429) and arms nothing,
/// while the endpoints it holds keep being published — and a stop frees the place of the one
/// stream it ends, leaving the others alone.
#[tokio::test]
async fn a_contact_takes_no_more_endpoints_than_its_bound_and_a_stop_frees_a_place() {
    let connect = Connect::new();
    let (instance_id, contact_id) = instance_with_a_chat(&connect, "contact-streaming-bound").await;

    // Up to the bound, each arming its own topic.
    let mut armed: Vec<(String, String)> = Vec::new();
    for index in 0..QUOTA {
        let case = format!("endpoint {} of {QUOTA}", index + 1);
        let endpoint_arn = topic_arn(REGION, &format!("chat-stream-{index}"));
        let answer = connect
            .start_streaming(start_body(
                &instance_id,
                &contact_id,
                &endpoint_arn,
                &format!("bound-token-{index}"),
            ))
            .await;
        armed.push((streaming_id_of(&case, &answer), endpoint_arn));
    }
    let published = published_endpoints(&connect, &contact_id);
    let expected: Vec<(String, String)> = armed
        .iter()
        .map(|(_, endpoint_arn)| (endpoint_arn.clone(), REGION.to_string()))
        .collect();
    assert_eq!(
        published, expected,
        "every armed endpoint is published, expected {expected:?}, got {published:?}"
    );

    // One past the bound.
    let beyond = topic_arn(REGION, "chat-stream-beyond");
    let refused = connect
        .start_streaming(start_body(
            &instance_id,
            &contact_id,
            &beyond,
            "bound-token-beyond",
        ))
        .await;
    assert_eq!(
        refused.status, 429,
        "case \"one endpoint past the bound\": expected HTTP 429, got {} {}",
        refused.status, refused.body
    );
    assert!(
        refused.error_code.starts_with("LimitExceededException"),
        "case \"one endpoint past the bound\": expected LimitExceededException, got {:?} {}",
        refused.error_code,
        refused.body
    );
    let published = published_endpoints(&connect, &contact_id);
    assert_eq!(
        published, expected,
        "case \"one endpoint past the bound\": a refused start arms nothing, got {published:?}"
    );

    // Ending one stream frees its place, and leaves the others exactly as they were.
    let (ended, ended_endpoint) = armed.remove(0);
    let stopped = connect
        .stop_streaming(&instance_id, &contact_id, &ended)
        .await;
    assert_eq!(
        stopped.status, 200,
        "StopContactStreaming got {} {}",
        stopped.status, stopped.body
    );
    let published = published_endpoints(&connect, &contact_id);
    assert!(
        !published.contains(&(ended_endpoint.clone(), REGION.to_string())),
        "the ended stream is published no longer, got {published:?}"
    );
    assert_eq!(
        published.len(),
        QUOTA - 1,
        "and the streams it did not end are still published, got {published:?}"
    );

    // And the contact takes another in its place.
    let again = connect
        .start_streaming(start_body(
            &instance_id,
            &contact_id,
            &beyond,
            "bound-token-again",
        ))
        .await;
    let replacement = streaming_id_of("an endpoint armed in the freed place", &again);
    let published = published_endpoints(&connect, &contact_id);
    assert!(
        published.contains(&(beyond.clone(), REGION.to_string())),
        "the endpoint armed in the freed place is published, got {published:?}"
    );
    let recorded = recorded_streaming(&connect, &instance_id, &contact_id);
    assert!(
        recorded
            .iter()
            .any(|(id, _, _)| id == &replacement)
            && !recorded.iter().any(|(id, _, _)| id == &ended),
        "expected the contact to record the replacement and not the ended stream, got {recorded:?}"
    );
}

/// RULE: `ClientToken` makes a start idempotent — a repeat of one request answers the
/// `StreamingId` it already minted and arms the contact with nothing further — while a start
/// under another token is a stream of its own.
#[tokio::test]
async fn a_repeated_client_token_answers_the_streaming_it_already_armed() {
    let connect = Connect::new();
    let (instance_id, contact_id) = instance_with_a_chat(&connect, "contact-streaming-token").await;
    let endpoint_arn = topic_arn(REGION, "chat-transcripts");

    let first = connect
        .start_streaming(start_body(
            &instance_id,
            &contact_id,
            &endpoint_arn,
            "one-token",
        ))
        .await;
    let streaming_id = streaming_id_of("the first start", &first);

    let repeated = connect
        .start_streaming(start_body(
            &instance_id,
            &contact_id,
            &endpoint_arn,
            "one-token",
        ))
        .await;
    let replayed = streaming_id_of("the same request again", &repeated);
    assert_eq!(
        replayed, streaming_id,
        "a repeated ClientToken answers the StreamingId the first call minted, got {replayed:?}"
    );
    assert_eq!(
        recorded_streaming(&connect, &instance_id, &contact_id).len(),
        1,
        "and arms the contact with nothing further"
    );

    let other = connect
        .start_streaming(start_body(
            &instance_id,
            &contact_id,
            &topic_arn(REGION, "other-transcripts"),
            "another-token",
        ))
        .await;
    let other_id = streaming_id_of("a start under another token", &other);
    assert_ne!(
        other_id, streaming_id,
        "a start under another token is a stream of its own, got {other_id:?}"
    );
    assert_eq!(
        published_endpoints(&connect, &contact_id).len(),
        2,
        "and both endpoints are published"
    );
}

/// RULE: a request this operation cannot act on arms nothing. An endpoint that names no standard
/// Amazon SNS topic is the bad parameter it is, named by member and with the value never quoted
/// back; a contact that cannot be resolved is the resource it is, in this service's one
/// not-found sentence.
#[tokio::test]
async fn a_request_that_breaks_a_rule_arms_nothing() {
    let connect = Connect::new();
    let (instance_id, contact_id) =
        instance_with_a_chat(&connect, "contact-streaming-refusals").await;
    let endpoint_arn = topic_arn(REGION, "chat-transcripts");

    // (case, the body, expected status, expected error code, expected sentence)
    let rows: Vec<(&str, Value, u16, &str, String)> = vec![
        (
            "an endpoint naming a FIFO topic",
            start_body(
                &instance_id,
                &contact_id,
                &topic_arn(REGION, "chat-transcripts.fifo"),
                "refusal-token",
            ),
            400,
            "InvalidParameterException",
            "Invalid parameter: StreamingEndpointArn".to_string(),
        ),
        (
            "an endpoint naming a subscription rather than a topic",
            start_body(
                &instance_id,
                &contact_id,
                &format!("{}:8e8d-4f1b", topic_arn(REGION, "chat-transcripts")),
                "refusal-token",
            ),
            400,
            "InvalidParameterException",
            "Invalid parameter: StreamingEndpointArn".to_string(),
        ),
        (
            "an endpoint naming another service's resource",
            start_body(
                &instance_id,
                &contact_id,
                &format!("arn:aws:sqs:{REGION}:{ACCOUNT}:chat-transcripts"),
                "refusal-token",
            ),
            400,
            "InvalidParameterException",
            "Invalid parameter: StreamingEndpointArn".to_string(),
        ),
        (
            "an endpoint that is no ARN at all",
            start_body(
                &instance_id,
                &contact_id,
                "chat-transcripts",
                "refusal-token",
            ),
            400,
            "InvalidParameterException",
            "Invalid parameter: StreamingEndpointArn".to_string(),
        ),
        (
            "a contact this instance does not hold",
            start_body(&instance_id, ABSENT_ID, &endpoint_arn, "refusal-token"),
            404,
            "ResourceNotFoundException",
            RESOURCE_NOT_FOUND.to_string(),
        ),
        (
            "a contact of an instance this account does not hold",
            start_body(ABSENT_ID, &contact_id, &endpoint_arn, "refusal-token"),
            404,
            "ResourceNotFoundException",
            RESOURCE_NOT_FOUND.to_string(),
        ),
    ];
    for (case, body, status, error_code, sentence) in rows {
        let answer = connect.start_streaming(body).await;
        assert_eq!(
            answer.status, status,
            "case {case:?}: expected HTTP {status}, got {} {}",
            answer.status, answer.body
        );
        assert!(
            answer.error_code.starts_with(error_code),
            "case {case:?}: expected {error_code:?}, got {:?} {}",
            answer.error_code,
            answer.body
        );
        let actual = answer
            .body
            .get("Message")
            .or_else(|| answer.body.get("message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            actual, sentence,
            "case {case:?}: expected {sentence:?}, got {actual:?}"
        );
        // Nothing a refused request named is streaming anywhere afterwards.
        let recorded = recorded_streaming(&connect, &instance_id, &contact_id);
        assert!(
            recorded.is_empty(),
            "case {case:?}: a refused start arms nothing, got {recorded:?}"
        );
        assert!(
            published_endpoints(&connect, &contact_id).is_empty(),
            "case {case:?}: and hands the session nothing"
        );
    }

    // A stop names a streaming the contact really holds: a `StreamingId` it is not armed with,
    // and the identifiers that resolve to nothing, end nothing.
    let stop_rows: Vec<(&str, &str, &str, &str)> = vec![
        (
            "a streaming this contact is not armed with",
            &instance_id,
            &contact_id,
            ABSENT_ID,
        ),
        (
            "a contact this instance does not hold",
            &instance_id,
            ABSENT_ID,
            ABSENT_ID,
        ),
        (
            "an instance this account does not hold",
            ABSENT_ID,
            &contact_id,
            ABSENT_ID,
        ),
    ];
    for (case, instance, contact, streaming) in stop_rows {
        let answer = connect.stop_streaming(instance, contact, streaming).await;
        assert_eq!(
            answer.status, 404,
            "case {case:?}: expected HTTP 404, got {} {}",
            answer.status, answer.body
        );
        assert!(
            answer.error_code.starts_with("ResourceNotFoundException"),
            "case {case:?}: expected ResourceNotFoundException, got {:?} {}",
            answer.error_code,
            answer.body
        );
    }

    // The same request with an endpoint of the documented form is served: what the rows above
    // were refused for is each one's own broken rule, not the shape of the request.
    let served = connect
        .start_streaming(start_body(
            &instance_id,
            &contact_id,
            &endpoint_arn,
            "served-token",
        ))
        .await;
    streaming_id_of("the complete request", &served);
    assert!(
        !published_endpoints(&connect, &contact_id).is_empty(),
        "and the served start hands the session its endpoint"
    );
}
