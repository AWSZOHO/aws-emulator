// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — merged into the crate suites that already pin each half
//! of the rule it read.
//!
//! It read, in two halves, that an index's mappings decide which documents a cluster takes and
//! that a Firehose destination indexes exactly those and parks the rest:
//!
//! * the DOMAIN's half — what a mapped field takes as its `coerce` parameter is set and the
//!   index's own `index.mapping.coerce` default behind it, over the forms a value can arrive in
//!   — is pinned by the Amazon OpenSearch Service crate's own tables at
//!   `services/service-com-amazonaws-opensearch-amazonopensearchservice/src/state/ingest.rs`,
//!   where that verdict is taken;
//! * the FIREHOSE half — each delivered record indexed only where the mappings accept it and
//!   each refused one written to the destination's Amazon S3 backup under
//!   `AmazonOpenSearchService-failed/` carrying the record's own bytes and the cluster's reason —
//!   is pinned by that crate's own
//!   `tests/all/opensearch_destination_delivery/failed_document_error_output.rs`, which mounts
//!   Amazon OpenSearch Service and Amazon S3 beside Firehose on ONE engine and drives a mixed
//!   batch against a strict mapping over a field of each class the mappings judge a value by.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every suite, and its compiled code has to stay inside the link budget the
//! release is built under.
