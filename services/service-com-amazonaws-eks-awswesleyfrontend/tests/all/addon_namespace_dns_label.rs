// SPDX-License-Identifier: CC0-1.0

//! What `CreateAddon` answers for the Kubernetes namespace an add-on is asked to be
//! installed into, driven over the wire through the same `MultiServiceRouter` the
//! production binary mounts (`tests/all/wire.rs`).
//!
//! The rule under test: **`namespaceConfig.namespace` is "the name of the Kubernetes
//! namespace to install the addon in. Must be a valid RFC 1123 DNS label", so a value
//! outside that LABEL form — its character set, its first and last character, or its
//! length — is refused 400 `InvalidParameterException` with the ONE sentence this API
//! states for the member, and nothing is installed; a value that IS a label installs the
//! add-on into it, and the add-on reports that namespace back.** The sentence is
//! entirely fixed text: it names neither the value the request carried nor which half of
//! the form that value broke, so a client cannot tell a too-long namespace from one
//! carrying an illegal character — which is the point, both being the same fault.
//!
//! The rows span what the rule generalises over rather than the one shape a recorded
//! request happens to have: the WAY the value misses the form (one character past the
//! maximum, far past it, an uppercase letter, a dot — which a Kubernetes object name may
//! carry but a label may not — an underscore, a space, a leading and a trailing hyphen,
//! and the empty value), and, on the accepted side, the FORM of the label (a single
//! character, a digit, a hyphenated name and the longest label the member accepts).
//!
//! The cluster helpers are `cluster_lifecycle`'s and the add-on helpers
//! `addon_lifecycle`'s: no suite grows its own client.

use service_com_amazonaws_eks_awswesleyfrontend::state::{
    MAX_DNS_LABEL_LEN, NAMESPACE_NOT_A_DNS_LABEL_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::addon_lifecycle::{create_addon, describe_addon};
use crate::cluster_lifecycle::{create, describe_when_active, minimal_request, REGION};
use crate::wire::{call, emulator, encode_label, error_code, Answer};

/// An add-on the published catalog carries for the Kubernetes version a minimal cluster
/// is created at, so every refusal below is about the NAMESPACE rather than about an
/// add-on this cluster could not take.
const ADDON: &str = "vpc-cni";

/// The add-on names the accepted rows install, one per row: an add-on name identifies
/// one add-on per cluster, so a row that installs cannot reuse a name an earlier row
/// installed.
const INSTALLED_BY_THE_ACCEPTED_ROWS: [&str; 4] =
    ["vpc-cni", "coredns", "aws-ebs-csi-driver", "kube-proxy"];

/// A cluster whose clock has carried it to `ACTIVE`, which is the state an add-on is
/// installed onto.
async fn active_cluster(router: &MultiServiceRouter, name: &str) {
    let created = create(router, &minimal_request(name)).await;
    assert_eq!(
        created.status, 200,
        "setup: creating the cluster {name:?} must succeed, got {created:?}"
    );
    describe_when_active(router, name).await;
}

/// `CreateAddon` for `addon` with `namespace` as its `namespaceConfig.namespace`.
async fn install_into(
    router: &MultiServiceRouter,
    cluster: &str,
    addon: &str,
    namespace: &str,
) -> Answer {
    create_addon(
        router,
        cluster,
        &serde_json::json!({
            "addonName": addon,
            "namespaceConfig": { "namespace": namespace },
        }),
    )
    .await
}

/// The add-on names `ListAddons` reports for `cluster`.
async fn listed(router: &MultiServiceRouter, cluster: &str) -> Vec<String> {
    let answer = call(
        router,
        REGION,
        "GET",
        &format!("/clusters/{}/addons", encode_label(cluster)),
        "",
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "ListAddons must be served, got {answer:?}"
    );
    answer.body["addons"]
        .as_array()
        .map(|names| {
            names
                .iter()
                .filter_map(|name| name.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn a_namespace_that_is_not_a_dns_label_is_refused_in_one_fixed_sentence() {
    const CLUSTER: &str = "addon-namespace-refused";
    let router = emulator();
    active_cluster(&router, CLUSTER).await;

    // (case, the namespace as sent)
    let refused: Vec<(&str, String)> = vec![
        (
            "one character past the maximum the member declares",
            "n".repeat(MAX_DNS_LABEL_LEN + 1),
        ),
        (
            "far past that maximum",
            format!("ns-{}", "a".repeat(MAX_DNS_LABEL_LEN * 3)),
        ),
        ("an uppercase letter", "Kube-System".to_string()),
        (
            "a dot, which a Kubernetes object name may carry and a label may not",
            "kube.system".to_string(),
        ),
        ("an underscore", "kube_system".to_string()),
        ("a space", "kube system".to_string()),
        ("a leading hyphen", "-kube-system".to_string()),
        ("a trailing hyphen", "kube-system-".to_string()),
        ("the empty value", String::new()),
    ];

    for (case, namespace) in &refused {
        let answer = install_into(&router, CLUSTER, ADDON, namespace).await;
        assert_eq!(
            (answer.status, error_code(&answer).as_str()),
            (400, "InvalidParameterException"),
            "case {case:?}: expected the parameter refusal, got {answer:?}"
        );
        let reported = answer.message();
        assert_eq!(
            reported, NAMESPACE_NOT_A_DNS_LABEL_MESSAGE,
            "case {case:?}: expected this API's namespace sentence, got {reported:?}"
        );
        assert!(
            namespace.is_empty() || !reported.contains(namespace.as_str()),
            "case {case:?}: the sentence must not echo the rejected value, got {reported:?}"
        );
        // Nothing of the add-on exists after the refusal: the read of it is the 404 a
        // name nothing holds earns, and the listing does not carry it.
        let described = describe_addon(&router, CLUSTER, ADDON).await;
        assert_eq!(
            (described.status, error_code(&described).as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: the refused add-on must not exist, got {described:?}"
        );
        assert!(
            listed(&router, CLUSTER).await.is_empty(),
            "case {case:?}: the refused add-on must not be listed"
        );
    }
}

#[tokio::test]
async fn a_namespace_that_is_a_dns_label_installs_the_addon_into_it() {
    const CLUSTER: &str = "addon-namespace-accepted";
    let router = emulator();
    active_cluster(&router, CLUSTER).await;

    // (case, the namespace as sent) — one accepted label form per add-on name.
    let accepted: Vec<(&str, String)> = vec![
        ("the shortest label", "a".to_string()),
        ("a digit", "9".to_string()),
        ("a hyphenated name", "tenant-apps-2026".to_string()),
        (
            "the longest label the member accepts",
            "n".repeat(MAX_DNS_LABEL_LEN),
        ),
    ];

    for ((case, namespace), addon) in accepted.iter().zip(INSTALLED_BY_THE_ACCEPTED_ROWS) {
        let created = install_into(&router, CLUSTER, addon, namespace).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected the install to be accepted, got {created:?}"
        );
        assert_eq!(
            created.addon()["namespaceConfig"]["namespace"],
            serde_json::json!(namespace),
            "case {case:?}: expected the requested namespace, got {:?}",
            created.addon()["namespaceConfig"]
        );
        // ROUND TRIP: the read of the add-on reports the namespace the create stored.
        let described = describe_addon(&router, CLUSTER, addon).await;
        assert_eq!(
            described.addon()["namespaceConfig"]["namespace"],
            serde_json::json!(namespace),
            "case {case:?}: expected the stored namespace on the read, got {described:?}"
        );
    }
}
