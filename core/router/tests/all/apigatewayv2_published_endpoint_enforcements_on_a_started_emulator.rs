// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of rules its in-crate
//! siblings already pin, kept because `automod` declares one module per `.rs` file under
//! `tests/all/` and this file's own body is what the link budget below is bought with.
//!
//! What it held: an HTTP api's PUBLISHED invoke address enforcing what the api's own records say
//! — nothing served on it while `Api$DisableExecuteApiEndpoint` is set, the part of a burst a
//! stage's `RouteSettings` have no capacity for shed, and the `Access-Control-*` decoration the
//! api's `CorsConfiguration` owns — driven over a real socket against the started binary.
//!
//! Who holds those rules now: API Gateway v2's own `published_invoke_socket_front_door` and
//! `published_endpoint_cors_browser_fields` suites, each over a wider table, on a router
//! assembled inside the test process; what the started binary answers at a published api address
//! stays pinned beside this file by
//! [`crate::apigatewayv2_published_jwt_audience_gate_on_a_started_emulator`].
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
