// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed ONE service, so its rule is read in the
//! crate that owns it.
//!
//! It drove the identity a `ListNotificationRules` page reports for a rule — the
//! `NotificationRuleSummary.Id` being byte-for-byte the resource segment of that entry's
//! `Arn`, however the listing is narrowed, paged, resumed or interleaved with later changes
//! — through `aws_emulator_router::build_router`, mounting every service crate of the
//! workspace to exercise one of them. That rule, over the same narrowings, page sizes and
//! interleavings, is read by the owning crate's own suites, whose test target links that
//! crate alone:
//! `services/service-com-amazonaws-codestarnotifications-codestarnotifications-20191015/tests/all/rule_id_identity.rs`
//! and `tests/all/rule_id_correlation.rs`.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the x86-64 link budget: a
//! single-service suite kept here spends that budget and proves nothing a suite in the owning
//! crate does not.
