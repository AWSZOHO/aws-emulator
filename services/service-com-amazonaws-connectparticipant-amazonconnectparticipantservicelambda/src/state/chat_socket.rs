// SPDX-License-Identifier: CC0-1.0

//! The SOCKET a chat is carried on: the core-owned listener the `Websocket$Url` of a chat
//! names, the sockets a chat's participants hold open on it, and the frames the chat pushes
//! to them.
//!
//! A chat client is not served by one request and one response: it completes an RFC 6455
//! opening handshake against the URL `StartChatContact` (and `CreateParticipantConnection`)
//! reports, subscribes to the chat topic, and is then DELIVERED every item of the
//! conversation as a frame — which is why a chat widget never polls the transcript. That
//! needs a socket of its own, which the core owns
//! ([`::emulator_server::Listeners::tcp_plaintext`], bound on the emulator's own interface,
//! the core assigning the port, capping the connections and severing them when the handle
//! is dropped), and this module holds the handle its lifetime hangs off plus the registry of
//! the sockets open on it.
//!
//! ONE listener serves every chat of the store, as one Amazon Connect participant endpoint
//! serves every chat of a region: the URL names its chat's connection token in the query
//! string ([`CONNECTION_TOKEN_PARAMETER`]), so nothing about the address has to. It is
//! opened the first time a websocket URL is reported and kept for the life of the store, so
//! the address never moves under a client that was handed it.
//!
//! The announced URL is `wss://`, and that scheme is served: the connection is handed over
//! plaintext and its FIRST byte says what the client opened with — a TLS record goes to the
//! core's own TLS server and everything after it is read decrypted, anything else is read as
//! it stands ([`::service_common::in_band_tls`]). So one address serves both the `wss://` a
//! client of AWS dials and the `ws://` a client that does not verify a self-signed
//! certificate dials, and this crate never touches a key or a certificate.
//!
//! Two rules this module owns, so neither the socket nor the operations re-decide them:
//!
//! * a socket is reached through a BOUNDED queue ([`SOCKET_FRAME_DEPTH`],
//!   [`MAX_SOCKET_FRAME_BYTES`]) and a frame is handed to it WITHOUT awaiting, so a client
//!   that has stopped reading cannot stall the store lock or grow this process;
//! * one chat holds at most [`MAX_SOCKETS_PER_SESSION`] sockets, so the connection count is
//!   the chat's and not the callers'.

use std::collections::HashMap;

use ::tokio::sync::mpsc::{channel, Receiver, Sender};

use super::{Attachment, TranscriptItem};

/// The path the chat data plane is dialled at: the path [`super::websocket_url`] writes into
/// every URL this emulator reports, and the only path this socket serves.
pub const CHAT_SOCKET_PATH: &str = "/participant/websocket";

/// The query parameter that URL carries its connection token in — the credential the
/// handshake authenticates the chat it joins by, as every other call of this service
/// authenticates with one.
pub const CONNECTION_TOKEN_PARAMETER: &str = "connectionToken";

/// The topic a chat's own items are delivered under, and the one topic this data plane
/// serves.
pub const CHAT_TOPIC: &str = "aws/chat";

/// The topic a client asks for topics under, and the one its acknowledgement carries.
pub const SUBSCRIBE_TOPIC: &str = "aws/subscribe";

/// The topic a client keeps an idle socket alive with; it is answered with itself.
pub const HEARTBEAT_TOPIC: &str = "aws/heartbeat";

/// The `status` a subscription acknowledgement reports.
pub const SUBSCRIBE_SUCCESS: &str = "success";

/// The `contentType` a delivered chat item carries: its `content` is the item as JSON.
pub const CHAT_FRAME_CONTENT_TYPE: &str = "application/json";

/// The topics a socket of this data plane may subscribe to. A subscription naming anything
/// else subscribes to nothing, because nothing else is ever published here.
pub const SERVED_TOPICS: &[&str] = &[CHAT_TOPIC];

