// SPDX-License-Identifier: CC0-1.0

//! What a client reaches AFTER a cluster it has just created has settled: the access entry
//! it writes, and the SAME update sent again under the clientRequestToken an SDK resends.
//!
//! The RULE under test: **a `CreateCluster` whose role ARN names a role of this account and
//! whose subnets name two Availability Zones is ACCEPTED on its first call — never refused
//! `InvalidParameterException` — and the cluster it mints is handed `ACTIVE` by the clock
//! with no further prompting, so the access-entry work a client does next on that cluster is
//! reachable in the same session; and because `UpdateAccessEntry` MINTS nothing, every call
//! of it is APPLIED whatever `clientRequestToken` it carries — a resend carrying the token
//! the first call carried rewrites the members it names and RESTAMPS `modifiedAt`, leaving
//! `createdAt` and the members it does not name alone, rather than being swallowed as a
//! duplicate.**
//!
//! Grounding: `UpdateAccessEntry` (`smithy_query query="operation"
//! operation="UpdateAccessEntry"`) takes `clientRequestToken` as an `@idempotencyToken`
//! beside the two mutable members and answers the `AccessEntry` it wrote; the operation
//! creates no resource, so there is no second resource for a token to keep a retry from
//! minting, and the recorded service answers a resent update with the entry restamped.
//! `CreateCluster` models `InvalidParameterException` for a role it cannot pass, which a
//! request naming a role of this account is not.
//!
//! What this adds to the suites beside it: `access_entry_updates` drives ONE update per
//! entry (including one that carries a token), and `cluster_lifecycle` drives the create and
//! the clock-owed move; neither sends the same token TWICE, which is the step a client makes
//! when its SDK retries, and neither runs the access-entry work on a cluster whose activation
//! it has waited out. The page-size half of the same session is
//! `listing_page_size_contract`'s.
//!
//! The rows differ along what the rule generalises over: the `accessConfig` the create asks
//! for (which authentication mode, and whether the creator is bootstrapped as an admin), the
//! endpoint-access switches it asks for, and the sequence of tokens the resends carry (the
//! same token twice, the same token three times, a changed token, and no token at all).
//!
//! Nothing here waits a span out or asserts on elapsed time: the activation is reached by
//! LOOKING AGAIN through the shared poll helper, and the instant a resend has to move is
//! held in the past through the store rather than raced.

use std::time::{Duration, SystemTime};

use service_com_amazonaws_eks_awswesleyfrontend::state::ACCESS_ENTRY_TYPE_STANDARD;
use smithy_server_runtime::MultiServiceRouter;

use crate::cluster_lifecycle::{create, describe_when_active, REGION};
use crate::wire::{
    call, emulator_with_engine, encode_label, error_code, hold_access_entry_modified_at, Answer,
};

/// The emulator's own account id, which every role ARN these rows pass carries.
const ACCOUNT: &str = "000000000000";

/// How far into the past an entry's `modifiedAt` is held before a resend, so the restamp the
/// resend owes is observable without racing the host clock. Any span works; this one is far
/// outside the millisecond resolution a reported instant carries.
const HELD_BACK: Duration = Duration::from_secs(600);

/// One row: the cluster's access configuration, its endpoint switches, and the tokens the
/// resends carry.
struct Session {
    case: &'static str,
    cluster: &'static str,
    /// The `accessConfig` the create asks for — the member whose authentication mode decides
    /// whether the access-entry API is served at all.
    access_config: serde_json::Value,
    /// The endpoint-access switch the create asks for; the other one is its opposite, so
    /// neither row leaves the control plane unreachable on both paths.
    endpoint_public_access: bool,
    /// The `clientRequestToken` of each update, in order: `None` for a call that carries
    /// none.
    tokens: &'static [Option<&'static str>],
}

fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{name}")
}

/// `CreateAccessEntry` over its modelled route.
async fn create_entry(
    router: &MultiServiceRouter,
    cluster: &str,
    body: &serde_json::Value,
) -> Answer {
    call(
        router,
        REGION,
        "POST",
        &format!("/clusters/{}/access-entries", encode_label(cluster)),
        &body.to_string(),
    )
    .await
}

