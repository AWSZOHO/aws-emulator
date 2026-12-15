// SPDX-License-Identifier: CC0-1.0

//! The access entry every access-entry-serving cluster holds for Amazon EKS's own
//! service-linked role.
//!
//! RULE: Amazon EKS reaches the Kubernetes API of a cluster it manages as the
//! service-linked role it assumes in the account
//! (`arn:aws:iam::<account>:role/aws-service-role/eks.amazonaws.com/AWSServiceRoleForAmazonEKS`,
//! the IAM path reserved for a service-linked role), and a cluster whose
//! `accessConfig.authenticationMode` includes the access-entry API grants Kubernetes
//! access through access entries — so such a cluster holds an access entry for that
//! role, alongside whatever the caller created, and every reader of the slice
//! reports it. A client that enumerates the entries to audit who may authenticate to
//! the cluster, or that deletes the entries it created and then asserts what is
//! left, sees the cluster's intrinsic entry rather than nothing.
//!
//! The rows span what the rule generalises over: each `authenticationMode` that
//! serves the API (`smithy_query(query="shape",shape="AuthenticationMode")`), the
//! cluster-creator bootstrap flag either way beside it, the Region the create is
//! signed for, how many entries the caller created, and HOW the cluster came to
//! serve the API — created in that mode, or moved onto it by `UpdateClusterConfig`.
//! The control half is a cluster that serves no access-entry API at all: it keeps no
//! access entries, so the API is refused rather than answering with one.
//!
//! The wire harness is the crate's one copy in `tests/all/wire.rs`, the cluster body
//! comes from `cluster_lifecycle` and the polling helper from
//! `certificate_authority_rotation`: nothing is duplicated here.

