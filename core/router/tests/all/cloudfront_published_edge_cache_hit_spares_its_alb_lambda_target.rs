// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: both halves of the rule it read are pinned by the
//! siblings it names, each over an estate of its own.
//!
//! What it held — the published `DomainName` a client dials, and the origin runs the edge's
//! cache SPARES behind it, over an Application Load Balancer with a `lambda` target group — is
//! two rules this workspace reads elsewhere, as its own header said:
//! [`super::cloudfront_custom_origin_alb_lambda_target_viewer_headers`] states the identical
//! cache accounting ("the origin behind the load balancer runs once per entry FILLED rather than
//! once per viewer request", read off the invocation id each answer reports) over a public load
//! balancer fronted as a custom origin, and
//! [`super::cloudfront_apigateway_lambda_origin_age_and_ttl_expiry`] reads a hit's age and the
//! refetch an expired entry earns; the published address a client dials is pinned by
//! [`super::cloudfront_dialled_edge_address_over_a_private_s3_origin`],
//! [`super::cloudfront_spa_estate_published_edge_address`] and
//! [`super::cloudfront_vpc_origin_edge_address_every_reader_publishes`], and the VPC-origin leg
//! this suite dialled it over by [`super::cloudfront_vpc_origin_alb_header_rule_at_the_published_edge`]
//! and [`super::cloudfront_vpc_origin_over_an_internal_load_balancer`]. So no rule it read loses
//! its only reading.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget: a
//! second reading of one rule over a second estate is that budget spent twice.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
