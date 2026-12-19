// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one more driving of the provider-exception rule, kept because
//! `automod` declares one module per `.rs` file under `tests/all/` and this target refuses a
//! file it cannot declare.
//!
//! It drove the rule that a failed resource's `ResourceStatusReason` quotes the exception the
//! provider's SDK raised — the owning service's own sentence, then that SDK's diagnostic of the
//! call (the service as its own SDK names it, the HTTP status it answered and the id of the
//! call) ahead of CloudFormation's own `RequestToken`/`HandlerErrorCode` suffix — over AWS
//! X-Ray's refused creates, with the accepted group the control row deploys.
//!
//! That rule is ONE rule, and the CloudFormation crate's own test target already states and
//! spans it over the services it owns resources of:
//! `apigateway_refused_resource_sdk_diagnostic`,
//! `apigateway_method_refused_resource_sdk_diagnostic`,
//! `apigatewayv2_refused_resource_sdk_diagnostic`,
//! `auto_scaling_refused_resource_sdk_diagnostic`,
//! `cloudfront_refused_resource_sdk_diagnostic`,
//! `cloudwatch_refused_resource_sdk_diagnostic` and
//! `firehose_refused_resource_sdk_diagnostic`, each over a table of that service's own refused
//! calls, create and update alike, with the accepted control beside them. What AWS X-Ray itself
//! words for a filter expression that is not of its language, or for a sampling rule name the
//! account already holds, is pinned by that service's own crate. So what this file held was a
//! further row of a rule those suites already assert, driven in the one target that cannot
//! afford it.
//!
//! Why it is empty: this crate's one integration-test target links every service crate and
//! every router suite, and the x86-64 release refuses to link a binary whose code reaches
//! further than the limit the merge gate measures — a binary that does not link blocks every
//! release. A suite whose rule is spanned in a crate target that CAN carry it is where that
//! reach is bought most cheaply; re-homing this row there, as
//! `firehose_refused_resource_sdk_diagnostic` was re-homed, is how it comes back without
//! spending the router binary's budget. It asserts nothing, on purpose.
