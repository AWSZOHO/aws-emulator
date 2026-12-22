// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of one rule, kept because `automod` declares
//! one module per `.rs` file under `tests/all/` and this target refuses a file it cannot
//! declare.
//!
//! It drove an HTTP api whose routes front Amazon SQS through the first-class `AWS_PROXY` QUEUE
//! subtypes over a router assembled INSIDE the test process: the action carried out in the
//! service that owns it as a session of the role the integration's `CredentialsArn` names, the
//! queue holding afterwards what the action did, and the write refused `400
//! BadRequestException` when the integration's `RequestParameters` leave a required parameter of
//! the subtype undefined.
//!
//! [`crate::apigatewayv2_sqs_subtypes_at_the_published_endpoint`] states and spans BOTH of those
//! rules — and pins the half only a socket can show, since it dials the address the api
//! published on the emulator a client STARTS — so what this file held was the same pair of rules
//! driven where the published authority is only text a request carries.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling pins over a wider table is where that reach is bought most cheaply, so it asserts
//! nothing, on purpose.
