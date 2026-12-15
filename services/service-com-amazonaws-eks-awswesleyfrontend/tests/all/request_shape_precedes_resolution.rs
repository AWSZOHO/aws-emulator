// SPDX-License-Identifier: CC0-1.0

//! WHEN a fault in the REQUEST'S OWN SHAPE is answered, relative to the resources the
//! request names.
//!
//! RULE: a member whose value is not the FORM or not one of the VALUES that member
//! admits names nothing this API could serve, so the operation it was sent to refuses it
//! 400 — in the error class that operation declares and in the sentence Amazon EKS states
//! for that parameter — BEFORE it resolves the cluster or the resource the request is
//! addressed to. Nothing any store holds can make such a request answerable, so the answer
//! tells the caller to fix the request rather than to create the resource it named.
//!
//! The rows span what the rule generalises over:
//!
//! * the MEMBER whose shape is wrong: an ARN that is not one (`CreateAccessEntry`'s
//!   `principalArn`), a value outside a modelled enum (the `deletePropagationPolicy` of
//!   `CreateCapability` and of `UpdateCapability`), and a required collection supplied
//!   empty (`TagResource`'s `tags`);
//! * the ERROR CLASS each operation declares for it — `InvalidParameterException` for the
//!   two cluster-scoped creates, `BadRequestException` for the tag plane, which declares
//!   no other 400;
//! * HOW the value misses the form (a bare name, another vendor's ARN, an IAM ARN of
//!   another resource type, an account that is not an account id; an unknown token, the
//!   right word in the wrong case, a declared value with padding);
//! * WHETHER the resource the request names exists at all — which is the half that pins
//!   the ORDER: the same body against a resource that DOES resolve is refused the same
//!   way, and the positive control shows that a request whose shape is right then earns
//!   the resolution's own answer (the 404 for a cluster no store holds, the tag plane's
//!   own not-found for an ARN it does not own).

use service_com_amazonaws_eks_awswesleyfrontend::state::{
    cluster_not_found_message, EMPTY_TAG_MAP_MESSAGE,
    INVALID_CAPABILITY_DELETE_PROPAGATION_POLICY_MESSAGE, INVALID_PRINCIPAL_ARN_FORMAT_MESSAGE,
    TAG_RESOURCE_NOT_FOUND_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::cluster_lifecycle::{access_entry_cluster_request, describe_when_active, REGION};
use crate::wire::{call, emulator, encode_label, error_code, Answer};

/// A cluster name no store here holds, so a request addressed to it resolves nothing.
const GHOST_CLUSTER: &str = "shape-ghost-cluster";

/// A role of the account this emulator serves, used wherever a row needs a well-formed
/// ARN so the pass-role authorization (403) is never what answers it.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{}:role/{name}", engine::emulator_account_id())
}

/// Every way a `principalArn` can miss the form of an IAM principal ARN
/// (`CreateAccessEntryRequest$principalArn`: "the ARN of the IAM principal for the
/// `AccessEntry`"), one row each.
fn malformed_principal_arns() -> Vec<(&'static str, String)> {
    vec![
        ("a bare name", "not-an-arn".to_string()),
        (
            "another vendor's ARN",
            format!(
                "arn:aws:eks:{REGION}:{}:cluster/probe",
                engine::emulator_account_id()
            ),
        ),
        (
            "an IAM ARN of another resource type",
            format!(
                "arn:aws:iam::{}:policy/AdministratorAccess",
                engine::emulator_account_id()
            ),
        ),
        (
            "an account that is not an account id",
            "arn:aws:iam::12:role/probe".to_string(),
        ),
        (
            "a principal with no name",
            format!("arn:aws:iam::{}:role/", engine::emulator_account_id()),
        ),
        ("the empty string", String::new()),
    ]
}

/// Every way a `deletePropagationPolicy` can miss the modelled
/// `CapabilityDeletePropagationPolicy`, whose one value is `RETAIN`.
const UNDEFINED_DELETE_PROPAGATION_POLICIES: &[(&str, &str)] = &[
    ("an unknown token", "DELETE_EVERYTHING"),
    ("the right word in the wrong case", "retain"),
    ("the declared value with padding", " RETAIN"),
    ("the empty string", ""),
];

/// `CreateAccessEntry` on `cluster`, with `principal_arn` as the entry's principal.
async fn create_access_entry(
    router: &MultiServiceRouter,
    cluster: &str,
    principal_arn: &str,
) -> Answer {
    call(
        router,
        REGION,
        "POST",
        &format!("/clusters/{}/access-entries", encode_label(cluster)),
        &serde_json::json!({ "principalArn": principal_arn }).to_string(),
    )
    .await
}

