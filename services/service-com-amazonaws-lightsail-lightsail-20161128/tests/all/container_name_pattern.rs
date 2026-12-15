// SPDX-License-Identifier: CC0-1.0

//! The NAME a container of a Lightsail container service deployment may carry,
//! driven over the wire.
//!
//! Every case here goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: Lightsail_20161128.<Operation>` and an `awsJson1_1` body,
//! dispatched by the multi-service router, so the modelled-constraint walk, the
//! handlers and the awsJson error envelope are all exercised rather than
//! bypassed.
//!
//! The rule under test: the key of a deployment's `containers` map is the
//! container's name, and it must match the pattern Lightsail publishes for it as
//! a WHOLE — one or two lowercase alphanumerics, or a name beginning and ending
//! with a lowercase alphanumeric with lowercase alphanumerics and hyphens
//! between them. The modelled `@pattern` states that as an alternation whose
//! anchors bind to its branches rather than to the alternation
//! (`^[a-z0-9]{1,2}|[a-z0-9][a-z0-9-]+[a-z0-9]$`), so the constraint walk admits
//! names the service refuses; a name outside the rule is refused with the
//! modelled `InvalidInputException`, quoting the name and the grouped pattern,
//! and nothing is deployed. Both doors that describe a deployment —
//! `CreateContainerService`, which nests it, and
//! `CreateContainerServiceDeployment`, which carries its members at the top
//! level — apply the one rule.
//!
//! The rows differ along what the rule generalises over: the character that is
//! wrong (an underscore, an upper-case letter, a space, a dot), where it sits
//! (first, inside, last), the length of the name (one and two characters, the
//! shortest the three-part branch admits, and a long one), and which of the two
//! doors carries the deployment.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::instance_lifecycle::error_code;

/// The `X-Amz-Target` prefix this service routes on (`OPERATIONS.md`, "Wire
/// protocol").
const TARGET_PREFIX: &str = "Lightsail_20161128";

/// The endpoint every call in this suite reaches the emulator on.
const ENDPOINT_HOST: &str = "127.0.0.1:9297";

/// The region every service of this suite is created in.
const REGION: &str = "us-east-1";

/// The pattern Lightsail quotes in the refusal, as the service states it
/// (`crate::state::CONTAINER_NAME_PATTERN`): the grouped, fully anchored reading
/// of the modelled alternation.
const PATTERN: &str = "^(?:[a-z0-9]{1,2}|[a-z0-9][a-z0-9-]+[a-z0-9])$";

/// One emulator with one Lightsail service mounted on one shared engine.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The suite signs nothing; routing is by `X-Amz-Target`, and the
        // `Authorization` header below carries only the credential SCOPE, which
        // is what names the region a request is made in.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_lightsail_lightsail_20161128::EmulatedService::new(engine),
        );
        Self { router }
    }

    /// Call `operation` with `body`, answering its HTTP status and parsed body.
    async fn call(&self, operation: &str, body: Value) -> (u16, Value) {
        let request = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", ENDPOINT_HOST)
            .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
            .header("content-type", "application/x-amz-json-1.1")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261022/{REGION}/lightsail/\
                     aws4_request, SignedHeaders=host, Signature=not-verified"
                ),
            )
            .body(bytes::Bytes::from(body.to_string()))
            .expect("the request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Call `operation` and require the 200 this RPC protocol answers.
    async fn ok(&self, operation: &str, body: Value) -> Value {
        let (status, parsed) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "{operation} must succeed, got {status} {parsed:?}"
        );
        parsed
    }

    /// The stored container service `name`, as `GetContainerServices` reports
    /// it.
    async fn read(&self, name: &str) -> Value {
        self.ok("GetContainerServices", json!({"serviceName": name}))
            .await["containerServices"][0]
            .clone()
    }
}

/// The deployment body naming one container `name`, as
/// `CreateContainerServiceDeployment` carries it.
fn deployment_body(service: &str, name: &str) -> Value {
    json!({
        "serviceName": service,
        "containers": {name: {"image": "nginx:latest", "ports": {"80": "HTTP"}}},
    })
}

/// The create body nesting the same deployment, as `CreateContainerService`
/// carries it.
fn create_body(service: &str, name: &str) -> Value {
    json!({
        "serviceName": service,
        "power": "nano",
        "scale": 1,
        "deployment": {
            "containers": {name: {"image": "nginx:latest", "ports": {"80": "HTTP"}}},
        },
    })
}

/// The sentence Lightsail refuses a container name that does not match the
/// published pattern with: fixed text, the name the request carried quoted, and
/// the pattern.
fn pattern_message(name: &str) -> String {
    format!("Container name \"{name}\" does not match pattern: {PATTERN}")
}

/// Every container name the service must refuse, as `(case, name)`.
///
/// The names are the service's own rule read in reverse: each row breaks exactly
/// one clause of it. The underscore row is the form a recorded refusal carries;
/// it is one row of the class, not the class.
fn refused_names() -> Vec<(&'static str, String)> {
    vec![
        ("an underscore inside the name", "worker_one".to_string()),
        ("an underscore at the end", "worker_".to_string()),
        ("an upper-case letter inside", "myWeb".to_string()),
        ("an upper-case first letter", "Web".to_string()),
        ("a hyphen first", "-web".to_string()),
        ("a hyphen last", "web-".to_string()),
        ("a hyphen on its own", "-".to_string()),
        ("two hyphens on their own", "--".to_string()),
        ("a space inside", "my web".to_string()),
        ("a dot inside", "web.one".to_string()),
        ("a colon inside", "web:1".to_string()),
        ("a non-ASCII letter", "wéb".to_string()),
        ("an upper-case letter in a long name", "a-LONG-name".to_string()),
    ]
}

