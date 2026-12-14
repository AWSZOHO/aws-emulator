// SPDX-License-Identifier: CC0-1.0

//! The `AWS::SQS::Queue` provisioning suite moved to the crate that OWNS that provisioning:
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/\
//! sqs_queue_provisioning.rs`, which mounts Amazon SQS beside CloudFormation on one engine
//! exactly as this target does — the shape the other queue-deploying suites of that crate
//! already use.
//!
//! It is there rather than here because this target's one test binary links every service
//! crate and every suite of this directory, and its linked code has to stay inside the
//! x86-64 release's reach: a suite that two service crates can serve between them costs
//! nothing extra in the owning crate's own binary. Nothing of what it asserts changed with
//! the move.
