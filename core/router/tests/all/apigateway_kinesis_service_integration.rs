// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns what it tests.
//!
//! It drove an API Gateway stage whose method integrates an AWS SERVICE ACTION of Amazon
//! Kinesis Data Streams — the call the `uri` names made under the role `credentials` names,
//! its answer mapped through the integration response the status selects, and the refusals a
//! role that may not make the call and a role this service cannot assume produce. Both the
//! stream api's crate and IAM's are in the API Gateway crate's own dependency closure, so all
//! three services mount on one engine inside that crate's own test target, where the suite now
//! is, as `services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/\
//! kinesis_service_integration.rs` — same rules, same rows, same reads.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a suite the
//! services of one crate's own closure can state end to end belongs in that crate.
