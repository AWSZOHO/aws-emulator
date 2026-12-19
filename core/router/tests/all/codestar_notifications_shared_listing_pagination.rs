// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed ONE service, so its rule is read in the
//! crate that owns it.
//!
//! It drove the page window every paginated listing of `codestar-notifications` answers with
//! — one page holding the first `MaxResults` items from the position its `NextToken` resumed
//! at, a `NextToken` only while the order still held more, and a token this service never
//! minted refused with `InvalidNextTokenException` — through
//! `aws_emulator_router::build_router`, mounting every service crate of the workspace to
//! exercise one of them. That rule is read over the same page sizes, narrowings and foreign
//! tokens, across all three of this service's paginated listings, by the owning crate's own
//! suites, whose test target links that crate alone:
//! `services/service-com-amazonaws-codestarnotifications-codestarnotifications-20191015/tests/all/event_type_catalog_and_next_token.rs`,
//! `tests/all/list_event_types.rs`, `tests/all/list_targets.rs` and
//! `tests/all/rule_id_identity.rs`.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the x86-64 link budget: a
//! single-service suite kept here spends that budget and proves nothing a suite in the owning
//! crate does not.
