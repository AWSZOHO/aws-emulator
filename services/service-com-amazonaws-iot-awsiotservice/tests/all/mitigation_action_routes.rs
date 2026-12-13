// SPDX-License-Identifier: CC0-1.0

//! The IoT DEVICE DEFENDER MITIGATION ACTION routes over the real wire path: this service
//! claims `POST /mitigationactions/actions/{actionName}`, its `GET` reader and
//! `GET /mitigationactions/actions` for the `iot` signing name, and the action one request
//! creates is the action the next requests read.
//!
//! The crate's `on_demand_audit_task/mitigation_actions.rs` suite owns the rules of the
//! store itself — what a created action reports member for member for every modelled
//! `MitigationActionType`, what an update replaces, what a delete leaves, and how a request
//! it cannot take is refused. What this suite adds is the ROUTE CLAIMING: a request a client
//! addresses by method and path, with nothing but the credential scope to say which service
//! owns it, reaches that store.
//!
//! It drives `MultiServiceRouter::dispatch` with this service mounted, the way every suite
//! of this crate does. It lived under `core/router/tests/all/` while it was read as an
//! assembled-emulator suite; it needs only THIS service, so it belongs here, where it does
//! not weigh on the one test binary that links every service crate.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for; the ARN assertion reads it back.
const REGION: &str = "eu-central-1";

/// The role the created action is applied with, of more than the modelled minimum length
/// (`RoleArn`, len 20..2048).
fn role_arn() -> String {
    format!(
        "arn:aws:iam::{}:role/device-defender-mitigation",
        ::engine::emulator_account_id()
    )
}

/// The account id every emulated ARN carries (`engine::emulator_account_id`).
fn account_id() -> String {
    ::engine::emulator_account_id().to_string()
}

/// A SigV4 credential scope naming `iot` in [`REGION`] — the signal the router picks the
/// owning service by, and the region the ARNs it mints are scoped to.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/iot/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=deadbeef"
    )
}

/// The emulator under test: ONE shared engine with the IoT service mounted on it.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

#[tokio::test]
async fn the_iot_mitigation_action_routes_reach_the_mitigation_action_store() {
    let router = build_router();
    let account = account_id();
    let role = role_arn();

    let control = |method: &'static str, path: String, body: String| {
        let router = &router;
        async move {
            let request = http::Request::builder()
                .method(method)
                .uri(format!("https://iot.{REGION}.amazonaws.com{path}"))
                .header("authorization", authorization())
                .header("content-type", "application/json")
                .body(bytes::Bytes::from(body))
                .expect("a well-formed request");
            let response = router.dispatch(request).await;
            let status = response.status().as_u16();
            let rendered = String::from_utf8_lossy(response.body()).to_string();
            let parsed: Value = serde_json::from_str(&rendered).unwrap_or(Value::Null);
            (status, rendered, parsed)
        }
    };

    let action_name = "routed-mitigation-action";
    let params = json!({
        "publishFindingToSnsParams": {
            "topicArn": format!("arn:aws:sns:{REGION}:{account}:defender-findings"),
        },
    });
    let (status, rendered, created) = control(
        "POST",
        format!("/mitigationactions/actions/{action_name}"),
        json!({ "roleArn": role, "actionParams": params }).to_string(),
    )
    .await;
    assert_eq!(
        status, 200,
        "creating a mitigation action over the router must answer 200, got {status} with \
         {rendered}"
    );
    let expected_arn = format!("arn:aws:iot:{REGION}:{account}:mitigationaction/{action_name}");
    assert_eq!(
        created["actionArn"].as_str(),
        Some(expected_arn.as_str()),
        "expected the ARN this plane mints, got {rendered}"
    );
    let action_id = created["actionId"].as_str().unwrap_or_default().to_string();
    assert!(
        !action_id.is_empty(),
        "expected a minted actionId, got {rendered}"
    );

    let (status, rendered, described) = control(
        "GET",
        format!("/mitigationactions/actions/{action_name}"),
        String::new(),
    )
    .await;
    assert_eq!(
        status, 200,
        "reading it back over the router must answer 200, got {status} with {rendered}"
    );
    assert_eq!(
        (
            described["actionName"].as_str(),
            described["actionId"].as_str(),
            described["actionType"].as_str(),
            described["roleArn"].as_str(),
        ),
        (
            Some(action_name),
            Some(action_id.as_str()),
            Some("PUBLISH_FINDING_TO_SNS"),
            Some(role.as_str()),
        ),
        "expected the record the create persisted, got {rendered}"
    );
    assert_eq!(
        described["actionParams"], params,
        "expected the parameters the create carried, got {rendered}"
    );

    let (status, rendered, listed) = control(
        "GET",
        "/mitigationactions/actions".to_string(),
        String::new(),
    )
    .await;
    assert_eq!(
        status, 200,
        "listing the account's mitigation actions over the router must answer 200, got \
         {status} with {rendered}"
    );
    let names: Vec<&str> = listed["actionIdentifiers"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .filter_map(|row| row["actionName"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        names,
        vec![action_name],
        "expected the listing to hold the created action, got {rendered}"
    );
}
