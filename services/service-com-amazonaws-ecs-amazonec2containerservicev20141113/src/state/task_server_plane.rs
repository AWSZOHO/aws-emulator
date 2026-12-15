// SPDX-License-Identifier: CC0-1.0

//! The SERVER of one container, as a CLIENT RUNNING INSIDE THIS PROCESS opens a connection to
//! it: the address it is dialled at, and what the security groups on the task's own interface do
//! to that connection.
//!
//! # The rule this module implements
//!
//! A task of the `awsvpc` network mode "is allocated its own elastic network interface"
//! (`RegisterTaskDefinition$networkMode`) with the launch's security groups, and "containers that
//! belong to the same task can communicate over the `localhost` interface": so the server a
//! container's program started answers at that interface's private address, and whether a packet
//! from somewhere else ARRIVES there is decided by the inbound rules of the groups on that
//! interface alone — "all rules are permissive", and a packet no rule names is DROPPED rather
//! than refused ([`super::task_reachability`], where that rule and its reading live).
//!
//! That is the same rule the HTTP CLIENT of a container's own session is held to
//! ([`super::container_http_client`]). What is DIFFERENT here is the client: a program of a
//! container that opens a CONNECTION itself — the standard library's own HTTP client inside a
//! guest program ([`super::container_python`]), the client library a function's deployment
//! package ships — reaches a destination by dialling it, not by invoking a command. Such a
//! client is served in this process ([`::service_common::dialable_data_planes`]): the connection
//! it opens is a pipe whose other end is served HERE, and what answers on it is the very server
//! the container published ([`::service_common::served_http_addresses`]) — so one server answers
//! one way however the client reached it.
//!
//! # What a connection is answered with
//!
//! * A connection the destination's own security groups ADMIT is served HTTP/1.1 over the pipe,
//!   with each request answered by the container's own server — the status, the media type and
//!   the document that server computes for that path, which for a static server is the file the
//!   container's program wrote there and for a program's own server is what its handler
//!   computed.
//! * A connection no rule of those groups names is DROPPED: nothing is written back and nothing
//!   is closed, so the client is left waiting for an answer that never comes, exactly as the
//!   command-line client of a container's session reports a request that timed out rather than a
//!   connection something refused. The pipe is held, unanswered, for as long as this emulator
//!   holds one ([`DROPPED_CONNECTION_HELD`]) and then let go.
//! * A client this emulator can read NO SOURCE ADDRESS for is one no rule can be read for
//!   either, so it is dropped too: the groups are the one control over who reaches a task, and a
//!   packet whose source is unknown is admitted by no rule of them.
//!
//! # Bounds
//!
//! Every bound is this emulator's: how many bytes of a request one connection carries
//! ([`MAX_REQUEST_BYTES`]), how long one request may take from its first byte to its answer, and
//! how long an unanswered connection is held. The CORE's own ceilings are what those are read
//! from ([`::emulator_server::listener_caps`]), so a connection opened in process is held to
//! what a connection on a socket of this emulator is.

use ::std::future::Future;
use ::std::net::SocketAddr;
use ::std::pin::Pin;
use ::std::sync::Arc;
use ::std::time::Duration;

use ::emulator_server::{listener_caps, ListenerConn};
use ::service_common::dialable_data_planes::{DialablePlane, DialablePlanes, OpenedPlanes};
use ::service_common::served_http_addresses::{
    AddressAnswer, ServedAddressHandle, ServedAddresses,
};

use super::task_reachability::{Reach, TaskNetwork};

/// How long a connection the destination's security groups DROP is held without an answer.
///
/// THIS NUMBER IS THE EMULATOR'S: a dropped packet is unanswered rather than refused, so the
/// client has to be left WAITING — a connection closed straight away would tell it something a
/// filtered destination never tells it. It is held for a span above the timeout a probe states
/// for itself and then let go, so no connection of a client that has stopped waiting is kept by
/// this process.
const DROPPED_CONNECTION_HELD: Duration = Duration::from_secs(30);

/// How many bytes of ONE request this address reads: the core's own per-connection ceiling, so a
/// connection opened in process carries what one on a socket of this emulator carries.
fn max_request_bytes() -> usize {
    usize::try_from(listener_caps::MAX_BYTES_PER_CONN).unwrap_or(usize::MAX)
}

