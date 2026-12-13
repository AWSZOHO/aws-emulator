// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It read the SAME rule as [`super::marketplace_signing_name_routing`] — that every service
//! sharing the `aws-marketplace` signing name claims only the requests its own modelled wire
//! surface binds, so the assembled router answers neither `AmbiguousService` nor
//! `UnknownService` for one of them — over a subset of that suite's rows, and mostly asserted
//! only that neither routing failure came back rather than the answer the owning service
//! gives. That suite carries every row of this one, each pinned to a status and code only the
//! owning service can produce, plus the unclaimed-path table; the one row it did not have —
//! a `listingId` past the length its own member declares — moved there with it.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a second suite of
//! one rule is that budget spent twice.
