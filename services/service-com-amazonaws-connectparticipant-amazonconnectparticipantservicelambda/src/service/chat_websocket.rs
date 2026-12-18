// SPDX-License-Identifier: CC0-1.0

//! The SOCKET a chat is carried on: the RFC 6455 opening handshake this data plane
//! completes, the topics a client subscribes to over it, and the chat items it is then
//! delivered.
//!
//! A chat's data plane cannot be served through the emulator's front door: that door serves
//! ONE buffered request per call, and the seams a service is given take an already-buffered
//! request and return a buffered response, so nothing there can switch a connection to
//! another protocol and carry frames over it. What a chat client needs is a socket, which
//! the core lends a service for a resource with a native protocol
//! ([`crate::state::chat_socket`] opens it and owns its lifetime, and the `Websocket$Url`
//! this service and `StartChatContact` report names it).
//!
//! # What this module does with a connection, in order
//!
//! 1. ENCRYPTION, negotiated in band: the connection's first byte says whether the client
//!    dialled `wss://` or `ws://`, and the TLS half is the core's own server
//!    ([`::service_common::in_band_tls`]), so this crate never touches a key or a
//!    certificate.
//! 2. The HANDSHAKE, decided from this service's own store: the URL carries the chat's
//!    CONNECTION TOKEN in its query string, so the handshake authenticates the same way
//!    every modelled call of this service does — the token resolves the chat it joins, and
//!    one that authenticates nobody is refused 403 with the sentence that refusal carries
//!    ([`crate::state::ComAmazonawsConnectparticipantAmazonconnectparticipantservicelambdaState::connection_token_denial`]).
//!    A handshake to any other path is refused 404, and one a browser made cross-site 403.
//!    The implementation derives `Sec-WebSocket-Accept` and writes the `101` or the refusal
//!    itself; nothing about the protocol is written here.
//! 3. The SUBSCRIPTION: a client asks for topics with an `aws/subscribe` frame and is
//!    acknowledged the topics it is subscribed to from then on. A socket is delivered
//!    nothing it did not ask for.
//! 4. The FRAMES: every item appended to this chat's transcript is pushed to the sockets
//!    subscribed to the chat topic — the chat's own items, published where they are appended
//!    (`crate::state::…::publish_chat_item`) and written to this socket by the task below.
//! 5. The CLOSE, which detaches the socket: from then on the chat has one fewer socket, and
//!    a chat that ENDS drops its sockets, which closes them here.
//!
//! Every decision is read from this service's own store under one lock, and a frame is
//! handed to a socket's bounded queue without ever awaiting
//! ([`crate::state::ChatSockets`]), so one client that has stopped reading cannot stall
//! another's frame or the store.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};

use ::emulator_server::{ListenerConn, NativeHandler, TlsUpgrader};
use ::futures_util::{SinkExt as _, StreamExt as _};
use ::tokio::io::{AsyncRead, AsyncWrite};
use ::tokio::sync::mpsc::Receiver;
use ::tokio_tungstenite::tungstenite::handshake::server::{
    ErrorResponse, Request as HandshakeRequest, Response as HandshakeResponse,
};
use ::tokio_tungstenite::tungstenite::Message;

use crate::state::ComAmazonawsConnectparticipantAmazonconnectparticipantservicelambdaState as ServiceStore;
use crate::state::{SocketAttachment, CHAT_SOCKET_PATH, CONNECTION_TOKEN_PARAMETER};

/// The member a client names the frame's topic in, and the one every frame this plane
/// writes names its own topic in.
const TOPIC_MEMBER: &str = "topic";

/// The member a subscribe frame carries its request in.
const CONTENT_MEMBER: &str = "content";

/// The member a subscribe frame lists the topics it asks for in.
const TOPICS_MEMBER: &str = "topics";

/// The largest MESSAGE this data plane reads FROM a client, in bytes.
///
/// Not an AWS quota — a chosen bound. A client of this socket sends subscriptions and
/// heartbeats, which are small; it never sends a chat message, because a message is sent
/// with the modelled `SendMessage` call. The ceiling is stated so the bytes one connection
/// buffers are citable rather than left to the implementation's default.
const MAX_MESSAGE_BYTES: usize = 16 * 1024;

