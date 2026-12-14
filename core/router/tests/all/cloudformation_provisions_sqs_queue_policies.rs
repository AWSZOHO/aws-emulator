// SPDX-License-Identifier: CC0-1.0

//! The `AWS::SQS::QueuePolicy` / `AWS::SQS::QueueInlinePolicy` provisioning suite moved to the
//! crate that OWNS that provisioning:
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/\
//! sqs_queue_policy_provisioning.rs`, which mounts Amazon SQS, IAM and STS beside
//! CloudFormation on one engine exactly as this target does.
//!
//! It is there rather than here for the reason
//! `cloudformation_provisions_sqs_queues.rs` beside it records: this target's one test binary
//! links every service crate and every suite of this directory, and its linked code has to
//! stay inside the x86-64 release's reach. Nothing of what the suite asserts changed with the
//! move.
