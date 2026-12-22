// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of one rule, kept because `automod` declares
//! one module per `.rs` file under `tests/all/` and this target refuses a file it cannot
//! declare.
//!
//! It drove the HTTP api a CloudFormation stack declares resource by resource — the execution
//! role, the function, the invoke permission and the `AWS::ApiGatewayV2::{Api,Integration,Route,
//! Stage}` family, with no serverless transform — against the emulator a client STARTS: the
//! route's integration answering at the address the stack published, the api's own
//! `CorsConfiguration` deciding the `Access-Control-*` answer of a preflight while it declares
//! one, the same api serving in place once that configuration is dropped, and the address of an
//! api a later phase replaced serving nothing.
//!
//! [`crate::apigatewayv2_cfn_cors_removal_and_api_replacement`] states and spans that rule over
//! the same three phases — the decoration's own members included — and
//! [`crate::apigatewayv2_cfn_published_endpoint_and_managed_overrides`] pins the published value
//! and the managed overrides of a stack-declared api, so what this file held beside them was the
//! resource-by-resource declaration of the same estate. The one axis that was ONLY here — the
//! second spelling of the stage's address, the root stage's own name appended to the published
//! value — is not an address at all: that stage serves the api's root, so its name is no path
//! segment of a deployment, which
//! `service-com-amazonaws-apigatewayv2-apigatewayv2`'s own
//! `http_api_default_stage_name_is_not_a_path_prefix` now states and spans.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling pins over a wider table is where that reach is bought most cheaply, so it asserts
//! nothing, on purpose.
