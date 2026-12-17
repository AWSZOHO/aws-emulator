// SPDX-License-Identifier: CC0-1.0

//! The KMS key an AppFlow resource created with no `kmsArn` of its own publishes, driven as
//! real HTTP against AppFlow AND KMS mounted on one engine.
//!
//! The rule under test: `kmsArn` "is required if you do not want to use the Amazon
//! AppFlow-managed KMS key. If you don't provide anything here, Amazon AppFlow uses the
//! Amazon AppFlow-managed KMS key"
//! (`smithy_query(query="doc", shape="CreateFlowRequest", member="kmsArn")`), and that key is
//! the Amazon Web Services managed key of this service for the account and Region — the key
//! behind the predefined [`MANAGED_KEY_ALIAS`]. So the `kmsArn` such a resource reports names
//! a key KMS itself resolves: `kms:DescribeKey` of the published ARN answers that key's
//! metadata, with `KeyManager` `AWS`, and `kms:DescribeKey` of the alias answers the very same
//! ARN — the two views of "the AppFlow-managed key" join. A resource created WITH a key of its
//! own publishes that key instead, which the same read resolves to `KeyManager` `CUSTOMER` and
//! which carries no alias of Amazon Web Services'.
//!
//! The rows differ in what the rule generalises over: which RESOURCE took the default (a
//! flow, a connector profile), the shape of the flow that took it (its trigger type, its
//! source and destination connectors, how many destinations it writes to), how many resources
//! of one Region took it, the ORDER the alias and the resource were created in, and the REGION
//! the create was signed for — a Region being half the identity of both an AppFlow resource
//! and a KMS key. The key id itself is read off the response rather than written here: it is
//! per-account and no part of the requirement.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_appflow_sandstoneconfigurationservicelambda::state::service_state;
use smithy_server_runtime::MultiServiceRouter;

use crate::flow_lifecycle::{
    appflow_with_engine, event_bridge_destination, event_trigger, map_task, on_demand_trigger,
    s3_destination, s3_source, salesforce_source, scheduled_trigger, Answer,
    FIXTURE_ACCESS_KEY_ID, REGION,
};

/// The alias KMS holds the Amazon Web Services managed key of this service under.
const MANAGED_KEY_ALIAS: &str = "alias/aws/appflow";

/// `KeyManager` of a key Amazon Web Services manages, and of one the customer does
/// (`smithy_query(query="shape", shape="KeyManagerType")` in the KMS model).
const KEY_MANAGER_AWS: &str = "AWS";
const KEY_MANAGER_CUSTOMER: &str = "CUSTOMER";

/// `KeyState` of a key that can be used (the KMS model's `KeyState` enum).
const KEY_STATE_ENABLED: &str = "Enabled";

/// A second Region, so the suite can tell a Region's own managed key from the one key an
/// account-wide default would be.
const OTHER_REGION: &str = "eu-central-1";

/// The operations this suite drives, as this service's model binds them.
const CREATE_FLOW: &str = "/create-flow";
const DESCRIBE_FLOW: &str = "/describe-flow";
const CREATE_CONNECTOR_PROFILE: &str = "/create-connector-profile";

/// A host of the form the ServiceNow connector documents, so the profile this suite creates
/// is one AppFlow stores.
const SERVICENOW_HOST: &str = "https://dev12345.service-now.com";

/// AppFlow, the object store its fixtures live in, KMS and Secrets Manager on ONE engine: the
/// key a flow publishes is KMS's own resource, so KMS has to be mounted for that key to
/// resolve at all, and a connector profile's credentials are held by Secrets Manager.
fn appflow_with_kms() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (mut router, engine) = appflow_with_engine();
    router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    (router, engine)
}

