// SPDX-License-Identifier: CC0-1.0

//! The real-time MESSAGE STREAMING one chat contact is armed with: what
//! `StartContactStreaming` records on the contact, what `StopContactStreaming` withdraws, and
//! what the Connect Participant Service is handed so the items of that chat really reach the
//! Amazon SNS topic.
//!
//! One concern, so one file. Streaming has the same TWO halves a chat has: it is STARTED here —
//! on the contact, inside the instance that holds it, so it is dropped with the contact — and
//! it ACTS where a chat item is APPENDED, which is an operation of the Connect Participant
//! Service (`SendMessage`, `CompleteAttachmentUpload`), whose own API carries no call that arms
//! it. So the endpoints a contact was armed with are PUBLISHED onto the chat session that
//! service serves ([`publish_chat_streaming`]), the way the contact's message processor is
//! ([`super::publish_message_processing`]), and the two services read one configuration instead
//! of each holding a half-true copy of it.
//!
//! The ARN a request names is read as a topic rather than taken on trust
//! ([`standard_sns_topic`]): the member documents "the Amazon Resource Name (ARN) of the
//! standard Amazon SNS topic", so a value naming another vendor's resource, another kind of
//! Amazon SNS resource, or a FIFO topic names no endpoint this operation can stream to.

use ::service_com_amazonaws_connectparticipant_amazonconnectparticipantservicelambda as participant;

use super::ChatContactRecord;

/// How many streaming endpoints ONE chat contact is armed with at once, past which
/// `StartContactStreaming` refuses with the modelled `LimitExceededException` (HTTP 429) —
/// which is the error that operation documents for "the allowed limit for the resource has been
/// exceeded".
///
/// Amazon Connect's real-time chat message streaming admits two endpoints per contact: a chat
/// streams to the topics it was started with and to no more, so the third configuration on one
/// contact is refused while the two it holds keep delivering. A configuration
/// `StopContactStreaming` withdrew frees its place, so the count bounds what a contact is
/// streaming NOW and not how many times it was ever armed.
pub const STREAMING_ENDPOINTS_PER_CONTACT_QUOTA: usize = 2;

/// The name a refusal of `StartContactStreaming` spells the streaming endpoint by, as the model
/// spells that member (`smithy_query(query="shape",shape="ChatStreamingConfiguration")` ->
/// `StreamingEndpointArn`).
pub const STREAMING_ENDPOINT_ARN_PARAMETER: &str = "StreamingEndpointArn";

/// The ARN vendor field of an Amazon SNS resource, which a streaming endpoint has to be one of.
const SNS_VENDOR: &str = "sns";

/// The suffix an Amazon SNS FIFO topic's name carries ("FIFO topic names must end with the
/// `.fifo` suffix", `CreateTopic$Name`): the one form of topic a streaming endpoint may NOT be,
/// the member documenting the STANDARD topic.
const FIFO_TOPIC_SUFFIX: &str = ".fifo";

/// The real-time message streaming one chat contact was armed with, as this service records it.
///
/// Everything here is what the start was MADE with: the identifier it minted, the topic it
/// named, the Region that topic is published in and the token it was requested under. Nothing
/// is derived from a chat item, so a chat that sends none still carries the streaming it was
/// armed with.
#[derive(Debug, Clone)]
pub struct ChatStreaming {
    /// `StreamingId`: what the start answered and what `StopContactStreaming` names this
    /// streaming by.
    pub id: String,
    /// `ChatStreamingConfiguration$StreamingEndpointArn`: the standard Amazon SNS topic
    /// the stream publishes to.
    pub streaming_endpoint_arn: String,
    /// The Region that topic is published in ([`streaming_endpoint_region`]).
    pub region: String,
    /// The `ClientToken` the start was made with, so a repeat of that request answers the
    /// `StreamingId` it minted instead of arming the contact a second time. `None` for a
    /// streaming armed by a call that carried no token of its own.
    pub client_token: Option<String>,
}

impl ChatContactRecord {
    /// The streaming this contact was armed with under `client_token`, if that token already
    /// armed one: a repeat of a request answers what the first call minted.
    #[must_use]
    pub fn streaming_started_with_token(&self, client_token: &str) -> Option<&ChatStreaming> {
        self.streaming
            .iter()
            .find(|streaming| streaming.client_token.as_deref() == Some(client_token))
    }

    /// Whether this contact can be armed with another streaming endpoint: whether it holds
    /// fewer than [`STREAMING_ENDPOINTS_PER_CONTACT_QUOTA`].
    #[must_use]
    pub fn has_streaming_room(&self) -> bool {
        self.streaming.len() < STREAMING_ENDPOINTS_PER_CONTACT_QUOTA
    }

    /// Arm this contact with `streaming`, which is what a served start does.
    pub fn start_streaming(&mut self, streaming: ChatStreaming) {
        self.streaming.push(streaming);
    }

    /// Withdraw the streaming `streaming_id` names, answering whether this contact held one.
    ///
    /// Ending a stream is what frees its place under the per-contact bound, so a contact that
    /// held its limit can be armed again once one of its streams is ended.
    pub fn stop_streaming(&mut self, streaming_id: &str) -> bool {
        let held = self.streaming.len();
        self.streaming
            .retain(|streaming| streaming.id != streaming_id);
        self.streaming.len() != held
    }
}