/// How long one request on this address may take, from its first field byte to the answer: the
/// core's own HTTP request deadline.
fn request_deadline() -> Duration {
    Duration::from_secs(listener_caps::HTTP_REQUEST_DEADLINE_SECS)
}

/// One container port a container is LISTENING on, as the records that make it reachable hold it.
///
/// Dropping it is that server STOPPING: both records go — the one a service that sends the task
/// traffic reads ([`::service_common::served_http_addresses`]) and the one an in-process client
/// dials ([`::service_common::dialable_data_planes`]) — so a container whose session has ended
/// leaves nothing listening at its task's address.
#[derive(Debug)]
pub struct ListeningAt {
    /// The record whatever sends this task traffic reads the server out of.
    #[allow(dead_code)]
    published: ServedAddressHandle,
    /// The record an in-process client dials the server at, and `None` on an engine that vends
    /// none — where such a client reaches nothing, exactly as it did before the address was
    /// recorded.
    #[allow(dead_code)]
    dialable: Option<OpenedPlanes>,
}

impl ListeningAt {
    /// The server `published` is the record of, also DIALABLE at `address` on `port` for a client
    /// running in this process — recorded in `planes`, the register such a client resolves an
    /// address through, and gated by `network`, the account's own, which decides whether a
    /// connection from one address arrives at another.
    ///
    /// A session given no register records no dialable address: such a server is reached by
    /// whatever sends the task traffic and by nothing opening a connection in this process.
    #[must_use]
    pub(super) fn dialable_in_process(
        published: ServedAddressHandle,
        addresses: &ServedAddresses,
        planes: Option<&DialablePlanes>,
        network: Option<&TaskNetwork>,
        address: &str,
        port: i32,
    ) -> Self {
        let dialable = planes.map(|planes| {
            let plane: Arc<dyn DialablePlane> = Arc::new(TaskServerPlane {
                addresses: addresses.clone(),
                network: network.cloned(),
                address: address.to_string(),
                port,
            });
            planes.opening(
                [::service_common::data_plane_addressing::host_port_authority(
                    address,
                    u16::try_from(port).unwrap_or_default(),
                )],
                SIGNING_NAME,
                &plane,
            )
        });
        Self {
            published,
            dialable,
        }
    }
}

/// The SigV4 signing name of this service, which is what the register of dialable planes records
/// as the service answering at an address it holds ([`DialablePlanes::opening`]).
const SIGNING_NAME: &str = "ecs";

/// The server of one container at one address, as an in-process client dials it.
struct TaskServerPlane {
    /// The records the server itself is read out of, so what answers a dialled connection is the
    /// very server the container published.
    addresses: ServedAddresses,
    /// The account's own network, which decides whether a connection from one address arrives at
    /// another ([`super::task_reachability`]) — `None` on an engine that vends none, where no
    /// address resolves to an interface and so no rule can be read for a packet at all.
    network: Option<TaskNetwork>,
    /// The address this server is reached at, which is the destination a rule is read for.
    address: String,
    /// The port it listens on.
    port: i32,
}

impl DialablePlane for TaskServerPlane {
    /// Open ONE connection to this container's server: the stream answered is the client end of a
    /// pipe whose other end is served here.
    ///
    /// The security groups on the DESTINATION's interface are read FIRST, from the address the
    /// client states it reaches this server from: a connection they admit is served HTTP/1.1 out
    /// of the container's own server, and one no rule names is held unanswered, which is what a
    /// dropped packet leaves a client with.
    fn dial(
        &self,
        from: Option<SocketAddr>,
    ) -> Pin<Box<dyn Future<Output = ::std::io::Result<ListenerConn>> + Send>> {
        let (client, served) = ::tokio::io::duplex(max_request_bytes().min(64 * 1024));
        let admitted = self.admits(from);
        // WHERE the connection came from, which is what the server answering it reads as the
        // client's own address ([`::service_common::served_http_addresses::ServesHttp`]): a
        // server that IS the container's own program reads it off its connection, so a program
        // written to answer or to log by source sees the workload that really reached it.
        let source = from.map(|from| from.ip().to_string());
        let addresses = self.addresses.clone();
        let address = self.address.clone();
        let port = self.port;
        Box::pin(async move {
            // The pipe's own end is served on a task of its own, exactly as a connection the
            // core accepted is: the client's reads and writes are answered while it holds the
            // stream, and dropping the stream ends the task's own.
            ::tokio::spawn(async move {
                let served: ListenerConn = Box::new(served);
                if !admitted {
                    // DROPPED: nothing is written back and nothing is closed for as long as this
                    // emulator holds the connection, so the client waits for an answer that
                    // never comes.
                    ::tokio::time::sleep(DROPPED_CONNECTION_HELD).await;
                    drop(served);
                    return;
                }
                serve_container_server(served, &addresses, &address, port, source.as_deref()).await;
            });
            Ok(Box::new(client) as ListenerConn)
        })
    }
}

