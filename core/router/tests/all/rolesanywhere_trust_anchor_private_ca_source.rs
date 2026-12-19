// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the rule that a trust-anchor write resolves the certificate authority its
//! `source` names through the service that OWNS that authority before anything is written —
//! IAM Roles Anywhere judging the source, Amazon Web Services Private CA answering the read —
//! and so needed two of the service crates this crate's one integration-test target links,
//! whose compiled code has to stay inside the link budget.
//!
//! That rule now runs, unchanged and over the same two services on one engine, in the IAM
//! Roles Anywhere crate's own test target, which links those two crates alone, at
//! `services/service-com-amazonaws-rolesanywhere-rolesanywhere/tests/all/trust_anchor_private_ca_source.rs`.
