// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — the rule this suite pinned is pinned by
//! [`crate::apigateway_started_cognito_user_pools_gate`] and by three suites of the
//! `service-com-amazonaws-apigateway-backplanecontrolservice` crate, so its rows live there and
//! this module holds none.
//!
//! The rule — a deployed method whose `authorizationType` is `COGNITO_USER_POOLS` decides every
//! request at the edge, BEFORE its integration, answering `401` `{"message":"Unauthorized"}` with
//! `UnauthorizedException` in `x-amzn-errortype` for a value no pool its `providerARNs` name
//! signed and the integration's own envelope for a token one of them minted, with the
//! `AWS_PROXY` function's own log group holding exactly one run per admitted request and nothing
//! for a refused one — is asserted, row for row and over the same wiring (the managed
//! execution-role policy, the wildcard `aws:SourceArn` grant of a whole api, and the log-group
//! read before any run and again once the group holds another request's run), by
//! [`crate::apigateway_started_cognito_user_pools_gate`] against the STARTED binary over TLS,
//! which is the stronger reading of the same observation channel. The same rule is read through
//! the handler's own SDK write by that crate's `stage_cognito_gate_spares_its_backend`, through
//! the narrowed `FilterLogEvents` selection by its
//! `stage_cognito_gate_watched_by_a_filtered_log_read`, over a served socket with complete HTTP
//! framing by its `stage_cognito_gate_on_the_served_wire`, and through the stage's own
//! `AWS/ApiGateway` counters and the function's own `AWS/Lambda` `Invocations` series by its
//! `stage_cognito_gate_metered_refusals`.
//!
//! Why this module is empty rather than absent: the `core/router/tests/all` binary links every
//! service crate and every router suite, and it had reached the size ceiling the x86-64 release
//! links under. A duplicate of a rule another suite pins more strongly is the coverage that costs
//! that binary the most and buys the least, so it was the one to go.
