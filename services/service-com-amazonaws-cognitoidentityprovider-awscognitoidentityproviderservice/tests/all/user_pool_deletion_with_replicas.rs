// SPDX-License-Identifier: CC0-1.0

//! What `DeleteUserPool` does with a pool another Region still holds a copy of,
//! over the wire through the router exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! RULE under test: **a user pool is the PRIMARY replica of its replication set —
//! "the primary replica supports all end user and administrator operations"
//! (`smithy_query(query="shape",shape="UserPoolReplicaType")`, member `Role`) — so
//! while any Region still holds a SECONDARY replica of it, `DeleteUserPool` is
//! refused HTTP 400 `InvalidParameterException` and the pool, its replicas and
//! everything in it stay exactly as they were. Each replica is removed by the
//! operation that owns one (`DeleteUserPoolReplica`), and the pool is deletable
//! once the last of them is gone from `ListUserPoolReplicas`.**
//!
//! The rows differ along what the pool holds when the delete is asked for: no
//! secondary replica at all, one, several, one that an `UpdateUserPoolReplica`
//! has activated, and one whose deletion has STARTED but whose entry is still
//! listed — the replica exists until the listing stops reporting it, so a delete
//! asked for while it is `DELETING` is refused too. Every refused delete is
//! checked to have left the pool readable, and every accepted one to have removed
//! it.
//!
//! Nothing here sleeps for a span: each wait looks again for the CONDITION the
//! listing reports until a generous deadline, so no row's outcome depends on how
//! fast the host runs.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// The Region every pool below is created in, which holds its primary replica.
const PRIMARY_REGION: &str = "us-east-1";

/// The Regions a replica is created in. Any Region other than the pool's own will
/// do; these are the ones the rows below name.
const REPLICA_REGIONS: [&str; 2] = ["us-west-2", "eu-west-1"];

/// A request's SigV4 credential scope is what routes it to this service and names
/// the Region it was addressed to; the signature itself is never checked here.
fn authorization(region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/cognito-idp/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=0000"
    )
}

/// The feature plan multi-Region replication needs, as `UserPoolTier` names it.
const PLUS_TIER: &str = "PLUS";

/// The `ReplicaStatusType` values this suite waits for.
const INACTIVE: &str = "INACTIVE";

/// How long a wait looks again for the condition before giving up: generous, so a
/// loaded host still settles inside it.
const BUDGET: Duration = Duration::from_secs(30);

/// How long a wait pauses between two looks.
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// The sentence `DeleteUserPool` refuses a pool with a secondary replica with.
const SECONDARY_REPLICAS: &str = "Cannot delete user pool that has secondary replicas. \
     Please delete all replicas before deleting the user pool.";

/// One emulator with just this service mounted.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(engine));
    router.set_request_authentication(false);
    router
}

/// Call `operation` in the pool's Region with `body`, and return its status and
/// JSON response body.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cognito-idp.{PRIMARY_REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        )
        .header("authorization", authorization(PRIMARY_REGION))
        .body(Bytes::from(body.to_string()))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    (status, payload)
}

/// Call `operation`, requiring success, and return its response body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, payload) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "{operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// The `__type` of an error body, which is the wire error code.
fn error_code(payload: &Value) -> &str {
    payload
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
}

