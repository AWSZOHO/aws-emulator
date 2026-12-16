// SPDX-License-Identifier: CC0-1.0

//! The operation input one request was read into, for the checks this service runs over a
//! request its handler has not seen yet.
//!
//! Two of them need the built input rather than the bytes — the `@pattern` the validating walk
//! could not apply ([`super::unapplied_patterns`]) and the idempotency token the front door
//! requires ([`super::idempotency_token`]) — and both read it the same way: the protocol's own
//! deserializer over the operation's own input schema, the operation's own generated input
//! type, and NOTHING claimed about a request that could not be read. That read lives here
//! once, so the number of times one request is read is visible in one place: the shared
//! collecting walk reads it for the model's violations, and this reads it again for each check
//! an operation's input gives something to check.

use aws_smithy_runtime_api::http::Request as WireRequest;
use smithy_server_runtime::{DeserializableStruct, Operation, ServerHttpProtocol};

/// `req` read into `Op`'s own input type, or `None` when it could not be read at all.
///
/// `None` covers a body outside the protocol's grammar and a request omitting a member the
/// model requires: both are refusals the model's own rules state on their own
/// ([`super::validation`]), so a check reached through this one answers nothing for them.
pub(super) fn read_input<Op: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &WireRequest,
) -> Option<Op::Input> {
    let mut deserializer = protocol.deserialize_input(req, Op::INPUT_SCHEMA).ok()?;
    let read = <Op::Input as DeserializableStruct>::deserialize(&mut *deserializer);
    // The deserializer borrows the request, and the input it built does not: dropped here so
    // the caller holds the input alone.
    drop(deserializer);
    read.ok()
}
