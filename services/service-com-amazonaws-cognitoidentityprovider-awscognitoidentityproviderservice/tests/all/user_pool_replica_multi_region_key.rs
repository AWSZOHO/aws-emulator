// SPDX-License-Identifier: CC0-1.0

//! The multi-Region user pool replica lifecycle, driven over the wire end to end
//! against the KEY SERVICE mounted beside this one on one shared engine — so the
//! customer managed key the replicated pool is encrypted under is a key that
//! service really holds, replicated into the second Region through its own
//! `ReplicateKey`.
//!
//! The rule under test: **every transition of this path is one the CLOCK makes
//! due, at the span the store records, and nothing waits on anything else** — a
//! replicated KMS key leaves `Creating` and settles `Enabled` in the Region it was
//! replicated to; a pool whose `KeyConfiguration` names that key takes a
//! `CreateUserPoolReplica` in that Region, whose replica leaves `CREATING` and
//! settles `INACTIVE`; `UpdateUserPoolReplica` moves it to `ACTIVE` and back; and
//! `DeleteUserPoolReplica` leaves it `DELETING` until the clock drops it from
//! `ListUserPoolReplicas`, after which `UpdateUserPoolReplica` on that Region is
//! `ResourceNotFoundException` `Replica not found in the requested region`.
//!
//! Every wait here POLLS for the condition the clock owes, under one generous
//! deadline, and nothing asserts on elapsed time: the spans are the store's
//! (`state::REPLICA_ACTIVATION_SPAN`, `state::REPLICA_DELETION_SPAN`), they are
//! sub-second, and no handler of either service sleeps for them.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;
use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::state;

/// The Region the pool below lives in, which holds its PRIMARY replica.
const PRIMARY_REGION: &str = "us-east-1";

/// The Region the pool is replicated to, which holds the SECONDARY replica.
const SECONDARY_REGION: &str = "us-west-2";

/// The local name of this service's Smithy shape, which is the `X-Amz-Target`
/// prefix.
const COGNITO_TARGET_PREFIX: &str = "AWSCognitoIdentityProviderService";

/// The `X-Amz-Target` prefix of the key service.
const KMS_TARGET_PREFIX: &str = "TrentService";

/// The service principal Amazon Cognito calls the key service as, which the key
/// policy below names.
const COGNITO_SERVICE_PRINCIPAL: &str = "cognito-idp.amazonaws.com";

/// The feature plan that includes multi-Region replication
/// (`smithy_query(query="shape",shape="UserPoolTierType")`).
const PLUS_TIER: &str = "PLUS";

/// How long a condition the clock owes is polled for. Far above every span this
/// path waits on — each of which is sub-second — so a loaded host still reaches
/// it; the test never asserts on how long it took.
const SETTLE_DEADLINE: Duration = Duration::from_secs(30);

/// How long to wait between two looks at a condition the clock owes.
const BETWEEN_LOOKS: Duration = Duration::from_millis(20);

/// Cognito and the key service over ONE shared engine, as `core/router/src/lib.rs`
/// mounts them.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(cognito_idp::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router
}

/// A SigV4 `Authorization` whose credential scope names `service` in `region`,
/// which is what routes the request and names the Region it is signed for. The
/// signature is never checked here.
fn authorization(service: &str, region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=emulator-test-key/20260101/{region}/{service}/aws4_request, \
         SignedHeaders=host, Signature=not-verified"
    )
}

