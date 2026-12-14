// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a single-service suite whose rows the OWNING crate already
//! carries.
//!
//! What it held — the one path a client walks over the Partner Central Selling
//! CustomerAccount resource (create, poll the asynchronous matching outcome, search, count,
//! delete) — needs the Partner Central Selling service and nothing else (it mounted that one
//! service on one engine, and the walk's own header already recorded that the rule tables are
//! the owning crate's). That crate's own suite
//! `services/service-com-amazonaws-partnercentralselling-awspartnercentralselling/tests/all/opportunity_lifecycle.rs`
//! drives every create payload, every filter and sort form, paging, the refusals, the
//! idempotency token, the duplicate-customer outcome and the store's ceiling — the whole class
//! this walk was one row of — through the same request path. So nothing it asserted is
//! unasserted now.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget: a
//! suite that needs ONE service belongs in that service's own test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
