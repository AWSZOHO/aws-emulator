// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a single-service suite whose rows the OWNING crate already
//! carries.
//!
//! What it held — the ONE catalog resolution a WRITING PartnerCentral Benefits operation goes
//! through, and where it sits relative to the partner-entitlement denial — needs the
//! PartnerCentral Benefits service and nothing else (it mounted that one service on one
//! engine). That crate's own suite
//! `services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice/tests/all/write_gate_order.rs`
//! drives the same rule over a SUPERSET of these rows: EVERY operation that binds a `Catalog`
//! member, split into the writing and the reporting side and asserted to cover every one of
//! them, crossed with catalog names the modelled `CatalogName` pattern admits and no catalog
//! answers to, at both entitlements, and with every catalog the service holds on the other side
//! of the rule — each row asserting the 404 sentence read out of the one gate rather than a
//! literal, and each going through `MultiServiceRouter::dispatch` exactly as this suite did.
//! So nothing it asserted is unasserted now.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget: a
//! suite that needs ONE service belongs in that service's own test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
