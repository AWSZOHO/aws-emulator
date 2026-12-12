// SPDX-License-Identifier: CC0-1.0

//! The value half of a constraint clause this service refuses a request with: the value the
//! request carried, rendered in full.
//!
//! # The rule
//!
//! A value outside a constraint the model declares is refused before any handler runs, with
//! one clause per violation — `Value '<value>' at '<member path>' failed to satisfy
//! constraint: <requirement>`. The clause is the only place the server reports the offending
//! input back, so the value between the quotes is the one the request SENT, rendered the way
//! that value renders: a string as its own bytes however long they are, and a collection as
//! its elements (`[<element>, …]`, each structure element as
//! `<ShapeName>(<member>=<value>, …)`).
//!
//! The framework's own constraint walk states neither. It renders a long value through a
//! ceiling of its own — a byte-bounded prefix plus `... [<n> bytes]` — and a collection,
//! whose `@length` is checked ON THE MEMBER before the walk descends into the elements, as a
//! size summary (`<n> items`, `<n> entries`,
//! `vendor/smithy-schema-server/src/constraints.rs`). Both are wire text AWS never emits, so
//! a caller that parses the quoted value out of the clause, or compares it with what it sent,
//! is shown a value it never submitted.
//!
//! # Where it is applied
//!
//! The walk that writes those renderings is vendored and read-only, and
//! [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) — where
//! this service words its refusals — is handed the violations ALONE, never the request they
//! were found in, so the value cannot be recovered there. It can be recovered at the one
//! layer that still holds the request: around the operation. So every operation of this
//! service is served behind the shared wrapper
//! ([`service_common::quoted_refusals::QuotedRefusals`]), which re-reads the request through
//! the framework's OWN deserializer and constraint walk — the same violations, and that
//! walk's own bounds on what one clause may quote — and then words the refusal through this
//! service's own [`Service::override_refusal`] and the generated envelope, exactly as the
//! walk would have. The status, the `ValidationError` code, the `<RequestId>` envelope, the
//! clause count, the member paths, the requirements and the stated enum value-set order are
//! therefore unchanged: only the value half of a clause differs, and only where the framework
//! wrote its own rendering in place of the request's value.
//!
//! Two clause classes are restored, which is the mode named below
//! ([`QuotedRefusals::over_restoring_elided_values_and_collections`]): the one whose stored
//! text IS the framework's elision of a submitted value, and the one whose stored text is the
//! framework's size summary of a collection the request carried. Every other clause keeps the
//! framework's text — a collection the shared walk cannot render, or one past the bounds that
//! walk states, keeps the summary, which is the fail-safe direction.
//!
//! # Which operations
//!
//! EVERY modelled operation, through the one table that already constructs them
//! ([`super::management_events::audited_table`]), because this model constrains string
//! members across its whole surface — a name, an ARN, a tag key or value, an attribute key, a
//! pool id, a page marker — and bounds collections on inputs of every kind. An operation
//! whose request breaks no modelled constraint pays nothing for it: the walk finds no
//! violation and the request is handed straight to the operation behind the wrapper.

use service_common::quoted_refusals::QuotedRefusals;
use smithy_server_runtime::{ErasedOperation, Operation};

/// Serve `operation` — already constructed, and already behind the audit recorder — with
/// every constraint clause of its refusals quoting the value the request carried.
///
/// `O` is the modelled operation whose input schema the request is read against, named
/// explicitly because `operation` arrives erased: the audit wrapper around it is an
/// [`ErasedOperation`] and no longer an [`Operation`], so the input shape has to be named
/// rather than inferred.
pub(crate) fn quoting_submitted_values<O: Operation>(
    operation: Box<dyn ErasedOperation>,
) -> QuotedRefusals {
    QuotedRefusals::over_restoring_elided_values_and_collections::<O>(operation)
}