/// The largest FRAME one such message may arrive in; a message may span several.
const MAX_FRAME_BYTES: usize = MAX_MESSAGE_BYTES;

/// How many bytes may wait on the WRITE side of one socket before the implementation stops
/// buffering: the frames one socket's queue already holds
/// ([`crate::state::SOCKET_FRAME_DEPTH`]) times the largest frame it takes
/// ([`crate::state::MAX_SOCKET_FRAME_BYTES`]), so a client that stops reading cannot pin
/// more than the queue it is already bounded by.
const MAX_WRITE_BUFFER_BYTES: usize =
    crate::state::SOCKET_FRAME_DEPTH * crate::state::MAX_SOCKET_FRAME_BYTES;

/// The explicit size bounds every socket of this data plane is read and written under; see
/// the constants above.
fn socket_limits() -> ::tokio_tungstenite::tungstenite::protocol::WebSocketConfig {
    ::tokio_tungstenite::tungstenite::protocol::WebSocketConfig::default()
        .max_message_size(Some(MAX_MESSAGE_BYTES))
        .max_frame_size(Some(MAX_FRAME_BYTES))
        .write_buffer_size(0)
        .max_write_buffer_size(MAX_WRITE_BUFFER_BYTES)
}

/// The handler the core hands each connection accepted on the chat socket.
///
/// It carries the shared store — so every connection reads the same chat sessions the
/// modelled operations write — and the core's TLS server, for a client that dialled `wss://`.
pub struct ChatSocket {
    state: ::engine::ServiceState<ServiceStore>,
    upgrader: Option<TlsUpgrader>,
}

impl ChatSocket {
    /// The socket handler over `state`, with the core's TLS server for the `wss://` half of
    /// the published address.
    #[must_use]
    pub fn new(
        state: ::engine::ServiceState<ServiceStore>,
        upgrader: Option<TlsUpgrader>,
    ) -> Self {
        Self { state, upgrader }
    }
}

impl NativeHandler for ChatSocket {
    /// One call per accepted connection. The handles are cloned into the connection's own
    /// future, which is what the core's `'static` handler contract asks for.
    fn serve(&self, conn: ListenerConn) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        let state = self.state.clone();
        let upgrader = self.upgrader.clone();
        Box::pin(async move {
            serve_connection(state, upgrader, conn).await;
        })
    }
}

/// How a handshake this endpoint does not complete is answered: an HTTP status and the
/// sentence the client reads with it.
#[derive(Debug, Clone)]
struct Refusal {
    /// The HTTP status the handshake is refused with.
    status: u16,
    /// The sentence the client reads with it.
    message: String,
}

impl Refusal {
    /// The refusal as the RFC 6455 implementation writes it. A status the `http` crate
    /// cannot build is answered as the internal failure it is.
    fn rendered(&self) -> ErrorResponse {
        ::http::Response::builder()
            .status(self.status)
            .header("content-type", "application/json")
            .body(Some(
                ::serde_json::json!({ "message": self.message }).to_string(),
            ))
            .unwrap_or_else(|_| {
                ::http::Response::builder()
                    .status(500)
                    .body(None)
                    .expect("500 with no body builds")
            })
    }
}

/// What a handshake to a path this socket does not serve is answered with. The socket
/// carries one chat data plane and nothing else, so every other path names nothing here.
const NO_SUCH_PATH: &str = "The requested resource was not found.";

/// What a handshake a browser made from another site is answered with.
const CROSS_SITE: &str = "This endpoint does not serve cross-site requests.";

/// What a handshake a chat can take no further socket for is answered with.
const CHAT_FULL: &str = "This participant already holds its open-connection limit.";

