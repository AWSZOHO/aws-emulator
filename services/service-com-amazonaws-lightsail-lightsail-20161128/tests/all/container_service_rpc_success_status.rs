// SPDX-License-Identifier: CC0-1.0

//! The STATUS a successful container-service call answers, driven over the wire.
//!
//! Every case here goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: Lightsail_20161128.<Operation>` and an `awsJson1_1` body,
//! dispatched by the multi-service router, so the status the protocol puts on the
//! wire is the one asserted rather than a handler constant read off the source.
//!
//! The rule under test: this service speaks `awsJson1_1`
//! (`smithy_query(query="service_info")` reports `protocols [awsJson1_1]`), an RPC
//! protocol on which every REST-shaped `@http` trait its model carries is inert —
//! `smithy_query(query="operation")` answers `httpBindingsInert: true` with the
//! reason "RPC protocol (awsJson/awsQuery/ec2Query/rpcv2Cbor):
//! @http/httpLabel/httpQuery/httpHeader are ignored on the wire" for every
//! operation. A successful call therefore answers **HTTP 200** with the JSON
//! output document, whatever `code` that inert `@http` trait declares, and an
//! output shape with no members answers 200 with an empty JSON object rather than
//! a bodyless `204 No Content`.
//!
//! So the first case is a TABLE over the axis the rule generalises over: the
//! modelled (inert) `@http` code — 200, 201 and 204 — crossed with whether the
//! operation's output shape has members. Each row's `modelled_code` is the
//! `http.code` `smithy_query(query="operation", operation="<Op>")` reports for
//! that operation. Each success is checked to be a real one as well: the
//! deployment the deploy answered is reported back, and the image and the service
//! the deletes answered are gone from what the reads report.
//!
//! The second case is the rule's boundary: a FAILED call is not flattened to 200.
//! It keeps the status its own refusal carries, so the 200 above says something.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_lightsail_lightsail_20161128::state::{self, StoredContainerImage};
use smithy_server_runtime::MultiServiceRouter;

use crate::instance_lifecycle::error_code;

/// The `X-Amz-Target` prefix this service routes on (`OPERATIONS.md`, "Wire
/// protocol").
const TARGET_PREFIX: &str = "Lightsail_20161128";

/// The content type this protocol's answers carry.
const AWS_JSON_1_1: &str = "application/x-amz-json-1.1";

/// The status every success of this RPC protocol answers, whatever `@http` `code`
/// the model records for the operation.
const RPC_SUCCESS: u16 = 200;

/// The Region every call of the first case is made in, and the one the second
/// case's fixtures live in.
const REGION: &str = "us-east-1";

/// The power and scale the services here run at: neither is what a case is about.
const POWER: &str = "nano";
const SCALE: i64 = 1;

/// One answer of the emulator: its status, its content type and its parsed body
/// (`Value::Null` when the answer carried no body at all).
#[derive(Debug)]
struct Answer {
    status: u16,
    content_type: Option<String>,
    body: Value,
}

/// One emulator with one Lightsail service mounted on one shared engine.
struct Emulator {
    router: MultiServiceRouter,
    /// The same engine the mounted service reads, so a case can seed a registry
    /// — see [`Emulator::seed_image`].
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The suite signs nothing: routing is by `X-Amz-Target`, and the
        // `Authorization` header below carries only the credential SCOPE, which
        // is what names the Region a request is made in.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_lightsail_lightsail_20161128::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        Self { router, engine }
    }

    /// Call `operation` in `region` with `body`, answering what the wire carried.
    async fn call(&self, region: &str, operation: &str, body: Value) -> Answer {
        let request = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
            .header("content-type", AWS_JSON_1_1)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261022/{region}/lightsail/\
                     aws4_request, SignedHeaders=host, Signature=not-verified"
                ),
            )
            .body(bytes::Bytes::from(body.to_string()))
            .expect("the request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        Answer {
            status,
            content_type,
            body: parsed,
        }
    }

    /// Call `operation` in `region` and require the protocol's success, answering
    /// the parsed body.
    async fn ok(&self, case: &str, region: &str, operation: &str, body: Value) -> Value {
        let answer = self.call(region, operation, body).await;
        assert_eq!(
            answer.status, RPC_SUCCESS,
            "case {case}: expected HTTP {RPC_SUCCESS} from {operation}, got {answer:?}"
        );
        answer.body
    }

    /// Put one image in the registry of the container service `service`, as a push
    /// to the account's container image registry followed by a registration would,
    /// so a delete of it has something to remove.
    ///
    /// Seeded straight into the store the handlers read, the push-and-register path
    /// being driven end to end in `container_image_push_and_register.rs`.
    fn seed_image(&self, case: &str, region: &str, service: &str, label: &str) {
        let seeded = state::with_state(&*self.engine, |store| {
            let Some(held) = store.container_service_mut(region, service) else {
                return false;
            };
            held.images.push(StoredContainerImage {
                label: label.to_string(),
                version: 1,
                digest: format!("sha256:{:064x}", 1),
                created_at_ms: 1_770_000_000_000,
            });
            true
        });
        assert_eq!(
            seeded,
            Some(true),
            "case {case}: seeding the registry of {service} in {region} needs that service to be \
             stored, got {seeded:?}"
        );
    }

    /// Every image name `GetContainerImages` reports for `service` in `region`.
    async fn image_names(&self, case: &str, region: &str, service: &str) -> Vec<String> {
        let body = self
            .ok(
                case,
                region,
                "GetContainerImages",
                json!({"serviceName": service}),
            )
            .await;
        body["containerImages"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case}: expected a list of images, got {body:?}"))
            .iter()
            .map(|image| image["image"].as_str().unwrap_or("<no name>").to_string())
            .collect()
    }

    /// Every container service name `GetContainerServices` reports in `region`.
    async fn service_names(&self, case: &str, region: &str) -> Vec<String> {
        let body = self
            .ok(case, region, "GetContainerServices", json!({}))
            .await;
        body["containerServices"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case}: expected a list of services, got {body:?}"))
            .iter()
            .map(|service| {
                service["containerServiceName"]
                    .as_str()
                    .unwrap_or("<no name>")
                    .to_string()
            })
            .collect()
    }
}

