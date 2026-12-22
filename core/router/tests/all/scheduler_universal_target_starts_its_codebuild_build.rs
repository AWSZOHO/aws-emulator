// SPDX-License-Identifier: CC0-1.0

//! The rule this suite pinned — an EventBridge Scheduler schedule whose target is AWS
//! CodeBuild's `StartBuild`, in both the templated form (the project's own ARN) and the
//! universal form (`arn:<partition>:scheduler:::aws-sdk:codebuild:startBuild`) — is pinned in
//! the owning service crate instead, at
//! `services/service-com-amazonaws-scheduler-awschronosservice/tests/all/codebuild_target_invocation.rs`,
//! which mounts EventBridge Scheduler, AWS CodeBuild, Amazon SQS and IAM on one engine and
//! asserts the build CodeBuild holds and the message the dead-letter queue holds.
//!
//! It lives there rather than here because this binary links every service crate and every
//! suite under `core/router/tests/all/`, and it is the one binary the release has to keep
//! linkable: a suite that needs only the four services it mounts costs nothing here.
