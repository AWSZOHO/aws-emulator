// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — the rule this suite pinned is pinned by
//! [`crate::apigateway_started_cognito_user_pools_gate`] and by three suites of the
//! `service-com-amazonaws-apigateway-backplanecontrolservice` crate, so its rows live there and
//! this module holds none.
//!
//! The rule — a deployed method whose `authorizationType` is `COGNITO_USER_POOLS` decides every
//! request at the edge, before its integration, and answers it synchronously: a value at the
//! authorizer's `Authorizer$identitySource` that is not a token one of the user pools its
//! `providerARNs` name signed authorized nobody, so the request is answered `401`
//! `{"message":"Unauthorized"}` with `UnauthorizedException` in `x-amzn-errortype` and the
//! integration is NOT dispatched, while a token such a pool signed reaches the integration, which
//! runs exactly once and whose own envelope is what the client is served — is asserted over every
//! presentation this suite drove (nothing at the identity source, the header carrying nothing, a
//! value that is no token, that value under the RFC 6750 bearer scheme, a token minted by a pool
//! the authorizer does not name, and the identity and access tokens of the pool it does) by
//! [`crate::apigateway_started_cognito_user_pools_gate`] against the STARTED binary over TLS and
//! by that crate's `stage_cognito_gate_spares_its_backend`, whose handler reports every
//! invocation through its OWN SDK before returning — the same side channel this suite used, so a
//! refused leg leaving the function uninvoked and an admitted leg invoking it exactly once is
//! read the same way there. The run count is read again through the function's own `AWS/Lambda`
//! `Invocations` series by that crate's `stage_cognito_gate_metered_refusals`.
//!
//! Why this module is empty rather than absent: the `core/router/tests/all` binary links every
//! service crate and every router suite, and it had reached the size ceiling the x86-64 release
//! links under. A duplicate of a rule another suite pins more strongly is the coverage that costs
//! that binary the most and buys the least, so it was the one to go.
