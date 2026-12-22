// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule a sibling
//! already pins in process, kept because `automod` declares one module per `.rs` file under
//! `tests/all/`.
//!
//! What it held: each entry of `GraphqlApi$uris` being a URL over the `host:port` the endpoint's
//! own `dns` record names — a socket this emulator answers on — so a client that parses the
//! published URI and dials exactly that reaches the API's endpoint and is answered there, with
//! every write read back through Amazon DynamoDB's own api.
//!
//! Who holds that rule now: [`crate::appsync_dynamodb_data_source_resolvers`], which spans what
//! a DynamoDB resolver generalises over on a router the test assembles in its own process,
//! dialling the published port.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
