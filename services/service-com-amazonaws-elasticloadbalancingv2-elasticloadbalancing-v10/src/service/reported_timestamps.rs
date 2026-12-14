// SPDX-License-Identifier: CC0-1.0

//! The PRECISION an instant leaves this service at: ISO 8601 UTC with exactly three
//! fractional-second digits.
//!
//! # The rule
//!
//! Elastic Load Balancing renders every timestamp member of a response — the instant a load
//! balancer was created, the instant a capacity reservation was last written — as the
//! fixed-width millisecond form `YYYY-MM-DDTHH:MM:SS.mmmZ`: three fractional digits, always
//! three, and the `Z` zone. The instant itself is whatever the clock read; its WIDTH on the
//! wire is a property of the service's rendering and is the same for every member and every
//! operation.
//!
//! # The gap this closes
//!
//! The model declares no `@timestampFormat` on any of those members
//! (`smithy_query(query="shape",shape="LoadBalancer")`), so the framework renders them in the
//! query protocols' default `date-time` form, which it writes by handing the value to
//! `aws_smithy_types`' own RFC-3339 formatter
//! (`vendor/smithy-schema-server/src/xml.rs`'s `write_timestamp`). That formatter prints
//! whatever fractional precision the value carries with its trailing zeros removed, so one
//! instant reads `…:47.88037Z`, the next `…:47.4Z` and an instant that landed on a whole
//! second carries no fraction at all. A client comparing, sorting or re-parsing the text — and
//! any date parser that expects the fixed-width millisecond form — is handed a value no
//! Elastic Load Balancing response carries.
//!
//! Nothing of that rendering is written here: the WIDTH this service answers is stated by
//! serving its operations through the shared wrapper that applies one
//! ([`service_common::query_millisecond_timestamps`], the sibling of the shared wrapper that
//! renders a floating-point member), whose own documentation carries the serializer seam, the
//! depth it reaches and what it leaves to the framework.
//!
//! # Which operations
//!
//! EVERY modelled operation, through the one table that already constructs them
//! ([`super::management_events::audited_table`]): the rendering belongs to the service, so an
//! operation that reports an instant today and one that reports a new member tomorrow render
//! it alike. An operation whose response carries no timestamp pays nothing for it — the walk
//! reaches no timestamp leaf. No modelled ERROR shape of this model carries a timestamp
//! member (every one of them carries a `Message` alone), so the success path the wrapper
//! rewrites is every response of this service that reports an instant.
//!
//! The wrapper sits OUTSIDE the audit recorder, so what a management event records stays the
//! operation's own output and only the bytes the caller receives are rendered here.

use service_common::query_millisecond_timestamps::{
    at_millisecond_precision, FixedWidthTimestampsOperation,
};
use smithy_server_runtime::{Operation, PreDispatchProtocol};

/// Serve `operation` — already constructed, and already behind the audit recorder — with
/// every instant of its response reported in the millisecond form this service reports one
/// in, and its pre-dispatch failures rendered in `envelope`.
pub(crate) fn in_this_services_precision<O: Operation>(
    operation: O,
    envelope: PreDispatchProtocol<'static>,
) -> FixedWidthTimestampsOperation<O> {
    at_millisecond_precision(operation, envelope)
}