/// How many sockets one chat holds at once.
///
/// Not an AWS quota — a chosen bound, the same ceiling this store already holds one
/// participant's open connections under ([`super::MAX_CONNECTIONS_PER_SESSION`]), since a
/// socket is opened with one of those connection tokens. Past it a handshake is refused
/// rather than an open socket being severed: a client in a conversation is never dropped to
/// make room for another.
pub const MAX_SOCKETS_PER_SESSION: usize = super::MAX_CONNECTIONS_PER_SESSION;

/// How many frames wait for ONE socket before the chat stops queueing for it.
///
/// Not an AWS quota — a chosen bound, and the reason a frame is never awaited under the
/// store lock: the queue is handed a frame with `try_send`, so a client that has stopped
/// reading loses frames instead of holding the lock or growing this process.
pub const SOCKET_FRAME_DEPTH: usize = 32;

/// How many BYTES one frame may carry into a socket's queue.
///
/// Not an AWS quota — a chosen bound, and the one that makes [`SOCKET_FRAME_DEPTH`] a bound
/// on MEMORY and not only on a count. A frame carries one transcript item, whose `Content`
/// is modelled `len 1..16384` (`SendMessageRequest$Content`), so this leaves room for that
/// content and the item's own members beside it; a larger frame is not queued at all.
pub const MAX_SOCKET_FRAME_BYTES: usize = 64 * 1024;

/// The socket every chat of this store is carried on, and the address it landed on.
///
/// The store OWNS the listener: dropping it closes the port and severs every connection on
/// it, so it must outlive every URL handed out — which is the whole life of the store.
pub struct ChatSocketEndpoint {
    /// Held both to keep the port open and to read the address a caller is published, which
    /// is a reading of the BIND the core made and of the address that caller reached this
    /// emulator at (`::service_common::data_plane_addressing`).
    listener: ::emulator_server::ResourceListener,
}

/// Written by hand rather than derived: a [`::emulator_server::ResourceListener`] is a live
/// socket and carries no `Debug`. What is diagnosable about the endpoint is the address it
/// landed on.
impl ::std::fmt::Debug for ChatSocketEndpoint {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("ChatSocketEndpoint")
            .field(
                "authority",
                &::service_common::data_plane_addressing::listener_authority(&self.listener),
            )
            .finish()
    }
}

impl ChatSocketEndpoint {
    /// The `host:port` a caller that reached this emulator at `reached` dials this socket
    /// at — the authority the `Websocket$Url` reported to THAT caller carries.
    #[must_use]
    pub fn published_authority(&self, reached: Option<&str>) -> String {
        ::service_common::data_plane_addressing::published_listener_authority_reached_at(
            &self.listener,
            reached,
        )
    }
}

