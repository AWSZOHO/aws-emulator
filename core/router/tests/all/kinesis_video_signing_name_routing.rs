// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It read the SAME rule as [`super::kinesisvideo_signing_name_routing`] — that every service
//! sharing the `kinesisvideo` signing name claims only the requests its own modelled path space
//! binds, so the assembled router answers neither `AmbiguousService` nor `UnknownService` for a
//! route one of them owns — over a second table of that rule, and mostly asserted only that
//! neither routing failure came back rather than the answer the owning service gives. That suite
//! carries a row per service, each pinned to a status and a body fragment only the owning crate
//! produces; the rows of this one it did not have — the segment whose first component has
//! another service's segment as its PREFIX, a bound segment in the wrong case, and the root path
//! — moved there with it, and the control-plane and data-plane round trips this suite set up
//! around them are read by the family's own suites beside it (the announced-endpoint, WebRTC
//! storage-session and fragment suites).
//!
//! The one row that did not move is a Kinesis Video route signed for ANOTHER service's signing
//! name: in the assembled router that key belongs to that other service, which claims and answers
//! the request itself, so the row belongs to that service's claim suite rather than to this
//! family's.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a second suite of one
//! rule is that budget spent twice.
