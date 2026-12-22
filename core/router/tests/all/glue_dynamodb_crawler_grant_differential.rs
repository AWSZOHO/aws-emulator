// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns what it tests.
//!
//! It drove the permission differential of a Glue crawler over an Amazon DynamoDB target — the
//! FORM a grant of the crawl's two table reads is written in (the calls named one by one, a
//! wildcard over the table service's actions, every resource, a wildcarded ARN scope, a
//! name-prefix wildcard), where that document lives, and the half-grant that leaves the identical
//! create refused naming the scan. It mounted Glue, IAM and Amazon DynamoDB on one engine, which
//! is exactly what the Glue crate's own suite over this rule already does, so the forms are
//! driven there instead, as one more axis of its table:
//! `services/service-com-amazonaws-glue-awsglue/tests/all/crawler_dynamodb_target_grant_propagation.rs`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
