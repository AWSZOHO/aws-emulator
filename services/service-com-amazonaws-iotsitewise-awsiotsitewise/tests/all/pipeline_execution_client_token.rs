// SPDX-License-Identifier: CC0-1.0

//! `StartPipelineExecution` is one of the operations this service's DATA endpoint
//! publishes no route for, so its `clientToken` is never read: every request naming
//! it is answered the endpoint's unknown-operation document from the request line
//! alone, whether it carries a token or not, so no token is ever spent on one.
//!
//! That rule is covered by `unpublished_data_operations`, whose rows carry this
//! operation's `clientToken` among the members a request may send. The
//! idempotency rule itself — a token names the CALL that spent it — is covered for
//! the creates this service does serve by `client_token_names_the_call`,
//! `client_token_spent_by_another_request` and `client_token_idempotency`.
