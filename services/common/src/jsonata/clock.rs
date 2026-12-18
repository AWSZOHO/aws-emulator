// SPDX-License-Identifier: CC0-1.0

//! The language's CLOCK functions, answered from the calling service's own clock.
//!
//! JSONata defines two functions that read the current time — `$now()`, the instant as
//! an ISO 8601 string, and `$millis()`, that same instant in milliseconds since the Unix
//! epoch — and [`::jsonata_rs`] answers both from the HOST's clock.
//!
//! That is the wrong clock for a service whose own clock is not this host's. An emulated
//! service that SIMULATES the spans its API documents — a wait a caller asked for, the
//! interval between two attempts of a retry — moves a run's clock forward by the span
//! instead of sleeping for it, so the instant that run stands at is ahead of the instant
//! this process is at. An expression such a run evaluates has to read the RUN's clock: a
//! definition that measures elapsed time against the instant its own run started measures
//! the spans that run was charged, and reading the host's clock instead reports every one
//! of them as the microseconds the walk really took.
//!
//! So a caller that HAS such a clock supplies it ([`super::Expression::clock`]) and the
//! two names are bound to it for the one expression being evaluated; a caller that
//! supplies none keeps the engine's own.
//!
//! ## Why they are bound in the LANGUAGE and not on the engine's extension seam
//!
//! The engine binds its own native functions when an evaluation STARTS, after everything
//! a caller registered ([`::jsonata_rs::JsonAta::register_function`]) or assigned
//! ([`::jsonata_rs::JsonAta::assign_var`]) — so a binding of one of its own names made
//! before the evaluation is replaced by it and never reached. The engine offers no seam
//! after that point, and the pinned version answers `$now()` from `Utc::now()` with
//! nothing to shift.
//!
//! What IS left is the language's own binding form: a JSONata BLOCK binds a name in a
//! frame of its own, and a name bound there shadows the binding around it for the rest of
//! the block. So the expression is evaluated inside a block that binds the two names to
//! the instant the caller supplied ([`bindings`]) — the language's own way to name a
//! value, applied to the caller's whole expression rather than to anything read out of its
//! text. Nothing of that text is inspected, matched or rewritten: it is the body of the
//! block, evaluated exactly as written, and the expression a diagnosis quotes stays the
//! one the caller wrote.
//!
//! Only the INSTANT is this module's: what each of the two answers for it is the
//! language's own — the milliseconds themselves, and the FORMATTING of them the engine's
//! `$fromMillis` does — so a picture a caller writes is read by the same binding that
//! reads one anywhere else in the language.

use std::time::{SystemTime, UNIX_EPOCH};

/// The language's two clock functions bound to `clock`, as the statements of a block
/// that binds them.
///
/// `$millis()` is the instant itself and takes no arguments; `$now([picture [, timezone]])`
/// is "`$fromMillis($millis())`" — the same instant FORMATTED, which is why it is written
/// as exactly that call rather than as a rendering of its own: the engine's own
/// `$fromMillis` reads the picture notation the language describes both by, so the picture
/// a caller gives is honoured by the one binding that already honours it, and a call that
/// gives none reads the ISO 8601 form that binding answers in.
///
/// Both are written for the block [`super::shadowed::binding_block`] evaluates the caller's
/// expression as the body of, which is the one place a name is bound around that
/// expression, and each goes behind the same READING of a call every other wrapped
/// function goes behind (`wrapper`, `reading`): the language declares a signature for both,
/// and a call those signatures do not admit — an argument handed to `$millis`, a picture
/// that is not a string — is refused at the position that reading names.
///
/// The picture and the timezone are handed on only where the CALL wrote them, because this
/// engine's `$fromMillis` refuses a value that is not there for either parameter rather
/// than reading the call as having written nothing there.
pub(super) fn bindings(clock: SystemTime, wrapper: &str, reading: &str) -> String {
    let millis = epoch_millis(clock);
    format!(
        "${now} := ${wrapper}(function($p, $t){{ $exists($t) ? \
         $fromMillis({millis}, $p, $t) : ($exists($p) ? $fromMillis({millis}, $p) : \
         $fromMillis({millis})) }}, \"{now}\", ${reading}); \
         ${millis_name} := ${wrapper}(function(){{{millis}}}, \"{millis_name}\", ${reading}); ",
        now = super::shadowed::NOW_NAME,
        millis_name = super::shadowed::MILLIS_NAME,
    )
}

/// `time` in whole milliseconds since the Unix epoch, saturating at the ends of the
/// range the figure carries rather than panicking: the instant is a caller's, and one
/// outside that range must not be able to end the process.
fn epoch_millis(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(since) => i64::try_from(since.as_millis()).unwrap_or(i64::MAX),
        Err(before) => i64::try_from(before.duration().as_millis())
            .map_or(i64::MIN, i64::saturating_neg),
    }
}
