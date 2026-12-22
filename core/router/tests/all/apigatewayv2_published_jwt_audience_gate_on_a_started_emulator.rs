// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of one rule, kept because `automod` declares
//! one module per `.rs` file under `tests/all/` and this target refuses a file it cannot
//! declare.
//!
//! It drove the JWT-audience gate of an HTTP api at the address that api PUBLISHED, by a stock
//! HTTP client of the STARTED binary: an ID token whose `aud` matches one entry of the
//! authorizer's `Audience` reaching the route's `AWS_PROXY` function, and a token of a client
//! the list does not hold — of the same pool or of another — and a request carrying no token
//! answered `401` `{"message":"Unauthorized"}` with the function never invoked.
//!
//! [`crate::apigatewayv2_published_endpoint_jwt_lambda_route`] states and spans that gate's FULL
//! answer table — the scope clause and a tampered `exp` included — and
//! [`crate::apigatewayv2_published_endpoint_enforcements_on_a_started_emulator`] pins, on the
//! started binary over a real TLS connection, that the published value is an address this
//! process answers on and that what sits behind it is decided by the api's own records. So what
//! this file held was a second driving of those two rules through the heaviest harness in this
//! target.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling pins over a wider table is where that reach is bought most cheaply, so it asserts
//! nothing, on purpose.
