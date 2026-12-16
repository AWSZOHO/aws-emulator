// SPDX-License-Identifier: CC0-1.0

//! What this service answers a request that asks for more than ONE secret-encryption
//! configuration, driven over the wire through the same `MultiServiceRouter` the
//! production binary mounts (`tests/all/wire.rs`).
//!
//! The rule under test: **a request carrying more than one `encryptionConfig` entry asks
//! for something Amazon EKS does not support, and is refused 400
//! `InvalidParameterException` with that sentence — "Multiple EncryptionConfigs are not
//! supported" — rather than with a report of the list bound the model happens to express
//! the limitation with; the refusal changes nothing, so the cluster is left with no
//! encryption configuration and no update is started.** The sentence is entirely fixed
//! text: it states the unsupported thing, and names neither how many entries the request
//! carried nor the cluster it was addressed to.
//!
//! The rows span what the rule generalises over: HOW MANY entries past the one the API
//! supports the request carries, whether those entries are identical or name different
//! keys, and WHICH operation carries the member — the association onto a running cluster
//! and the create of a cluster both bind `encryptionConfig` to the same list.
//!
//! The boundary is asserted as a control: ONE entry is accepted and starts the update
//! that associates it, so no refusal above is an artefact of the member being unusable.

use service_com_amazonaws_eks_awswesleyfrontend::state::MULTIPLE_ENCRYPTION_CONFIGS_UNSUPPORTED;
use smithy_server_runtime::MultiServiceRouter;

use crate::cluster_lifecycle::{create, describe_when_active, minimal_request, names_of, REGION};
use crate::wire::{call, emulator, encode_label, error_code, Answer};

/// A KMS key reference in the cluster's own Region, in the form `Provider$keyArn`
/// documents ("Amazon Resource Name (ARN) or alias of the KMS key").
fn key_arn(id: &str) -> String {
    format!("arn:aws:kms:{REGION}:000000000000:key/{id}")
}

/// One `encryptionConfig` entry naming `id`'s key for the only resource this API
/// encrypts.
fn entry(id: &str) -> serde_json::Value {
    serde_json::json!({
        "resources": ["secrets"],
        "provider": { "keyArn": key_arn(id) },
    })
}

/// `AssociateEncryptionConfig` on `cluster` with `encryption_config` as sent.
async fn associate(
    router: &MultiServiceRouter,
    cluster: &str,
    encryption_config: &serde_json::Value,
) -> Answer {
    call(
        router,
        REGION,
        "POST",
        &format!(
            "/clusters/{}/encryption-config/associate",
            encode_label(cluster)
        ),
        &serde_json::json!({ "encryptionConfig": encryption_config }).to_string(),
    )
    .await
}

/// The update ids `ListUpdates` reports for `cluster`.
async fn updates(router: &MultiServiceRouter, cluster: &str) -> Vec<String> {
    let answer = call(
        router,
        REGION,
        "GET",
        &format!("/clusters/{}/updates", encode_label(cluster)),
        "",
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "ListUpdates must be served, got {answer:?}"
    );
    answer.body["updateIds"]
        .as_array()
        .map(|ids| {
            ids.iter()
                .filter_map(|id| id.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// The refusal every row earns: the class, the status and the one sentence.
fn assert_unsupported(case: &str, answer: &Answer) {
    assert_eq!(
        (answer.status, error_code(answer).as_str()),
        (400, "InvalidParameterException"),
        "case {case:?}: expected the parameter refusal, got {answer:?}"
    );
    let reported = answer.message();
    assert_eq!(
        reported, MULTIPLE_ENCRYPTION_CONFIGS_UNSUPPORTED,
        "case {case:?}: expected this API's own sentence, got {reported:?}"
    );
    for forbidden in ["length", "constraint", "items"] {
        assert!(
            !reported.contains(forbidden),
            "case {case:?}: the sentence states the unsupported thing rather than a schema \
             bound, got {reported:?}"
        );
    }
}

/// The two entries, the three entries and the two different keys a row sends, as
/// `(case, the encryptionConfig as sent)`.
fn rows() -> Vec<(&'static str, serde_json::Value)> {
    vec![
        (
            "two identical entries",
            serde_json::json!([entry("aaaa"), entry("aaaa")]),
        ),
        (
            "two entries naming different keys",
            serde_json::json!([entry("aaaa"), entry("bbbb")]),
        ),
        (
            "three entries",
            serde_json::json!([entry("aaaa"), entry("bbbb"), entry("cccc")]),
        ),
        (
            "two entries, the second naming no resources",
            serde_json::json!([
                entry("aaaa"),
                serde_json::json!({ "provider": { "keyArn": key_arn("bbbb") } }),
            ]),
        ),
    ]
}

#[tokio::test]
async fn a_second_encryption_config_is_refused_as_unsupported_and_changes_nothing() {
    const CLUSTER: &str = "encryption-arity";
    let router = emulator();
    let created = create(&router, &minimal_request(CLUSTER)).await;
    assert_eq!(
        created.status, 200,
        "setup: creating the cluster must succeed, got {created:?}"
    );
    describe_when_active(&router, CLUSTER).await;

    for (case, encryption_config) in rows() {
        let answer = associate(&router, CLUSTER, &encryption_config).await;
        assert_unsupported(case, &answer);

        // The refusal changes nothing: the cluster still reports no encryption
        // configuration, it is still ACTIVE, and no update was started.
        let described = describe_when_active(&router, CLUSTER).await;
        let reported = &described.cluster()["encryptionConfig"];
        assert!(
            reported.is_null() || reported.as_array().is_some_and(Vec::is_empty),
            "case {case:?}: the refused request must leave no encryptionConfig, got {reported:?}"
        );
        let started = updates(&router, CLUSTER).await;
        assert!(
            started.is_empty(),
            "case {case:?}: the refused request must start no update, got {started:?}"
        );
    }

    // CONTROL, and the boundary of the rule: ONE entry is accepted and starts the update
    // that associates it.
    let accepted = associate(&router, CLUSTER, &serde_json::json!([entry("aaaa")])).await;
    assert_eq!(
        accepted.status, 200,
        "control: one entry must be accepted, got {accepted:?}"
    );
    assert!(
        accepted.body["update"]["id"].as_str().is_some(),
        "control: the accepted association reports the update it started, got {accepted:?}"
    );
}

#[tokio::test]
async fn a_cluster_create_carrying_two_encryption_configs_earns_the_same_sentence() {
    const CLUSTER: &str = "encryption-arity-create";
    let router = emulator();

    for (case, encryption_config) in rows() {
        let mut request = minimal_request(CLUSTER);
        request["encryptionConfig"] = encryption_config;
        let answer = create(&router, &request).await;
        assert_unsupported(case, &answer);

        // And no cluster was created under the name the refused request asked for.
        let listed = call(&router, REGION, "GET", "/clusters", "").await;
        assert!(
            !names_of(&listed).contains(&CLUSTER.to_string()),
            "case {case:?}: the refused create must leave no cluster, got {listed:?}"
        );
    }
}
