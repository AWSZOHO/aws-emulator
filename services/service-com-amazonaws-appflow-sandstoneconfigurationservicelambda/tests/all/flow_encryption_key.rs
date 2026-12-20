// SPDX-License-Identifier: CC0-1.0

//! The KMS key a `CreateFlow` NAMES: whether AppFlow may encrypt a flow's data under it, and
//! the standing permission it leaves behind on it. Driven as real HTTP against AppFlow AND
//! KMS mounted on one engine, so every key here is KMS's own resource.
//!
//! # The rules under test
//!
//! 1. `kmsArn` is "the ARN (Amazon Resource Name) of the Key Management Service (KMS) key you
//!    provide for encryption"
//!    (`smithy_query(query="doc", shape="CreateFlowRequest", member="kmsArn")`), so the value
//!    has to resolve, in the caller's account and Region, to a KMS KEY this service can
//!    encrypt the flow's data under. One that does not — a key ARN KMS holds no key for, an
//!    ARN naming an ALIAS however that alias resolves, a key ARN of another Region — is
//!    refused with the modelled `ResourceNotFoundException` (HTTP 404), "[t]he resource
//!    specified in the request … is not found"
//!    (`smithy_query(query="shape", shape="ResourceNotFoundException")`), and NOTHING is
//!    created: `DescribeFlow` of that name then answers the absence of a flow, and no grant
//!    appears on the key an alias pointed at.
//!
//! 2. A flow that IS created is encrypted under the key it names, and a run of it asks that
//!    key for the data key its output is sealed under long after the create returned: so the
//!    key carries a KMS grant for each principal this service uses it as — "a policy
//!    instrument that allows Amazon Web Services principals to use KMS keys in cryptographic
//!    operations" (`smithy_query(query="doc", shape="CreateGrant")` in the KMS model) —
//!    permitting the key's data operations and nothing else, scoped by an encryption-context
//!    constraint to the flows of this account, which is what `kms:ListGrants`
//!    reports to a client auditing who may use its key. A key no flow names any more carries
//!    none.
//!
//! The rows differ along what the rules generalise over: WHICH way the named identifier fails
//! to name a usable key (an unused key id, an alias that resolves, an alias that does not,
//! the service's own predefined Amazon Web Services alias, a key of another Region), and for
//! the grants, how many flows name one key, whether the flow named a key at all, and which of
//! several flows on one key is deleted. The key ids themselves are read off `kms:CreateKey`
//! rather than written here: they are per-account and no part of either requirement.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::flow_lifecycle::{
    appflow_with_engine, map_task, on_demand_trigger, s3_destination, s3_source, Answer, ACCOUNT,
    FIXTURE_ACCESS_KEY_ID, REGION,
};

/// The operations this suite drives, as this service's model binds them.
const CREATE_FLOW: &str = "/create-flow";
const DESCRIBE_FLOW: &str = "/describe-flow";
const DELETE_FLOW: &str = "/delete-flow";

/// The error code and the FIXED sentence AppFlow refuses a `kmsArn` naming no usable key
/// with. The sentence carries nothing from the request: what the caller got wrong is the
/// identifier as a whole, which it already holds.
const KEY_NOT_FOUND_CODE: &str = "ResourceNotFoundException";
const KEY_NOT_FOUND_MESSAGE: &str = "The request was rejected because a specified KMS ARN, or \
                                     an ARN in a key policy, is either not valid or not found.";

/// A second Region, so a row can name a key that exists — in another Region's endpoint.
const OTHER_REGION: &str = "eu-central-1";

/// The alias KMS holds the Amazon Web Services managed key of this service under.
const MANAGED_KEY_ALIAS: &str = "alias/aws/appflow";

/// The alias a row points at an enabled customer key of this account and Region.
const CUSTOMER_ALIAS: &str = "alias/flow-encryption";

/// An alias name the account holds no alias under.
const ABSENT_ALIAS: &str = "alias/nothing-here";

/// Key ids no `kms:CreateKey` of this suite ever mints, so the account holds no key for
/// either: the UUID form a key id takes.
const UNUSED_KEY_IDS: [&str; 2] = [
    "3f7c1f36-2b3a-4a1e-9a0d-0b1c2d3e4f50",
    "a1b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d",
];

/// What the grants AppFlow holds on a flow's key permit, in the order a grant reader reports
/// a grant's operations in (the order the KMS model declares its `GrantOperation` values).
const GRANT_OPERATIONS: [&str; 3] = ["Decrypt", "Encrypt", "GenerateDataKey"];

/// The encryption-context pair AppFlow's grants on a flow's key are constrained to: the
/// account's flows, named as the encryption context of a flow's data keys names them.
const FLOW_ARN_CONTEXT_KEY: &str = "FlowArn";
fn flow_arn_context_value() -> String {
    format!("aws:appflow::{ACCOUNT}:flow/*")
}