/// One `awsJson` call to the service whose signing name is `service`, addressed by
/// `X-Amz-Target`, as its status and parsed body.
async fn json_call(
    router: &MultiServiceRouter,
    service: &str,
    region: &str,
    target: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{service}.{region}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", target)
        .header("authorization", authorization(service, region))
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One Cognito call in `region`, as its status and parsed body.
async fn cognito(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    json_call(
        router,
        "cognito-idp",
        region,
        &format!("{COGNITO_TARGET_PREFIX}.{operation}"),
        body,
    )
    .await
}

/// A Cognito call in the pool's primary Region that must answer 200.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, payload) = cognito(router, PRIMARY_REGION, operation, body).await;
    assert_eq!(
        status, 200,
        "{operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// One key-service call in `region`, as its status and parsed body.
async fn kms(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    json_call(
        router,
        "kms",
        region,
        &format!("{KMS_TARGET_PREFIX}.{operation}"),
        body,
    )
    .await
}

/// A key-service call that must answer 200.
async fn kms_ok(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, payload) = kms(router, region, operation, body).await;
    assert_eq!(
        status, 200,
        "KMS {operation} in {region} must succeed, got {status} with {payload}"
    );
    payload
}

/// The wire error code of an error body (`__type`), without its namespace.
fn error_code(body: &Value) -> String {
    body["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The sentence an error body carries.
fn error_message(body: &Value) -> String {
    body["message"]
        .as_str()
        .or_else(|| body["Message"].as_str())
        .unwrap_or_default()
        .to_string()
}

/// The key policy of the multi-Region key: the account statement the key service
/// writes for a key created without a policy, plus the grant Amazon Cognito's own
/// read of the key rests on.
fn key_policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [
            {
                "Sid": "Enable IAM User Permissions",
                "Effect": "Allow",
                "Principal": { "AWS": engine::emulator_arn("iam", "", "root") },
                "Action": "kms:*",
                "Resource": "*"
            },
            {
                "Sid": "AllowCognitoToUseTheKey",
                "Effect": "Allow",
                "Principal": { "Service": COGNITO_SERVICE_PRINCIPAL },
                "Action": ["kms:DescribeKey", "kms:GenerateDataKey*", "kms:Encrypt", "kms:Decrypt"],
                "Resource": "*"
            }
        ]
    })
    .to_string()
}

/// The status `ListUserPoolReplicas` reports for `region`, or `None` when the
/// listing holds no entry for that Region at all.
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
    listed["UserPoolReplicas"]
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .find(|replica| replica["RegionName"].as_str() == Some(region))
        .map(|replica| replica["Status"].as_str().unwrap_or_default().to_string())
}

/// Look at the replica's reported status until it is `expected`, or the deadline
/// passes — the transitions here are ones the CLOCK makes due and nothing sleeps
/// server-side, so the test looks again rather than waiting a fixed time.
async fn wait_for_status(
    router: &MultiServiceRouter,
    case: &str,
    user_pool_id: &str,
    region: &str,
    expected: Option<&str>,
) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    let mut last = listed_status(router, user_pool_id, region).await;
    while Instant::now() < deadline {
        if last.as_deref() == expected {
            return;
        }
        tokio::time::sleep(BETWEEN_LOOKS).await;
        last = listed_status(router, user_pool_id, region).await;
    }
    panic!("case {case:?}: the replica must reach {expected:?}, last reported {last:?}");
}

