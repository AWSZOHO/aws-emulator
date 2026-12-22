// SPDX-License-Identifier: CC0-1.0

//! An EMPTY module — superseded with [`super::required_query`], and kept only because this
//! tool set can write a file but not remove one.
//!
//! It answered a request whose query left out a member the operation requires, or carried a
//! value the member's enum does not publish, in this plane's per-field envelope. Both are now
//! answered by the operation the request's path publishes, through the same
//! [`super::ModelledValidation`] wrapper every other request of this service passes: the
//! wrapper reads the request with that operation's own input shape and schema, and the
//! surfaces that state one diagnostic per offending member word the refusal
//! ([`super::per_field_diagnostics`]).
