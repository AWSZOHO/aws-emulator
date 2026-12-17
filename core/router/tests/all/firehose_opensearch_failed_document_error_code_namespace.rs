// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — merged into the crate suites that already pin the rule
//! it read.
//!
//! It read the `errorCode` namespace of a document an Amazon OpenSearch Service destination did
//! not take: `OS.` for an `Amazonopensearchservice` destination and `ES.` for the same offering
//! under its legacy `Elasticsearch` name, followed by Firehose's own exception name for the
//! class of the refusal, beside the index named in that kind's own member and the cluster's
//! wording in `errorMessage`. The Firehose crate's own
//! `tests/all/opensearch_destination_delivery/failed_document_error_output.rs` pins exactly that
//! rule — both destination kinds with their namespaces and `esIndexName`/`osIndexName` members,
//! and every class a delivery can fail in (the index mappings refusing a document, the cluster
//! refusing the destination's role, and an address no domain of this emulator answers at, whose
//! error output is that kind's own `ServiceUnavailable`) — mounting Amazon OpenSearch Service
//! and Amazon S3 beside Firehose on ONE engine, which that crate takes as dependencies, and
//! driving every reading over the same wire.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every suite, and its compiled code has to stay inside the link budget the
//! release is built under.
