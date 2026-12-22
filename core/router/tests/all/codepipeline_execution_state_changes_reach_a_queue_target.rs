// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own
//! integration-test target already mounts, and its rule is read there.
//!
//! It drove the state changes of a CodePipeline execution, of its stages and of their actions
//! onto the account's default EventBridge bus and through a rule's `EventPattern` to an SQS
//! queue target, with a twin pipeline of the same shape whose own transitions the rule's
//! `detail.pipeline` member must keep out of that queue. CodePipeline, Amazon S3, EventBridge
//! and Amazon SQS are a dependency or a dev-dependency of
//! `services/service-com-amazonaws-codepipeline-codepipeline-20150709`, so the suite needed
//! none of the other service crates this crate's one integration-test target links, whose
//! compiled code has to stay inside the link budget.
//!
//! The same rule, over the same four services mounted on one shared engine — including the
//! pattern table that routes by `detail.pipeline` and the twin pipeline whose events must not
//! arrive — now runs at
//! `services/service-com-amazonaws-codepipeline-codepipeline-20150709/tests/all/state_change_events.rs`,
//! and what a queue WITHHOLDING its resource policy does stays with EventBridge's own target
//! suite.
