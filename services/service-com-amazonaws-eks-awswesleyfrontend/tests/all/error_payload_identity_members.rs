// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for WHICH optional resource-identifier member this service's
//! error bodies serialize, driven over the wire through the same
//! `MultiServiceRouter` the production binary mounts.
//!
//! RULE (the cluster plane): an error body names the resource the refusal is ABOUT,
//! and only where the exception models a member for that kind of resource. The
//! identifier members the error shapes declare are `clusterName`, `nodegroupName`,
//! `fargateProfileName`, `addonName` and `subscriptionId`
//! (`smithy_query query="shape" shape="ResourceInUseException"` and the other error
//! shapes), so a refusal that reports an access entry, a Fargate profile, a
//! certificate authority or a member of the request body — none of which has a
//! member of its own — serializes NO identifier member at all and carries the
//! identity in `message` alone, while a refusal whose subject IS the cluster still
//! names it in `clusterName`.
//!
//! RULE (the EKS Pod Identity association plane): every refusal that plane answers
//! for a cluster it resolved names that cluster in `clusterName`, the 404 for an
//! `associationId` the cluster holds no association for included — an association
//! exists only inside its cluster, and `associationId` is an opaque id the error
//! shapes model no member for.
//!
//! Each suite asserts its rule over a TABLE whose rows differ along what the rule
//! generalises over: which resource the refusal reports and which exception class
//! carries it, how the request spells the offending body member, why an association
//! id resolves to nothing, which operation resolved it, and the shape of the cluster
//! name — never one recorded request.
//!
//! The wire harness (`Answer`, `emulator`, `call`, `encode_label`) is the shared one
//! in `tests/all/wire.rs`, and the cluster, access-entry, certificate-authority and
//! pod-identity setup helpers are the crate's own: no suite grows a second copy.

use service_com_amazonaws_eks_awswesleyfrontend::state::{
    access_policy_arn, cluster_not_found_message, ACCESS_ENTRY_ALREADY_IN_USE,
    ACCESS_SCOPE_NAMESPACE_REQUIRED, ACTIVE_CERTIFICATE_AUTHORITY_UNDELETABLE,
    ASSOCIATION_ID_BODY_LEN, ASSOCIATION_ID_PREFIX,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::certificate_authority_deletion::delete_authority;
use crate::certificate_authority_listing::signer_id;
use crate::cluster_lifecycle::{create as create_cluster, minimal_request, REGION};
use crate::fargate_profiles::PROFILE_NAME_IN_USE;
use crate::pod_identity_associations::{
    association_id_of, create_association, delete_association, describe_association, minimal_create,
    update_association, OTHER_ROLE_ARN,
};
use crate::refusal_contract::{active_cluster, create_entry, principal_arn};
use crate::wire::{call, emulator, encode_label, error_code, Answer};

/// Every optional resource-identifier member the error shapes of this service model
/// — the whole set an error body can name a resource through
/// (`smithy_query query="shape" shape="ResourceNotFoundException"`, which declares
/// all five; `ResourceInUseException` declares three of them).
const IDENTITY_MEMBERS: [&str; 5] = [
    "clusterName",
    "nodegroupName",
    "fargateProfileName",
    "addonName",
    "subscriptionId",
];

/// The identifier members an answer actually serializes, in the order above — what
/// a client reading the exception learns the refusal is about.
fn named_resources(answer: &Answer) -> Vec<&'static str> {
    IDENTITY_MEMBERS
        .into_iter()
        .filter(|member| !answer.body[*member].is_null())
        .collect()
}

/// One row of the cluster-plane table: a refusal, and what it must answer.
struct Refusal {
    case: &'static str,
    answer: Answer,
    status: u16,
    code: &'static str,
    /// The sentence the refusal must carry, where the service states one fixed
    /// sentence for it; `None` where the message is built from the caller's own
    /// value and only its presence is part of this rule.
    message: Option<String>,
}

