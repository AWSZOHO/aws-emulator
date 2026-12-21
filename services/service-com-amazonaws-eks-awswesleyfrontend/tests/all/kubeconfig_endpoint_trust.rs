// SPDX-License-Identifier: CC0-1.0

//! The trust material a cluster PUBLISHES verifies the certificate presented at
//! the endpoint it is published beside.
//!
//! The RULE under test: **`Cluster$endpoint` is "the endpoint for your Kubernetes
//! API server" and `Certificate$data` is "the Base64-encoded certificate data
//! required to communicate with your cluster. Add this to the
//! `certificate-authority-data` section of the kubeconfig file for your cluster"
//! (`smithy_query(query="shape", shape="Certificate")`) — so the member is the
//! trust store a client builds and then dials the endpoint with, and what it
//! carries has to verify the certificate that endpoint actually presents: a client
//! that installs exactly that material and nothing else completes the handshake
//! and is served the Kubernetes API, while material that does not carry what the
//! endpoint presents is refused in the TLS layer before any request is served.**
//!
//! Beside that, the member carries the cluster's TRUST BUNDLE: every certificate
//! authority the cluster holds is published in it ("appending a successor CA adds
//! its public certificate to the cluster's trust bundle so that the cluster trusts
//! both CAs simultaneously", `CreateCertificateAuthority`). Whose material that is
//! — each cluster's own — is the rule of
//! `kubeconfig_authority_is_per_cluster.rs`.
//!
//! The rows differ along what the rule generalises over: the cluster and the region
//! it was created in (three clusters, two in one region and one in another), how
//! many certificate authorities the cluster holds when the material is read (the one
//! Amazon EKS provisioned with it, and that one plus an appended successor), and
//! what the client installs (the published material, the cluster's own authority
//! alone, and another cluster's authority alone). Over the client that installed the
//! published material, the rows continue into the Kubernetes paths such a client
//! calls on a cluster whose ONLY capacity is an ACTIVE Fargate profile: the
//! namespace collection read and written, and the pod collection of a namespace that
//! profile selects, with each object read back.
//!
//! The client is the raw, kubeconfig-built one `kubernetes_api.rs` dials with — a TCP
//! connection to the published address, TLS verified against nothing but the material
//! installed, and one HTTP/1.1 exchange. The rows that must be REFUSED are opened
//! through that module's own fallible connect
//! (`crate::kubernetes_api::tls_connection`), which answers the handshake error
//! instead of panicking, so both clients are built by the one place that builds them.

use service_com_amazonaws_eks_awswesleyfrontend::state::kubernetes_fargate::fargate_node_name;

use crate::certificate_authority::{
    append_authority, describe_authority, describe_cluster, published_certificates, str_member,
    REGION,
};
use crate::kubernetes_api::{dial, kubeconfig_of, provisioned_cluster, tls_connection, Kubeconfig};
use crate::kubernetes_fargate_scheduling::active_profile;
use crate::wire::emulator;

/// The second region a row is created in, so the rule is shown to hold per cluster
/// rather than per region.
const OTHER_REGION: &str = "eu-central-1";

/// The namespace the Fargate profile of this suite selects, which is the one a
/// kubeconfig-built client creates its pod in.
const SELECTED_NAMESPACE: &str = "default";

/// Open a TLS connection to `endpoint` trusting NOTHING but the certificates
/// `trusted_pem` carries, and answer what the handshake did: `Ok` for a handshake the
/// served certificate verified in, and the error it was refused with otherwise.
///
/// The connection is the crate's own ([`tls_connection`]); what this adds is that the
/// stream is dropped straight away, because what a row asserts is the handshake rather
/// than anything served over it.
async fn handshake(endpoint: &str, trusted_pem: &str) -> Result<(), String> {
    tls_connection(endpoint, trusted_pem)
        .await
        .map(|_connection| ())
}

/// The PEM of the certificate authority that signs for the cluster `cluster`, read
/// back through `DescribeCertificateAuthority` — the cluster's own root of trust, on
/// its own, without whatever else the cluster publishes beside it.
async fn signing_authority_pem(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    region: &str,
    cluster: &str,
) -> String {
    let described = describe_cluster(router, region, cluster).await;
    let id = str_member(
        case,
        "cluster.certificateAuthority.active.id",
        &described.body["cluster"]["certificateAuthority"]["active"]["id"],
    );
    let authority = describe_authority(router, region, cluster, &id).await;
    assert_eq!(
        authority.status, 200,
        "case {case:?}: the cluster's own certificate authority must be readable, got \
         {authority:?}"
    );
    let data = str_member(
        case,
        "certificateAuthority.data",
        &authority.body["certificateAuthority"]["data"],
    );
    published_certificates(case, &data).join("")
}

