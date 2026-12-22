// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the rule it read is pinned by the crate that owns the
//! header and by the sibling that carries it over the same hop.
//!
//! What it held — that `CloudFront-Viewer-Address` describes the connection one viewer request
//! arrived on, as `<address>:<port>` with an IPv6 literal bracketed, added to an origin request
//! exactly where the matched behaviour's origin request policy names it, dropped where it does
//! not and never relayed from the viewer's own claim — is read in full by the CloudFront crate's
//! own `edge_viewer_connection_address` suite, which spans the same forms, the same policy
//! arrangements and the same viewer claims over a Lambda function URL origin, as this suite's own
//! header said. That the value SURVIVES the extra hop a load balancer adds is read by
//! [`super::cloudfront_custom_origin_alb_lambda_target_viewer_headers`], whose function at the far
//! end of an Application Load Balancer with a `lambda` target group reports what the edge told it,
//! and the listener leg itself by
//! [`super::cloudfront_vpc_origin_alb_header_rule_at_the_published_edge`]. So no rule it read
//! loses its only reading.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget: a
//! second reading of one rule over a second origin kind is that budget spent twice.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