/// `CreateFargateProfile`: `POST /clusters/{clusterName}/fargate-profiles`, with the
/// smallest body the operation accepts.
async fn create_profile(router: &MultiServiceRouter, cluster: &str, name: &str) -> Answer {
    let body = serde_json::json!({
        "fargateProfileName": name,
        "podExecutionRoleArn": format!(
            "arn:aws:iam::{}:role/eksFargatePodExecutionRole",
            engine::emulator_account_id()
        ),
        "selectors": [{ "namespace": "default" }],
    });
    call(
        router,
        REGION,
        "POST",
        &format!("/clusters/{}/fargate-profiles", encode_label(cluster)),
        &body.to_string(),
    )
    .await
}

/// `AssociateAccessPolicy` with the scope spelled as the row asks: the shared
/// `refusal_contract::associate_policy` always sends a `cluster` scope, and these
/// rows are about the scope itself.
async fn associate_policy_scoped(
    router: &MultiServiceRouter,
    cluster: &str,
    principal: &str,
    policy_arn: &str,
    access_scope: &serde_json::Value,
) -> Answer {
    let body = serde_json::json!({ "policyArn": policy_arn, "accessScope": access_scope });
    call(
        router,
        REGION,
        "POST",
        &format!(
            "/clusters/{}/access-entries/{}/access-policies",
            encode_label(cluster),
            encode_label(principal)
        ),
        &body.to_string(),
    )
    .await
}

