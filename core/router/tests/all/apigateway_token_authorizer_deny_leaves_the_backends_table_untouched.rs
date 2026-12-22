// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of ONE rule whose rows a sibling suite carries whole.
//!
//! What it held — a `TOKEN` Lambda authorizer gating a deployed method whose `AWS_PROXY` backend
//! writes an item to a DynamoDB table, driven so that a policy which does not admit the call is
//! answered a terminal `403` with the integration never dispatched (the item the handler would
//! have put absent from DynamoDB's own strongly consistent read) while a policy that admits it
//! leaves that item present — is read row for row by
//! [`crate::apigateway_held_token_authorizer_result_decides_each_token`], over the same four
//! crates and the same table: its rows span both decisions, assert for each that "the integration
//! — and so the item it would write to DynamoDB — follows the decision that actually served the
//! request", re-read every key the earlier rows wrote, and add the HELD half of the gate this file
//! never reached. The answers themselves, the backend's un-run state and the access-log record are
//! the API Gateway crate's own `tests/all/stage_authorizer_deny_blocks_the_backend.rs`. So the RULE
//! stays asserted, on a wider table than this file drove.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate enforces for the x86-64 release: the binary was over that budget, and one of two
//! suites driving one rule over the same estate is what gives way first.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change to touch this directory should delete it.