/// `endpoint_arn` when it names a STANDARD Amazon SNS topic, and `None` for every value that
/// names no endpoint this service can stream a chat to.
///
/// Read off the ARN itself (`service_common::arn`), because what the member documents is the
/// kind of resource rather than its name: a value that is no ARN at all, one of another
/// vendor, one naming another kind of Amazon SNS resource (a subscription, say) and one naming
/// a FIFO topic are each a parameter this operation cannot act on, whatever the account holds.
#[must_use]
pub fn standard_sns_topic(endpoint_arn: &str) -> Option<&str> {
    let arn = ::service_common::arn::parse(endpoint_arn)?;
    // An Amazon SNS topic's ARN carries the topic NAME as its whole resource field, so a
    // resource field with a type ahead of it (`subscription/...`, `endpoint/...`) is not one.
    let topic_name = arn.resource;
    (arn.vendor == SNS_VENDOR
        && !topic_name.contains(['/', ':'])
        && !topic_name.ends_with(FIFO_TOPIC_SUFFIX))
    .then_some(endpoint_arn)
}

/// The Region the streaming endpoint `endpoint_arn` is published in: the Region its own ARN
/// names, and `fallback_region` when the ARN names none of its own.
///
/// A publish only reaches "topics and endpoints in the same Amazon Web Services Region", so the
/// topic's own Region is where the chat's items go. Read through
/// `service_common::arn::region_of`, so a Region field that is not a Region LABEL — one that
/// could re-point or truncate an endpoint's authority — is reported as no Region at all and
/// `fallback_region` stands in; no text of a request can therefore steer where a chat item is
/// published.
#[must_use]
pub fn streaming_endpoint_region(endpoint_arn: &str, fallback_region: &str) -> String {
    ::service_common::arn::region_of(endpoint_arn, SNS_VENDOR)
        .unwrap_or(fallback_region)
        .to_string()
}

/// The streaming endpoints the Connect Participant Service is handed for one chat.
#[must_use]
pub fn chat_streams_of(contact: &ChatContactRecord) -> Vec<participant::state::ChatStream> {
    contact
        .streaming
        .iter()
        .map(|streaming| participant::state::ChatStream {
            endpoint_arn: streaming.streaming_endpoint_arn.clone(),
            region: streaming.region.clone(),
        })
        .collect()
}

/// Publish the endpoints `contact` streams its items to onto the chat session the Connect
/// Participant Service serves for it — the ones it is armed with now, and none once every
/// streaming of it has been stopped.
///
/// The calls that append a chat item are that service's, while streaming is started and stopped
/// HERE, so what a chat streams to has to reach the session those operations read. Nothing is
/// written for a chat whose session that service no longer holds.
pub fn publish_chat_streaming(
    contact: &ChatContactRecord,
    sessions: &mut participant::state::ComAmazonawsConnectparticipantAmazonconnectparticipantservicelambdaState,
) {
    if let Some(session) = sessions.sessions.get_mut(&contact.id) {
        session.streaming = chat_streams_of(contact);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a streaming endpoint is a STANDARD Amazon SNS topic, read off the ARN's own vendor
    /// and resource fields.
    ///
    /// The rows span what the rule generalises over: a topic, a topic of another Region and of
    /// a Region-less ARN, a FIFO topic, another kind of Amazon SNS resource, another vendor's
    /// resource and values that are no ARN at all.
    #[test]
    fn only_a_standard_sns_topic_is_a_streaming_endpoint() {
        let rows: &[(&str, &str, bool)] = &[
            ("a standard topic", "arn:aws:sns:us-east-1:000000000000:chat-stream", true),
            ("a topic of another Region", "arn:aws:sns:eu-west-2:000000000000:chat-stream", true),
            ("a topic whose ARN names no Region", "arn:aws:sns::000000000000:chat-stream", true),
            ("a FIFO topic", "arn:aws:sns:us-east-1:000000000000:chat-stream.fifo", false),
            (
                "a subscription of a topic",
                "arn:aws:sns:us-east-1:000000000000:chat-stream:8e8d-4f1b",
                false,
            ),
            (
                "another service's resource",
                "arn:aws:sqs:us-east-1:000000000000:chat-stream",
                false,
            ),
            ("a bare topic name", "chat-stream", false),
            ("an empty value", "", false),
        ];
        for (case, endpoint_arn, expected) in rows {
            let actual = standard_sns_topic(endpoint_arn).is_some();
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected a streaming endpoint = {expected}, got {actual} for \
                 {endpoint_arn:?}"
            );
        }
    }

    /// RULE: a chat item is published in the Region the topic's own ARN names, and in the
    /// Region the request was served in when the ARN names none that is a Region label.
    #[test]
    fn a_streams_region_is_its_topics_own_region() {
        let rows: &[(&str, &str, &str)] = &[
            ("the topic's own Region", "arn:aws:sns:eu-west-2:000000000000:t", "eu-west-2"),
            ("an ARN naming no Region", "arn:aws:sns::000000000000:t", "us-east-1"),
            (
                "a Region field that is no Region label",
                "arn:aws:sns:not a region/x:000000000000:t",
                "us-east-1",
            ),
            ("a value that is no ARN", "t", "us-east-1"),
        ];
        for (case, endpoint_arn, expected) in rows {
            let actual = streaming_endpoint_region(endpoint_arn, "us-east-1");
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
