// SPDX-License-Identifier: CC0-1.0

//! Type definitions reached only by the `list_pod_identity_associations` operation.
//!
//! The `@generated` marker is absent on purpose, and this file is HAND-WRITTEN at a
//! generated path: the published model snapshot beside it is kept EXACTLY as shipped, and
//! the one shape that carries a member the snapshot does not declare —
//! `PodIdentityAssociationSummary$roleArn`, which every recorded
//! `ListPodIdentityAssociations` answer carries on each row — is declared from the small
//! overlay model `smithy-model/local-additions.json` instead (see
//! `smithy-model/LOCAL-ADDITIONS.md`).
//! The overlay restates that structure against the snapshot's own members and targets and
//! adds that one, so nothing about the wire is hand-written: the member names, the shape
//! ids and the targets all come from a model file.
//!
//! Each structure/union is declared exactly once across this service's `types/`
//! modules, and `types/mod.rs` re-exports them all.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-eks-awswesleyfrontend.json");

#[smithy_macros::smithy(shape = "com.amazonaws.eks#ListPodIdentityAssociationsRequest")]
#[derive(Debug, Clone, Default)]
pub struct ListPodIdentityAssociationsInput {
    pub cluster_name: String,
    pub namespace: Option<String>,
    pub service_account: Option<String>,
    pub max_results: Option<i32>,
    pub next_token: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.eks#ListPodIdentityAssociationsResponse")]
#[derive(Debug, Clone, Default)]
pub struct ListPodIdentityAssociationsOutput {
    pub associations: Option<Vec<PodIdentityAssociationSummary>>,
    pub next_token: Option<String>,
}

/// One row of the pod-identity association listing, declared from the overlay model — the
/// one shape of this service that carries a member the snapshot does not declare (see the
/// module docs).
#[smithy_macros::smithy(
    shape = "com.amazonaws.eks#PodIdentityAssociationSummary",
    model = "smithy-model/local-additions.json"
)]
#[derive(Debug, Clone, Default)]
pub struct PodIdentityAssociationSummary {
    pub cluster_name: Option<String>,
    pub namespace: Option<String>,
    pub service_account: Option<String>,
    /// The IAM role the association maps its service account to. Not in the snapshot,
    /// whose documentation of this shape lists the member as one the summary drops: every
    /// recorded listing answer carries it on each row.
    pub role_arn: Option<String>,
    pub association_arn: Option<String>,
    pub association_id: Option<String>,
    pub owner_arn: Option<String>,
}
