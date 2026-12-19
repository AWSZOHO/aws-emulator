// SPDX-License-Identifier: CC0-1.0

//! How long the OIDC provider a cluster announces is SERVED for: exactly as long as the
//! cluster itself.
//!
//! RULE under test: the documents published under `Cluster$identity.oidc.issuer` are served
//! for the cluster that announced that issuer and for no other — so every address under an
//! announced issuer answers while this service holds that cluster, every one of them is
//! answered `404` naming no provider document once the cluster is gone, and the removal of
//! one cluster leaves every other cluster's provider answering. The documents' contents are
//! recorded behaviour, not modelled: the EKS model types the member as a plain `String`
//! (`smithy_query(query="shape", shape="OIDC")`).
//!
//! That is the other half of the fetch a relying party makes: a client that registered the
//! issuer follows it again later, and after the cluster is deleted it has to get an ANSWER —
//! a refusal — rather than somebody else's metadata or nothing at all.
//!
//! The rows span what the rule generalises over: which document under the issuer is
//! addressed (the provider metadata, and the key set its `jwks_uri` announces), how it is
//! addressed (by the whole URL the member published, and by the path alone, which is what
//! reaches this emulator once a client has dialled the host in that URL), and which cluster
//! announced it (two clusters in two Regions, one deleted and one kept).
//!
//! The harness is the crate's own: the emulator with both EKS planes and the cluster
//! provision (`kubernetes_api.rs`), the control-plane wire (`wire.rs`), and the anonymous
//! fetch every relying party makes (`cluster_oidc_provider_documents.rs`) — the fetches
//! below carry no `Authorization` header at all.