/// Serve one accepted connection: negotiate encryption, decide the handshake, complete (or
/// refuse) it, attach the socket to its chat, then carry frames until either side closes.
// The handshake callback's `Err` is the REFUSAL RESPONSE the WebSocket implementation writes
// (`http::Response<Option<String>>`), which is that dependency's own signature and is large
// by the `http` crate's measure. Boxing it is not available: the callback's type is the one
// `accept_hdr_async_with_config` takes.
#[allow(clippy::result_large_err)]
async fn serve_connection(
    state: ::engine::ServiceState<ServiceStore>,
    upgrader: Option<TlsUpgrader>,
    conn: ListenerConn,
) {
    let Some(conn) = ::service_common::in_band_tls::negotiated(conn, upgrader).await else {
        return;
    };
    // The decision is a read of this service's own store, so it is made inside the
    // handshake callback the implementation calls with the request it parsed: nothing here
    // has to read or replay the handshake's bytes.
    let decided: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let deciding = Arc::clone(&decided);
    let deciding_state = state.clone();
    let decide = move |request: &HandshakeRequest,
                       response: HandshakeResponse|
     -> Result<HandshakeResponse, ErrorResponse> {
        match admission(&deciding_state, request) {
            Ok(contact_id) => {
                *deciding.lock().unwrap_or_else(PoisonError::into_inner) = Some(contact_id);
                Ok(response)
            }
            Err(refusal) => {
                ::tracing::debug!(
                    status = refusal.status,
                    message = refusal.message,
                    "refusing a chat WebSocket handshake"
                );
                Err(refusal.rendered())
            }
        }
    };
    let socket = match ::tokio_tungstenite::accept_hdr_async_with_config(
        conn,
        decide,
        Some(socket_limits()),
    )
    .await
    {
        Ok(socket) => socket,
        Err(error) => {
            // Either the refusal above (already written to the client by the handshake) or
            // a client that did not complete the handshake at all.
            ::tracing::debug!(%error, "a chat WebSocket handshake was not completed");
            return;
        }
    };
    let admitted = decided
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    let Some(contact_id) = admitted else {
        return;
    };

    // The socket EXISTS on the chat from here: its queue is the one every item published on
    // that chat is handed to, and the task below is what writes that queue to this
    // connection. The attachment it is held under is what its detach below is matched
    // against, so a socket that closes cannot evict another.
    let attached = state.lock().chat_sockets.attach(&contact_id);
    let Some((attachment, queued)) = attached else {
        // The chat filled up between the handshake and here, or its session was reclaimed.
        ::tracing::debug!(%contact_id, "a chat socket could not be attached to its chat");
        return;
    };
    ::tracing::info!(%contact_id, "a chat participant's socket is connected");

    carry_frames(&state, &contact_id, attachment, socket, queued).await;

    state.lock().chat_sockets.detach(&contact_id, attachment);
    ::tracing::info!(%contact_id, "a chat participant's socket is disconnected");
}

/// Whether this opening handshake is completed, and for which chat: the contact whose
/// session the connection token it carries authenticates.
///
/// The browser check the core applies to every request on one of its own listeners is
/// applied first, because an RFC 6455 handshake is a request a page can make to a loopback
/// port without a CORS preflight.
fn admission(
    state: &::engine::ServiceState<ServiceStore>,
    request: &HandshakeRequest,
) -> Result<String, Refusal> {
    let header = |name: &str| {
        request
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
    };
    let authority = header(::http::header::HOST.as_str()).unwrap_or_default();
    if let ::emulator_server::BrowserVerdict::Forbid(reason) =
        ::service_common::data_plane_addressing::self_origin_handshake_verdict(
            header("origin"),
            header("sec-fetch-site"),
            authority,
        )
    {
        ::tracing::info!(%reason, "refusing a chat handshake a browser made cross-site");
        return Err(Refusal {
            status: 403,
            message: CROSS_SITE.to_string(),
        });
    }

    // The published URL names ONE path; a handshake to any other names nothing this socket
    // serves.
    if request.uri().path() != CHAT_SOCKET_PATH {
        return Err(Refusal {
            status: 404,
            message: NO_SUCH_PATH.to_string(),
        });
    }

    let presented =
        query_parameter(request.uri().query().unwrap_or_default(), CONNECTION_TOKEN_PARAMETER)
            .unwrap_or_default();
    let now = ::std::time::SystemTime::now();
    let store = state.lock();
    // The same credential every modelled call of this service authenticates with, resolved
    // the same way and refused in the same words.
    let Some(session) = store.session_for_connection_token(&presented, now) else {
        return Err(Refusal {
            status: 403,
            message: store.connection_token_denial(&presented).to_string(),
        });
    };
    let contact_id = session.contact_id.clone();
    // Whether the chat can carry another socket at all is decided here, so a client is
    // refused by the handshake rather than admitted and then dropped.
    if store.chat_sockets.open_count(&contact_id) >= crate::state::MAX_SOCKETS_PER_SESSION {
        return Err(Refusal {
            status: 403,
            message: CHAT_FULL.to_string(),
        });
    }
    Ok(contact_id)
}

