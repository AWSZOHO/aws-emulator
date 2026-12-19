// SPDX-License-Identifier: CC0-1.0

//! The real-time MESSAGE STREAMING one chat's items are published on: the Amazon SNS topics
//! the chat was armed with, and the publication one appended item makes to each of them.
//!
//! Streaming has the two halves a chat has. It is STARTED where the CONTACT is — the Amazon
//! Connect service, whose `StartContactStreaming` records the topic on the contact and whose
//! `StopContactStreaming` withdraws it again; no call THIS service's API carries arms or
//! disarms it, exactly as none creates the chat session itself. So the topics a contact was
//! armed with are published onto the session that service registers here
//! ([`ChatSession::streaming`]), the way that component publishes the chat's message processor
//! and its file scanner, and the operations that APPEND an item read them.
//!
//! What is published is the item's own document — the same one a chat client is delivered over
//! the chat socket ([`super::chat_item_document`]) — so a subscriber of the topic and a client
//! of the socket read ONE chat item rather than two accounts of it.
//!
//! Publishing is a call into another service, so it is made with NO store lock held: the
//! operation that appended the item lifts what that item owes out from under the lock
//! ([`ComAmazonawsConnectparticipantAmazonconnectparticipantservicelambdaState::streamed_chat_item`])
//! and publishes it afterwards. The hop is the emulator's own in-process transport
//! ([`::service_common::sns_client`]) — no socket is opened and no name is resolved — and the
//! Region it is addressed to is already a Region LABEL by the time it gets here, read by the
//! component that published the endpoint.
//!
//! BEST EFFORT, like every other fan-out of this emulator: a topic the account no longer holds
//! is a delivery that did not happen, logged and never raised, because the item itself is
//! already part of the conversation and the caller was answered for it.

use ::smithy_server_runtime::EmbeddedEmulator;

use super::ComAmazonawsConnectparticipantAmazonconnectparticipantservicelambdaState;

/// One streaming endpoint a chat's items are published to.
///
/// Both members are written by the component that ARMED the chat
/// (`StartContactStreaming`): this service models no input that names a topic, so nothing here
/// composes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatStream {
    /// `ChatStreamingConfiguration$StreamingEndpointArn`: "the Amazon Resource Name (ARN) of
    /// the standard Amazon SNS topic" this chat's items are published to.
    pub endpoint_arn: String,
    /// The Region that topic is published in, which a publish only reaches "topics and
    /// endpoints in the same Amazon Web Services Region".
    pub region: String,
}

/// What ONE appended chat item owes the streaming endpoints of its chat: the endpoints, and
/// the document each of them is published.
///
/// Lifted out from under the store lock by the operation that appended the item, so the
/// publication below holds no lock of this store while it awaits another service.
#[derive(Debug, Clone)]
pub struct StreamedChatItem {
    /// The endpoints this item is published to, in the order the chat was armed with them.
    streams: Vec<ChatStream>,
    /// The item's own document, as [`super::chat_item_document`] writes it.
    message: String,
}

impl ComAmazonawsConnectparticipantAmazonconnectparticipantservicelambdaState {
    /// What the item `item_id` of `contact_id`'s chat owes that chat's streaming endpoints, or
    /// `None` for a chat that is armed with none and for an item this store does not hold.
    ///
    /// Reads only: the item's attachments are resolved from this store exactly as the
    /// transcript and the chat socket resolve them, so what a topic's subscriber receives and
    /// what a client reads back describe one chat item.
    #[must_use]
    pub fn streamed_chat_item(&self, contact_id: &str, item_id: &str) -> Option<StreamedChatItem> {
        let session = self.sessions.get(contact_id)?;
        if session.streaming.is_empty() {
            return None;
        }
        let item = session.item(item_id)?;
        let attachments: Vec<&super::Attachment> = item
            .attachments
            .iter()
            .filter_map(|id| self.attachments.get(id))
            .collect();
        Some(StreamedChatItem {
            streams: session.streaming.clone(),
            message: super::chat_item_document(&session.initial_contact_id, item, &attachments),
        })
    }
}

impl StreamedChatItem {
    /// Publish this item to every streaming endpoint its chat was armed with.
    ///
    /// Call it with NO store lock held, for the reason the module docs give. Best effort: a
    /// publish Amazon SNS refused is logged and never raised, and the endpoints after it are
    /// still published, because one topic the account dropped is not the other topics'
    /// delivery.
    pub async fn publish(&self, callback: &EmbeddedEmulator) {
        for stream in &self.streams {
            let published = ::service_common::sns_client::sns_client(callback, &stream.region)
                .publish()
                .topic_arn(&stream.endpoint_arn)
                .message(self.message.as_str())
                .send()
                .await;
            match published {
                Ok(_) => ::tracing::debug!(
                    topic = %stream.endpoint_arn,
                    "a chat item was published to a streaming endpoint of its contact"
                ),
                // The endpoint is rendered in its escaped `Debug` form, so a value carrying a
                // newline cannot forge a log line.
                Err(error) => ::tracing::warn!(
                    topic = ?stream.endpoint_arn,
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "a chat item could not be published to a streaming endpoint of its contact"
                ),
            }
        }
    }
}
