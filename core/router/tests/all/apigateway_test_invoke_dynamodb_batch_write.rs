// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns what it tests.
//!
//! It drove what `TestInvokeMethod` does with a REST method whose `AWS` integration names the
//! batch write action of Amazon DynamoDB — the action performed with the rendered request
//! document under the integration's role, every write it asked for readable afterwards through
//! that service's own api, and a refused document writing nothing. Both DynamoDB's crate and
//! IAM's are in the API Gateway crate's own dependency closure, so all three services mount on
//! one engine inside that crate's own test target, where the suite now is, as
//! `services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/\
//! test_invoke_dynamodb_batch_write.rs` — same rule, same rows, same reads.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a suite the
//! services of one crate's own closure can state end to end belongs in that crate.
