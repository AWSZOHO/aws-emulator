// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving, on the STARTED binary, of a rule the owning crate's
//! in-process suites pin, kept because `automod` declares one module per `.rs` file under
//! `tests/all/` and this target refuses a file it cannot declare.
//!
//! The rule it drove — a request to a deployed method whose `authorizationType` is
//! `COGNITO_USER_POOLS` is decided at the edge, before its integration: a value at the
//! authorizer's identity source that no named user pool signed is answered `401` with the fixed
//! `{"message":"Unauthorized"}` body and the `UnauthorizedException` class, with the method's
//! `AWS_PROXY` function never run, while a token such a pool minted reaches the integration,
//! which runs exactly once — is pinned by the three suites of the crate that owns the gate, as
//! this file's own header named them:
//! `services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/`'s
//! `stage_cognito_gate_on_the_served_wire` (the same decision over a SERVED socket),
//! `stage_cognito_gate_spares_its_backend` (the backend never run) and
//! `stage_cognito_gate_watched_by_a_filtered_log_read` (the narrowed log read that shows it).
//! So nothing this file asserted is unasserted now.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace, and the x86-64 release refuses to link a binary whose
//! code reaches further than the limit the merge gate measures — a binary that does not link
//! blocks every release. A second driving of a rule a sibling pins, through the heaviest
//! harness in this target (a suite that STARTS the binary carries the largest body of all), is
//! where that reach is bought most cheaply, so it asserts nothing, on purpose. The next change
//! that can delete a path should remove this file.
