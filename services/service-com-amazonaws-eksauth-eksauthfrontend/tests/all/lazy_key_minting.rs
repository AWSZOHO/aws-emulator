// SPDX-License-Identifier: CC0-1.0

//! WHICH clusters hold key material, and when.
//!
//! A cluster's key id is that key's own thumbprint, so an id can only ever name a key
//! something already minted. RESOLVING a presented `kid` is therefore a read: it compares
//! the presented value against the key material that exists and mints none — not for the
//! cluster the request addresses, and above all not for the clusters it does not. The
//! calls that NEED a key are the ones that mint one: signing a token, and publishing the
//! key set (or the id of the key the cluster announces).
//!
//! The rows span what the rule generalises over: how many clusters the service holds and
//! which of them the request addresses (a registered one, a different registered one, one
//! that is not registered at all), what the presented value is (a token a cluster really
//! issued, a well-formed value naming a key nothing published, a value that is not a
//! token), and every caller of the key accessors in turn. The wire half drives
//! `POST /clusters/{clusterName}/assume-role-for-pod-identity` through the harness
//! `tests/all/assume_role_for_pod_identity.rs` owns; the seam half asks the state
//! accessors directly, because WHICH record holds a key is not an output member.

use std::time::SystemTime;

use service_com_amazonaws_eksauth_eksauthfrontend::state::{
    encode_jwt_segment, parse_service_account_token, service_state, ServiceAccountTokenRequest,
    TokenRejection, DEFAULT_REGION,
};

use crate::assume_role_for_pod_identity::{Harness, SEEDS};
use crate::rejection_errors::token_for_key;

/// The cluster whose Kubernetes API server issues the tokens these rows present, and so
/// the one cluster with a reason to hold key material.
const ISSUER: &str = SEEDS[0].cluster;

/// The other seeded cluster: registered, addressed by some rows, and never asked for a
/// token.
const OTHER_CLUSTER: &str = SEEDS[3].cluster;

/// A cluster name no registration used, so a request naming it addresses no resource.
const UNREGISTERED_CLUSTER: &str = "no-such-cluster";

/// The role every extra cluster's association points at — the same role the seeded world
/// uses, so nothing about these clusters is special but their number.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/pod-role";

/// Cluster names to register beside the seeded two, so the store is big enough that a
/// scan over all of it would be visible. They differ along the form the modelled
/// `ClusterName` admits (`^[0-9A-Za-z][A-Za-z0-9\-_]*$`, 1 to 100 characters, as
/// `smithy_query shape=ClusterName` states): one character, a leading digit, upper case,
/// underscores, hyphens and the longest name EKS accepts.
fn extra_cluster_names() -> Vec<String> {
    let mut names: Vec<String> = [
        "a",
        "9lives",
        "Z",
        "ops_cluster",
        "ops-cluster",
        "MixedCase2",
        "staging",
        "eu-west-1-workers",
    ]
    .iter()
    .map(|name| (*name).to_string())
    .collect();
    names.push("c".repeat(100));
    names
}

/// The seeded world plus [`extra_cluster_names`], every cluster carrying one association,
/// registered through the state seam exactly as the EKS control plane would.
fn harness_with_many_clusters() -> (Harness, Vec<String>) {
    let harness = Harness::seeded();
    let extras = extra_cluster_names();
    {
        let state =
            service_state(&*harness.engine).expect("the engine carries this service's state");
        let mut guard = state.lock();
        for name in &extras {
            guard
                .register_cluster(name, DEFAULT_REGION)
                .unwrap_or_else(|| panic!("{name} is a cluster name EKS accepts"));
            guard
                .associate_pod_identity(name, "default", "my-sa", ROLE_ARN)
                .unwrap_or_else(|refusal| {
                    panic!("cluster {name} takes an association, got {refusal:?}")
                });
        }
    }
    (harness, extras)
}

/// The names of the clusters that HOLD key material, read without minting any.
fn clusters_holding_key_material(harness: &Harness) -> Vec<String> {
    let state = service_state(&*harness.engine).expect("the engine carries this service's state");
    let guard = state.lock();
    let mut holding: Vec<String> = guard
        .clusters
        .values()
        .filter(|cluster| cluster.minted_signing_key_id().is_some())
        .map(|cluster| cluster.name.clone())
        .collect();
    holding.sort();
    holding
}