/// The whole multi-Region path of a replicated user pool: the customer managed
/// key, the replica it is replicated with, and every status the replica reaches.
#[tokio::test]
async fn a_replicated_pool_settles_every_status_the_clock_owes_it() {
    let router = router();

    // The multi-Region customer managed key, created in the pool's own Region and
    // REPLICATED into the Region the pool will be replicated to: "you must use a
    // multi-region key to enable multi-region replication for a user pool"
    // (`smithy_query(query="doc",shape="KeyConfigurationType",member="KeyType")`).
    let created = kms_ok(
        &router,
        PRIMARY_REGION,
        "CreateKey",
        &json!({
            "KeySpec": "SYMMETRIC_DEFAULT",
            "MultiRegion": true,
            "Policy": key_policy(),
        }),
    )
    .await;
    let key_arn = created["KeyMetadata"]["Arn"]
        .as_str()
        .expect("the created key's ARN")
        .to_string();
    let key_id = created["KeyMetadata"]["KeyId"]
        .as_str()
        .expect("the created key's id")
        .to_string();
    kms_ok(
        &router,
        PRIMARY_REGION,
        "ReplicateKey",
        &json!({
            "KeyId": key_id,
            "ReplicaRegion": SECONDARY_REGION,
            "Policy": key_policy(),
        }),
    )
    .await;

    // The replica key leaves its transient state by the clock alone, which the
    // Region it was replicated to reports.
    let deadline = Instant::now() + SETTLE_DEADLINE;
    let mut state_of_the_replica_key = String::new();
    while Instant::now() < deadline {
        let described = kms_ok(
            &router,
            SECONDARY_REGION,
            "DescribeKey",
            &json!({ "KeyId": key_id }),
        )
        .await;
        state_of_the_replica_key = described["KeyMetadata"]["KeyState"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if state_of_the_replica_key == "Enabled" {
            break;
        }
        tokio::time::sleep(BETWEEN_LOOKS).await;
    }
    assert_eq!(
        state_of_the_replica_key, "Enabled",
        "the replicated key must settle Enabled in {SECONDARY_REGION}, last reported {state_of_the_replica_key:?}"
    );

    // The pool: on the plan that includes replication, encrypted under that key.
    let created = ok(
        &router,
        "CreateUserPool",
        &json!({
            "PoolName": "replicated-pool",
            "UserPoolTier": PLUS_TIER,
            "KeyConfiguration": { "KeyType": "CUSTOMER_MANAGED_KEY", "KmsKeyArn": key_arn },
        }),
    )
    .await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .expect("a minted pool id")
        .to_string();

    // The replica comes up CREATING: a replica is NOT ready when the call
    // returns, so a caller reading straight after the create still sees the
    // transient status.
    let replica = ok(
        &router,
        "CreateUserPoolReplica",
        &json!({ "UserPoolId": user_pool_id, "RegionName": SECONDARY_REGION }),
    )
    .await;
    assert_eq!(
        (
            replica["UserPoolReplica"]["Status"].as_str(),
            replica["UserPoolReplica"]["Role"].as_str(),
        ),
        (
            Some(state::REPLICA_STATUS_CREATING),
            Some(state::REPLICA_ROLE_SECONDARY),
        ),
        "a created replica comes up creating, got {replica}"
    );

    // And settles INACTIVE: `ACTIVE` is reached only by `UpdateUserPoolReplica`.
    wait_for_status(
        &router,
        "a freshly created replica",
        &user_pool_id,
        SECONDARY_REGION,
        Some(state::REPLICA_STATUS_INACTIVE),
    )
    .await;

    // "You can modify the status to activate or deactivate the replica"
    // (`smithy_query(query="doc",shape="UpdateUserPoolReplica")`): each update
    // stores the status it names, and every later read reports it.
    for status in [
        state::REPLICA_STATUS_ACTIVE,
        state::REPLICA_STATUS_INACTIVE,
        state::REPLICA_STATUS_ACTIVE,
        // The last leg leaves the replica deactivated, which is the state a
        // delete is served in: "only a replica in the INACTIVE status can be
        // deleted" is this service's own precondition on that call.
        state::REPLICA_STATUS_INACTIVE,
    ] {
        let updated = ok(
            &router,
            "UpdateUserPoolReplica",
            &json!({
                "UserPoolId": user_pool_id,
                "RegionName": SECONDARY_REGION,
                "Status": status,
            }),
        )
        .await;
        assert_eq!(
            updated["UserPoolReplica"]["Status"].as_str(),
            Some(status),
            "case {status:?}: the update answers the status it stored, got {updated}"
        );
        wait_for_status(
            &router,
            status,
            &user_pool_id,
            SECONDARY_REGION,
            Some(status),
        )
        .await;
    }

    // The delete leaves the replica DELETING until the clock drops it from the
    // listing.
    let deleted = cognito(
        &router,
        PRIMARY_REGION,
        "DeleteUserPoolReplica",
        &json!({ "UserPoolId": user_pool_id, "RegionName": SECONDARY_REGION }),
    )
    .await;
    assert_eq!(
        deleted.0, 200,
        "the delete must succeed, got {} with {}",
        deleted.0, deleted.1
    );
    wait_for_status(
        &router,
        "a deleted replica",
        &user_pool_id,
        SECONDARY_REGION,
        None,
    )
    .await;

    // A Region the pool holds no replica in any more names no replica to update.
    let (status, payload) = cognito(
        &router,
        PRIMARY_REGION,
        "UpdateUserPoolReplica",
        &json!({
            "UserPoolId": user_pool_id,
            "RegionName": SECONDARY_REGION,
            "Status": state::REPLICA_STATUS_ACTIVE,
        }),
    )
    .await;
    assert_eq!(
        (status, error_code(&payload), error_message(&payload)),
        (
            400,
            "ResourceNotFoundException".to_string(),
            "Replica not found in the requested region".to_string()
        ),
        "an update of a deleted replica names no replica, got {status} with {payload}"
    );
}