/// The `host:port` every chat of this store is carried on, as published to a caller that
/// reached this emulator at `reached`, opening the socket on first use.
///
/// Idempotent: the first listener opened is kept, so the address never moves under a client
/// that was handed a URL. `None` when this service was mounted on an engine with no listener
/// surface or no store, or when the core could not bind — the caller then answers with a
/// modelled error rather than reporting a URL nothing serves.
pub async fn ensure_chat_socket<Eng: Send + Sync + 'static>(
    engine: &Eng,
    reached: Option<&str>,
) -> Option<String> {
    let state = super::service_state(engine)?;
    // The guard is taken and dropped before the await below: a lock held across an await
    // would make this future non-`Send`.
    if let Some(published) = state
        .lock()
        .chat_socket
        .as_ref()
        .map(|endpoint| endpoint.published_authority(reached))
    {
        return Some(published);
    }

    let listeners = (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()?
        .listeners();
    let listener = listeners
        .tcp_plaintext(crate::service::chat_websocket::ChatSocket::new(
            state.clone(),
            // The core's own TLS server, for a client that dialled `wss://`. A core that
            // cannot prepare one leaves this `None`, and such a client is then dropped at
            // its first byte rather than answered in the clear.
            listeners.tls_upgrader().ok(),
        ))
        .await
        .ok()?;
    let endpoint = ChatSocketEndpoint { listener };
    let published = endpoint.published_authority(reached);

    let mut store = state.lock();
    // Another call may have opened one while this was binding; keep the first, so an
    // address already handed out never changes. Dropping the loser closes its port.
    if let Some(held) = store.chat_socket.as_ref() {
        return Some(held.published_authority(reached));
    }
    store.chat_socket = Some(endpoint);
    ::tracing::info!(%published, "opened the chat data plane's WebSocket socket");
    Some(published)
}

/// Which attachment of a chat's socket list a connection holds — what its socket task hands
/// back when it closes, so a detach removes ITS socket and never one that came after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SocketAttachment(u64);

/// One socket open on a chat: the bounded queue the chat hands its frames to, which topics
/// that socket asked for, and the attachment that tells one connection from the next.
///
/// The socket's own task owns the other end ([`ChatSockets::attach`]), so a frame queued
/// here is written to that socket by that task and by nothing holding the store lock.
#[derive(Debug)]
struct OpenSocket {
    /// The frames queued for this socket, oldest first.
    frames: Sender<String>,
    /// The topics this socket is subscribed to, which is what decides whether a published
    /// frame is queued for it. Empty until the client subscribes: a socket is delivered
    /// nothing it did not ask for.
    topics: Vec<String>,
    /// Which attachment of this chat's list this socket is.
    generation: u64,
}

/// The sockets open on each chat, and the listener they are all accepted on.
///
/// A field of [`super::ComAmazonawsConnectparticipantAmazonconnectparticipantservicelambdaState`]
/// rather than a store of its own, so the sessions that say which chats exist and the sockets
/// those chats are carried on are read under ONE lock and cannot drift apart.
#[derive(Debug, Default)]
pub struct ChatSockets {
    /// Contact id -> the sockets open on that chat.
    open: HashMap<String, Vec<OpenSocket>>,
    /// How many sockets this registry has attached, which is what makes each
    /// [`SocketAttachment`] a new one.
    attachments: u64,
}

impl ChatSockets {
    /// Attach a socket to `contact_id`'s chat, answering the receiving half its own task
    /// reads frames from and the attachment its detach is matched against.
    ///
    /// `None` past [`MAX_SOCKETS_PER_SESSION`], the handshake being refused rather than an
    /// open socket severed. Sockets whose task has ended are forgotten first, so closed
    /// connections never keep a chat at its limit.
    pub fn attach(&mut self, contact_id: &str) -> Option<(SocketAttachment, Receiver<String>)> {
        let open = self.open.entry(contact_id.to_string()).or_default();
        open.retain(|socket| !socket.frames.is_closed());
        if open.len() >= MAX_SOCKETS_PER_SESSION {
            return None;
        }
        self.attachments = self.attachments.wrapping_add(1);
        let attachment = SocketAttachment(self.attachments);
        let (frames, queued) = channel(SOCKET_FRAME_DEPTH);
        open.push(OpenSocket {
            frames,
            topics: Vec::new(),
            generation: attachment.0,
        });
        Some((attachment, queued))
    }

    /// Forget the socket `attachment` names on `contact_id`'s chat, which is what its
    /// connection closing does. A no-op for an attachment this chat no longer holds.
    pub fn detach(&mut self, contact_id: &str, attachment: SocketAttachment) {
        let Some(open) = self.open.get_mut(contact_id) else {
            return;
        };
        open.retain(|socket| socket.generation != attachment.0);
        if open.is_empty() {
            self.open.remove(contact_id);
        }
    }

    /// Subscribe the socket `attachment` names to `topics`, and answer the topics it is
    /// subscribed to from now on.
    ///
    /// Only the topics this data plane publishes are taken ([`SERVED_TOPICS`]): a client is
    /// told which of the topics it asked for it will actually be delivered, rather than
    /// being acknowledged for one nothing is ever published on. A repeated subscription
    /// adds to what the socket already holds, so asking for one topic does not drop another.
    pub fn subscribe(
        &mut self,
        contact_id: &str,
        attachment: SocketAttachment,
        topics: &[String],
    ) -> Vec<String> {
        let Some(socket) = self
            .open
            .get_mut(contact_id)
            .and_then(|open| {
                open.iter_mut()
                    .find(|socket| socket.generation == attachment.0)
            })
        else {
            return Vec::new();
        };
        for topic in topics {
            if SERVED_TOPICS.contains(&topic.as_str()) && !socket.topics.contains(topic) {
                socket.topics.push(topic.clone());
            }
        }
        socket.topics.clone()
    }

    /// Hand `frame` to every socket of `contact_id`'s chat subscribed to `topic`, and answer
    /// how many were delivered.
    ///
    /// Never awaits and never blocks: a socket whose queue is full, whose task has ended, or
    /// whose frame is larger than [`MAX_SOCKET_FRAME_BYTES`] simply does not get it.
    pub fn publish(&self, contact_id: &str, topic: &str, frame: &str) -> usize {
        if frame.len() > MAX_SOCKET_FRAME_BYTES {
            return 0;
        }
        self.open
            .get(contact_id)
            .into_iter()
            .flatten()
            .filter(|socket| socket.topics.iter().any(|held| held == topic))
            .filter(|socket| socket.frames.try_send(frame.to_string()).is_ok())
            .count()
    }

    /// How many sockets are open on `contact_id`'s chat.
    #[must_use]
    pub fn open_count(&self, contact_id: &str) -> usize {
        self.open
            .get(contact_id)
            .map_or(0, |open| open.iter().filter(|socket| !socket.frames.is_closed()).count())
    }

    /// Drop every socket of `contact_id`'s chat: dropping the queue ends the task writing
    /// it, which closes the connection. What a chat ENDING does to the sockets carrying it —
    /// a chat's data plane cannot outlive the chat.
    pub fn forget(&mut self, contact_id: &str) {
        self.open.remove(contact_id);
    }

    /// Drop the sockets of every chat `held` no longer holds a session for, which is what
    /// reclaiming a session does to the sockets that carried it.
    pub fn retain_sessions<Session>(&mut self, held: &HashMap<String, Session>) {
        self.open.retain(|contact_id, _| held.contains_key(contact_id));
    }
}

/// The `aws/chat` frame one transcript `item` is delivered as: the topic, the content type
/// its content is written in, and the item itself as that content.
///
/// The content is a JSON DOCUMENT CARRIED AS TEXT, which is what `contentType`
/// ([`CHAT_FRAME_CONTENT_TYPE`]) states it is and what a chat client parses it as; it is the
/// one document this service writes for a chat item ([`chat_item_document`]).
#[must_use]
pub fn chat_item_frame(
    initial_contact_id: &str,
    item: &TranscriptItem,
    attachments: &[&Attachment],
) -> String {
    ::serde_json::json!({
        "topic": CHAT_TOPIC,
        "contentType": CHAT_FRAME_CONTENT_TYPE,
        "content": chat_item_document(initial_contact_id, item, attachments),
    })
    .to_string()
}

/// The JSON document ONE transcript `item` is reported as, wherever this service hands a chat
/// item to a reader of the conversation.
///
/// Its members are the ones a transcript `Item` reports for the same item, so what a client is
/// delivered over the socket, what a streaming endpoint of the contact is published
/// (`crate::state::chat_streaming`) and what a reader would get back from the transcript all
/// describe one chat item. The attachments are resolved from the store for the same reason the
/// transcript resolves them: an attachment's name, type and status live on the attachment and
/// not on the item.
///
/// `initial_contact_id` is the chat session's, the only member of the document that is not the
/// item's own.
#[must_use]
pub fn chat_item_document(
    initial_contact_id: &str,
    item: &TranscriptItem,
    attachments: &[&Attachment],
) -> String {
    let mut content = ::serde_json::Map::new();
    let mut put = |name: &str, value: ::serde_json::Value| {
        content.insert(name.to_string(), value);
    };
    put("AbsoluteTime", item.absolute_time.clone().into());
    if let Some(carried) = item.content.clone() {
        put("Content", carried.into());
    }
    put("ContentType", item.content_type.clone().into());
    put("Id", item.id.clone().into());
    put("Type", item.item_type.clone().into());
    put("ParticipantId", item.participant_id.clone().into());
    if let Some(name) = item.display_name.clone() {
        put("DisplayName", name.into());
    }
    put("ParticipantRole", item.participant_role.clone().into());
    put("InitialContactId", initial_contact_id.to_string().into());
    put("ContactId", item.contact_id.clone().into());
    if !attachments.is_empty() {
        put(
            "Attachments",
            attachments
                .iter()
                .map(|attachment| {
                    ::serde_json::json!({
                        "AttachmentId": attachment.id,
                        "AttachmentName": attachment.name,
                        "ContentType": attachment.content_type,
                        "Status": attachment.status,
                    })
                })
                .collect::<Vec<_>>()
                .into(),
        );
    }
    ::serde_json::Value::Object(content).to_string()
}

/// The frame a subscription is acknowledged with: the topics the socket is subscribed to
/// from now on, under the subscribe topic the client asked on.
#[must_use]
pub fn subscribe_ack(topics: &[String]) -> String {
    ::serde_json::json!({
        "topic": SUBSCRIBE_TOPIC,
        "content": {
            "status": SUBSCRIBE_SUCCESS,
            "topics": topics,
        },
    })
    .to_string()
}

/// The frame an idle socket's heartbeat is answered with.
#[must_use]
pub fn heartbeat_ack() -> String {
    ::serde_json::json!({ "topic": HEARTBEAT_TOPIC }).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An item as one of this chat's operations appends it.
    fn item(id: &str, content: &str) -> TranscriptItem {
        TranscriptItem {
            id: id.to_string(),
            absolute_time: "2019-11-08T02:41:28.172Z".to_string(),
            content: Some(content.to_string()),
            content_type: "text/plain".to_string(),
            item_type: super::super::CHAT_ITEM_TYPE_MESSAGE.to_string(),
            participant_id: "participant".to_string(),
            display_name: Some("Jane".to_string()),
            participant_role: super::super::PARTICIPANT_ROLE_CUSTOMER.to_string(),
            contact_id: "contact".to_string(),
            attachments: Vec::new(),
            receipts: Vec::new(),
            processing_status: None,
        }
    }

    #[test]
    fn a_socket_is_delivered_only_the_topics_it_subscribed_to() {
        // The rows span what the rule generalises over: a socket that asked for the topic
        // this plane publishes, one that asked for nothing, and one that asked only for a
        // topic no chat publishes.
        let cases: &[(&str, &[&str], bool)] = &[
            ("subscribed to the chat topic", &[CHAT_TOPIC], true),
            ("subscribed to nothing", &[], false),
            ("subscribed to a topic nothing publishes", &["aws/unknown"], false),
            (
                "subscribed to the chat topic beside an unserved one",
                &[CHAT_TOPIC, "aws/unknown"],
                true,
            ),
        ];
        for (case, asked, delivered) in cases {
            let mut sockets = ChatSockets::default();
            let (attachment, mut queued) = sockets
                .attach("contact")
                .unwrap_or_else(|| panic!("case {case:?}: the chat must take a socket"));
            let asked: Vec<String> = asked.iter().map(|topic| (*topic).to_string()).collect();
            let subscribed = sockets.subscribe("contact", attachment, &asked);
            assert!(
                subscribed.iter().all(|topic| SERVED_TOPICS.contains(&topic.as_str())),
                "case {case:?}: only a served topic is acknowledged, got {subscribed:?}"
            );
            let reached = sockets.publish("contact", CHAT_TOPIC, "{}");
            assert_eq!(
                reached,
                usize::from(*delivered),
                "case {case:?}: expected the frame to reach {} socket(s), got {reached}",
                usize::from(*delivered)
            );
            assert_eq!(
                queued.try_recv().is_ok(),
                *delivered,
                "case {case:?}: expected delivered={delivered}"
            );
        }
    }

    #[test]
    fn a_chat_takes_no_more_sockets_than_its_limit_and_a_closed_one_frees_its_place() {
        let mut sockets = ChatSockets::default();
        let mut held = Vec::new();
        for index in 0..MAX_SOCKETS_PER_SESSION {
            let attached = sockets.attach("contact");
            assert!(
                attached.is_some(),
                "case {index}: a chat below its limit must take another socket"
            );
            held.push(attached);
        }
        assert!(
            sockets.attach("contact").is_none(),
            "case {MAX_SOCKETS_PER_SESSION}: a chat at its limit takes no further socket"
        );
        // A socket whose task has ended does not keep the chat at its limit.
        held.pop();
        assert!(
            sockets.attach("contact").is_some(),
            "a closed socket must free its place"
        );
    }

    #[test]
    fn a_detached_socket_is_delivered_nothing_and_another_chats_socket_never_is() {
        let mut sockets = ChatSockets::default();
        let (mine, mut queued) = sockets.attach("contact").expect("a socket attaches");
        sockets.subscribe("contact", mine, &[CHAT_TOPIC.to_string()]);
        let (theirs, mut other) = sockets.attach("other-contact").expect("a socket attaches");
        sockets.subscribe("other-contact", theirs, &[CHAT_TOPIC.to_string()]);

        assert_eq!(
            sockets.publish("contact", CHAT_TOPIC, "{}"),
            1,
            "a published frame reaches the chat it was published on"
        );
        assert!(queued.try_recv().is_ok(), "this chat's socket is delivered it");
        assert!(
            other.try_recv().is_err(),
            "another chat's socket is delivered nothing"
        );

        sockets.detach("contact", mine);
        assert_eq!(
            sockets.publish("contact", CHAT_TOPIC, "{}"),
            0,
            "a detached socket is delivered nothing"
        );
        assert_eq!(
            sockets.open_count("contact"),
            0,
            "a detached socket is no longer open"
        );
    }

    #[test]
    fn a_delivered_item_carries_the_items_own_members_as_json_text() {
        let frame: ::serde_json::Value =
            ::serde_json::from_str(&chat_item_frame("initial", &item("item-1", "hello"), &[]))
                .expect("the frame is JSON");
        assert_eq!(
            frame["topic"].as_str(),
            Some(CHAT_TOPIC),
            "a delivered item carries the chat topic, got {frame}"
        );
        assert_eq!(
            frame["contentType"].as_str(),
            Some(CHAT_FRAME_CONTENT_TYPE),
            "a delivered item states its content is JSON, got {frame}"
        );
        let content: ::serde_json::Value = ::serde_json::from_str(
            frame["content"]
                .as_str()
                .unwrap_or_else(|| panic!("the content is carried as text, got {frame}")),
        )
        .expect("the content is JSON");
        for (member, expected) in [
            ("Type", super::super::CHAT_ITEM_TYPE_MESSAGE),
            ("Content", "hello"),
            ("ContentType", "text/plain"),
            ("ParticipantId", "participant"),
            ("ParticipantRole", super::super::PARTICIPANT_ROLE_CUSTOMER),
            ("ContactId", "contact"),
            ("InitialContactId", "initial"),
            ("Id", "item-1"),
        ] {
            assert_eq!(
                content[member].as_str(),
                Some(expected),
                "case {member:?}: expected {expected:?}, got {content}"
            );
        }
        assert!(
            content.get("Attachments").is_none(),
            "an item carrying no attachment reports none, got {content}"
        );
    }

    #[test]
    fn a_frame_past_the_queue_byte_bound_is_not_queued() {
        let mut sockets = ChatSockets::default();
        let (attachment, mut queued) = sockets.attach("contact").expect("a socket attaches");
        sockets.subscribe("contact", attachment, &[CHAT_TOPIC.to_string()]);
        let oversize = "x".repeat(MAX_SOCKET_FRAME_BYTES + 1);
        assert_eq!(
            sockets.publish("contact", CHAT_TOPIC, &oversize),
            0,
            "a frame past the byte bound is queued for nobody"
        );
        assert!(
            queued.try_recv().is_err(),
            "a frame past the byte bound reaches no socket"
        );
    }
}