/// A value in the FORM a cluster issues whose `kid` is a key id nothing published, made
/// different per `seed`.
fn value_naming_an_unpublished_key(seed: u8) -> String {
    token_for_key(&encode_jwt_segment([seed; 32]))
}

/// Three base64url segments whose first one is not a JOSE header at all: the layer BEFORE
/// any key id is resolved.
fn value_that_is_not_a_token() -> String {
    format!(
        "{}.{}.{}",
        encode_jwt_segment("not a JOSE header"),
        encode_jwt_segment("{}"),
        encode_jwt_segment([0_u8; 32]),
    )
}

/// OVER THE WIRE: an exchange mints key material for the cluster that SIGNED the token
/// and for no other cluster the service holds, whichever cluster the request addresses and
/// whatever value it presents.
#[tokio::test]
async fn an_exchange_mints_no_key_for_the_clusters_it_does_not_address() {
    let (harness, extras) = harness_with_many_clusters();
    // The one call that needs a key: the issuer signs a token, so the issuer — and only
    // the issuer — has a reason to hold one.
    let issued = harness.token(&SEEDS[0]);
    let first_extra = extras[0].clone();
    assert_eq!(
        clusters_holding_key_material(&harness),
        vec![ISSUER.to_string()],
        "signing a token must mint the signing cluster's key and nothing else"
    );

    // (case, the cluster addressed, the presented value, the status the exchange answers)
    let rows: Vec<(String, &str, String, u16)> = vec![
        (
            "the token the addressed cluster issued".to_string(),
            ISSUER,
            issued.clone(),
            200,
        ),
        (
            format!("that token presented to the other seeded cluster {OTHER_CLUSTER}"),
            OTHER_CLUSTER,
            issued.clone(),
            400,
        ),
        (
            format!("that token presented to {first_extra}, registered after the seeds"),
            first_extra.as_str(),
            issued.clone(),
            400,
        ),
        (
            "a value naming a key id no cluster publishes, addressed to the issuer".to_string(),
            ISSUER,
            value_naming_an_unpublished_key(0x5a),
            400,
        ),
        (
            format!("a value naming a key id no cluster publishes, addressed to {OTHER_CLUSTER}"),
            OTHER_CLUSTER,
            value_naming_an_unpublished_key(0x17),
            400,
        ),
        (
            "a value naming a key id no cluster publishes, addressed to an unregistered cluster"
                .to_string(),
            UNREGISTERED_CLUSTER,
            value_naming_an_unpublished_key(0xa3),
            400,
        ),
        (
            "a value that is not a token, addressed to the issuer".to_string(),
            ISSUER,
            value_that_is_not_a_token(),
            400,
        ),
    ];

    for (case, cluster, token, expected_status) in &rows {
        let (status, body) = harness.assume(cluster, token).await;
        assert_eq!(
            status, *expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {status} {body}"
        );
        let holding = clusters_holding_key_material(&harness);
        assert_eq!(
            holding,
            vec![ISSUER.to_string()],
            "case {case:?}: only the cluster that signed a token may hold key material, \
             got {holding:?}"
        );
    }

    // The observation is not vacuous: a SECOND cluster that signs a token does hold key
    // material afterwards, so the rows above report absence rather than blindness.
    let other_token = harness.token(&SEEDS[3]);
    let mut both = vec![ISSUER.to_string(), OTHER_CLUSTER.to_string()];
    both.sort();
    assert_eq!(
        clusters_holding_key_material(&harness),
        both,
        "a second cluster that signs a token holds its own key"
    );
    let (status, body) = harness.assume(OTHER_CLUSTER, &other_token).await;
    assert_eq!(
        status, 200,
        "the token {OTHER_CLUSTER} issued must exchange, got {status} {body}"
    );
}

/// What one row of the seam table asks of a cluster.
#[derive(Debug)]
enum Call {
    /// Resolve a presented key id against every cluster the service holds.
    ResolveAcrossTheService(String),
    /// Ask ONE cluster whether it publishes a presented key id.
    AskTheCluster(String),
    /// Read a presented token through the cluster's own verification.
    VerifyPresentedToken(String),
    /// Publish the cluster's key set.
    PublishTheKeySet,
    /// Publish the id of the key the cluster announces.
    PublishTheKeyId,
    /// Sign a projected service account token.
    SignAToken,
}

