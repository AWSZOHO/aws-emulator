// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — the way the other empty suite files beside it are
//! (`opensearch_fresh_domain_readiness_and_upgrade`,
//! `opensearch_log_publishing_turned_on_by_an_update`): `automod` declares it as a module of
//! this target with nothing in it.
//!
//! Both rules it drove are pinned in the owning service's OWN crate, which mounts AWS IAM and
//! AWS STS beside Amazon OpenSearch Service on one shared engine — so the principal a decision
//! is taken for is the one `sts:GetCallerIdentity` answers for the key that signed, and every
//! data-plane request is sent to the address the control plane published:
//!
//! * that the host a control-plane read publishes serves THAT domain's document surface, over a
//!   table of routes and both addressings a client can use, by
//!   `services/service-com-amazonaws-opensearch-amazonopensearchservice/tests/all/`
//!   `domain_rest_data_plane.rs`, beside `domain_plane_address.rs` for the address itself and
//!   `index_document_writes.rs` for what a write stores and reads back;
//! * that a signed data-plane request is admitted when a policy in force allows the
//!   `es:ESHttp*` action its method asks for and refused `403` in AWS's own sentence when none
//!   does, with the grant on either side and the change driven in both directions, by
//!   `data_plane_iam_authorization.rs`, beside `data_plane_identity_grant_evidence.rs` and
//!   `data_plane_account_delegated_access_policy.rs`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every suite of this directory, and its compiled code has to stay inside
//! the link budget the merge gate may link: a second copy of a rule the owning crate already
//! pins is budget spent twice.