/// The `message` of an error body.
fn error_message(payload: &Value) -> &str {
    payload
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// A `PLUS` pool encrypted under a customer-managed key, which is what a pool has
/// to be to be replicated at all: "you must use a multi-region key to enable
/// multi-region replication for a user pool"
/// (`smithy_query(query="doc",shape="KeyConfigurationType",member="KeyType")`).
async fn replicable_pool(router: &MultiServiceRouter, pool_name: &str) -> String {
    let created = ok(
        router,
        "CreateUserPool",
        &json!({
            "PoolName": pool_name,
            "UserPoolTier": PLUS_TIER,
            "DeletionProtection": "INACTIVE",
            "KeyConfiguration": {
                "KeyType": "CUSTOMER_MANAGED_KEY",
                "KmsKeyArn": engine::emulator_arn(
                    "kms",
                    PRIMARY_REGION,
                    "key/mrk-0123456789abcdef0123456789abcdef",
                ),
            },
        }),
    )
    .await;
    created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPool must mint an id, got {created}"))
        .to_string()
}

/// The status `ListUserPoolReplicas` reports for the replica in `region`, or
/// `None` when the listing holds no entry for that Region.
async fn listed_status(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    region: &str,
) -> Option<String> {
    let listed = ok(
        router,
        "ListUserPoolReplicas",
        &json!({ "UserPoolId": user_pool_id }),
    )
    .await;
    let entries = listed["UserPoolReplicas"]
        .as_array()
        .unwrap_or_else(|| panic!("ListUserPoolReplicas answers a list, got {listed}"))
        .clone();
    let found = entries
        .into_iter()
        .find(|entry| entry["RegionName"] == json!(region))?;
    Some(
        found["Status"]
            .as_str()
            .unwrap_or_else(|| panic!("a listed replica carries a status: {found}"))
            .to_string(),
    )
}

/// Look again until the listing reports `want` for the replica in `region` —
/// `None` meaning the Region is no longer listed.
async fn wait_for_status(
    router: &MultiServiceRouter,
    case: &str,
    user_pool_id: &str,
    region: &str,
    want: Option<&str>,
) {
    let deadline = Instant::now() + BUDGET;
    loop {
        let seen = listed_status(router, user_pool_id, region).await;
        if seen.as_deref() == want {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the listing never reported {want:?} for the replica in {region}, \
             last saw {seen:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// What a row leaves the pool holding when the delete is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Held {
    /// No secondary replica at all.
    Nothing,
    /// One secondary replica, settled.
    OneReplica,
    /// A replica in each of [`REPLICA_REGIONS`].
    TwoReplicas,
    /// One secondary replica an update has ACTIVATED.
    ActivatedReplica,
    /// One secondary replica whose deletion has started and whose entry the
    /// listing still reports.
    DeletingReplica,
    /// One secondary replica that was created and then deleted, whose entry the
    /// listing no longer reports.
    RemovedReplica,
}

/// One row: what the pool holds, and whether the delete is served.
struct DeleteRow {
    case: &'static str,
    pool_name: &'static str,
    held: Held,
    served: bool,
}

/// The rows span what a pool can hold when its delete is asked for: nothing, one
/// replica, several, one in each status an existing replica can report, and a
/// replica the listing has stopped reporting.
const DELETE_ROWS: &[DeleteRow] = &[
    DeleteRow {
        case: "a pool nothing was replicated to",
        pool_name: "unreplicated",
        held: Held::Nothing,
        served: true,
    },
    DeleteRow {
        case: "a pool with one settled secondary replica",
        pool_name: "one-replica",
        held: Held::OneReplica,
        served: false,
    },
    DeleteRow {
        case: "a pool with a replica in two Regions",
        pool_name: "two-replicas",
        held: Held::TwoReplicas,
        served: false,
    },
    DeleteRow {
        case: "a pool whose replica an update activated",
        pool_name: "active-replica",
        held: Held::ActivatedReplica,
        served: false,
    },
    DeleteRow {
        case: "a pool whose replica is on its way out but still listed",
        pool_name: "deleting-replica",
        held: Held::DeletingReplica,
        served: false,
    },
    DeleteRow {
        case: "a pool whose replica the listing no longer reports",
        pool_name: "removed-replica",
        held: Held::RemovedReplica,
        served: true,
    },
];

/// Create the replica in `region` and wait until it settles.
async fn settled_replica(
    router: &MultiServiceRouter,
    case: &str,
    user_pool_id: &str,
    region: &str,
) {
    ok(
        router,
        "CreateUserPoolReplica",
        &json!({ "UserPoolId": user_pool_id, "RegionName": region }),
    )
    .await;
    wait_for_status(router, case, user_pool_id, region, Some(INACTIVE)).await;
}

#[tokio::test]
async fn a_pool_with_a_secondary_replica_is_not_deleted() {
    let router = router();

    for row in DELETE_ROWS {
        let case = row.case;
        let user_pool_id = replicable_pool(&router, row.pool_name).await;
        let first = REPLICA_REGIONS[0];

        match row.held {
            Held::Nothing => {}
            Held::OneReplica => settled_replica(&router, case, &user_pool_id, first).await,
            Held::TwoReplicas => {
                for region in REPLICA_REGIONS {
                    settled_replica(&router, case, &user_pool_id, region).await;
                }
            }
            Held::ActivatedReplica => {
                settled_replica(&router, case, &user_pool_id, first).await;
                ok(
                    &router,
                    "UpdateUserPoolReplica",
                    &json!({
                        "UserPoolId": user_pool_id,
                        "RegionName": first,
                        "Status": "ACTIVE",
                    }),
                )
                .await;
            }
            Held::DeletingReplica => {
                settled_replica(&router, case, &user_pool_id, first).await;
                let deleted = ok(
                    &router,
                    "DeleteUserPoolReplica",
                    &json!({ "UserPoolId": user_pool_id, "RegionName": first }),
                )
                .await;
                assert_eq!(
                    deleted["UserPoolReplica"]["Status"].as_str(),
                    Some("DELETING"),
                    "case {case:?}: a started deletion reports DELETING, got {deleted}"
                );
            }
            Held::RemovedReplica => {
                settled_replica(&router, case, &user_pool_id, first).await;
                ok(
                    &router,
                    "DeleteUserPoolReplica",
                    &json!({ "UserPoolId": user_pool_id, "RegionName": first }),
                )
                .await;
                // The replica exists until the listing stops reporting it.
                wait_for_status(&router, case, &user_pool_id, first, None).await;
            }
        }

        let (status, payload) = call(
            &router,
            "DeleteUserPool",
            &json!({ "UserPoolId": user_pool_id }),
        )
        .await;
        let (read_status, read) = call(
            &router,
            "DescribeUserPool",
            &json!({ "UserPoolId": user_pool_id }),
        )
        .await;

        if row.served {
            assert_eq!(
                status, 200,
                "case {case:?}: the delete must be served, got {status} with {payload}"
            );
            assert_eq!(
                (read_status, error_code(&read)),
                (400, "ResourceNotFoundException"),
                "case {case:?}: a deleted pool must read back as gone, got {read_status} with \
                 {read}"
            );
            continue;
        }

        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (400, "InvalidParameterException", SECONDARY_REPLICAS),
            "case {case:?}: expected the refusal {SECONDARY_REPLICAS:?}, got {status} with \
             {payload}"
        );
        // A refused delete left the pool whole: it still reads back, and it still
        // holds the replica the refusal was about.
        assert_eq!(
            (read_status, read["UserPool"]["Id"].as_str()),
            (200, Some(user_pool_id.as_str())),
            "case {case:?}: a refused delete leaves the pool readable, got {read_status} with \
             {read}"
        );
        let held = listed_status(&router, &user_pool_id, first).await;
        assert!(
            held.is_some(),
            "case {case:?}: the replica the refusal was about is still listed, got {held:?}"
        );

        // Once every replica is gone from the listing, the same delete is served.
        // A replica is removed by asking for it: only an `INACTIVE` one may be
        // deleted — "you can only delete replicas that are in the INACTIVE
        // status" (`DeleteUserPoolReplica` in this service's model) — so an
        // activated one is deactivated first, and one whose deletion has already
        // started only has to be waited out.
        for region in REPLICA_REGIONS {
            let Some(status) = listed_status(&router, &user_pool_id, region).await else {
                continue;
            };
            if status == "ACTIVE" {
                ok(
                    &router,
                    "UpdateUserPoolReplica",
                    &json!({
                        "UserPoolId": user_pool_id,
                        "RegionName": region,
                        "Status": INACTIVE,
                    }),
                )
                .await;
            }
            if status != "DELETING" {
                ok(
                    &router,
                    "DeleteUserPoolReplica",
                    &json!({ "UserPoolId": user_pool_id, "RegionName": region }),
                )
                .await;
            }
            wait_for_status(&router, case, &user_pool_id, region, None).await;
        }
        let (status, payload) = call(
            &router,
            "DeleteUserPool",
            &json!({ "UserPoolId": user_pool_id }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the pool must be deletable once no replica is listed, got {status} \
             with {payload}"
        );
    }
}
