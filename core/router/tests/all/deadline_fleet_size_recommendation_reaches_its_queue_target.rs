// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns what it tests,
//! `services/service-com-amazonaws-deadline-deadline/tests/all/\
//! fleet_size_recommendation_delivery.rs`.
//!
//! What it read is AWS Deadline Cloud's own rule — a customer-managed fleet whose
//! `autoScalingMode` is `EVENT_BASED_AUTO_SCALING` is sent every change of the size this
//! service recommends for it, once, on the account's default EventBridge bus, while its
//! `NO_SCALING` twin is sent nothing — with EventBridge and Amazon SQS standing as the bus
//! that routes the envelope and the queue that holds what arrived. That crate's own test
//! target mounts both beside this service on one engine
//! (`tests/all/farm_queue_job.rs`, `Emulator::with_event_bus`), so the rule is read end to end
//! where the service is: same twins, same rule, same assertions on the envelope.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a suite the owning
//! service crate can state end to end belongs in that crate.