/// `CreateCapability` on `cluster`, with `policy` as its `deletePropagationPolicy`.
async fn create_capability(
    router: &MultiServiceRouter,
    cluster: &str,
    capability_name: &str,
    policy: &str,
) -> Answer {
    call(
        router,
        REGION,
        "POST",
        &format!("/clusters/{}/capabilities", encode_label(cluster)),
        &serde_json::json!({
            "capabilityName": capability_name,
            "type": "KRO",
            "roleArn": role_arn("eksCapabilityRole"),
            "deletePropagationPolicy": policy,
        })
        .to_string(),
    )
    .await
}

/// `UpdateCapability` on `cluster`, restating `policy` as the capability's
/// `deletePropagationPolicy` — the same modelled enum, on the operation that CHANGES a
/// capability.
async fn update_capability(
    router: &MultiServiceRouter,
    cluster: &str,
    capability_name: &str,
    policy: &str,
) -> Answer {
    call(
        router,
        REGION,
        "POST",
        &format!(
            "/clusters/{}/capabilities/{}",
            encode_label(cluster),
            encode_label(capability_name)
        ),
        &serde_json::json!({ "deletePropagationPolicy": policy }).to_string(),
    )
    .await
}

/// `TagResource` for `resource_arn`, with `tags` as the map to add.
async fn tag_resource(
    router: &MultiServiceRouter,
    resource_arn: &str,
    tags: serde_json::Value,
) -> Answer {
    call(
        router,
        REGION,
        "POST",
        &format!("/tags/{}", encode_label(resource_arn)),
        &serde_json::json!({ "tags": tags }).to_string(),
    )
    .await
}

/// Assert one refusal: the status, the error class and the whole sentence.
fn refused_as(answer: &Answer, case: &str, code: &str, message: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400 for a request whose shape is wrong, got {answer:?}"
    );
    assert_eq!(
        error_code(answer),
        code,
        "case {case:?}: expected the {code} class, got {answer:?}"
    );
    assert_eq!(
        answer.body["message"].as_str(),
        Some(message),
        "case {case:?}: expected the sentence {message:?}, got {:?}",
        answer.body["message"]
    );
}

// ---------------------------------------------------------------------------
// RULE: the shape of the request is judged before the cluster it is addressed to, so a
// malformed member is the 400 it is even when the cluster does not exist.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_malformed_member_is_refused_before_the_cluster_is_resolved() {
    let router = emulator();

    for (why, principal_arn) in malformed_principal_arns() {
        let case = format!("CreateAccessEntry principalArn: {why}");
        let answer = create_access_entry(&router, GHOST_CLUSTER, &principal_arn).await;
        refused_as(
            &answer,
            &case,
            "InvalidParameterException",
            INVALID_PRINCIPAL_ARN_FORMAT_MESSAGE,
        );
    }

    for (why, policy) in UNDEFINED_DELETE_PROPAGATION_POLICIES {
        let case = format!("CreateCapability deletePropagationPolicy: {why}");
        let answer = create_capability(&router, GHOST_CLUSTER, "shape-cap", policy).await;
        refused_as(
            &answer,
            &case,
            "InvalidParameterException",
            INVALID_CAPABILITY_DELETE_PROPAGATION_POLICY_MESSAGE,
        );

        // The same member on the operation that CHANGES a capability, which takes the same
        // enum: the value names no propagation policy there either.
        let case = format!("UpdateCapability deletePropagationPolicy: {why}");
        let answer = update_capability(&router, GHOST_CLUSTER, "shape-cap", policy).await;
        refused_as(
            &answer,
            &case,
            "InvalidParameterException",
            INVALID_CAPABILITY_DELETE_PROPAGATION_POLICY_MESSAGE,
        );
    }

    // The tag plane's own member, on an ARN this service owns nothing under: the empty map
    // asks for no tag to be assigned at all, which is refused before the ARN is resolved.
    let unowned = format!(
        "arn:aws:eks:{REGION}:{}:cluster/{GHOST_CLUSTER}",
        engine::emulator_account_id()
    );
    let answer = tag_resource(&router, &unowned, serde_json::json!({})).await;
    refused_as(
        &answer,
        "TagResource tags: an empty map",
        "BadRequestException",
        EMPTY_TAG_MAP_MESSAGE,
    );
}