use service_com_amazonaws_eks_awswesleyfrontend::state::{
    eks_service_linked_role_arn, ACCESS_ENTRY_AUTHENTICATION_MODES, ACCESS_ENTRY_TYPE_STANDARD,
    EKS_SERVICE_LINKED_ROLE_NAME, EKS_SERVICE_PRINCIPAL,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::certificate_authority_rotation::poll_until;
use crate::cluster_lifecycle::{minimal_request, REGION};
use crate::wire::{call, emulator, encode_label, error_code, Answer};

/// The emulator's own canonical account id, which every ARN it mints carries.
const ACCOUNT: &str = "000000000000";

async fn create_cluster_in(
    router: &MultiServiceRouter,
    region: &str,
    name: &str,
    access_config: serde_json::Value,
) -> Answer {
    let mut body = minimal_request(name);
    body["accessConfig"] = access_config;
    call(router, region, "POST", "/clusters", &body.to_string()).await
}

async fn list_entries_in(router: &MultiServiceRouter, region: &str, cluster: &str) -> Answer {
    call(
        router,
        region,
        "GET",
        &format!("/clusters/{}/access-entries", encode_label(cluster)),
        "",
    )
    .await
}

async fn describe_entry_in(
    router: &MultiServiceRouter,
    region: &str,
    cluster: &str,
    principal: &str,
) -> Answer {
    call(
        router,
        region,
        "GET",
        &format!(
            "/clusters/{}/access-entries/{}",
            encode_label(cluster),
            encode_label(principal)
        ),
        "",
    )
    .await
}

async fn create_entry_in(
    router: &MultiServiceRouter,
    region: &str,
    cluster: &str,
    principal: &str,
) -> Answer {
    let body = serde_json::json!({ "principalArn": principal });
    call(
        router,
        region,
        "POST",
        &format!("/clusters/{}/access-entries", encode_label(cluster)),
        &body.to_string(),
    )
    .await
}

/// The principal ARNs a `ListAccessEntries` answer reports, in the order returned.
fn listed_principals(answer: &Answer) -> Vec<String> {
    answer.body["accessEntries"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// RULE: the service-linked role's ARN is the one IAM publishes for Amazon EKS —
// the reserved service-linked-role path under the service principal, in this
// account.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_service_linked_role_arn_has_the_published_form() {
    // SOURCE: IAM files a service-linked role under
    // `role/aws-service-role/<service principal>/<role name>`, and the two parts
    // are this service's own published values.
    assert_eq!(
        eks_service_linked_role_arn(),
        format!(
            "arn:aws:iam::{ACCOUNT}:role/aws-service-role/{EKS_SERVICE_PRINCIPAL}/\
             {EKS_SERVICE_LINKED_ROLE_NAME}"
        ),
        "the service-linked role ARN must name the reserved path, the service principal and \
         the published role name, got {:?}",
        eks_service_linked_role_arn()
    );
}

// ---------------------------------------------------------------------------
// RULE: a cluster whose `authenticationMode` serves the access-entry API holds an
// access entry for Amazon EKS's service-linked role — whatever mode, Region,
// bootstrap flag or caller-created entries it carries beside it.
// ---------------------------------------------------------------------------

/// One row: the access configuration the cluster is created with, the Region it is
/// created in, and the principals the caller creates entries for afterwards.
struct Row {
    case: &'static str,
    cluster: &'static str,
    region: &'static str,
    access_config: serde_json::Value,
    created: Vec<String>,
}

#[tokio::test]
async fn every_access_entry_serving_cluster_holds_the_service_linked_role_entry() {
    let router = emulator();
    let service_linked_role = eks_service_linked_role_arn();

    let rows = vec![
        Row {
            case: "API_AND_CONFIG_MAP, the bootstrap entry turned off, no created entries",
            cluster: "slr-api-and-config-map",
            region: REGION,
            access_config: serde_json::json!({
                "authenticationMode": "API_AND_CONFIG_MAP",
                "bootstrapClusterCreatorAdminPermissions": false,
            }),
            created: Vec::new(),
        },
        Row {
            case: "API only, the bootstrap entry turned off",
            cluster: "slr-api-only",
            region: REGION,
            access_config: serde_json::json!({
                "authenticationMode": "API",
                "bootstrapClusterCreatorAdminPermissions": false,
            }),
            created: Vec::new(),
        },
        Row {
            case: "the bootstrap entry left on, so the cluster holds the creator's too",
            cluster: "slr-with-bootstrap",
            region: REGION,
            access_config: serde_json::json!({ "authenticationMode": "API" }),
            created: Vec::new(),
        },
        Row {
            case: "entries the caller created beside it",
            cluster: "slr-with-created-entries",
            region: REGION,
            access_config: serde_json::json!({
                "authenticationMode": "API_AND_CONFIG_MAP",
                "bootstrapClusterCreatorAdminPermissions": false,
            }),
            created: vec![
                format!("arn:aws:iam::{ACCOUNT}:role/zeta"),
                format!("arn:aws:iam::{ACCOUNT}:user/analyst"),
            ],
        },
        Row {
            case: "another Region",
            cluster: "slr-elsewhere",
            region: "eu-central-1",
            access_config: serde_json::json!({
                "authenticationMode": "API",
                "bootstrapClusterCreatorAdminPermissions": false,
            }),
            created: vec![format!("arn:aws:iam::{ACCOUNT}:role/elsewhere")],
        },
    ];

    for Row {
        case,
        cluster,
        region,
        access_config,
        created,
    } in &rows
    {
        let answer = create_cluster_in(&router, region, cluster, access_config.clone()).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: setup CreateCluster expected 200, got {answer:?}"
        );
        // The mode the cluster actually carries is the one the rule turns on, read
        // off the create's own answer rather than assumed.
        let mode = answer.cluster()["accessConfig"]["authenticationMode"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            ACCESS_ENTRY_AUTHENTICATION_MODES.contains(&mode.as_str()),
            "case {case:?}: the fixture must serve the access-entry API, got {mode:?}"
        );
        for principal in created {
            let answer = create_entry_in(&router, region, cluster, principal).await;
            assert_eq!(
                answer.status, 200,
                "case {case:?}: setup CreateAccessEntry {principal:?} expected 200, got \
                 {answer:?}"
            );
        }

        let listed = list_entries_in(&router, region, cluster).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: ListAccessEntries expected 200, got {listed:?}"
        );
        let principals = listed_principals(&listed);
        assert!(
            principals.contains(&service_linked_role),
            "case {case:?}: the listing must report {service_linked_role:?}, got {principals:?}"
        );
        assert_eq!(
            principals
                .iter()
                .filter(|principal| *principal == &service_linked_role)
                .count(),
            1,
            "case {case:?}: the entry is listed exactly once, got {principals:?}"
        );
        for principal in created {
            assert!(
                principals.contains(principal),
                "case {case:?}: the listing must still report {principal:?}, got {principals:?}"
            );
        }

        // It is an access entry like any other, so the reader of one resolves it:
        // a `STANDARD` entry of this cluster, named by that principal, with the
        // server-generated ARN and instants.
        let described = describe_entry_in(&router, region, cluster, &service_linked_role).await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: DescribeAccessEntry expected 200, got {described:?}"
        );
        let entry = &described.body["accessEntry"];
        assert_eq!(
            (
                entry["clusterName"].as_str(),
                entry["principalArn"].as_str(),
                entry["type"].as_str(),
            ),
            (
                Some(*cluster),
                Some(service_linked_role.as_str()),
                Some(ACCESS_ENTRY_TYPE_STANDARD),
            ),
            "case {case:?}: expected the service-linked role's STANDARD entry of this \
             cluster, got {entry:?}"
        );
        assert!(
            entry["accessEntryArn"]
                .as_str()
                .unwrap_or_default()
                .starts_with(&format!("arn:aws:eks:{region}:{ACCOUNT}:access-entry/{cluster}/")),
            "case {case:?}: expected a generated access-entry ARN of this cluster, got \
             {entry:?}"
        );
        for member in ["createdAt", "modifiedAt"] {
            assert!(
                entry[member].as_f64().is_some(),
                "case {case:?}: {member} must be a timestamp, got {entry:?}"
            );
        }

        // Listing is a READ: the next caller sees the same set.
        let again = list_entries_in(&router, region, cluster).await;
        assert_eq!(
            listed_principals(&again),
            principals,
            "case {case:?}: a listing must not change what the next caller sees, got \
             {again:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// RULE: the entry follows the MODE, not the create: a cluster `UpdateClusterConfig`
// moves onto an access-entry-serving mode holds it once that update completes, and
// a cluster that serves no access-entry API keeps no access entries at all.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_cluster_moved_onto_the_api_mode_holds_the_entry_and_a_config_map_cluster_has_none() {
    let router = emulator();
    let service_linked_role = eks_service_linked_role_arn();
    let cluster = "slr-mode-change";

    // The control half first: created in the mode that authenticates through the
    // `aws-auth` ConfigMap alone, the cluster keeps no access entries, so the API
    // that would report one is refused rather than answering with it.
    let created = create_cluster_in(
        &router,
        REGION,
        cluster,
        serde_json::json!({ "authenticationMode": "CONFIG_MAP" }),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "setup CreateCluster expected 200, got {created:?}"
    );
    let refused = list_entries_in(&router, REGION, cluster).await;
    assert_eq!(
        (refused.status, error_code(&refused).as_str()),
        (400, "InvalidRequestException"),
        "a cluster authenticating through the ConfigMap alone serves no access-entry API, \
         got {refused:?}"
    );

    // An `UpdateClusterConfig` only starts from an `ACTIVE` cluster, and the mode it
    // asks for is written when the clock completes that update.
    crate::cluster_lifecycle::describe_when_active(&router, cluster).await;
    let update = call(
        &router,
        REGION,
        "POST",
        &format!("/clusters/{cluster}/update-config"),
        &serde_json::json!({ "accessConfig": { "authenticationMode": "API_AND_CONFIG_MAP" } })
            .to_string(),
    )
    .await;
    assert_eq!(
        update.status, 200,
        "UpdateClusterConfig expected 200, got {update:?}"
    );

    // Once the cluster serves the access-entry API, its intrinsic entry is there to
    // be read — polled for the CONDITION, because when the clock completes the
    // update is the service's own span.
    poll_until(
        "the mode change",
        "the cluster reporting the new authentication mode",
        || crate::cluster_lifecycle::describe(&router, cluster),
        |answer| {
            answer.cluster()["accessConfig"]["authenticationMode"].as_str()
                == Some("API_AND_CONFIG_MAP")
        },
    )
    .await;
    let listed = list_entries_in(&router, REGION, cluster).await;
    assert_eq!(
        listed.status, 200,
        "a cluster moved onto the API mode serves the access-entry API, got {listed:?}"
    );
    assert!(
        listed_principals(&listed).contains(&service_linked_role),
        "a cluster moved onto the API mode must hold {service_linked_role:?}, got {listed:?}"
    );
    let described = describe_entry_in(&router, REGION, cluster, &service_linked_role).await;
    assert_eq!(
        described.status, 200,
        "the entry must be readable once the mode serves it, got {described:?}"
    );
}