/// Make `call` against the cluster named `cluster` and answer what it reported, as a
/// string a row can assert on.
fn make_call(harness: &Harness, cluster: &str, call: &Call) -> String {
    let state = service_state(&*harness.engine).expect("the engine carries this service's state");
    let mut guard = state.lock();
    match call {
        Call::ResolveAcrossTheService(key_id) => {
            format!("resolved={}", guard.resolves_signing_key(key_id))
        }
        Call::AskTheCluster(key_id) => {
            let cluster = guard
                .cluster(cluster)
                .unwrap_or_else(|| panic!("cluster {cluster} is registered"));
            format!("publishes={}", cluster.publishes_signing_key(key_id))
        }
        Call::VerifyPresentedToken(token) => {
            let headers =
                parse_service_account_token(token).expect("the row presents a readable JWT");
            let cluster = guard
                .cluster(cluster)
                .unwrap_or_else(|| panic!("cluster {cluster} is registered"));
            match cluster.verify_service_account_token(token, &headers, SystemTime::now()) {
                Ok(identity) => format!(
                    "named={}/{}",
                    identity.namespace, identity.service_account
                ),
                Err(TokenRejection::UnpublishedKey) => "rejected=UnpublishedKey".to_string(),
                Err(other) => format!("rejected={other:?}"),
            }
        }
        Call::PublishTheKeySet => {
            let cluster = guard
                .cluster(cluster)
                .unwrap_or_else(|| panic!("cluster {cluster} is registered"));
            let keys = cluster.jwks();
            let published = keys["keys"]
                .as_array()
                .map(Vec::len)
                .expect("a key set renders a `keys` array");
            format!("published_keys={published}")
        }
        Call::PublishTheKeyId => {
            let cluster = guard
                .cluster(cluster)
                .unwrap_or_else(|| panic!("cluster {cluster} is registered"));
            format!("key_id_len={}", cluster.signing_key_id().len())
        }
        Call::SignAToken => {
            let cluster = guard
                .cluster_mut(cluster)
                .unwrap_or_else(|| panic!("cluster {cluster} is registered"));
            let token = cluster
                .issue_service_account_token(&ServiceAccountTokenRequest::for_pod(
                    "default", "my-sa", "pod-0",
                ))
                .expect("a cluster signs the token it was asked for");
            format!("signed_segments={}", token.split('.').count())
        }
    }
}

