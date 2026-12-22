// SPDX-License-Identifier: CC0-1.0

//! The ONE handler type every resource's NATIVE-protocol plane is opened through, so the
//! core's generic connection-serving stack is compiled once for this whole tree.
//!
//! The companion of [`crate::http_plane`], for the other listener the core opens: a resource
//! whose data plane speaks its own wire protocol (a SQL or CQL port, a broker, a cache, a
//! registry, a TLS endpoint a client dials directly) hands the core a connection handler and
//! the core owns the socket, the bind interface, the TLS and the connection caps. That call
//! is GENERIC over the handler's type, so the accept loop, the handshake and the per-connection
//! future it builds are compiled afresh for every distinct handler type — and one binary links
//! every service crate of this workspace and has to stay inside the link budget the merge gate
//! measures. The handler trait is object-safe, so every plane can hand the core the SAME type
//! and keep its own handler behind it.
//!
//! Nothing new calls `Listeners::tcp` or `Listeners::tcp_plaintext` directly — call this
//! module, so the copy stays one.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

/// Open a native-protocol listener whose connections the CORE terminates TLS on before
/// `handler` sees them ([`::emulator_server::Listeners::tcp`]).
pub async fn open_tcp(
    listeners: &::emulator_server::Listeners,
    handler: Arc<dyn ::emulator_server::NativeHandler>,
) -> Result<::emulator_server::ResourceListener, ::emulator_server::SurfaceError> {
    listeners.tcp(SharedNativeHandler(handler)).await
}

/// Open a native-protocol listener that hands `handler` the RAW connection, for a protocol
/// that negotiates encryption in band ([`::emulator_server::Listeners::tcp_plaintext`]).
pub async fn open_tcp_plaintext(
    listeners: &::emulator_server::Listeners,
    handler: Arc<dyn ::emulator_server::NativeHandler>,
) -> Result<::emulator_server::ResourceListener, ::emulator_server::SurfaceError> {
    listeners.tcp_plaintext(SharedNativeHandler(handler)).await
}

/// The one handler type the core's connection-serving stack is instantiated for in this tree:
/// it holds the caller's own handler behind a pointer and serves every connection with it.
///
/// Private, because what a caller needs is [`open_tcp`] or [`open_tcp_plaintext`]: a second
/// public wrapper would be a second type to instantiate that stack for, which is the cost this
/// module exists to avoid.
struct SharedNativeHandler(Arc<dyn ::emulator_server::NativeHandler>);

impl ::emulator_server::NativeHandler for SharedNativeHandler {
    fn serve(
        &self,
        conn: ::emulator_server::ListenerConn,
    ) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        self.0.serve(conn)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::emulator_server::NativeHandler as _;

    /// A handler that records the connection it was handed, so what the shared wrapper
    /// forwards is observable.
    struct Counting(Arc<::std::sync::atomic::AtomicUsize>);

    impl ::emulator_server::NativeHandler for Counting {
        fn serve(
            &self,
            _conn: ::emulator_server::ListenerConn,
        ) -> Pin<Box<dyn Future<Output = ()> + Send>> {
            self.0.fetch_add(1, ::std::sync::atomic::Ordering::SeqCst);
            Box::pin(async {})
        }
    }

    /// RULE: the one handler type the core's connection stack is instantiated for serves every
    /// connection with the handler BEHIND it — it answers none itself — so sharing it changes
    /// nothing about what a plane serves.
    #[tokio::test]
    async fn the_shared_handler_serves_every_connection_with_the_handler_behind_it() {
        // The rows span what a plane varies: how many connections arrive before the handler
        // is asked about them.
        for (case, connections) in [("one connection", 1_usize), ("several connections", 4)] {
            let served = Arc::new(::std::sync::atomic::AtomicUsize::new(0));
            let shared = SharedNativeHandler(Arc::new(Counting(Arc::clone(&served))));
            for _ in 0..connections {
                shared.serve(Box::new(::tokio::io::empty())).await;
            }
            let counted = served.load(::std::sync::atomic::Ordering::SeqCst);
            assert_eq!(
                counted, connections,
                "case {case:?}: expected the handler behind it to serve {connections}, got \
                 {counted}"
            );
        }
    }
}
