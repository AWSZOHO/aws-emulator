// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It read an AWS Batch job's state changes arriving at an EventBridge rule's Amazon SQS
//! target on a router that VERIFIES request signatures. Its own header named what it added
//! and what already held it: the publication rule — every status a job MOVES INTO is
//! published onto the account's default bus as `aws.batch` / `Batch Job State Change`, in an
//! envelope naming the caller's account, the calling region and the job's ARN, whose `detail`
//! is the record `DescribeJobs` serves, with the submitted status itself never published — is
//! pinned by [`super::batch_job_state_change_reaches_matching_rules`] (which rules such an
//! event matches) and by [`super::batch_job_state_change_is_scoped_to_its_own_job_queue`]
//! (the routing by job queue), each over its own table. The axis this file alone added was
//! the authenticating router.
//!
//! That axis is one rule of the EMULATOR rather than of this service — a publication a
//! handler makes through the emulator's own callback, including one the CLOCK makes with no
//! request in flight, is accepted by a router that authenticates every request — and this
//! directory re-drove it once per service. The suites that keep it are
//! [`super::sfn_execution_status_change_on_an_authenticating_router`], whose rows cover both
//! the request-driven publication and the clock-owed one,
//! [`super::alarm_state_change_reaches_its_queue_on_the_assembled_router`] and
//! [`super::rds_s3_export_grant_on_an_authenticating_router`], where a refusal rests on the
//! in-process probe's answer arriving at all, with [`super::boot_serve`] for the served front
//! door itself. This file was the copy of that axis whose own rule two siblings already pin,
//! so it is the copy that goes.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget the x86-64
//! release is measured against; the next change able to remove a path should delete it.