/// AppFlow, the object store its fixtures live in, and KMS on ONE engine: the key a flow
/// names is KMS's own resource, so KMS has to be mounted for any of it to resolve.
fn appflow_with_kms() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (mut router, engine) = appflow_with_engine();
    router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
        Arc::clone(&engine),
    ));
    (router, engine)
}

/// One AppFlow call signed for [`REGION`].
async fn appflow_call(router: &MultiServiceRouter, uri_path: &str, body: &Value) -> Answer {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://appflow.{REGION}.amazonaws.com{uri_path}"))
        .header("host", format!("appflow.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={FIXTURE_ACCESS_KEY_ID}/20260101/{REGION}/appflow/\
                 aws4_request, SignedHeaders=host, Signature=unverified"
            ),
        )
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed AppFlow request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(|value| value.rsplit('/').next().unwrap_or(value).to_string())
        .unwrap_or_default();
    let payload = response.into_body();
    let body: Value = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload).unwrap_or(Value::Null)
    };
    Answer {
        status,
        error,
        body,
    }
}

/// One KMS call: `awsJson1_1`, `POST /` with `X-Amz-Target: TrentService.<Operation>`, signed
/// for `region` — the Region whose endpoint holds the keys it answers for.
async fn kms(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("kms.{region}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("TrentService.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={FIXTURE_ACCESS_KEY_ID}/20260101/{region}/kms/\
                 aws4_request, SignedHeaders=host;x-amz-target, Signature=unverified"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("the KMS request body serializes"),
        ))
        .expect("a well-formed KMS request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// A body member as text, or `"<unset>"` when the member is absent.
fn member(body: &Value, name: &str) -> String {
    body.get(name)
        .and_then(Value::as_str)
        .unwrap_or("<unset>")
        .to_string()
}

/// A customer managed key of `region`, created through KMS itself, and its key ARN.
async fn created_key(router: &MultiServiceRouter, case: &str, region: &str) -> String {
    let (status, created) = kms(router, region, "CreateKey", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected kms:CreateKey at {region} to answer 200, got {status} {created:?}"
    );
    member(&created["KeyMetadata"], "Arn")
}

/// Point the alias `alias_name` at the key `target` in [`REGION`].
async fn create_alias(router: &MultiServiceRouter, case: &str, alias_name: &str, target: &str) {
    let (status, answered) = kms(
        router,
        REGION,
        "CreateAlias",
        &json!({ "AliasName": alias_name, "TargetKeyId": target }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected kms:CreateAlias({alias_name}) to answer 200, got {status} \
         {answered:?}"
    );
}

/// The ARN of an alias of this account in [`REGION`] — the form `kmsArn`'s own pattern
/// admits (`^arn:aws:kms:.*:[0-9]+:`) and the form a client mistypes a key as.
fn alias_arn(alias_name: &str) -> String {
    format!("arn:aws:kms:{REGION}:{ACCOUNT}:{alias_name}")
}

/// The ARN a key id of this account in [`REGION`] would be named by.
fn key_arn(key_id: &str) -> String {
    format!("arn:aws:kms:{REGION}:{ACCOUNT}:key/{key_id}")
}

/// The definition of an on-demand Amazon S3-to-Amazon S3 flow, naming `kms_arn` as its
/// encryption key when there is one.
fn flow_definition(flow_name: &str, kms_arn: Option<&str>) -> Value {
    let mut definition = json!({
        "flowName": flow_name,
        "triggerConfig": on_demand_trigger(),
        "sourceFlowConfig": s3_source("orders-in"),
        "destinationFlowConfigList": [s3_destination("orders-out")],
        "tasks": [map_task("order_id", "id")]
    });
    if let Some(kms_arn) = kms_arn {
        definition["kmsArn"] = json!(kms_arn);
    }
    definition
}

/// Every grant `region`'s endpoint holds on the key `key_id`, as
/// `(granteePrincipal, operations, the FlowArn encryption-context constraint)`, ordered by
/// grantee so two readings compare.
async fn grants_on(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    key_id: &str,
) -> Vec<(String, Vec<String>, String)> {
    let (status, listed) = kms(router, region, "ListGrants", &json!({ "KeyId": key_id })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected kms:ListGrants({key_id}) to answer 200, got {status} {listed:?}"
    );
    let mut grants: Vec<(String, Vec<String>, String)> = listed["Grants"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|grant| {
            (
                member(grant, "GranteePrincipal"),
                grant["Operations"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|operation| operation.as_str().unwrap_or_default().to_string())
                    .collect(),
                member(
                    &grant["Constraints"]["EncryptionContextSubset"],
                    FLOW_ARN_CONTEXT_KEY,
                ),
            )
        })
        .collect();
    grants.sort();
    grants
}

/// The grants a flow's key is expected to carry: one per principal this service uses the key
/// as, each permitting the key's data operations for the flows of this account.
fn expected_grants() -> Vec<(String, Vec<String>, String)> {
    let operations: Vec<String> = GRANT_OPERATIONS.iter().map(|op| (*op).to_string()).collect();
    let mut expected = vec![
        (
            "appflow.amazonaws.com".to_string(),
            operations.clone(),
            flow_arn_context_value(),
        ),
        (
            format!("appflow.{REGION}.amazonaws.com"),
            operations,
            flow_arn_context_value(),
        ),
    ];
    expected.sort();
    expected
}

/// A `kmsArn` that names no KMS key this account and Region holds is refused with the
/// not-found sentence, and leaves nothing behind: no flow of that name, and no grant on the
/// key an alias pointed at.
#[tokio::test]
async fn create_flow_refuses_a_kms_arn_that_names_no_usable_key() {
    let (router, _engine) = appflow_with_kms();
    // An alias of this account that RESOLVES to an enabled customer key: naming the alias is
    // still not naming the key.
    let aliased = created_key(&router, "setup", REGION).await;
    create_alias(&router, "setup", CUSTOMER_ALIAS, &aliased).await;
    // A key that exists at ANOTHER Region's endpoint, which is not this one's.
    let elsewhere = created_key(&router, "setup", OTHER_REGION).await;

    let rows: Vec<(String, String)> = vec![
        (
            "a key ARN the account holds no key for".to_string(),
            key_arn(UNUSED_KEY_IDS[0]),
        ),
        (
            "another unused key id, so it is the resolution and not the value".to_string(),
            key_arn(UNUSED_KEY_IDS[1]),
        ),
        (
            "an alias ARN resolving to an enabled customer key".to_string(),
            alias_arn(CUSTOMER_ALIAS),
        ),
        (
            "an alias ARN of an alias the account does not hold".to_string(),
            alias_arn(ABSENT_ALIAS),
        ),
        (
            "the ARN of this service's own predefined Amazon Web Services alias".to_string(),
            alias_arn(MANAGED_KEY_ALIAS),
        ),
        (
            "a key ARN of a key of another Region".to_string(),
            elsewhere.clone(),
        ),
    ];

    for (index, (case, kms_arn)) in rows.iter().enumerate() {
        let flow_name = format!("unusable-key-flow-{index}");
        let refused = appflow_call(
            &router,
            CREATE_FLOW,
            &flow_definition(&flow_name, Some(kms_arn)),
        )
        .await;
        assert_eq!(
            (
                refused.status,
                refused.error.as_str(),
                refused.string("message")
            ),
            (404, KEY_NOT_FOUND_CODE, KEY_NOT_FOUND_MESSAGE),
            "case {case:?}: expected the KMS-ARN not-found refusal for {kms_arn}, got {} {} {:?}",
            refused.status,
            refused.error,
            refused.body
        );

        // Nothing was created: the flow the refused request named is not there.
        let described =
            appflow_call(&router, DESCRIBE_FLOW, &json!({ "flowName": flow_name })).await;
        assert_eq!(
            (described.status, described.error.as_str()),
            (404, KEY_NOT_FOUND_CODE),
            "case {case:?}: expected no flow {flow_name:?} to exist, got {} {:?}",
            described.status,
            described.body
        );
        assert_eq!(
            described.string("message"),
            format!("There is no flow with the name {flow_name}"),
            "case {case:?}: expected the absent-flow sentence, got {:?}",
            described.body
        );
    }

    // And no permission was taken on the key the alias points at.
    let listed = grants_on(&router, "the aliased key", REGION, &aliased).await;
    assert!(
        listed.is_empty(),
        "expected no grant on the aliased key {aliased} after every refusal, got {listed:?}"
    );
}

/// The control rows: the same definition naming a key that DOES resolve, and naming none at
/// all, are created and report the key they are encrypted under.
#[tokio::test]
async fn create_flow_accepts_the_key_arn_of_a_key_the_account_holds() {
    let (router, _engine) = appflow_with_kms();
    let key = created_key(&router, "setup", REGION).await;

    for (case, flow_name, named) in [
        ("a key ARN of a key the account holds", "usable-key-flow", Some(key.clone())),
        ("no key at all, so the service settles one", "no-key-flow", None),
    ] {
        let created = appflow_call(
            &router,
            CREATE_FLOW,
            &flow_definition(flow_name, named.as_deref()),
        )
        .await;
        assert!(
            created.is_ok(),
            "case {case:?}: expected CreateFlow {flow_name:?} to answer 200, got {} {:?}",
            created.status,
            created.body
        );
        let described =
            appflow_call(&router, DESCRIBE_FLOW, &json!({ "flowName": flow_name })).await;
        assert!(
            described.is_ok(),
            "case {case:?}: expected DescribeFlow {flow_name:?} to answer 200, got {} {:?}",
            described.status,
            described.body
        );
        let reported = described.string("kmsArn").to_string();
        match named {
            Some(named) => assert_eq!(
                reported, named,
                "case {case:?}: expected the flow to report the key it named, got {reported}"
            ),
            // The key the service settled is one KMS itself resolves: the predefined alias of
            // this service names it.
            None => {
                let (status, metadata) = kms(
                    &router,
                    REGION,
                    "DescribeKey",
                    &json!({ "KeyId": MANAGED_KEY_ALIAS }),
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected kms:DescribeKey({MANAGED_KEY_ALIAS}) to answer 200, \
                     got {status} {metadata:?}"
                );
                assert_eq!(
                    reported,
                    member(&metadata["KeyMetadata"], "Arn"),
                    "case {case:?}: expected the key {MANAGED_KEY_ALIAS} resolves to, got \
                     {reported}"
                );
            }
        }
    }
}

/// A flow that was created leaves AppFlow a grant on the key it is encrypted under, for each
/// principal this service uses the key as — and the key keeps those grants while any flow
/// still names it, then holds none once the last one is deleted.
#[tokio::test]
async fn an_accepted_flow_grants_appflow_use_of_its_key() {
    let (router, _engine) = appflow_with_kms();
    let shared_key = created_key(&router, "setup", REGION).await;
    let own_key = created_key(&router, "setup", REGION).await;

    // (case, flow name, the key the definition names)
    let rows = [
        (
            "the first of two flows on one key",
            "granting-flow-one",
            Some(shared_key.clone()),
        ),
        (
            "the second flow on that same key",
            "granting-flow-two",
            Some(shared_key.clone()),
        ),
        (
            "a flow on a key of its own",
            "granting-flow-three",
            Some(own_key.clone()),
        ),
        ("a flow that names no key", "granting-flow-managed", None),
    ];
    let mut settled_key = String::new();
    for (case, flow_name, named) in &rows {
        let created = appflow_call(
            &router,
            CREATE_FLOW,
            &flow_definition(flow_name, named.as_deref()),
        )
        .await;
        assert!(
            created.is_ok(),
            "case {case:?}: expected CreateFlow {flow_name:?} to answer 200, got {} {:?}",
            created.status,
            created.body
        );
        if named.is_none() {
            let described =
                appflow_call(&router, DESCRIBE_FLOW, &json!({ "flowName": flow_name })).await;
            settled_key = described.string("kmsArn").to_string();
        }
    }

    // Every key a flow is encrypted under carries the grants — the two the service named, and
    // the one it settled for the flow that named none.
    for (case, key) in [
        ("the shared key", shared_key.clone()),
        ("the key of one flow", own_key.clone()),
        ("the key the service settled", settled_key.clone()),
    ] {
        assert_eq!(
            grants_on(&router, case, REGION, &key).await,
            expected_grants(),
            "case {case:?}: expected the two AppFlow grantees on {key} permitting \
             {GRANT_OPERATIONS:?} for {}",
            flow_arn_context_value()
        );
    }

    // One of the two flows on the shared key is deleted: the other still uses the key, so the
    // permission stays.
    let case = "one of two flows on the shared key deleted";
    let deleted = appflow_call(
        &router,
        DELETE_FLOW,
        &json!({ "flowName": "granting-flow-one", "forceDelete": true }),
    )
    .await;
    assert!(
        deleted.is_ok(),
        "case {case:?}: expected the forced delete to answer 200, got {} {:?}",
        deleted.status,
        deleted.body
    );
    assert_eq!(
        grants_on(&router, case, REGION, &shared_key).await,
        expected_grants(),
        "case {case:?}: expected the shared key {shared_key} to keep its grants"
    );

    // The last flow on it goes too: nothing of this account is encrypted under the key any
    // more, so the permission goes back.
    let case = "the last flow on the shared key deleted";
    let deleted = appflow_call(
        &router,
        DELETE_FLOW,
        &json!({ "flowName": "granting-flow-two", "forceDelete": true }),
    )
    .await;
    assert!(
        deleted.is_ok(),
        "case {case:?}: expected the forced delete to answer 200, got {} {:?}",
        deleted.status,
        deleted.body
    );
    let listed = grants_on(&router, case, REGION, &shared_key).await;
    assert!(
        listed.is_empty(),
        "case {case:?}: expected no grant left on {shared_key}, got {listed:?}"
    );
    // And the other flow's key is untouched by that delete.
    assert_eq!(
        grants_on(&router, case, REGION, &own_key).await,
        expected_grants(),
        "case {case:?}: expected the key of another flow ({own_key}) to keep its grants"
    );
}
