// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the classification of an alarm-configuration-change event an Amazon SQS target will
//! not take — dead-lettered under the class of WHY the delivery failed, with the answer that
//! service gave beside it in `ERROR_MESSAGE` — over CloudWatch, EventBridge, Amazon SQS and KMS on
//! one engine, which it mounted itself rather than through
//! `aws_emulator_router::build_router`. CloudWatch's own crate carries all three of the other
//! services as dev-dependencies, so the same four services are mounted the same way there, and the
//! whole suite — every row, every assertion, the sibling rule's delivery, the counters and the
//! repair — now runs out of a test binary that links those four crates instead of every service
//! crate of the workspace, at
//! `services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/tests/all/alarm_change_delivery_refusal_class.rs`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget the merge gate
//! measures: a binary that does not link blocks every release, and a suite that mounts its own
//! service set costs that budget nothing where it belongs.
