// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It held a topic's delivery-status feedback role to the trust document IAM holds for it, on
//! a router that VERIFIES request signatures. Its own header named what already holds that
//! rule: the SNS crate's own `tests/all/feedback_role_trust.rs` reads the whole attribute
//! catalog and the whole trust-document table — a write of a
//! `<Protocol>SuccessFeedbackRoleArn` / `<Protocol>FailureFeedbackRoleArn` is answered from
//! the live trust document, accepted and read back where that document grants this service's
//! principal `sts:AssumeRole` for the topic and refused `400 InvalidParameter` otherwise,
//! leaving the topic carrying no such attribute — and
//! [`super::sns_service_trusted_feedback_role_logs_each_delivery`] reads the delivery records
//! an accepted role authorizes. The axis this file alone added was the authenticating router.
//!
//! That axis is one rule of the EMULATOR rather than of this service — a hop a handler makes
//! through the emulator's own callback is reachable on a router that authenticates every
//! request — and this directory re-drove it once per service. The suites that keep it are
//! [`super::rds_s3_export_grant_on_an_authenticating_router`], where exactly this shape of
//! refusal (a decision resting on what IAM answered an in-process probe) is read on such a
//! router, [`super::sfn_execution_status_change_on_an_authenticating_router`] and
//! [`super::alarm_state_change_reaches_its_queue_on_the_assembled_router`] for a publication
//! made through the callback, with [`super::boot_serve`] for the served front door itself.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget the x86-64
//! release is measured against; the next change able to remove a path should delete it.
