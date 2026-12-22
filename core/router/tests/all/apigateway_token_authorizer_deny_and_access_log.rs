// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of a rule the OWNING crate now pins.
//!
//! What it held — a `TOKEN` Lambda authorizer gating a deployed method, the three answers such a
//! gate gives (the `403` an explicit `Deny` earns with API Gateway's own sentence and the
//! `AccessDeniedException` class, the `401` a request presenting nothing at the identity source
//! earns, and the integration's own answer for a policy that admits the call), that the backend
//! never ran for a refused request, and the ONE access-log record the stage writes for each answer
//! carrying its status, the request id the response reported and the stage-qualified path — is
//! read row for row by the API Gateway crate's own
//! `tests/all/stage_authorizer_deny_blocks_the_backend.rs`, which asserts those three halves of
//! one request together, over the same policies and the same two addressings of the stage (the
//! api's own `execute-api` host and the endpoint-label path this emulator publishes), reading "the
//! backend never ran" from that function's own CloudWatch Logs group and the record from the
//! destination the `accessLogSettings` name. Its sibling
//! `tests/all/stage_authorizer_decision_on_the_served_wire.rs` reads the same decisions as a
//! client of a served socket sees them, and
//! [`crate::apigateway_held_token_authorizer_result_decides_each_token`] drives the held half of
//! the same gate on the assembled router. So the RULE itself stays asserted, and the access-log
//! DELIVERY it read through is [`crate::apigateway_stage_access_log_destination_delivery`]'s.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate enforces for the x86-64 release: the binary was over that budget, and a second
//! driving of a rule the owning crate already pins is what gives way first — exactly as the
//! sibling [`crate::apigateway_started_token_authorizer_backend_log_group`] of this same family
//! already did.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change to touch this directory should delete it.
