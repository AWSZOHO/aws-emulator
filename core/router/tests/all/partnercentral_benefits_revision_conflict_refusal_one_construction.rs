// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a single-service suite whose rule the OWNING crate pins.
//!
//! What it held — that the stale-revision refusal both revision-checking operations
//! (`UpdateBenefitApplication`, `AmendBenefitApplication`) answer is the ONE construction
//! `state::revision_conflict_refusal` builds — needs PartnerCentral Benefits and nothing else.
//! That crate's own
//! `services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice/\
//! tests/all/revision_conflict_message.rs` states the same rule over the same two operations,
//! in every catalog the service holds and over the forms a request's `Revision` can take around
//! the stored one (a revision the record has left behind, one below every revision it ever had,
//! one far above, and a value that is no number), with every expected sentence read out of the
//! shared construction itself against the live store — so a handler carrying its own copy of the
//! comparison still fails there.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget: a
//! suite that needs ONE service belongs in that service's own test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