// ---------------------------------------------------------------------------
// RULE: a refusal reporting a resource the exception models no member for — an
// access entry, a Fargate profile, a certificate authority — or reporting a member
// of the request body serializes NO identifier member, whichever class carries it;
// a refusal reporting the CLUSTER names it in `clusterName` and nothing else.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_refusal_about_a_resource_with_no_modelled_member_names_no_resource() {
    const CLUSTER: &str = "payload-members";
    let router = emulator();
    active_cluster(&router, "setup", CLUSTER).await;

    // An access entry the cluster already holds: the create that repeats it is the
    // row, the first create is its precondition.
    let principal = principal_arn("payload-members-role");
    let created_entry = create_entry(&router, CLUSTER, &principal).await;
    assert_eq!(
        created_entry.status, 200,
        "setup: the first CreateAccessEntry must be accepted, got {created_entry:?}"
    );
    let duplicate_entry = create_entry(&router, CLUSTER, &principal).await;

    // A Fargate profile name the cluster already holds.
    let created_profile = create_profile(&router, CLUSTER, "payload-profile").await;
    assert_eq!(
        created_profile.status, 200,
        "setup: the first CreateFargateProfile must be accepted, got {created_profile:?}"
    );
    let taken_profile_name = create_profile(&router, CLUSTER, "payload-profile").await;

    // The certificate authority that signs for the cluster, which cannot be deleted.
    let signer = signer_id(&router, "setup", CLUSTER).await;
    let signing_authority = delete_authority(&router, REGION, CLUSTER, &signer, None).await;

    // And the body of an association: the scope, spelled two ways, and a `policyArn`
    // that names no published policy.
    let view_policy = access_policy_arn("AmazonEKSViewPolicy");
    let scope_without_namespaces = associate_policy_scoped(
        &router,
        CLUSTER,
        &principal,
        &view_policy,
        &serde_json::json!({ "type": "namespace" }),
    )
    .await;
    let scope_with_an_empty_list = associate_policy_scoped(
        &router,
        CLUSTER,
        &principal,
        &view_policy,
        &serde_json::json!({ "type": "namespace", "namespaces": [] }),
    )
    .await;
    let unpublished_policy = associate_policy_scoped(
        &router,
        CLUSTER,
        &principal,
        "arn:aws:iam::aws:policy/ReadOnlyAccess",
        &serde_json::json!({ "type": "cluster" }),
    )
    .await;

    // The rows differ along the resource the refusal reports (an access entry, a
    // Fargate profile, a certificate authority, a body member), the exception class
    // that carries it (409 `ResourceInUseException`, 400
    // `InvalidParameterException`), and how the request spells the offending member.
    let rows = vec![
        Refusal {
            case: "a second access entry for a principal the cluster already holds one for",
            answer: duplicate_entry,
            status: 409,
            code: "ResourceInUseException",
            message: Some(ACCESS_ENTRY_ALREADY_IN_USE.to_string()),
        },
        Refusal {
            case: "a Fargate profile name the cluster already holds",
            answer: taken_profile_name,
            status: 409,
            code: "ResourceInUseException",
            message: Some(PROFILE_NAME_IN_USE.to_string()),
        },
        Refusal {
            case: "deleting the certificate authority that signs for the cluster",
            answer: signing_authority,
            status: 409,
            code: "ResourceInUseException",
            message: Some(ACTIVE_CERTIFICATE_AUTHORITY_UNDELETABLE.to_string()),
        },
        Refusal {
            case: "a namespace-scoped association with no namespaces member",
            answer: scope_without_namespaces,
            status: 400,
            code: "InvalidParameterException",
            message: Some(ACCESS_SCOPE_NAMESPACE_REQUIRED.to_string()),
        },
        Refusal {
            case: "a namespace-scoped association with an empty namespaces list",
            answer: scope_with_an_empty_list,
            status: 400,
            code: "InvalidParameterException",
            message: Some(ACCESS_SCOPE_NAMESPACE_REQUIRED.to_string()),
        },
        Refusal {
            case: "a policyArn that names no Amazon EKS access policy",
            answer: unpublished_policy,
            status: 400,
            code: "InvalidParameterException",
            message: None,
        },
    ];

    for row in &rows {
        let case = row.case;
        assert_eq!(
            (row.answer.status, error_code(&row.answer).as_str()),
            (row.status, row.code),
            "case {case:?}: expected HTTP {} {}, got {:?}",
            row.status,
            row.code,
            row.answer
        );
        if let Some(expected) = &row.message {
            assert_eq!(
                &row.answer.message(),
                expected,
                "case {case:?}: expected the message {expected:?}, got {:?}",
                row.answer.message()
            );
        } else {
            assert!(
                !row.answer.message().is_empty(),
                "case {case:?}: the refusal must state what is wrong, got {:?}",
                row.answer
            );
        }
        // The whole of this rule: the identity lives in the sentence, and no
        // identifier member is serialized.
        assert_eq!(
            named_resources(&row.answer),
            Vec::<&str>::new(),
            "case {case:?}: expected no resource-identifier member, got {:?}",
            row.answer.body
        );
    }

    // CONTROL — the other half of the same rule: where the CLUSTER is the resource
    // the refusal reports, the body names it, so the rows above are memberless
    // because of what they report and not because this service stopped naming
    // anything.
    const GHOST: &str = "payload-members-ghost";
    let absent_cluster = vec![
        (
            "CreateAccessEntry",
            create_entry(&router, GHOST, &principal).await,
        ),
        (
            "CreateFargateProfile",
            create_profile(&router, GHOST, "payload-profile").await,
        ),
        (
            "DeleteCertificateAuthority",
            delete_authority(&router, REGION, GHOST, &signer, None).await,
        ),
    ];
    for (case, answer) in &absent_cluster {
        assert_eq!(
            (answer.status, error_code(answer).as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected HTTP 404 ResourceNotFoundException, got {answer:?}"
        );
        assert_eq!(
            answer.message(),
            cluster_not_found_message(GHOST),
            "case {case:?}: expected the cluster's own not-found sentence, got {answer:?}"
        );
        assert_eq!(
            named_resources(answer),
            vec!["clusterName"],
            "case {case:?}: expected clusterName alone, got {:?}",
            answer.body
        );
        assert_eq!(
            answer.body["clusterName"],
            serde_json::json!(GHOST),
            "case {case:?}: expected clusterName {GHOST:?}, got {:?}",
            answer.body["clusterName"]
        );
    }
}

// ---------------------------------------------------------------------------
// RULE: every refusal the EKS Pod Identity association plane answers for a cluster
// it resolved names that cluster in `clusterName` — including the 404 for an
// `associationId` the cluster holds no association for, whose sentence names the id
// the request carried.
// ---------------------------------------------------------------------------

/// A well-formed association id no cluster of this emulator ever minted: the
/// documented prefix ([`ASSOCIATION_ID_PREFIX`]) plus [`ASSOCIATION_ID_BODY_LEN`]
/// lowercase alphanumerics, so the id passes its form check and reaches the lookup.
fn never_minted_association_id() -> String {
    format!(
        "{ASSOCIATION_ID_PREFIX}{}",
        "0".repeat(ASSOCIATION_ID_BODY_LEN)
    )
}

