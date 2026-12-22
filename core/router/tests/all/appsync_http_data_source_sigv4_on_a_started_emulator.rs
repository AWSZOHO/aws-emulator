// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule a sibling
//! already pins in process, kept because `automod` declares one module per `.rs` file under
//! `tests/all/`.
//!
//! What it held: a field whose `HTTP` data source configures `authorizationConfig` `AWS_IAM`
//! having AppSync's own outbound call SigV4-signed for the service and Region `awsIamConfig`
//! names — admitted by an endpoint method that requires that signature, refused for a data
//! source that configures none — driven against the built binary, where every signature is
//! verified.
//!
//! Who holds that rule now: [`crate::appsync_http_data_source_sigv4`], which spans what the HTTP
//! data source generalises over (the verbs, what the request carries, the paths, both definition
//! forms and the refusals of a request that cannot be made) on a router the test assembles in
//! its own process.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
