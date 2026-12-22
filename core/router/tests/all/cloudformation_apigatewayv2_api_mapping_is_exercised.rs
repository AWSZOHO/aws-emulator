// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: every rule it read is pinned by the siblings named below,
//! and this crate's one integration-test target links every service crate, so its compiled code
//! has to stay inside the link budget the merge gate holds it to.
//!
//! It declared one `AWS::ApiGatewayV2::DomainName`, two quick-created apis and two
//! `AWS::ApiGatewayV2::ApiMapping`s, then asked the endpoint the record published for the paths
//! those mappings claim. Both halves are read elsewhere, each over a wider table:
//!
//! * the CloudFormation hand-off — the declared record, the endpoint members it reports, the
//!   `RegionalDomainName` output being the host API Gateway v2 itself publishes for the record,
//!   and each declared mapping read back through `GetApiMapping` — by
//!   [`crate::cloudformation_apigatewayv2_resources`], in this same crate, which drives the same
//!   two services over one engine;
//! * what the published endpoint SERVES — the api mapping whose key a path begins with, the
//!   stage it names, the path left under that key, the `404` of a path the mapped stage holds no
//!   route for and the `421` of a `Host` no record of the account stands for — by the owning
//!   crate's own suites over the socket the published name stands for
//!   (`services/service-com-amazonaws-apigatewayv2-apigatewayv2/tests/all/custom_domain_published_address_is_dialled_as_published.rs`,
//!   `.../custom_domain_published_host_is_served.rs` and `.../custom_domain_mapping_invoke.rs`).
//!
//! What the record's data plane answers is read off the stored record, which `CreateDomainName`
//! writes whoever called it, so no rule of it was the stack's own.
//!
//! The file stays without items because `automod` declares one module per `.rs` file under
//! `tests/all/`, and this target refuses a file it cannot declare — it is to be removed by any
//! change that can delete a path.
