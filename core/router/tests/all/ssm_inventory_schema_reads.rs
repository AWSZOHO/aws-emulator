// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns what it tests,
//! as `services/service-com-amazonaws-ssm-amazonssm/tests/all/inventory_schema_reads.rs`.
//!
//! It read what `GetInventorySchema` reports — the published inventory catalog, the custom
//! types a Region holds items of, the two narrowing flags, the page bounds and the token
//! chain — and every call it made was a call of ONE service, Systems Manager, so nothing it
//! covered needed the assembled router. The suite moved unchanged apart from the harness it
//! calls through (this crate's `authorization` helper and the whole-router build, replaced by
//! the owning crate's own single-service router), so the same rules are asserted over the
//! same rows.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
