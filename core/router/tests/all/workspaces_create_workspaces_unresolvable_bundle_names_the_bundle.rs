// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a single-service suite whose rows the OWNING crate already
//! carries.
//!
//! What it held — which resource a `CreateWorkspaces` per-element refusal names, the
//! bundle-before-directory resolution order, the fixed sentence of each per-item code, and the
//! independence of each element of a batch — needs Amazon WorkSpaces and nothing else. That
//! crate's own suites drive the same rule over a SUPERSET of these rows:
//! `services/service-com-amazonaws-workspaces-workspacesservice/tests/all/\
//! create_workspaces_validation.rs` states the rule (every element judged on its own, the
//! resource the element would be BUILT FROM resolved first, the submitted request echoed, a 200
//! carrying the entry, nothing minted) over the full cross product of the two lookups, with the
//! fixed `ResourceNotFound.Bundle` / `ResourceNotFound.Directory` sentences written out and the
//! failures asserted in submitted order; `create_workspaces_effective_properties.rs` crosses
//! the same codes with unheld `BundleId`s at both published bounds of
//! `^wsb-[0-9a-z]{8,63}$`; and `batch_per_item_error_codes.rs` pins that a batch reports only
//! the items that failed, whatever its count and their order. So nothing it asserted is
//! unasserted now.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget: a
//! suite that needs ONE service belongs in that service's own test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
