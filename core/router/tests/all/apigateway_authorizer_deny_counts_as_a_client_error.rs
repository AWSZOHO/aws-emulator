// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of a rule the OWNING crate now pins.
//!
//! What it held — a deployed REST stage whose method is gated by a `TOKEN` Lambda authorizer,
//! driven so that each answer the gate gives (the `403` an explicit `Deny` earns, the `401` a
//! request presenting nothing at the identity source earns, the integration's own answer for a
//! policy that admits the call) is then read back in the stage's own `AWS/ApiGateway` series: one
//! observation of `Count`, one of `4XXError` and one of `5XXError` per answered request, 1 in the
//! counter of the class the ANSWER falls in and 0 in the other — is read row for row by the API
//! Gateway crate's own `tests/all/stage_authorizer_refusal_counts_as_a_client_error.rs`, which
//! drives the same outcomes of an authorizer's returned policy (an explicit deny, a document
//! allowing nothing of the call, an authorizer that decided nothing, an admitted call) and asserts
//! that same attribution of each answer to the stage's counters. The DIMENSION SETS those series
//! are published under, the per-method `metricsEnabled` opt-in and the alarm built on a stage's
//! `5XXError` are [`crate::apigateway_stage_request_metrics`]'s, and how often the authorizer's
//! own function is invoked is [`crate::apigateway_held_token_authorizer_result_decides_each_token`]'s.
//! So the RULE stays asserted.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate enforces for the x86-64 release: the binary was over that budget, and a driving of a
//! rule the owning crate already pins is what gives way first.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change to touch this directory should delete it.