/// AT THE SEAM: every caller that only RESOLVES a presented key id leaves the cluster
/// without key material and answers that it publishes none; every caller that needs a key
/// — signing a token, publishing the key set or the announced key id — mints one.
///
/// Each row gets a cluster of its own, so one row's minting cannot answer another's.
#[test]
fn only_the_calls_that_need_a_key_mint_one() {
    let harness = Harness::seeded();
    // A key id in the form every key id takes that nothing published, and two values
    // outside that form — the resolution has to answer all three from the key material
    // that exists.
    let unpublished = encode_jwt_segment([0x5a_u8; 32]);
    let presented_token = token_for_key(&unpublished);

    // (case, the call, what it must report, whether the cluster holds a key afterwards)
    let rows: Vec<(&str, Call, &str, bool)> = vec![
        (
            "resolving a well-formed key id nothing published, across the service",
            Call::ResolveAcrossTheService(unpublished.clone()),
            "resolved=false",
            false,
        ),
        (
            "resolving the empty key id across the service",
            Call::ResolveAcrossTheService(String::new()),
            "resolved=false",
            false,
        ),
        (
            "resolving a value that is not a key id at all, across the service",
            Call::ResolveAcrossTheService("not a key id".to_string()),
            "resolved=false",
            false,
        ),
        (
            "asking one cluster about a well-formed key id nothing published",
            Call::AskTheCluster(unpublished.clone()),
            "publishes=false",
            false,
        ),
        (
            "asking one cluster about the empty key id",
            Call::AskTheCluster(String::new()),
            "publishes=false",
            false,
        ),
        (
            "verifying a presented token naming a key nothing published",
            Call::VerifyPresentedToken(presented_token.clone()),
            "rejected=UnpublishedKey",
            false,
        ),
        (
            "publishing the cluster's key set",
            Call::PublishTheKeySet,
            "published_keys=1",
            true,
        ),
        (
            "publishing the id of the key the cluster announces",
            Call::PublishTheKeyId,
            // A key id is the base64url of a 32-byte thumbprint, unpadded: 43 characters.
            "key_id_len=43",
            true,
        ),
        (
            "signing a projected service account token",
            Call::SignAToken,
            "signed_segments=3",
            true,
        ),
    ];

    for (index, (case, call, expected, mints)) in rows.iter().enumerate() {
        // One cluster per row, registered with nothing but its name: no token signed, no
        // key set fetched.
        let cluster = format!("probe-{index}");
        {
            let state =
                service_state(&*harness.engine).expect("the engine carries this service's state");
            let mut guard = state.lock();
            guard
                .register_cluster(&cluster, DEFAULT_REGION)
                .unwrap_or_else(|| panic!("{cluster} is a cluster name EKS accepts"));
        }
        assert!(
            !clusters_holding_key_material(&harness).contains(&cluster),
            "case {case:?}: a freshly registered cluster must hold no key material"
        );

        let reported = make_call(&harness, &cluster, call);
        assert_eq!(
            reported, *expected,
            "case {case:?}: expected {expected:?}, got {reported:?}"
        );
        let holds = clusters_holding_key_material(&harness).contains(&cluster);
        assert_eq!(
            holds, *mints,
            "case {case:?}: expected holds_key_material={mints}, got {holds}"
        );
    }

    // Nothing in the table minted a key for a cluster it did not name: the clusters that
    // hold key material are exactly the rows whose call needed a key.
    let expected_holders: Vec<String> = rows
        .iter()
        .enumerate()
        .filter(|(_, (_, _, _, mints))| *mints)
        .map(|(index, _)| format!("probe-{index}"))
        .collect();
    let holding = clusters_holding_key_material(&harness);
    assert_eq!(
        holding, expected_holders,
        "only the calls that need a key may have minted one, got {holding:?}"
    );
}

/// The id a cluster publishes is the id resolution accepts: once a cluster has minted its
/// key — by signing or by publishing — the presented value naming that key resolves, both
/// across the service and against the cluster itself, while every other cluster's record
/// still answers that it publishes nothing.
#[test]
fn a_minted_key_resolves_for_its_own_cluster_only() {
    let (harness, extras) = harness_with_many_clusters();
    let issuer_key_id = {
        let state =
            service_state(&*harness.engine).expect("the engine carries this service's state");
        let mut guard = state.lock();
        let cluster = guard
            .cluster_mut(ISSUER)
            .unwrap_or_else(|| panic!("cluster {ISSUER} is seeded"));
        cluster
            .issue_service_account_token(&ServiceAccountTokenRequest::for_pod(
                SEEDS[0].namespace,
                SEEDS[0].service_account,
                SEEDS[0].pod,
            ))
            .expect("the cluster signs the token it was asked for");
        cluster
            .minted_signing_key_id()
            .expect("signing a token minted the cluster's key")
            .to_string()
    };

    let state = service_state(&*harness.engine).expect("the engine carries this service's state");
    let guard = state.lock();
    assert!(
        guard.resolves_signing_key(&issuer_key_id),
        "the id of a minted key must resolve across the service"
    );
    let mut every_cluster: Vec<String> = vec![ISSUER.to_string(), OTHER_CLUSTER.to_string()];
    every_cluster.extend(extras.iter().cloned());
    for cluster_name in &every_cluster {
        let cluster = guard
            .cluster(cluster_name)
            .unwrap_or_else(|| panic!("cluster {cluster_name} is registered"));
        let publishes = cluster.publishes_signing_key(&issuer_key_id);
        assert_eq!(
            publishes,
            cluster_name == ISSUER,
            "cluster {cluster_name:?}: expected publishes={}, got {publishes}",
            cluster_name == ISSUER
        );
        let holds = cluster.minted_signing_key_id().is_some();
        assert_eq!(
            holds,
            cluster_name == ISSUER,
            "cluster {cluster_name:?}: expected holds_key_material={}, got {holds}",
            cluster_name == ISSUER
        );
    }
}