/// One row of the table: the operation, its request, the `code` the model's inert
/// `@http` trait declares for it, and whether its output shape has any member.
struct Row {
    case: &'static str,
    operation: &'static str,
    /// The `http.code` `smithy_query(query="operation")` reports for this
    /// operation — inert on this protocol, and so NOT the status it answers.
    modelled_code: u16,
    input: Value,
    /// True when the modelled output shape declares no member at all, so the
    /// body is the empty JSON object.
    empty_output: bool,
}

/// The deployment body a row deploys, as `CreateContainerServiceDeployment`
/// carries it: the containers at the top level, with one of them the public
/// endpoint.
fn deployment(service: &str) -> Value {
    json!({
        "serviceName": service,
        "containers": {
            "api": {"image": "my-registry/api:1", "ports": {"8080": "HTTP"}}
        },
        "publicEndpoint": {"containerName": "api", "containerPort": 8080},
    })
}

/// Assert one row's answer is this protocol's success: HTTP 200, the awsJson1_1
/// content type, and a JSON document whose emptiness matches the output shape.
fn assert_rpc_success(row: &Row, answer: &Answer) {
    let case = row.case;
    let operation = row.operation;
    let modelled = row.modelled_code;
    assert_eq!(
        answer.status, RPC_SUCCESS,
        "case {case}: {operation} is an awsJson1_1 operation, so a success answers HTTP \
         {RPC_SUCCESS} and not the modelled (inert) @http code {modelled}, got {answer:?}"
    );
    assert_eq!(
        answer.content_type.as_deref(),
        Some(AWS_JSON_1_1),
        "case {case}: a success must carry this protocol's content type, got {answer:?}"
    );
    let members = answer
        .body
        .as_object()
        .unwrap_or_else(|| {
            panic!("case {case}: a success must carry the JSON document, got {answer:?}")
        })
        .len();
    if row.empty_output {
        assert_eq!(
            members, 0,
            "case {case}: an output shape with no member answers the empty JSON document, got \
             {answer:?}"
        );
    } else {
        assert!(
            members > 0,
            "case {case}: an output shape with members must answer them, got {answer:?}"
        );
    }
}