/// The route `UpdateAccessEntry` and `DescribeAccessEntry` address one entry at.
fn entry_path(cluster: &str, principal: &str) -> String {
    format!(
        "/clusters/{}/access-entries/{}",
        encode_label(cluster),
        encode_label(principal)
    )
}

/// `UpdateAccessEntry` over its modelled route.
async fn update_entry(
    router: &MultiServiceRouter,
    cluster: &str,
    principal: &str,
    body: &serde_json::Value,
) -> Answer {
    call(
        router,
        REGION,
        "POST",
        &entry_path(cluster, principal),
        &body.to_string(),
    )
    .await
}

/// `DescribeAccessEntry` over its modelled route.
async fn describe_entry(router: &MultiServiceRouter, cluster: &str, principal: &str) -> Answer {
    call(router, REGION, "GET", &entry_path(cluster, principal), "").await
}

/// The epoch seconds a timestamp member of the answer's `accessEntry` carries, as the number
/// the wire reports it as.
fn instant(answer: &Answer, member: &str) -> f64 {
    answer.body["accessEntry"][member].as_f64().unwrap_or(-1.0)
}

/// The Kubernetes groups an answer's `accessEntry` reports, in the order returned.
fn groups(answer: &Answer) -> Vec<String> {
    answer.body["accessEntry"]["kubernetesGroups"]
        .as_array()
        .map(|values| {
            values
                .iter()
                .map(|value| value.as_str().unwrap_or_default().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: see the module docs — the create is accepted and settles on its own, and the update
/// a client resends under the same token is applied again rather than swallowed.
#[tokio::test]
async fn a_resent_update_restamps_the_entry_of_a_settled_cluster() {
    let rows: &[Session] = &[
        Session {
            case: "the API-only cluster a client bootstraps no admin entry on, updated twice \
                   under one token",
            cluster: "session-api-no-bootstrap",
            access_config: serde_json::json!({
                "authenticationMode": "API",
                "bootstrapClusterCreatorAdminPermissions": false,
            }),
            endpoint_public_access: true,
            tokens: &[Some("11111111-2222-3333-4444-555555555555"); 2],
        },
        Session {
            case: "the cluster that also keeps its aws-auth mapping, updated three times \
                   under one token",
            cluster: "session-both-modes",
            access_config: serde_json::json!({
                "authenticationMode": "API_AND_CONFIG_MAP",
                "bootstrapClusterCreatorAdminPermissions": true,
            }),
            endpoint_public_access: true,
            tokens: &[Some("aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee"); 3],
        },
        Session {
            case: "a private-endpoint cluster whose client changes the token between sends",
            cluster: "session-token-changes",
            access_config: serde_json::json!({ "authenticationMode": "API" }),
            endpoint_public_access: false,
            tokens: &[
                Some("99999999-8888-4777-8666-555555555555"),
                Some("00000000-1111-4222-8333-444444444444"),
            ],
        },
        Session {
            case: "a client that carries no token at all",
            cluster: "session-no-token",
            access_config: serde_json::json!({ "authenticationMode": "API" }),
            endpoint_public_access: true,
            tokens: &[None, None],
        },
    ];

    for row in rows {
        let case = row.case;
        let (router, engine) = emulator_with_engine();

        // The create a client makes, in the shape the access-entry flows send it: a role of
        // this account, two subnets, the endpoint switches and the access configuration.
        let mut request = serde_json::json!({
            "name": row.cluster,
            "roleArn": role_arn("eksClusterRole"),
            "resourcesVpcConfig": {
                "subnetIds": ["subnet-aaaa1111", "subnet-bbbb2222"],
                "endpointPublicAccess": row.endpoint_public_access,
                "endpointPrivateAccess": !row.endpoint_public_access,
            },
        });
        request["accessConfig"] = row.access_config.clone();
        let created = create(&router, &request).await;
        assert_eq!(
            (created.status, error_code(&created).as_str()),
            (200, ""),
            "case {case:?}: a create naming a role of this account and two subnets is \
             accepted on its first call, got {created:?}"
        );
        assert_eq!(
            created.cluster()["status"],
            serde_json::json!("CREATING"),
            "case {case:?}: a new cluster is reported CREATING, got {created:?}"
        );

        // And the clock hands it ACTIVE with no further prompting: the wait is for the
        // CONDITION, through the helper every suite of this crate polls with.
        let active = describe_when_active(&router, row.cluster).await;
        assert_eq!(
            active.cluster()["status"],
            serde_json::json!("ACTIVE"),
            "case {case:?}: the cluster reaches ACTIVE on its own, got {active:?}"
        );

        // The entry the client writes on that cluster.
        let principal = role_arn("eksSessionRole");
        let entry = create_entry(
            &router,
            row.cluster,
            &serde_json::json!({
                "principalArn": principal,
                "type": ACCESS_ENTRY_TYPE_STANDARD,
                "kubernetesGroups": ["view"],
                "username": "set-at-create",
            }),
        )
        .await;
        assert_eq!(
            entry.status, 200,
            "case {case:?}: the access entry must be created on the settled cluster, got \
             {entry:?}"
        );
        let created_at = instant(&entry, "createdAt");

        // Every send is APPLIED: each one names groups of its own, and each one is answered
        // with those groups and an instant past the one the entry carried before it.
        for (send, token) in row.tokens.iter().enumerate() {
            let asked: Vec<String> = (0..=send).map(|index| format!("group-{index}")).collect();
            // The instant the entry is held at before the send, so the restamp the send owes
            // is readable: the shared store-driving helper puts it there, and the send has to
            // answer an instant past it.
            let held = SystemTime::now()
                .checked_sub(HELD_BACK)
                .unwrap_or_else(SystemTime::now);
            hold_access_entry_modified_at(&engine, REGION, row.cluster, &principal, held);
            let held_seconds = held
                .duration_since(SystemTime::UNIX_EPOCH)
                .map(|since| since.as_secs_f64())
                .unwrap_or_default();

            let mut body = serde_json::json!({ "kubernetesGroups": asked });
            if let Some(token) = token {
                body["clientRequestToken"] = serde_json::json!(token);
            }
            let updated = update_entry(&router, row.cluster, &principal, &body).await;
            assert_eq!(
                (updated.status, error_code(&updated).as_str()),
                (200, ""),
                "case {case:?}, send {send} ({token:?}): a resent update is applied rather \
                 than refused, got {updated:?}"
            );
            assert_eq!(
                groups(&updated),
                asked,
                "case {case:?}, send {send} ({token:?}): expected the groups the send names, \
                 got {:?}",
                groups(&updated)
            );
            assert!(
                instant(&updated, "modifiedAt") > held_seconds,
                "case {case:?}, send {send} ({token:?}): modifiedAt must be restamped past \
                 {held_seconds}, got {:?}",
                updated.body["accessEntry"]["modifiedAt"]
            );
            assert_eq!(
                instant(&updated, "createdAt"),
                created_at,
                "case {case:?}, send {send} ({token:?}): createdAt must not move, got {:?}",
                updated.body["accessEntry"]["createdAt"]
            );
            assert_eq!(
                updated.body["accessEntry"]["username"],
                serde_json::json!("set-at-create"),
                "case {case:?}, send {send} ({token:?}): a member the send does not name is \
                 left alone, got {updated:?}"
            );

            // The send WROTE: the read reports exactly what it answered, so the answer came
            // from the store rather than from the request.
            let read_back = describe_entry(&router, row.cluster, &principal).await;
            assert_eq!(
                (read_back.status, read_back.body["accessEntry"].clone()),
                (200, updated.body["accessEntry"].clone()),
                "case {case:?}, send {send} ({token:?}): the stored entry must be what the \
                 update answered, got {read_back:?}"
            );
        }
    }
}
