// SPDX-License-Identifier: CC0-1.0

//! The value half of a constraint refusal's clause: the bytes the caller submitted,
//! however long they were.
//!
//! # The gap this closes
//!
//! A constraint-validation message is built FROM THE REQUEST — `1 validation error
//! detected: Value '<value>' at '<member path>' failed to satisfy constraint:
//! <requirement>` — and the value between the quotes is the caller's own, in full: the
//! message is the only place the server reports the offending input back, so a caller
//! comparing the echo against what it sent has to find its own bytes there. The
//! framework's own constraint walk renders that value through a ceiling of its own
//! instead (a byte-bounded prefix followed by `... [<n> bytes]`), which is wire text AWS
//! never emits — so every refusal of a value longer than that ceiling quoted something
//! the caller never submitted, and the invented marker makes the message unparseable by
//! anything matching the format.
//!
//! The rule is the PROTOCOL's, not this service's, and the walk it belongs in cannot be
//! edited here (`vendor/` is read-only), so it is applied at the one seam a service owns:
//! each operation is served behind the shared wrapper
//! ([`service_common::quoted_refusals::QuotedRefusals`]), which re-reads the request
//! through the framework's OWN deserializer and constraint walk (which owns every bound
//! on what one clause may quote) and hands the violations to this service's own wording
//! ([`crate::service::EmulatedService::override_refusal`] and the generated envelope)
//! exactly as that walk would have. The envelope, the clause count, the member path, the
//! requirement and the stated enum value-set order are therefore unchanged.
//!
//! ONE clause is touched, and only its value half: the one whose stored text IS the
//! framework's elision of the value the request carried, which is the wrapper's
//! [`service_common::quoted_refusals::QuotedRefusals::restoring_elided_values`] mode. A
//! clause the framework wrote from something else — the `<n> items` summary of a
//! collection whose own `@length` was broken, a value with no text rendering — keeps the
//! framework's own text, because what AWS quotes there is that operation's own recorded
//! fact rather than this rule.
//!
//! # Which operations are served through it
//!
//! EVERY modelled operation. The rule reaches a value wherever a request can carry one
//! past the walk's ceiling, and this model's constrained string members are spread across
//! the whole surface: a name or an identifier bound to the URI (`JobName` 1..240,
//! `DatasetName`/`RecipeName`/`ScheduleName` 1..255), a description in the body
//! (`RecipeDescription` 0..1024), a tag key or value, a page token. So there is no
//! operation whose refusals could not quote an elided value. An operation whose request
//! breaks no modelled constraint pays nothing for the row: the walk finds no violation and
//! the wrapper hands the request straight to the operation behind it.
//!
//! Where the rows are BUILT is [`super::management_events`], the one table this service
//! serves every modelled operation from: each row is the operation served AUDITED — recorded
//! as a management event of the account — wrapped by [`quoting_refused_values`] below, so a
//! record reports the operation's own input and outcome and a refusal is still worded with
//! the value the caller submitted in full.

use service_common::quoted_refusals::QuotedRefusals;
use smithy_server_runtime::{ErasedOperation, Operation};

/// One already-wrapped operation served behind the shared wrapper in the mode this service's
/// refusals need, with `S` naming the OPERATION whose input schema the restored violations
/// are collected against.
///
/// The operation arrives ALREADY BOXED because the layer it is wrapped in here is no longer an
/// [`Operation`] of its own ([`service_common::audited_operation::AuditedTable::serve_behind`]
/// hands over the audited call), which is exactly the case
/// [`QuotedRefusals::over_restoring_elided_values`] takes: the mode that restores ONLY the
/// clause whose stored text is the framework's elision of the submitted value, and leaves
/// every clause the framework wrote from something else as that walk recorded it.
pub fn quoting_refused_values<S: Operation>(operation: Box<dyn ErasedOperation>) -> QuotedRefusals {
    QuotedRefusals::over_restoring_elided_values::<S>(operation)
}