/// The value of the query parameter `name`, percent-decoded by the framework's own query
/// reader (`aws_smithy_schema_server::query::parse_form_urlencoded`, the decoder its query
/// protocols use), or `None` when the query carries no such parameter or an empty one.
///
/// The name is matched case-insensitively, as a client that re-writes a URL may re-case it.
fn query_parameter(query: &str, name: &str) -> Option<String> {
    ::aws_smithy_schema_server::query::parse_form_urlencoded(query.as_bytes())
        .into_iter()
        .find(|(parameter, value)| parameter.eq_ignore_ascii_case(name) && !value.is_empty())
        .map(|(_, value)| value)
}

/// Carry one established connection: write every frame published for this socket, answer
/// every frame the client sends, and end when either side closes.
async fn carry_frames<S>(
    state: &::engine::ServiceState<ServiceStore>,
    contact_id: &str,
    attachment: SocketAttachment,
    socket: ::tokio_tungstenite::WebSocketStream<S>,
    mut queued: Receiver<String>,
) where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (mut outgoing, mut incoming) = socket.split();
    loop {
        ::tokio::select! {
            published = queued.recv() => {
                // `None` is the chat dropping this socket: its session was reclaimed or the
                // chat ended, and a chat's data plane does not outlive it.
                let Some(frame) = published else { break };
                if outgoing.send(Message::Text(frame.into())).await.is_err() {
                    break;
                }
            }
            sent = incoming.next() => {
                let Some(Ok(frame)) = sent else { break };
                let body = match frame {
                    Message::Text(text) => text.as_str().to_string(),
                    Message::Binary(bytes) => match String::from_utf8(bytes.to_vec()) {
                        Ok(text) => text,
                        // A frame of this plane is JSON; bytes that are not text name no
                        // topic and ask for nothing.
                        Err(_) => continue,
                    },
                    Message::Close(_) => break,
                    // Ping, Pong and Frame are the protocol's own: the implementation
                    // answers a ping itself and nothing of this plane is carried in one.
                    _ => continue,
                };
                let Some(answer) = answered(state, contact_id, attachment, &body) else {
                    continue;
                };
                if outgoing.send(Message::Text(answer.into())).await.is_err() {
                    break;
                }
            }
        }
    }
}

/// What this plane answers the frame `body` a client sent, or `None` for one it answers
/// nothing to.
///
/// Two frames a client sends: the SUBSCRIPTION, which records the topics this socket is to
/// be delivered and is acknowledged with them, and the HEARTBEAT an idle client keeps the
/// connection alive with, which is answered with itself. A frame that is not JSON, or names
/// another topic, asks for nothing.
fn answered(
    state: &::engine::ServiceState<ServiceStore>,
    contact_id: &str,
    attachment: SocketAttachment,
    body: &str,
) -> Option<String> {
    let frame: ::serde_json::Value = ::serde_json::from_str(body).ok()?;
    let topic = frame.get(TOPIC_MEMBER)?.as_str()?;
    if topic == crate::state::HEARTBEAT_TOPIC {
        return Some(crate::state::heartbeat_ack());
    }
    if topic != crate::state::SUBSCRIBE_TOPIC {
        ::tracing::debug!(%contact_id, %topic, "a chat socket frame named no topic this plane serves");
        return None;
    }
    let asked: Vec<String> = frame
        .get(CONTENT_MEMBER)
        .and_then(|content| content.get(TOPICS_MEMBER))
        .and_then(::serde_json::Value::as_array)
        .map(|topics| {
            topics
                .iter()
                .filter_map(|topic| topic.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let subscribed = state
        .lock()
        .chat_sockets
        .subscribe(contact_id, attachment, &asked);
    Some(crate::state::subscribe_ack(&subscribed))
}