use serde_json::json;
use service_com_amazonaws_eks_awswesleyfrontend::state::{
    cluster_not_found_message, oidc_id_of_issuer, oidc_key_set_uri,
    oidc_provider_not_found_message, STATUS_DELETING,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::certificate_authority::describe_cluster;
use crate::cluster_oidc_provider_documents::{announced_issuer, fetch, path_of, DISCOVERY_PATH};
use crate::kubernetes_api::{emulator_with_pod_identity, provisioned_cluster};
use crate::wire::{call, encode_label, error_code, read_until};

/// The cluster whose provider is taken away, and the one that keeps serving beside it: two
/// Regions, so what a deletion removes is shown to be the deleted cluster's OWN provider.
const RETIRED: (&str, &str) = ("us-west-2", "oidc-provider-retired");
const KEPT: (&str, &str) = ("eu-west-1", "oidc-provider-kept");

/// Every address the documents of the provider `issuer` publishes are reached at, as
/// `(case, request target)` pairs: the provider metadata at the one discovery path under the
/// issuer, and the key set at the `jwks_uri` that metadata announces
/// ([`oidc_key_set_uri`]) — each addressed twice, by the whole URL a client read out of the
/// published member and by the path alone.
fn provider_targets(issuer: &str) -> Vec<(String, String)> {
    let mut targets = Vec::new();
    for (document, url) in [
        ("the provider metadata", format!("{issuer}{DISCOVERY_PATH}")),
        ("the key set it announces", oidc_key_set_uri(issuer)),
    ] {
        targets.push((format!("{document}, by its whole URL"), url.clone()));
        targets.push((format!("{document}, by its path"), path_of(document, &url)));
    }
    targets
}

/// `DeleteCluster` for one cluster, as a client sends it.
async fn delete_cluster(router: &MultiServiceRouter, region: &str, name: &str) {
    let accepted = call(
        router,
        region,
        "DELETE",
        &format!("/clusters/{}", encode_label(name)),
        "",
    )
    .await;
    assert_eq!(
        accepted.status, 200,
        "cluster {name:?}: expected the delete to be accepted, got {accepted:?}"
    );
    assert_eq!(
        accepted.cluster()["status"],
        json!(STATUS_DELETING),
        "cluster {name:?}: expected the accepted delete to report {STATUS_DELETING}, got \
         {accepted:?}"
    );
}

/// RULE: an announced issuer serves its provider's documents for as long as the cluster
/// that announced it exists, answers `404` for all of them once that cluster is gone, and
/// no other cluster's provider is touched by that removal.
#[tokio::test]
async fn a_providers_documents_are_served_for_as_long_as_their_cluster() {
    let (router, _engine) = emulator_with_pod_identity();
    for (region, name) in [RETIRED, KEPT] {
        provisioned_cluster(&router, region, name).await;
    }
    let (retired_issuer, _) = announced_issuer(&router, RETIRED.0, RETIRED.1).await;
    let (kept_issuer, _) = announced_issuer(&router, KEPT.0, KEPT.1).await;
    assert_ne!(
        retired_issuer, kept_issuer,
        "two clusters announce two issuers, got {retired_issuer} for both"
    );

    // While both clusters exist, every address of both providers answers.
    for (owner, issuer) in [
        ("the cluster being deleted", &retired_issuer),
        ("the cluster that stays", &kept_issuer),
    ] {
        for (document, target) in provider_targets(issuer) {
            let case = format!("{owner}: {document}, before the delete");
            let answered = fetch(&router, &case, &target).await;
            assert_eq!(
                answered.status, 200,
                "case {case:?}: {target} must be served while the cluster exists, got \
                 {answered:?}"
            );
        }
    }

    delete_cluster(&router, RETIRED.0, RETIRED.1).await;

    // The documents go when the CLUSTER goes, not when the delete is accepted: inside the
    // window the deletion runs in the cluster is still this service's, so a relying party
    // acting straight after the delete still reads the provider describing itself.
    let case = "inside the deletion window";
    let during = fetch(&router, case, &format!("{retired_issuer}{DISCOVERY_PATH}")).await;
    assert_eq!(
        during.status, 200,
        "case {case:?}: a cluster that is still being deleted still has its provider, got \
         {during:?}"
    );
    assert_eq!(
        during.body["issuer"],
        json!(retired_issuer),
        "case {case:?}: expected the document to keep naming {retired_issuer}, got {:?}",
        during.body
    );

    // Once the clock has finished the deletion the cluster is held by nothing. Looked at
    // again until that holds rather than waited out ([`crate::wire::read_until`]).
    let gone = read_until(
        "the deletion finishes",
        "the deleted cluster became absent",
        || describe_cluster(&router, RETIRED.0, RETIRED.1),
        |read| read.status == 404,
    )
    .await;
    assert_eq!(
        error_code(&gone),
        "ResourceNotFoundException",
        "a cluster whose deletion finished is not found, got {gone:?}"
    );
    assert_eq!(
        gone.message(),
        cluster_not_found_message(RETIRED.1),
        "the read names the cluster it could not resolve, got {gone:?}"
    );

    // ...and with it its provider: every address under the issuer it announced is refused,
    // with the id that issuer carries named and no document of a provider in the body.
    let retired_id = oidc_id_of_issuer(&retired_issuer)
        .unwrap_or_else(|| panic!("the announced issuer {retired_issuer} must carry its id"))
        .to_string();
    for (document, target) in provider_targets(&retired_issuer) {
        let case = format!("the deleted cluster: {document}");
        let answered = fetch(&router, &case, &target).await;
        assert_eq!(
            answered.status, 404,
            "case {case:?}: {target} must not be served once the cluster is gone, got \
             {answered:?}"
        );
        assert_eq!(
            answered.body["message"],
            json!(oidc_provider_not_found_message(&retired_id)),
            "case {case:?}: expected the refusal to name the provider's id {retired_id}, got \
             {:?}",
            answered.body
        );
        assert!(
            answered.body.get("issuer").is_none() && answered.body.get("keys").is_none(),
            "case {case:?}: {target} must answer no provider document, got {:?}",
            answered.body
        );
    }

    // The cluster that stays is untouched by that removal: its own provider goes on serving
    // every one of its documents, and its metadata still describes itself.
    for (document, target) in provider_targets(&kept_issuer) {
        let case = format!("the cluster that stays: {document}");
        let answered = fetch(&router, &case, &target).await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: {target} must go on being served, got {answered:?}"
        );
    }
    let case = "the cluster that stays: its metadata after the other delete";
    let kept_metadata = fetch(&router, case, &format!("{kept_issuer}{DISCOVERY_PATH}")).await;
    assert_eq!(
        kept_metadata.body["issuer"],
        json!(kept_issuer),
        "case {case:?}: expected the document to name {kept_issuer}, got {:?}",
        kept_metadata.body
    );
    assert_eq!(
        kept_metadata.body["jwks_uri"],
        json!(oidc_key_set_uri(&kept_issuer)),
        "case {case:?}: expected the key set under its own issuer, got {:?}",
        kept_metadata.body
    );
}