impl TaskServerPlane {
    /// Whether the security groups on this server's own interface ADMIT a connection from
    /// `from` — the address the client states it reaches this server from.
    ///
    /// A client this emulator can read no source address for, and one on an engine with no
    /// network at all, is admitted by no rule: the groups are the one control over who reaches a
    /// task, so a packet whose source cannot be read is dropped rather than let through.
    fn admits(&self, from: Option<SocketAddr>) -> bool {
        let Some((network, from)) = self.network.as_ref().zip(from) else {
            return false;
        };
        network.reach(&from.ip().to_string(), &self.address, self.port) == Reach::Admitted
    }
}

/// Serve HTTP/1.1 on one dialled connection until the client closes it, answering each request
/// out of the container's own server.
///
/// HTTP/1.1 only, as this emulator's own front door offers and as a client library speaks: every
/// request is fully buffered, so nothing relies on HTTP/2 streaming. The header-read deadline and
/// the body ceiling are the CORE's, so a client that dribbles a request line cannot hold this
/// connection open for longer than one on a socket of this emulator.
async fn serve_container_server(
    served: ListenerConn,
    addresses: &ServedAddresses,
    address: &str,
    port: i32,
    from: Option<&str>,
) {
    let io = ::hyper_util::rt::TokioIo::new(served);
    let addresses = addresses.clone();
    let address = address.to_string();
    let from = from.map(str::to_string);
    let service = ::hyper::service::service_fn(move |request: ::http::Request<_>| {
        let addresses = addresses.clone();
        let address = address.clone();
        let from = from.clone();
        async move {
            let method = request.method().as_str().to_string();
            // The request TARGET as the client wrote it, which is what the server reads a path
            // out of: an origin-form target is the path itself, and an absolute-form one names
            // the authority in front of it.
            let path = request
                .uri()
                .path_and_query()
                .map_or_else(|| request.uri().path().to_string(), ToString::to_string);
            Ok::<_, ::std::convert::Infallible>(answered(addresses.serve_from(
                &address,
                port,
                &method,
                &path,
                from.as_deref(),
            )))
        }
    });
    if let Err(error) = ::hyper::server::conn::http1::Builder::new()
        .timer(::hyper_util::rt::TokioTimer::new())
        .header_read_timeout(request_deadline())
        .serve_connection(io, service)
        .await
    {
        // A connection the client dropped, or a request this emulator could not frame, ends here
        // and takes nothing else with it.
        ::tracing::debug!(
            %error,
            "a connection dialled to a container's server ended before its response"
        );
    }
}

/// The response one request is answered with: what the container's own server answered, and the
/// status a server answers for a request it has no answer for at all.
fn answered(answer: Option<AddressAnswer>) -> ::http::Response<::http_body_util::Full<::bytes::Bytes>> {
    let Some(answer) = answer else {
        // The server answered nothing for that request, which is what a connection carrying a
        // request the workload has no answer for comes to: the server is listening, so the
        // connection stands, and the request is answered as one nothing could be served for.
        return ::http::Response::builder()
            .status(::http::StatusCode::BAD_GATEWAY)
            .body(::http_body_util::Full::new(::bytes::Bytes::new()))
            .unwrap_or_default();
    };
    let mut response = ::http::Response::builder().status(
        ::http::StatusCode::from_u16(answer.status).unwrap_or(::http::StatusCode::BAD_GATEWAY),
    );
    if let Some(content_type) = answer.content_type.as_deref() {
        response = response.header(::http::header::CONTENT_TYPE, content_type);
    }
    response
        .body(::http_body_util::Full::new(::bytes::Bytes::from(
            answer.body,
        )))
        .unwrap_or_default()
}
