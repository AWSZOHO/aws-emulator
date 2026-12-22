// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: every rule it read is read in the crate that owns the
//! API it drove.
//!
//! It read the handle Cloud Control API hands back for a state machine it created — that for a
//! type whose schema points `primaryIdentifier` at an ARN the OWNING service assigns, every
//! answer reports that ARN and the owning service resolves the resource by it — and that a
//! property the schema declares write-only may only be `add`ed. The Cloud Control crate's own
//! `arn_assigned_identifiers` suite reads the first for this very type, against the Step
//! Functions service mounted beside it on one engine, and its `patch_path_refusals` suite
//! reads the second over a wider table of patch documents and pointers.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
