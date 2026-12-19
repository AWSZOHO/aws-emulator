// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the `RECOMMENDATION_ID` column of an interaction row across the two Personalize
//! data planes — Amazon Personalize Events ingests the interaction, Amazon Personalize
//! Runtime reads it back through a filter clause — and mounted those TWO services and
//! nothing else, while this crate's single integration-test target links every service
//! crate of this workspace, whose compiled code has to stay inside the link budget.
//!
//! The inference crate's own test target mounts both planes on one engine
//! (`support::Emulator::with_ingestion`), so every row of it is read there, unchanged, at
//! `services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/tests/all/interaction_recommendation_id_column.rs`.