// ---------------------------------------------------------------------------
// RULE: the material a cluster publishes verifies the certificate served at that
// cluster's published endpoint, and material that does not carry it is refused.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn published_trust_material_verifies_the_published_endpoint() {
    let router = emulator();

    // Three clusters, two in one region and one in another: the material is read
    // per cluster, so the rule is shown to hold per cluster rather than once.
    let clusters = [
        ("the first cluster", REGION, "kubeconfig-trust-one"),
        ("a second cluster in the same region", REGION, "kubeconfig-trust-two"),
        ("a cluster in another region", OTHER_REGION, "kubeconfig-trust-one"),
    ];
    let mut published: Vec<(&str, &str, &str, Kubeconfig)> = Vec::new();
    for (case, region, name) in clusters {
        let config = provisioned_cluster(&router, region, name).await;
        published.push((case, region, name, config));
    }

    for (case, region, name, config) in &published {
        // The row's own material verifies its own endpoint, and the API answers over
        // the connection it opened.
        let answered = handshake(&config.endpoint, &config.certificate_authority_pem).await;
        assert!(
            answered.is_ok(),
            "case {case:?}: the certificate served at the cluster's own endpoint must verify \
             against the material it published, got {answered:?}"
        );
        let listed = dial(config, case, "GET", "/api/v1/namespaces", None).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: a client built from the published pair must be served the \
             Kubernetes API, got {listed:?}"
        );

        // The published material carries the cluster's own certificate authority, so
        // what a client installs is the cluster's trust bundle and not a bundle the
        // service hands out with no cluster behind it.
        let own = signing_authority_pem(&router, case, region, name).await;
        let installed = published_certificates(case, &{
            let described = describe_cluster(&router, region, name).await;
            str_member(
                case,
                "cluster.certificateAuthority.data",
                &described.body["cluster"]["certificateAuthority"]["data"],
            )
        });
        assert!(
            installed.contains(&own),
            "case {case:?}: the cluster's own certificate authority must be among the \
             certificates it publishes, got {installed:?} for authority {own:?}"
        );

        // Material that does NOT carry what the endpoint presents is refused in the
        // TLS layer: the cluster's own authority on its own, and another cluster's.
        let refused = handshake(&config.endpoint, &own).await;
        assert!(
            refused.is_err(),
            "case {case:?}: material that does not carry the certificate the endpoint \
             presents must be refused, got {refused:?}"
        );
        for (other_case, other_region, other_name, _) in &published {
            if other_name == name && other_region == region {
                continue;
            }
            let other = signing_authority_pem(&router, other_case, other_region, other_name).await;
            let refused = handshake(&config.endpoint, &other).await;
            assert!(
                refused.is_err(),
                "case {case:?}: the certificate authority of {other_case:?} alone must not \
                 verify this endpoint, got {refused:?}"
            );
        }

        // What the endpoint PRESENTS is the one certificate every address this
        // emulator opens is served under, so a client holding only that reaches the
        // cluster — and the cluster publishes it, which is what makes the two
        // clients above agree.
        let served = emulator_server::TlsCertificateAuthority::for_this_process().pem();
        let accepted = handshake(&config.endpoint, &served).await;
        assert!(
            accepted.is_ok(),
            "case {case:?}: the certificate the endpoint presents must be the one this \
             emulator serves every address under, got {accepted:?}"
        );
        assert!(
            installed
                .iter()
                .any(|certificate| *certificate == format!("{}\n", served.trim())),
            "case {case:?}: the certificate the endpoint presents must be among the \
             certificates the cluster publishes, got {installed:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// RULE: an appended certificate authority joins the cluster's trust bundle, so it
// joins what the cluster publishes — and the published material still verifies the
// endpoint.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn an_appended_authority_joins_the_published_trust_material() {
    let router = emulator();
    let case = "a cluster with a successor certificate authority";
    let cluster = "kubeconfig-trust-rotation";
    let before = provisioned_cluster(&router, REGION, cluster).await;
    let installed_before = published_certificates(case, &{
        let described = describe_cluster(&router, REGION, cluster).await;
        str_member(
            case,
            "cluster.certificateAuthority.data",
            &described.body["cluster"]["certificateAuthority"]["data"],
        )
    });

    let appended = append_authority(&router, REGION, cluster, None).await;
    assert_eq!(
        appended.status, 200,
        "case {case:?}: expected 200 from CreateCertificateAuthority, got {appended:?}"
    );
    let successor_id = str_member(
        case,
        "certificateAuthority.id",
        &appended.body["certificateAuthority"]["id"],
    );
    let successor = describe_authority(&router, REGION, cluster, &successor_id).await;
    let successor_pem = published_certificates(
        case,
        &str_member(
            case,
            "certificateAuthority.data",
            &successor.body["certificateAuthority"]["data"],
        ),
    )
    .join("");

    let described = describe_cluster(&router, REGION, cluster).await;
    let after = kubeconfig_of(cluster, &described);
    let installed_after = published_certificates(case, &{
        str_member(
            case,
            "cluster.certificateAuthority.data",
            &described.body["cluster"]["certificateAuthority"]["data"],
        )
    });

    assert!(
        installed_after.contains(&successor_pem),
        "case {case:?}: the appended authority must join the material the cluster publishes, \
         got {installed_after:?} for successor {successor_pem:?}"
    );
    assert_eq!(
        installed_after.len(),
        installed_before.len() + 1,
        "case {case:?}: appending one authority adds one certificate to the published \
         material, got {installed_after:?} after {installed_before:?}"
    );
    for (row, config) in [("before the append", &before), ("after it", &after)] {
        let answered = handshake(&config.endpoint, &config.certificate_authority_pem).await;
        assert!(
            answered.is_ok(),
            "case {case:?} {row}: the material the cluster publishes must verify the \
             certificate served at its endpoint, got {answered:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// RULE: what answers at the published endpoint, to a client that installed the
// published material, is the Kubernetes API — on a cluster whose only capacity is
// an ACTIVE Fargate profile.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_kubeconfig_built_client_is_served_the_kubernetes_api_of_a_fargate_cluster() {
    let router = emulator();
    let cluster = "kubeconfig-fargate-api";
    let config = provisioned_cluster(&router, REGION, cluster).await;
    // Its ONLY capacity: one Fargate profile selecting the namespace the pod below is
    // created in, created and waited for through the crate's own driver.
    active_profile(
        &router,
        cluster,
        "kubeconfig-profile",
        &serde_json::json!([{ "namespace": SELECTED_NAMESPACE }]),
    )
    .await;

    // The rows are the requests such a client makes: the namespace collection read and
    // written, and the pod collection of the namespace the profile selects.
    let pod = "kubeconfig-pod";
    let namespace = "aws-observability";
    let pods_path = format!("/api/v1/namespaces/{SELECTED_NAMESPACE}/pods");
    let rows: [(&str, &str, &str, Option<serde_json::Value>, u16); 3] = [
        (
            "the namespace collection, read",
            "GET",
            "/api/v1/namespaces",
            None,
            200,
        ),
        (
            "a namespace, created",
            "POST",
            "/api/v1/namespaces",
            Some(serde_json::json!({
                "apiVersion": "v1",
                "kind": "Namespace",
                "metadata": { "name": namespace },
            })),
            201,
        ),
        (
            "a pod of the namespace the profile selects, created",
            "POST",
            pods_path.as_str(),
            Some(serde_json::json!({
                "apiVersion": "v1",
                "kind": "Pod",
                "metadata": { "name": pod },
                "spec": {
                    "containers": [{
                        "name": "app",
                        "image": "public.ecr.aws/nginx/nginx:1.27",
                    }],
                },
            })),
            201,
        ),
    ];
    for (case, method, path, body, expected) in &rows {
        let answered = dial(&config, case, method, path, body.as_ref()).await;
        assert_eq!(
            answered.status, *expected,
            "case {case:?}: expected HTTP {expected} from the published endpoint, got {answered:?}"
        );
    }

    // ROUND TRIP: each object the client created is read back through the collection
    // and by name, over the same verified connection.
    let listed = dial(
        &config,
        "the namespaces after the create",
        "GET",
        "/api/v1/namespaces",
        None,
    )
    .await;
    let names: Vec<String> = listed.body["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|item| item["metadata"]["name"].as_str().map(str::to_string))
        .collect();
    assert!(
        names.iter().any(|held| held == namespace),
        "case \"the namespaces after the create\": the namespace the client created must be \
         listed, got {names:?}"
    );

    let read = dial(
        &config,
        "the pod, read back",
        "GET",
        &format!("/api/v1/namespaces/{SELECTED_NAMESPACE}/pods/{pod}"),
        None,
    )
    .await;
    assert_eq!(
        read.status, 200,
        "case \"the pod, read back\": the pod must be readable, got {read:?}"
    );
    assert_eq!(
        read.body["spec"]["containers"][0]["image"],
        serde_json::json!("public.ecr.aws/nginx/nginx:1.27"),
        "case \"the pod, read back\": the spec the cluster admitted is the one it reports, got \
         {read:?}"
    );
    // The capacity it was placed on is the Fargate profile's, which is the only
    // capacity this cluster has.
    assert_eq!(
        read.body["spec"]["nodeName"],
        serde_json::json!(fargate_node_name(SELECTED_NAMESPACE, pod)),
        "case \"the pod, read back\": the pod must be placed on the profile's own capacity, got \
         {read:?}"
    );
}
