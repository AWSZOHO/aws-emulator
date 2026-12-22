// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, over a bucket's static website, of rules a
//! sibling pins over a wider table.
//!
//! What it held: a `HTTP_STR_MATCH` health check of a bucket serving a static website, with the
//! description every checker reports following the body a client rewrote under a health check
//! nobody touched, and a table over how that endpoint is addressed and published.
//!
//! Where each half of that is still read:
//!
//! * the string-match criterion itself — the case-sensitive search of the first
//!   `MAX_SEARCHED_BODY_BYTES` of the answered body, and the description each outcome is
//!   reported as — is pinned over a wider table of bodies, cases, positions and statuses by the
//!   owning crate's own `state::endpoint_probe` tables and its
//!   `tests/all/health_check_endpoint_probe` suite;
//! * that the body a checker searches is the body the ENDPOINT serves at the instant of the
//!   probe, rewritten under a health check nobody touched, is pinned over a bucket's static
//!   website by the second table of [`crate::route53_checker_address_gated_endpoint`];
//! * that a probe reaches an endpoint this emulator really serves, at the address and port that
//!   endpoint publishes, and reports the answer it was served, is pinned end to end by
//!   [`crate::route53_health_check_iam_function_url`].
//!
//! What this file held beside them was those rules driven together over one more published
//! address.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling pins over a wider table is the first thing to go.
//!
//! It asserts nothing, on purpose.
