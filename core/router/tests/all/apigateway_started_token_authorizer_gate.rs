// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of one rule, kept because `automod` declares
//! one module per `.rs` file under `tests/all/` and this target refuses a file it cannot
//! declare.
//!
//! It drove the `TOKEN` Lambda-authorizer gate of a deployed REST stage against the emulator a
//! client STARTS, over its TLS port with request-signature verification on, for the two
//! decisive rows: a policy that allows `execute-api:Invoke` on the invoked method is served
//! `200` with the integration's own body, and one that denies it is refused `403` with the
//! integration never dispatched.
//!
//! [`crate::apigateway_token_authorizer_gate_over_narrowed_invoke_grants`] states and spans
//! that rule — the gate's FULL answer table, under the invocation grants a client narrows to
//! one authorizer and one method — so the two rows this file held were a second driving of it
//! through the heaviest harness in this target. That a stage is served whatever its request's
//! `Authorization` header carries, on the started binary with its own authentication on, is
//! read by the started-binary suites that keep their own rules —
//! [`crate::apigateway_started_cognito_user_pools_gate`] over the same front door, and
//! [`crate::apigateway_started_token_authorizer_backend_log_group`] over this same authorizer.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling pins over a wider table is where that reach is bought most cheaply, so it asserts
//! nothing, on purpose.