#[tokio::test]
async fn every_pod_identity_not_found_names_the_cluster_it_was_addressed_to() {
    let router = emulator();

    // The rows differ along the shape of the cluster name the rule holds under, so
    // it is not keyed to one cluster.
    let clusters = ["pod-identity-payload", "PodIdentity_Payload-2"];
    for cluster in clusters {
        let created = create_cluster(&router, &minimal_request(cluster)).await;
        assert_eq!(
            created.status, 200,
            "setup: the cluster {cluster:?} must be created, got {created:?}"
        );
    }

    for cluster in clusters {
        // One association is created and deleted, so a row can ask for an id this
        // cluster DID mint and no longer holds.
        let created = create_association(
            &router,
            REGION,
            cluster,
            &minimal_create("default", "payload-sa"),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "setup: the association on {cluster:?} must be created, got {created:?}"
        );
        let deleted_id = association_id_of(&created);
        let deleted = delete_association(&router, REGION, cluster, &deleted_id).await;
        assert_eq!(
            deleted.status, 200,
            "setup: the association on {cluster:?} must be deleted, got {deleted:?}"
        );

        // The rows differ along WHY the id resolves to nothing and along which
        // operation resolved it: all three read the same id, so all three answer the
        // same payload.
        for (why, association_id) in [
            ("an id this emulator never minted", never_minted_association_id()),
            ("the id of an association just deleted", deleted_id.clone()),
        ] {
            let answers = vec![
                (
                    "DescribePodIdentityAssociation",
                    describe_association(&router, REGION, cluster, &association_id).await,
                ),
                (
                    "UpdatePodIdentityAssociation",
                    update_association(
                        &router,
                        REGION,
                        cluster,
                        &association_id,
                        &serde_json::json!({ "roleArn": OTHER_ROLE_ARN }),
                    )
                    .await,
                ),
                (
                    "DeletePodIdentityAssociation",
                    delete_association(&router, REGION, cluster, &association_id).await,
                ),
            ];
            for (operation, answer) in &answers {
                let case = (cluster, why, operation);
                assert_eq!(
                    (answer.status, error_code(answer).as_str()),
                    (404, "ResourceNotFoundException"),
                    "case {case:?}: expected HTTP 404 ResourceNotFoundException, got {answer:?}"
                );
                assert_eq!(
                    answer.message(),
                    format!("No service account role association found for ID: {association_id}"),
                    "case {case:?}: expected the plane's one not-found sentence, got {answer:?}"
                );
                assert_eq!(
                    named_resources(answer),
                    vec!["clusterName"],
                    "case {case:?}: expected clusterName alone, got {:?}",
                    answer.body
                );
                assert_eq!(
                    answer.body["clusterName"],
                    serde_json::json!(cluster),
                    "case {case:?}: expected clusterName {cluster:?}, got {:?}",
                    answer.body["clusterName"]
                );
            }
        }
    }

    // CONTROL: a cluster this Region does not hold is still reported as the cluster,
    // in the cluster's own sentence — so the rows above name the cluster for the
    // association they could not resolve, not because every refusal of this plane
    // answers one sentence.
    const GHOST: &str = "pod-identity-payload-ghost";
    let absent = describe_association(&router, REGION, GHOST, &never_minted_association_id()).await;
    assert_eq!(
        (absent.status, error_code(&absent).as_str()),
        (404, "ResourceNotFoundException"),
        "case \"a cluster the Region does not hold\": expected HTTP 404 \
         ResourceNotFoundException, got {absent:?}"
    );
    assert_eq!(
        absent.message(),
        cluster_not_found_message(GHOST),
        "case \"a cluster the Region does not hold\": expected the cluster's own \
         not-found sentence, got {absent:?}"
    );
    assert_eq!(
        absent.body["clusterName"],
        serde_json::json!(GHOST),
        "case \"a cluster the Region does not hold\": expected clusterName {GHOST:?}, got {:?}",
        absent.body["clusterName"]
    );
}