/// RULE: every container-service call answers HTTP 200 on success, whatever
/// `code` the model's inert `@http` trait declares for it — and the 200 is a real
/// outcome, not a status over nothing.
#[tokio::test]
async fn a_container_service_success_answers_200_whatever_the_modelled_code_is() {
    let emulator = Emulator::new();
    let service = "rpc-status-service";
    let label = "api";

    // The rows that need something to act on: the service, and one image in its
    // registry for the delete to remove.
    emulator
        .ok(
            "standing up the service the table acts on",
            REGION,
            "CreateContainerService",
            json!({"serviceName": "rpc-status-seed", "power": POWER, "scale": SCALE}),
        )
        .await;
    emulator.seed_image(
        "seeding the registry the delete removes from",
        REGION,
        "rpc-status-seed",
        label,
    );
    let seeded = emulator
        .image_names("reading the seeded registry", REGION, "rpc-status-seed")
        .await;
    let held_image = seeded
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("the seeded registry must report its one image, got {seeded:?}"));

    let rows = vec![
        Row {
            case: "CreateContainerService, modelled POST 201, members in the output",
            operation: "CreateContainerService",
            modelled_code: 201,
            input: json!({"serviceName": service, "power": POWER, "scale": SCALE}),
            empty_output: false,
        },
        Row {
            case: "CreateContainerServiceDeployment, modelled POST 201, members in the output",
            operation: "CreateContainerServiceDeployment",
            modelled_code: 201,
            input: deployment(service),
            empty_output: false,
        },
        Row {
            case: "UpdateContainerService, modelled PATCH 200, members in the output",
            operation: "UpdateContainerService",
            modelled_code: 200,
            input: json!({"serviceName": service, "scale": 2}),
            empty_output: false,
        },
        Row {
            case: "GetContainerServices, modelled GET 200, members in the output",
            operation: "GetContainerServices",
            modelled_code: 200,
            input: json!({"serviceName": service}),
            empty_output: false,
        },
        Row {
            case: "DeleteContainerImage, modelled DELETE 204, output shape with no member",
            operation: "DeleteContainerImage",
            modelled_code: 204,
            input: json!({"serviceName": "rpc-status-seed", "image": held_image.clone()}),
            empty_output: true,
        },
        Row {
            case: "DeleteContainerService, modelled DELETE 204, output shape with no member",
            operation: "DeleteContainerService",
            modelled_code: 204,
            input: json!({"serviceName": service}),
            empty_output: true,
        },
    ];

    // The table is a test of the RULE only if it spans more than the one code the
    // protocol's own status already is.
    let mut modelled: Vec<u16> = rows.iter().map(|row| row.modelled_code).collect();
    modelled.sort_unstable();
    modelled.dedup();
    assert!(
        modelled.len() >= 3,
        "the table must span several modelled @http codes, got {modelled:?}"
    );
    assert!(
        rows.iter().any(|row| row.empty_output),
        "the table must carry an operation whose output shape has no member"
    );

    for row in &rows {
        // The deployment the deploy row reported has to be in the service's own
        // history, which is only readable while the service is still there, so it
        // is read right before the row that deletes it.
        if row.operation == "DeleteContainerService" {
            let deployments = emulator
                .ok(
                    "reading the deployed deployment back",
                    REGION,
                    "GetContainerServiceDeployments",
                    json!({"serviceName": service}),
                )
                .await;
            let history = deployments["deployments"].as_array().unwrap_or_else(|| {
                panic!("case the deploy: expected the modelled list, got {deployments:?}")
            });
            assert_eq!(
                history.len(),
                1,
                "case the deploy: expected the one deployment this table created, got \
                 {deployments:?}"
            );
            assert_eq!(
                (
                    history[0]["version"].as_i64(),
                    history[0]["containers"]["api"]["image"].as_str(),
                ),
                (Some(1), Some("my-registry/api:1")),
                "case the deploy: expected the container the deploy carried to be reported \
                 back, got {deployments:?}"
            );
        }
        let answer = emulator.call(REGION, row.operation, row.input.clone()).await;
        assert_rpc_success(row, &answer);
    }

    // The deletes' 200s were real outcomes too: the image and the service they
    // answered for are gone from what the reads report.
    let left = emulator
        .image_names("reading the registry after the delete", REGION, "rpc-status-seed")
        .await;
    assert!(
        !left.contains(&held_image),
        "case the image delete: expected {held_image} to be gone, got {left:?}"
    );
    let services = emulator
        .service_names("reading the services after the delete", REGION)
        .await;
    assert!(
        !services.contains(&service.to_string()),
        "case the service delete: expected {service} to be gone, got {services:?}"
    );
}

/// RULE's boundary: a refused call is NOT flattened to the protocol's success
/// status — it keeps the status its own refusal carries, with the error shape in
/// the awsJson `__type`.
#[tokio::test]
async fn a_refused_container_service_call_keeps_its_own_status() {
    let emulator = Emulator::new();
    let held = "rpc-status-held";
    emulator
        .ok(
            "standing up the service the refusals address",
            REGION,
            "CreateContainerService",
            json!({"serviceName": held, "power": POWER, "scale": SCALE}),
        )
        .await;

    // One row per kind of refusal these operations reach: a name this account
    // already holds, a name that addresses no container service, and a delete of
    // an image of a service that does not exist.
    let rows: Vec<(&str, &str, Value, u16, &str)> = vec![
        (
            "a create of a name the account already holds",
            "CreateContainerService",
            json!({"serviceName": held, "power": POWER, "scale": SCALE}),
            400,
            "InvalidInputException",
        ),
        (
            "a deployment to a service that does not exist",
            "CreateContainerServiceDeployment",
            deployment("rpc-status-absent"),
            400,
            "NotFoundException",
        ),
        (
            "a delete of a service that does not exist",
            "DeleteContainerService",
            json!({"serviceName": "rpc-status-absent"}),
            400,
            "NotFoundException",
        ),
        (
            "an image delete on a service that does not exist",
            "DeleteContainerImage",
            json!({"serviceName": "rpc-status-absent", "image": ":rpc-status-absent.api.1"}),
            400,
            "InvalidInputException",
        ),
        (
            "a create whose public domain names are keyed by a certificate the account \
             does not hold",
            "CreateContainerService",
            json!({
                "serviceName": "rpc-status-domains",
                "power": POWER,
                "scale": SCALE,
                "publicDomainNames": {"rpc-status-absent-cert": ["rpc.example.com"]},
            }),
            400,
            "NotFoundException",
        ),
    ];

    for (case, operation, input, want_status, want_code) in &rows {
        let answer = emulator.call(REGION, operation, input.clone()).await;
        assert_eq!(
            answer.status, *want_status,
            "case {case}: {operation} must answer HTTP {want_status} and never the protocol's \
             success status, got {answer:?}"
        );
        assert_eq!(
            error_code(&answer.body),
            *want_code,
            "case {case}: expected the {want_code} wire code, got {answer:?}"
        );
    }
}