/// One AppFlow call signed for `region` — the suite's own request builder, because the Region
/// a call is signed for is one of the dimensions these rows span and the shared harness
/// (`flow_lifecycle::call`) signs every request for one Region.
async fn appflow_call(
    router: &MultiServiceRouter,
    region: &str,
    uri_path: &str,
    body: &Value,
) -> Answer {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://appflow.{region}.amazonaws.com{uri_path}"))
        .header("host", format!("appflow.{region}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={FIXTURE_ACCESS_KEY_ID}/20260101/{region}/appflow/\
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
/// for `region` — the Region whose endpoint the keys it answers for live in.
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

/// A body member as text, or `"<unset>"` when the member is absent — so an assertion names
/// what came back rather than an empty string for two different answers.
fn member(body: &Value, name: &str) -> String {
    body.get(name)
        .and_then(Value::as_str)
        .unwrap_or("<unset>")
        .to_string()
}

/// What `kms:DescribeKey` answers for `key_id` at `region`'s endpoint: the `KeyMetadata` it
/// reported.
async fn key_metadata(router: &MultiServiceRouter, case: &str, region: &str, key_id: &str) -> Value {
    let (status, described) = kms(router, region, "DescribeKey", &json!({ "KeyId": key_id })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected kms:DescribeKey({key_id}) at {region} to answer 200, got \
         {status} {described:?}"
    );
    described["KeyMetadata"].clone()
}

/// Create the flow `body` describes in `region` and answer the `kmsArn` a later
/// `DescribeFlow` of it reports — the value a client reads, from the call that did not write
/// it.
async fn flow_key(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    flow_name: &str,
    body: &Value,
) -> String {
    let created = appflow_call(router, region, CREATE_FLOW, body).await;
    assert!(
        created.is_ok(),
        "case {case:?}: expected CreateFlow {flow_name:?} in {region} to answer 200, got {} {:?}",
        created.status,
        created.body
    );
    let described = appflow_call(
        router,
        region,
        DESCRIBE_FLOW,
        &json!({ "flowName": flow_name }),
    )
    .await;
    assert!(
        described.is_ok(),
        "case {case:?}: expected DescribeFlow {flow_name:?} in {region} to answer 200, got {} {:?}",
        described.status,
        described.body
    );
    member(&described.body, "kmsArn")
}

/// The flows that name no key of their own, as (case, Region, flow name, create body) — one
/// row per shape of flow the default applies to, in both Regions.
fn flows_without_a_key() -> Vec<(&'static str, &'static str, &'static str, Value)> {
    vec![
        (
            "an on-demand S3-to-S3 flow",
            REGION,
            "managed-key-ondemand",
            json!({
                "flowName": "managed-key-ondemand",
                "triggerConfig": on_demand_trigger(),
                "sourceFlowConfig": s3_source("orders-in"),
                "destinationFlowConfigList": [s3_destination("orders-out")],
                "tasks": [map_task("order_id", "id")]
            }),
        ),
        (
            "a scheduled flow out of a connector profile",
            REGION,
            "managed-key-scheduled",
            json!({
                "flowName": "managed-key-scheduled",
                "triggerConfig": scheduled_trigger("rate(1hours)"),
                "sourceFlowConfig": salesforce_source("Account"),
                "destinationFlowConfigList": [s3_destination("sf-archive")],
                "tasks": [map_task("Id", "id")]
            }),
        ),
        (
            "an event-triggered flow writing to EventBridge",
            REGION,
            "managed-key-event",
            json!({
                "flowName": "managed-key-event",
                "triggerConfig": event_trigger(),
                "sourceFlowConfig": s3_source("events-in"),
                "destinationFlowConfigList": [event_bridge_destination("appflow-events")],
                "tasks": [map_task("event_id", "id")]
            }),
        ),
        (
            "a flow with two destinations",
            REGION,
            "managed-key-fanout",
            json!({
                "flowName": "managed-key-fanout",
                "triggerConfig": on_demand_trigger(),
                "sourceFlowConfig": s3_source("fanout-in"),
                "destinationFlowConfigList": [
                    s3_destination("fanout-out"),
                    s3_destination("fanout-plain")
                ],
                "tasks": [map_task("id", "id")]
            }),
        ),
        (
            "a flow of another Region",
            OTHER_REGION,
            "managed-key-elsewhere",
            json!({
                "flowName": "managed-key-elsewhere",
                "triggerConfig": on_demand_trigger(),
                "sourceFlowConfig": s3_source("other-in"),
                "destinationFlowConfigList": [s3_destination("other-out")],
                "tasks": [map_task("order_id", "id")]
            }),
        ),
        (
            "a second flow of another Region",
            OTHER_REGION,
            "managed-key-elsewhere-too",
            json!({
                "flowName": "managed-key-elsewhere-too",
                "triggerConfig": on_demand_trigger(),
                "sourceFlowConfig": s3_source("runs-in"),
                "destinationFlowConfigList": [s3_destination("runs-out")],
                "tasks": [map_task("order_id", "id")]
            }),
        ),
    ]
}

/// Every flow created with no `kmsArn` reports the key the predefined alias of this service
/// resolves to in that Region: one Amazon Web Services managed key per Region, named by both
/// reads.
#[tokio::test]
async fn a_flow_without_a_kms_arn_reports_the_key_the_service_alias_resolves_to() {
    let (router, _engine) = appflow_with_kms();

    let mut published: Vec<(&str, &str, String)> = Vec::new();
    for (case, region, flow_name, body) in flows_without_a_key() {
        let key = flow_key(&router, case, region, flow_name, &body).await;
        assert!(
            key.starts_with(&format!("arn:aws:kms:{region}:")),
            "case {case:?}: expected a KMS key ARN of {region}, got {key:?}"
        );
        published.push((case, region, key));
    }

    for region in [REGION, OTHER_REGION] {
        // The two reads of "the AppFlow-managed key" have to name ONE key: the alias is
        // resolved AFTER the flows were created, exactly as a client that goes looking for
        // the key protecting them does.
        let case = format!("the alias at {region}");
        let metadata = key_metadata(&router, &case, region, MANAGED_KEY_ALIAS).await;
        assert_eq!(
            (
                member(&metadata, "KeyManager"),
                member(&metadata, "KeyState")
            ),
            (KEY_MANAGER_AWS.to_string(), KEY_STATE_ENABLED.to_string()),
            "case {case:?}: expected {MANAGED_KEY_ALIAS} to resolve to an enabled \
             {KEY_MANAGER_AWS} key, got {metadata:?}"
        );
        let alias_key = member(&metadata, "Arn");
        for (case, flow_region, key) in published.iter().filter(|row| row.1 == region) {
            assert_eq!(
                key.clone(),
                alias_key,
                "case {case:?}: expected the flow of {flow_region} to report the key \
                 {MANAGED_KEY_ALIAS} resolves to ({alias_key}), got {key}"
            );
            // The key the flow published resolves on its own too, as the same key.
            let described = key_metadata(&router, case, region, key).await;
            assert_eq!(
                (member(&described, "Arn"), member(&described, "KeyManager")),
                (alias_key.clone(), KEY_MANAGER_AWS.to_string()),
                "case {case:?}: expected the published key {key} to resolve as the \
                 {KEY_MANAGER_AWS} key itself, got {described:?}"
            );
        }
    }

    // One Region, one managed key — and the other Region's is its own.
    let here: Vec<String> = published
        .iter()
        .filter(|row| row.1 == REGION)
        .map(|row| row.2.clone())
        .collect();
    let elsewhere: Vec<String> = published
        .iter()
        .filter(|row| row.1 == OTHER_REGION)
        .map(|row| row.2.clone())
        .collect();
    assert!(
        here.windows(2).all(|pair| pair[0] == pair[1])
            && elsewhere.windows(2).all(|pair| pair[0] == pair[1]),
        "expected every flow of one Region to report one key, got {here:?} and {elsewhere:?}"
    );
    assert_ne!(
        here.first(),
        elsewhere.first(),
        "expected {OTHER_REGION}'s managed key to be that Region's own, got {here:?} again"
    );
}

/// A flow created WITH a key of its own reports that key — which the same read resolves as the
/// customer's, carrying no alias of this service — while its twin created with none reports
/// the managed key.
#[tokio::test]
async fn a_flow_with_its_own_key_reports_that_key_and_not_the_managed_one() {
    let (router, _engine) = appflow_with_kms();
    let (status, created) = kms(&router, REGION, "CreateKey", &json!({})).await;
    assert_eq!(
        status, 200,
        "setup: kms:CreateKey expected 200, got {status} {created:?}"
    );
    let customer_key = member(&created["KeyMetadata"], "Arn");

    let case = "a customer managed key the definition names";
    let key = flow_key(
        &router,
        case,
        REGION,
        "own-key-flow",
        &json!({
            "flowName": "own-key-flow",
            "kmsArn": customer_key,
            "triggerConfig": on_demand_trigger(),
            "sourceFlowConfig": s3_source("orders-in"),
            "destinationFlowConfigList": [s3_destination("orders-out")],
            "tasks": [map_task("order_id", "id")]
        }),
    )
    .await;
    assert_eq!(
        key, customer_key,
        "case {case:?}: expected the flow to report the key it was created with, got {key}"
    );
    let metadata = key_metadata(&router, case, REGION, &key).await;
    assert_eq!(
        member(&metadata, "KeyManager"),
        KEY_MANAGER_CUSTOMER,
        "case {case:?}: expected the named key to resolve as the customer's, got {metadata:?}"
    );

    let (status, listed) = kms(&router, REGION, "ListAliases", &json!({ "KeyId": key })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected kms:ListAliases({key}) to answer 200, got {status} {listed:?}"
    );
    let aliased = listed["Aliases"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .any(|alias| member(&alias, "AliasName") == MANAGED_KEY_ALIAS);
    assert!(
        !aliased,
        "case {case:?}: expected the customer's own key {key} to carry no \
         {MANAGED_KEY_ALIAS} alias, got {listed:?}"
    );

    let case = "the twin that names none";
    let managed = flow_key(
        &router,
        case,
        REGION,
        "twin-flow",
        &json!({
            "flowName": "twin-flow",
            "triggerConfig": on_demand_trigger(),
            "sourceFlowConfig": s3_source("orders-in"),
            "destinationFlowConfigList": [s3_destination("orders-out")],
            "tasks": [map_task("order_id", "id")]
        }),
    )
    .await;
    assert_ne!(
        managed, customer_key,
        "case {case:?}: expected another key than the one its twin named, got {managed}"
    );
    let alias_key = member(
        &key_metadata(&router, case, REGION, MANAGED_KEY_ALIAS).await,
        "Arn",
    );
    assert_eq!(
        managed, alias_key,
        "case {case:?}: expected the key {MANAGED_KEY_ALIAS} resolves to ({alias_key}), got \
         {managed}"
    );
}

/// The ORDER does not matter: a client that resolves the alias BEFORE any flow exists, and the
/// flow created afterwards, still name one key.
#[tokio::test]
async fn the_alias_resolved_first_names_the_key_a_later_flow_reports() {
    let (router, _engine) = appflow_with_kms();
    let case = "the alias resolved before the flow was created";
    let alias_key = member(&key_metadata(&router, case, REGION, MANAGED_KEY_ALIAS).await, "Arn");

    let key = flow_key(
        &router,
        case,
        REGION,
        "after-alias-flow",
        &json!({
            "flowName": "after-alias-flow",
            "triggerConfig": on_demand_trigger(),
            "sourceFlowConfig": s3_source("orders-in"),
            "destinationFlowConfigList": [s3_destination("orders-out")],
            "tasks": [map_task("order_id", "id")]
        }),
    )
    .await;
    assert_eq!(
        key, alias_key,
        "case {case:?}: expected the flow to report the key the alias already resolved to \
         ({alias_key}), got {key}"
    );
}

/// The default is the SERVICE's, not one operation's: a connector profile created with no
/// `kmsArn` records the same Amazon Web Services managed key a flow does, and one created with
/// a key of its own records that key.
#[tokio::test]
async fn a_connector_profile_without_a_kms_arn_records_the_same_managed_key() {
    let (router, engine) = appflow_with_kms();
    let (status, created) = kms(&router, REGION, "CreateKey", &json!({})).await;
    assert_eq!(
        status, 200,
        "setup: kms:CreateKey expected 200, got {status} {created:?}"
    );
    let customer_key = member(&created["KeyMetadata"], "Arn");

    // (case, the profile's name, the key its create names)
    let rows = vec![
        ("a profile that names no key", "default-key-profile", None),
        (
            "a profile that names its own key",
            "own-key-profile",
            Some(customer_key.clone()),
        ),
    ];
    for (case, name, named) in &rows {
        let mut body = json!({
            "connectorProfileName": name,
            "connectorType": "Servicenow",
            "connectionMode": "Public",
            "connectorProfileConfig": {
                "connectorProfileProperties": {
                    "ServiceNow": { "instanceUrl": SERVICENOW_HOST },
                },
                "connectorProfileCredentials": {
                    "ServiceNow": { "username": "probe", "password": "not-a-real-password" },
                },
            },
        });
        if let Some(named) = named {
            body["kmsArn"] = json!(named);
        }
        let answer = appflow_call(&router, REGION, CREATE_CONNECTOR_PROFILE, &body).await;
        assert!(
            answer.is_ok(),
            "case {case:?}: expected CreateConnectorProfile {name:?} to answer 200, got {} {:?}",
            answer.status,
            answer.body
        );
    }

    // The key a profile holds its credentials under is not a member `DescribeConnectorProfiles`
    // reports (`smithy_query(query="shape", shape="ConnectorProfile")` declares none), so it is
    // read from the record the create stored.
    let state = service_state(&*engine).expect("the AppFlow store is on this engine");
    let recorded: Vec<(&str, String)> = {
        let store = state.lock();
        rows.iter()
            .map(|(case, name, _)| {
                (
                    *case,
                    store
                        .connector_profiles
                        .get(*name)
                        .map(|profile| profile.kms_arn.clone())
                        .unwrap_or_else(|| "<no such profile>".to_string()),
                )
            })
            .collect()
    };

    let alias_key = member(
        &key_metadata(&router, "the alias", REGION, MANAGED_KEY_ALIAS).await,
        "Arn",
    );
    for ((case, _, named), (_, key)) in rows.iter().zip(recorded) {
        let expected = named.clone().unwrap_or_else(|| alias_key.clone());
        assert_eq!(
            key, expected,
            "case {case:?}: expected the profile to be encrypted under {expected}, got {key}"
        );
    }
}
