// SPDX-License-Identifier: CC0-1.0

//! The IoT JOB TEMPLATE routes over the real wire path: this service claims
//! `PUT /job-templates/{jobTemplateId}` and `GET /job-templates/{jobTemplateId}` for the
//! `iot` signing name, and the template one request creates is the template the next
//! request reads.
//!
//! The crate's `job_description.rs` suite owns the rules of the store itself — what a
//! created template reports member for member and how a request it cannot take is refused.
//! What this suite adds is the ROUTE CLAIMING: a request a client addresses by method and
//! path, with nothing but the credential scope to say which service owns it, reaches that
//! store.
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
const REGION: &str = "eu-west-2";

/// The account id every emulated ARN carries (`engine::emulator_account_id`).
fn account_id() -> String {
    ::engine::emulator_account_id().to_string()
}

/// A SigV4 credential scope naming `iot` in [`REGION`] — the signal the router picks the
/// owning service by.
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
async fn the_iot_job_template_routes_reach_the_job_template_store() {
    let router = build_router();
    let account = account_id();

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

    let id = "routed-template";
    let request = json!({
        "description": "the template a client of the routed emulator creates",
        "document": r#"{"operation":"reboot"}"#,
        "timeoutConfig": { "inProgressTimeoutInMinutes": 30 },
    });
    let (status, rendered, created) = control(
        "PUT",
        format!("/job-templates/{id}"),
        request.to_string(),
    )
    .await;
    assert_eq!(
        status, 200,
        "creating a job template over the router must answer 200, got {status} with \
         {rendered}"
    );
    assert_eq!(
        (
            created["jobTemplateId"].as_str(),
            created["jobTemplateArn"].as_str()
        ),
        (
            Some(id),
            Some(format!("arn:aws:iot:{REGION}:{account}:jobtemplate/{id}").as_str())
        ),
        "expected the created id and the ARN this plane mints, got {rendered}"
    );

    let (status, rendered, described) =
        control("GET", format!("/job-templates/{id}"), String::new()).await;
    assert_eq!(
        status, 200,
        "reading it back over the router must answer 200, got {status} with {rendered}"
    );
    assert_eq!(
        (
            described["jobTemplateId"].as_str(),
            described["document"].as_str(),
            described["timeoutConfig"]["inProgressTimeoutInMinutes"].as_i64()
        ),
        (Some(id), Some(r#"{"operation":"reboot"}"#), Some(30)),
        "expected the record the create persisted, got {rendered}"
    );
}