/// Every container name the service must accept, as `(case, name)`.
///
/// One row per branch of the rule, including both lengths the short branch
/// admits and the longest name the modelled `ContainerName` length (1..53)
/// allows.
fn accepted_names() -> Vec<(&'static str, String)> {
    vec![
        ("one lowercase letter", "a".to_string()),
        ("one digit", "7".to_string()),
        ("two characters", "a7".to_string()),
        ("the shortest three-character name", "a-b".to_string()),
        ("an ordinary name", "web".to_string()),
        ("hyphens and digits inside", "my-web-01".to_string()),
        ("the longest name the modelled length admits", format!("a{}b", "-".repeat(51))),
    ]
}

/// RULE: a container whose name does not match the published pattern is refused
/// by both doors, with the name and the pattern in the message, and nothing is
/// deployed.
#[tokio::test]
async fn a_container_name_outside_the_pattern_is_refused_by_both_doors() {
    let emulator = Emulator::new();
    let service = "name-rule-service";
    emulator
        .ok(
            "CreateContainerService",
            json!({"serviceName": service, "power": "nano", "scale": 1}),
        )
        .await;
    let before = emulator.read(service).await;
    assert!(
        before["currentDeployment"].is_null() && before["nextDeployment"].is_null(),
        "case the fixture service: expected a service with no deployment, got {before:?}"
    );

    for (case, name) in refused_names() {
        // The door that deploys to an existing service.
        let (status, body) = emulator
            .call(
                "CreateContainerServiceDeployment",
                deployment_body(service, &name),
            )
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "InvalidInputException"),
            "case {case} ({name:?}) on CreateContainerServiceDeployment: expected the modelled \
             InvalidInputException, got {status} {body:?}"
        );
        assert_eq!(
            body["message"].as_str(),
            Some(pattern_message(&name).as_str()),
            "case {case} ({name:?}): expected AWS's pattern sentence, got {body:?}"
        );
        assert_eq!(
            body["code"].as_str(),
            None,
            "case {case} ({name:?}): the recorded refusal carries no class, got {body:?}"
        );

        // Nothing was deployed: the service still holds no deployment at all.
        // (Its own `state` is not compared: the clock settles a new service into
        // `READY` on its own, which the name rule says nothing about.)
        let after = emulator.read(service).await;
        assert!(
            after["currentDeployment"].is_null() && after["nextDeployment"].is_null(),
            "case {case} ({name:?}): a refused deployment must store nothing, got {after:?}"
        );

        // And the door that nests the deployment in the create: the service is
        // not created either.
        let created = format!("name-rule-create-{}", name.len());
        let (status, body) = emulator
            .call("CreateContainerService", create_body(&created, &name))
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "InvalidInputException"),
            "case {case} ({name:?}) on CreateContainerService: expected the modelled \
             InvalidInputException, got {status} {body:?}"
        );
        assert_eq!(
            body["message"].as_str(),
            Some(pattern_message(&name).as_str()),
            "case {case} ({name:?}) on CreateContainerService: expected AWS's pattern sentence, \
             got {body:?}"
        );
        let listed = emulator
            .ok("GetContainerServices", json!({}))
            .await["containerServices"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(
            listed
                .iter()
                .all(|service| service["containerServiceName"].as_str() != Some(created.as_str())),
            "case {case} ({name:?}): a refused create must store no service, got {listed:?}"
        );
    }
}

/// RULE: a container whose name DOES match the pattern is deployed, and the
/// deployment reads back under that name — so the refusals above are about the
/// name and not about the request's shape.
#[tokio::test]
async fn a_container_name_inside_the_pattern_is_deployed() {
    let emulator = Emulator::new();
    let service = "name-rule-accepted";
    emulator
        .ok(
            "CreateContainerService",
            json!({"serviceName": service, "power": "nano", "scale": 1}),
        )
        .await;

    for (case, name) in accepted_names() {
        let answered = emulator
            .ok(
                "CreateContainerServiceDeployment",
                deployment_body(service, &name),
            )
            .await;
        let deployed = answered["containerService"]["nextDeployment"].clone();
        assert!(
            deployed["containers"][&name].is_object(),
            "case {case} ({name:?}): expected the container deployed under its name, got \
             {deployed:?}"
        );

        // Read back through the service's own reader, so the deployment is the
        // store's rather than the answer's. Whether it is still the WAITING
        // deployment or already the active one depends on the clock, which the
        // name rule says nothing about, so either place it is reported from
        // satisfies this case.
        let read = emulator.read(service).await;
        let waiting = read["nextDeployment"]["containers"][&name].is_object();
        let active = read["currentDeployment"]["containers"][&name].is_object();
        assert!(
            waiting || active,
            "case {case} ({name:?}): expected the stored deployment to name the container, got \
             {read:?}"
        );
    }
}
