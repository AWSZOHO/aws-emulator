// SPDX-License-Identifier: CC0-1.0

//! AWS's envelope over the clauses ONE constraint-violation refusal of this service states,
//! shared by every suite that asserts one.
//!
//! The envelope is the same sentence whichever constraint class was broken and whichever
//! operation carried the member, so it is written here once rather than per suite: a suite
//! spelling it itself is how one suite comes to assert a sentence another suite does not.
//! The CLAUSES are each suite's own — they name the member and the requirement the case is
//! about.

/// The whole message a refusal of `clauses` carries: how many clauses there are, then the
/// clauses themselves.
pub(crate) fn refusal(clauses: &[String]) -> String {
    let plural = if clauses.len() == 1 { "error" } else { "errors" };
    format!(
        "{} validation {plural} detected: {}",
        clauses.len(),
        clauses.join("; ")
    )
}