// ---------------------------------------------------------------------------
// POSITIVE CONTROL: the order is about the SHAPE, so a request whose shape is right
// earns the resolution's own answer — the missing cluster, or the tag plane's not-found.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_well_formed_request_then_earns_the_resolution_of_what_it_names() {
    let router = emulator();

    let answer = create_access_entry(&router, GHOST_CLUSTER, &role_arn("shape-principal")).await;
    assert_eq!(
        answer.status, 404,
        "case \"CreateAccessEntry with an ARN-shaped principal\": expected the missing \
         cluster, got {answer:?}"
    );
    assert_eq!(
        error_code(&answer),
        "ResourceNotFoundException",
        "case \"CreateAccessEntry with an ARN-shaped principal\": expected the not-found \
         class, got {answer:?}"
    );
    assert_eq!(
        answer.body["message"].as_str(),
        Some(cluster_not_found_message(GHOST_CLUSTER).as_str()),
        "case \"CreateAccessEntry with an ARN-shaped principal\": expected the cluster \
         sentence, got {:?}",
        answer.body["message"]
    );

    let answer = create_capability(&router, GHOST_CLUSTER, "shape-cap", "RETAIN").await;
    assert_eq!(
        answer.status, 404,
        "case \"CreateCapability with the declared propagation policy\": expected the \
         missing cluster, got {answer:?}"
    );
    assert_eq!(
        answer.body["message"].as_str(),
        Some(cluster_not_found_message(GHOST_CLUSTER).as_str()),
        "case \"CreateCapability with the declared propagation policy\": expected the \
         cluster sentence, got {:?}",
        answer.body["message"]
    );

    let unowned = format!(
        "arn:aws:eks:{REGION}:{}:cluster/{GHOST_CLUSTER}",
        engine::emulator_account_id()
    );
    let answer = tag_resource(&router, &unowned, serde_json::json!({ "team": "platform" })).await;
    assert_eq!(
        answer.status, 404,
        "case \"TagResource with a non-empty map\": expected the tag plane's not-found, got \
         {answer:?}"
    );
    assert_eq!(
        error_code(&answer),
        "NotFoundException",
        "case \"TagResource with a non-empty map\": expected the not-found class, got \
         {answer:?}"
    );
    assert_eq!(
        answer.body["message"].as_str(),
        Some(TAG_RESOURCE_NOT_FOUND_MESSAGE),
        "case \"TagResource with a non-empty map\": expected the tag plane's sentence, got \
         {:?}",
        answer.body["message"]
    );
}

// ---------------------------------------------------------------------------
// CONTROL: the rule is about ORDER and WORDING, not about dropping the checks — on a
// cluster that DOES resolve, the same members are refused with the same sentences, and a
// request whose shape is right is served and reads back.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_same_members_are_refused_on_a_cluster_that_resolves() {
    let router = emulator();
    let cluster = "shape-real-cluster";
    let created = call(
        &router,
        REGION,
        "POST",
        "/clusters",
        &access_entry_cluster_request(cluster).to_string(),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "setup: creating {cluster:?} must succeed, got {created:?}"
    );
    let active = describe_when_active(&router, cluster).await;
    assert_eq!(
        active.cluster()["status"],
        serde_json::json!("ACTIVE"),
        "setup: {cluster:?} must become ACTIVE, got {active:?}"
    );

    for (why, principal_arn) in malformed_principal_arns() {
        let case = format!("CreateAccessEntry principalArn on a real cluster: {why}");
        let answer = create_access_entry(&router, cluster, &principal_arn).await;
        refused_as(
            &answer,
            &case,
            "InvalidParameterException",
            INVALID_PRINCIPAL_ARN_FORMAT_MESSAGE,
        );
    }

    for (why, policy) in UNDEFINED_DELETE_PROPAGATION_POLICIES {
        let case = format!("CreateCapability deletePropagationPolicy on a real cluster: {why}");
        let answer = create_capability(&router, cluster, "shape-cap", policy).await;
        refused_as(
            &answer,
            &case,
            "InvalidParameterException",
            INVALID_CAPABILITY_DELETE_PROPAGATION_POLICY_MESSAGE,
        );
    }

    // ROUND TRIP: a well-formed principal on that cluster is written and reads back, so
    // the refusals above are earned by the shape and not by the operation being broken.
    let principal = role_arn("shape-good-principal");
    let created = create_access_entry(&router, cluster, &principal).await;
    assert_eq!(
        created.status, 200,
        "an ARN-shaped principal on a resolvable cluster must be created, got {created:?}"
    );
    let read = call(
        &router,
        REGION,
        "GET",
        &format!(
            "/clusters/{}/access-entries/{}",
            encode_label(cluster),
            encode_label(&principal)
        ),
        "",
    )
    .await;
    assert_eq!(
        read.status, 200,
        "the stored access entry must read back, got {read:?}"
    );
    assert_eq!(
        read.body["accessEntry"]["principalArn"],
        serde_json::json!(principal),
        "the entry read back must carry the principal it was created for, got {read:?}"
    );

    // And the tag plane on a resource this service DOES own: the empty map is still the
    // same refusal, and a non-empty one is served.
    let arn = active.cluster()["arn"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        !arn.is_empty(),
        "setup: the cluster must report its ARN, got {active:?}"
    );
    let answer = tag_resource(&router, &arn, serde_json::json!({})).await;
    refused_as(
        &answer,
        "TagResource tags on a resource this service owns: an empty map",
        "BadRequestException",
        EMPTY_TAG_MAP_MESSAGE,
    );
    let tagged = tag_resource(&router, &arn, serde_json::json!({ "team": "platform" })).await;
    assert_eq!(
        tagged.status, crate::wire::TAG_MUTATION_STATUS,
        "a non-empty tag map on an owned resource must be served, got {tagged:?}"
    );
}
