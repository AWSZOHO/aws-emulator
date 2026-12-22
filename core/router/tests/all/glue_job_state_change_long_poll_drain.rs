// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the crate that owns what it tested already holds it.
//!
//! It drove what a CONSUMER of an EventBridge target queue observes of a Glue job run through the
//! long-poll `ReceiveMessage` a client watches a queue with: the run reported at rest with its
//! completion stamps and no `ErrorMessage`, its state change handed over ONCE to each target whose
//! queue policy admits the events principal and never to one whose policy does not, and a second
//! round of polls answering nothing more. The Glue crate's own suite over that rule,
//! `services/service-com-amazonaws-glue-awsglue/tests/all/job_run_event_long_poll_consumer.rs`,
//! mounts EventBridge, Amazon SQS and IAM beside Glue on one engine, reads the same publication
//! with consumers that are already waiting when the delivery lands, tables the wait spans up to
//! the largest Amazon SQS takes, and bounds the absence by a COUNT of polls — beside
//! `job_run_event_target_permission.rs`, which owns the per-target permission boundary, and
//! `job_run_state_change_events.rs`, which owns the publication itself.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
