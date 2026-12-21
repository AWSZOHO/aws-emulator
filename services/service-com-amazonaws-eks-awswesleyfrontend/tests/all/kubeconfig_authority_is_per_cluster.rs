// SPDX-License-Identifier: CC0-1.0

//! The certificate authority a cluster publishes is the cluster's OWN.
//!
//! The RULE under test: **a cluster's `certificateAuthority.data` carries the
//! certificate authority Amazon EKS provisioned for THAT cluster
//! (`CertificateAuthority$createdBy` `EKS`, `signingStatus` `IN_USE`), so no two
//! clusters publish the same authority and two reads of one cluster publish the
//! same one — the material belongs to the cluster that published it rather than to
//! the service.**
//!
//! That the published material also VERIFIES the certificate served at the
//! cluster's endpoint is the rule of `kubeconfig_endpoint_trust.rs`; this suite is
//! about whose material it is.
//!
//! The rows differ along what the rule generalises over: which cluster published it
//! (three clusters, two in one region and one in another, so the material is shown
//! to be per cluster rather than per region or per service) and how often it is
//! read.

use crate::certificate_authority::{
    describe_authority, describe_cluster, published_certificates, str_member, REGION,
};
use crate::kubernetes_api::provisioned_cluster;
use crate::wire::emulator;

/// The second region a row is created in, so the rule is shown to hold per cluster
/// rather than per region.
const OTHER_REGION: &str = "eu-central-1";

#[tokio::test]
async fn each_cluster_publishes_a_certificate_authority_of_its_own() {
    let router = emulator();

    let clusters = [
        ("the first cluster", REGION, "kubeconfig-authority-one"),
        ("a second cluster in the same region", REGION, "kubeconfig-authority-two"),
        ("a cluster in another region", OTHER_REGION, "kubeconfig-authority-one"),
    ];
    let mut signers: Vec<(&str, String)> = Vec::new();
    for (case, region, name) in clusters {
        provisioned_cluster(&router, region, name).await;

        // The authority the cluster reports as its signer, read back as the resource
        // it is, and the material the cluster publishes.
        let described = describe_cluster(&router, region, name).await;
        let signer_id = str_member(
            case,
            "cluster.certificateAuthority.active.id",
            &described.body["cluster"]["certificateAuthority"]["active"]["id"],
        );
        let authority = describe_authority(&router, region, name, &signer_id).await;
        assert_eq!(
            authority.status, 200,
            "case {case:?}: the cluster's own certificate authority must be readable, got \
             {authority:?}"
        );
        assert_eq!(
            authority.body["certificateAuthority"]["createdBy"],
            serde_json::json!("EKS"),
            "case {case:?}: the authority a cluster publishes is the one Amazon EKS \
             provisioned for it, got {:?}",
            authority.body["certificateAuthority"]["createdBy"]
        );
        let signer = published_certificates(
            case,
            &str_member(
                case,
                "certificateAuthority.data",
                &authority.body["certificateAuthority"]["data"],
            ),
        )
        .join("");
        let published = published_certificates(
            case,
            &str_member(
                case,
                "cluster.certificateAuthority.data",
                &described.body["cluster"]["certificateAuthority"]["data"],
            ),
        );
        assert!(
            published.contains(&signer),
            "case {case:?}: the cluster must publish its own signer's certificate, got \
             {published:?} for signer {signer:?}"
        );

        // A second read publishes the same material: it is issued once, when the
        // cluster is created, and stored.
        let again = describe_cluster(&router, region, name).await;
        assert_eq!(
            again.body["cluster"]["certificateAuthority"]["data"],
            described.body["cluster"]["certificateAuthority"]["data"],
            "case {case:?}: two reads of one cluster publish the same material, got {:?}",
            again.body["cluster"]["certificateAuthority"]["data"]
        );
        signers.push((case, signer));
    }

    for (index, (case, signer)) in signers.iter().enumerate() {
        assert!(
            signer.starts_with("-----BEGIN CERTIFICATE-----"),
            "case {case:?}: the authority must decode to a PEM certificate block, got {signer:?}"
        );
        let repeats = signers
            .iter()
            .enumerate()
            .filter(|(other, (_, published))| *other != index && published == signer)
            .count();
        assert_eq!(
            repeats, 0,
            "case {case:?}: each cluster publishes an authority of its own, but one was \
             published twice"
        );
    }
}
