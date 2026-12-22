// SPDX-License-Identifier: CC0-1.0

//! The ONE handler type every resource's HTTP plane is opened through, so the core's generic
//! HTTP serving stack is compiled once for this whole tree.
//!
//! A service whose resource has an HTTP data plane of its own opens it through the core
//! (`engine.listeners().http(..)`, which owns the socket, the bind interface and the TLS) and
//! writes only the handler. That call is GENERIC over the handler's type, and the stack it
//! builds around one — the router, the service wrapper, the per-request future — is compiled
//! afresh for every distinct handler type. One binary links every service crate of this
//! workspace and has to stay inside the link budget the merge gate measures, so a per-service
//! copy of that stack is a cost no service needs to pay: the handler trait is object-safe, so
//! every plane can hand the core the SAME type and keep its own handler behind it.
//!
//! [`open_http`] is that one call. A caller passes its handler as `Arc<dyn HttpHandler>` and
//! gets back the core's listener handle unchanged — the socket, the bind interface, the TLS,
//! the browser checks and the caps are all still the core's, and the handler still answers
//! every request itself.
//!
//! What this one type adds, because it is the one place every such plane's request passes
//! through: PANIC CONTAINMENT. The core's own front door drives a request's whole response
//! future through [`::emulator_server::contain_panics`], and a resource's own listener has to
//! do the same or a single request that panics anywhere behind that address takes the
//! connection with it instead of reading the protocol-shaped `500 InternalFailure`. The
//! listener, the connection and the process survive, and the next request is served normally.
//!
//! Nothing new calls `Listeners::http` directly — call this module, so the copy stays one.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

/// Open the HTTP listener a resource's data plane is served on, with `handler` answering
/// every request the core accepts.
///
/// The arguments and the answer are the core's own
/// ([`::emulator_server::Listeners::http`]): `policy` is the operator-resolved browser check,
/// and the returned handle keeps the port open for as long as it is held — dropping it closes
/// the port and severs what is in flight.
pub async fn open_http(
    listeners: &::emulator_server::Listeners,
    handler: Arc<dyn ::emulator_server::HttpHandler>,
    policy: ::emulator_server::HttpPolicy,
) -> Result<::emulator_server::ResourceListener, ::emulator_server::SurfaceError> {
    listeners.http(SharedHttpHandler(handler), policy).await
}

/// The one handler type the core's HTTP stack is instantiated for in this tree: it holds the
/// caller's own handler behind a pointer, forwards every request to it, and CONTAINS a panic
/// raised anywhere behind it ([`::emulator_server::contain_panics`]) so one request cannot
/// take the connection, the listener or the process down.
///
/// Private, because what a caller needs is [`open_http`]: a second public wrapper would be a
/// second type to instantiate that stack for, which is the cost this module exists to avoid.
struct SharedHttpHandler(Arc<dyn ::emulator_server::HttpHandler>);

impl ::emulator_server::HttpHandler for SharedHttpHandler {
    fn handle(
        &self,
        req: ::http::Request<Vec<u8>>,
    ) -> Pin<Box<dyn Future<Output = ::http::Response<Vec<u8>>> + Send>> {
        // The facts are read BEFORE the request is handed on, because they are what a
        // contained panic is reported and answered with.
        let facts = ::emulator_server::RequestFacts::from_request(&req);
        let answering = self.0.handle(req);
        Box::pin(::emulator_server::contain_panics(facts, answering))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::emulator_server::HttpHandler as _;

    /// A handler that answers with its own name and the path it was asked for, so what the
    /// shared wrapper forwards is visible in the answer.
    struct Named(&'static str, u16);

    impl ::emulator_server::HttpHandler for Named {
        fn handle(
            &self,
            req: ::http::Request<Vec<u8>>,
        ) -> Pin<Box<dyn Future<Output = ::http::Response<Vec<u8>>> + Send>> {
            let answered = format!("{} {} {}", self.0, req.method(), req.uri().path());
            let status = self.1;
            Box::pin(async move {
                ::http::Response::builder()
                    .status(status)
                    .body(answered.into_bytes())
                    .unwrap_or_else(|_| ::http::Response::new(Vec::new()))
            })
        }
    }

    /// RULE: the one handler type the core's HTTP stack is instantiated for answers with
    /// exactly what the handler BEHIND it answered — it adds no status, header or byte of its
    /// own — so sharing it changes nothing about what a plane serves.
    #[tokio::test]
    async fn the_shared_handler_answers_with_what_the_handler_behind_it_answered() {
        // The rows span what a plane varies: which handler is behind the wrapper, the status
        // it answers, and the request it is asked.
        let rows: &[(&str, Named, &str, &str)] = &[
            ("a plane answering a read", Named("first", 200), "GET", "/versions"),
            (
                "another plane, another status and path",
                Named("second", 404),
                "POST",
                "/info/gem",
            ),
        ];
        for (case, handler, method, path) in rows {
            let expected_status = handler.1;
            let expected_body = format!("{} {method} {path}", handler.0).into_bytes();
            let shared = SharedHttpHandler(Arc::new(Named(handler.0, handler.1)));
            let request = ::http::Request::builder()
                .method(*method)
                .uri(*path)
                .body(Vec::new())
                .expect("the request is well formed");
            let answered = shared.handle(request).await;
            assert_eq!(
                answered.status().as_u16(),
                expected_status,
                "case {case:?}: expected the handler's own status {expected_status}, got {}",
                answered.status()
            );
            assert_eq!(
                answered.body(),
                &expected_body,
                "case {case:?}: expected the handler's own answer {:?}, got {:?}",
                String::from_utf8_lossy(&expected_body),
                String::from_utf8_lossy(answered.body())
            );
        }
    }

    /// A handler whose request path decides whether it panics, so the containment the shared
    /// handler adds is observable from the answer alone.
    struct Panicking;

    impl ::emulator_server::HttpHandler for Panicking {
        fn handle(
            &self,
            req: ::http::Request<Vec<u8>>,
        ) -> Pin<Box<dyn Future<Output = ::http::Response<Vec<u8>>> + Send>> {
            let panics = req.uri().path() == "/panics";
            Box::pin(async move {
                assert!(!panics, "this handler panics on the /panics route");
                ::http::Response::new(b"served".to_vec())
            })
        }
    }

    /// RULE: a request that panics anywhere behind a resource's own address is answered the
    /// protocol-shaped internal failure rather than taking the connection with it, and the
    /// listener keeps serving the next request.
    #[tokio::test]
    async fn a_request_that_panics_is_answered_rather_than_taking_the_connection() {
        let shared = SharedHttpHandler(Arc::new(Panicking));
        // (case, the path asked for, the status it must answer)
        let rows: &[(&str, &str, u16)] = &[
            ("a request the handler serves", "/served", 200),
            ("a request the handler panics on", "/panics", 500),
            ("the next request after the panic", "/served", 200),
        ];
        for (case, path, expected) in rows {
            let request = ::http::Request::builder()
                .method("GET")
                .uri(*path)
                .body(Vec::new())
                .expect("the request is well formed");
            let answered = shared.handle(request).await;
            assert_eq!(
                answered.status().as_u16(),
                *expected,
                "case {case:?}: expected HTTP {expected}, got {} with body {:?}",
                answered.status(),
                String::from_utf8_lossy(answered.body())
            );
        }
    }
}
