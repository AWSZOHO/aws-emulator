// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a single-service suite whose rule the OWNING crate pins.
//!
//! What it held — that an application in a terminal `BenefitApplicationStatus` accepts no change
//! to its stored record, whichever operation asks and whichever part of the record it names —
//! needs PartnerCentral Benefits and nothing else, and that crate's own suites carry it for
//! every operation this one tabled:
//! `services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice/\
//! tests/all/application_status_gates.rs` refuses an amendment, a cancel and a tag change from
//! every terminal status in every seeded catalog with nothing persisted (and pins that the
//! terminal gate is read before the tag quota); `tests/all/amend_terminal_refusal.rs` drives the
//! amendment's own table over every terminal status, every amendment shape and every form of the
//! revision a request may carry, with the accepted side from every NON-terminal status beside
//! it; `tests/all/associate_benefit_application_resource.rs` carries the association and the
//! dissociation's own refusal from a terminal status with nothing persisted; and
//! `tests/all/application_refusal_one_construction/status_gate_one_construction.rs` pins that a
//! status gate's refusal is one construction read out of the state helper itself. So nothing it
//! asserted is unasserted now.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget: a
//! suite that needs ONE service belongs in that service's own test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
