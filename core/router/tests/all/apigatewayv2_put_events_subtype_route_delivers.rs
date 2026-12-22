// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of one rule, kept because `automod` declares
//! one module per `.rs` file under `tests/all/` and this target refuses a file it cannot
//! declare.
//!
//! It drove an HTTP api whose route is the first-class `EventBridge-PutEvents` subtype over a
//! router assembled INSIDE the test process: the publication carried out as a session of the
//! role the integration's `CredentialsArn` names, the event reaching the target of every rule of
//! the named bus whose pattern matches it, the serving service's own `400 AccessDeniedException`
//! relayed with nothing delivered for a role that does not hold the action, and the same route
//! publishing once the grant is written onto that role.
//!
//! [`crate::apigatewayv2_put_events_subtype_at_the_published_endpoint`] states and spans that
//! rule — and pins the half only a socket can show, since it dials the address the api published
//! on the emulator a client STARTS — so what this file held was the same rule driven where the
//! published authority is only text a request carries.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling pins over a wider table is where that reach is bought most cheaply, so it asserts
//! nothing, on purpose.
