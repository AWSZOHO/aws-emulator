// SPDX-License-Identifier: CC0-1.0

//! `GetContainerLog` driven over the wire, through the same front door a client
//! uses: `POST /` with `X-Amz-Target: Lightsail_20161128.<Operation>` and an
//! `awsJson1_1` body, dispatched by the multi-service router, so the
//! modelled-constraint walk, the handler and the awsJson error envelope are all
//! exercised rather than bypassed.
//!
//! The rules under test:
//!
//! * Reading a container log is a REPORT on the container service record the store
//!   holds and on the log events it holds for that container: one event per LINE
//!   the container wrote on standard output when the deployment that declares it
//!   launched it — the lines its `command` produces with its `environment` — and,
//!   for a page that reported events, the `nextPageToken` the events after them
//!   start at, so a caller walks the rest of the log and keeps reading a container
//!   that is still writing. A container that declares no command, or one whose
//!   program this emulator performs nothing of, wrote nothing and reports an empty
//!   list with no token at all: no container
//!   image is started here, so no line is invented for one. The call writes nothing
//!   a later caller can see.
//! * The containers it answers about are the ones a deployment that BECAME ACTIVE
//!   declared — the deployment active now AND every superseded one the store still
//!   holds, since a container of a deployment a later one replaced previously ran
//!   on the service: before the clock activates a service's first deployment, no
//!   container has run on it, and a service created without a deployment never has
//!   one. Every other container name — and every service name that names no
//!   container service in the region the request is made in — earns the service's
//!   `DoesNotExist` envelope (HTTP 400, wire error `NotFoundException`, body `code`
//!   `DoesNotExist`) rather than an empty report.
//! * An interval whose end does not follow its start, and a `pageToken` that is no
//!   value a `GetContainerLog` read ever reported as a `nextPageToken`, are
//!   refused with the modelled 400 `InvalidInputException`.
//!
//! The harness is this suite's own (rather than `container_service_lifecycle`'s,
//! whose `Emulator` is private to that module).

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_lightsail_lightsail_20161128::state::{
    MAX_CONTAINERS_PER_DEPLOYMENT, MAX_CONTAINER_LOG_EVENTS_PER_PAGE, MAX_CONTAINER_LOG_LINES,
    MAX_DEPLOYMENTS_PER_SERVICE,
};
use smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix this service routes on (`OPERATIONS.md`, "Wire
/// protocol").
const TARGET_PREFIX: &str = "Lightsail_20161128";

/// The endpoint every call in this suite reaches the emulator on.
const ENDPOINT_HOST: &str = "127.0.0.1:9297";

/// The body member `code` Lightsail sets on a rejection whose cause is that what
/// the request names does not exist.
const DOES_NOT_EXIST: &str = "DoesNotExist";

/// The lifecycle state a container service settles in once a deployment of it is
/// active, and the one it settles in with no deployment at all (the modelled
/// `ContainerServiceState` values, as `ContainerService$state` documents them).
const RUNNING: &str = "RUNNING";
/// See [`RUNNING`].
const READY: &str = "READY";

/// An instant the intervals in this suite are built around, in epoch seconds — an
/// arbitrary fixed point, so a case's interval is the same on every run.
const WINDOW_START: i64 = 1_760_000_000;

/// One emulator with one Lightsail service mounted on one shared engine.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: std::sync::Arc<engine::InMemoryEngine> =
            std::sync::Arc::new(engine::InMemoryEngine::new());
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

    /// Call `operation` in `region` with `body`, answering its HTTP status and
    /// parsed body.
    async fn call(&self, region: &str, operation: &str, body: Value) -> (u16, Value) {
        let request = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", ENDPOINT_HOST)
            .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
            .header("content-type", "application/x-amz-json-1.1")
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
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Call `operation` in `region` and require `want_status`, answering the body.
    async fn ok(&self, region: &str, operation: &str, body: Value, want_status: u16) -> Value {
        let (status, parsed) = self.call(region, operation, body).await;
        assert_eq!(
            status, want_status,
            "case {operation} in {region}: expected HTTP {want_status}, got {status} {parsed:?}"
        );
        parsed
    }

    /// Create the container service `body` describes, answering the
    /// `containerService` the create reports. `CreateContainerService` answers
    /// HTTP 200: this service speaks awsJson1_1, so the model's `@http` `code`
    /// is inert on the wire.
    async fn create(&self, region: &str, body: Value) -> Value {
        self.ok(region, "CreateContainerService", body, 200).await["containerService"].clone()
    }

    /// Deploy a deployment declaring `containers` to the container service
    /// `service` in `region`, answering the `containerService` the call reports.
    /// `CreateContainerServiceDeployment` answers HTTP 200, like every other
    /// call of this RPC service.
    async fn deploy(&self, region: &str, service: &str, containers: &[&str]) -> Value {
        let mut body = json!({"serviceName": service, "containers": {}});
        for container in containers {
            body["containers"][*container] =
                json!({"image": "nginx:latest", "ports": {"80": "HTTP"}});
        }
        self.ok(region, "CreateContainerServiceDeployment", body, 200)
            .await["containerService"]
            .clone()
    }

    /// The stored container service `name` in `region`, as `GetContainerServices`
    /// reports it.
    async fn service(&self, region: &str, name: &str) -> Value {
        self.ok(
            region,
            "GetContainerServices",
            json!({"serviceName": name}),
            200,
        )
        .await["containerServices"][0]
            .clone()
    }

    /// `GetContainerLog` for `container` on `service` in `region`, with the extra
    /// members `extra` carries merged into the request body.
    async fn log(&self, region: &str, service: &str, container: &str, extra: Value) -> (u16, Value) {
        let mut body = json!({"serviceName": service, "containerName": container});
        if let Some(members) = extra.as_object() {
            for (name, value) in members {
                body[name] = value.clone();
            }
        }
        self.call(region, "GetContainerLog", body).await
    }
}

/// The wire error code of a failure body: awsJson carries it in `__type`, either
/// bare or namespaced.
fn error_code(body: &Value) -> String {
    body["__type"]
        .as_str()
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or("<no __type>")
        .to_string()
}

/// Assert that the answer is this service's `DoesNotExist` envelope: HTTP 400,
/// wire error `NotFoundException`, body `code` `DoesNotExist`, and a message.
fn assert_does_not_exist(case: &str, status: u16, refused: &Value) {
    assert_eq!(
        status, 400,
        "case {case}: expected HTTP 400, got {status} {refused:?}"
    );
    assert_eq!(
        error_code(refused),
        "NotFoundException",
        "case {case}: expected the NotFoundException wire code, got {refused:?}"
    );
    assert_eq!(
        refused["code"].as_str(),
        Some(DOES_NOT_EXIST),
        "case {case}: expected the DoesNotExist body code, got {refused:?}"
    );
    assert!(
        refused["message"]
            .as_str()
            .is_some_and(|message| !message.is_empty()),
        "case {case}: expected a message saying what does not exist, got {refused:?}"
    );
}

/// Assert that the answer is the modelled `InvalidInputException`: HTTP 400 and
/// that wire code, with a message, and NOT the `DoesNotExist` envelope.
fn assert_invalid_input(case: &str, status: u16, refused: &Value) {
    assert_eq!(
        status, 400,
        "case {case}: expected HTTP 400, got {status} {refused:?}"
    );
    assert_eq!(
        error_code(refused),
        "InvalidInputException",
        "case {case}: expected the InvalidInputException wire code, got {refused:?}"
    );
    assert_ne!(
        refused["code"].as_str(),
        Some(DOES_NOT_EXIST),
        "case {case}: an invalid-input refusal is not a DoesNotExist, got {refused:?}"
    );
    assert!(
        refused["message"]
            .as_str()
            .is_some_and(|message| !message.is_empty()),
        "case {case}: expected a message naming what was wrong, got {refused:?}"
    );
}

/// Assert that `answered` is an empty log report: a `logEvents` list that is
/// present and carries no event, and no `nextPageToken` at all.
///
/// Every container in the tables above declares no `command`, so its image's own
/// entrypoint is what would write a line — and this emulator starts no image, so
/// nothing wrote one. A page that reported no event displays nothing to continue
/// from, so it names no next page either. The containers that DO declare a command
/// are the subject of the section at the end of this file.
fn assert_empty_log(case: &str, status: u16, answered: &Value) {
    assert_eq!(
        status, 200,
        "case {case}: expected HTTP 200, got {status} {answered:?}"
    );
    assert!(
        answered["logEvents"].is_array(),
        "case {case}: expected a logEvents list, got {answered:?}"
    );
    assert_eq!(
        answered["logEvents"],
        json!([]),
        "case {case}: the container declares no command, so it wrote no log event, got \
         {answered:?}"
    );
    assert!(
        answered["nextPageToken"].is_null(),
        "case {case}: a report that displayed no event has nothing to continue from, so it \
         names no next page, got {answered:?}"
    );
}

/// Poll `GetContainerServices` until the service `name` in `region` reports
/// `want`, answering the whole record. The transition is owed by the clock, not by
/// the poll.
async fn wait_for_state(emulator: &Emulator, region: &str, name: &str, want: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let service = emulator.service(region, name).await;
        if service["state"].as_str() == Some(want) {
            return service;
        }
        assert!(
            Instant::now() < deadline,
            "case waiting for '{want}' on {name}: expected it within 5s, got {:?}",
            service["state"]
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// Poll `GetContainerServices` until the deployment `version` of the service
/// `name` in `region` is its `currentDeployment`, answering the whole record. The
/// activation is owed by the clock, not by the poll.
async fn wait_for_current_deployment(
    emulator: &Emulator,
    region: &str,
    name: &str,
    version: i64,
) -> Value {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let service = emulator.service(region, name).await;
        if service["currentDeployment"]["version"].as_i64() == Some(version) {
            return service;
        }
        assert!(
            Instant::now() < deadline,
            "case waiting for deployment {version} of {name} to activate: expected it within \
             10s, got {:?}",
            service["currentDeployment"]
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

// ---------------------------------------------------------------------------
// The tables
// ---------------------------------------------------------------------------

/// One container service to create and then read container logs from. The rows
/// differ along everything the rule generalises over: the region the requests are
/// made in, the length and shape of the service name (the shortest the modelled
/// `ContainerServiceName` pattern admits, a hyphenated one, one carrying digits),
/// how many containers the deployment declares, the form of their names, and
/// whether one of them is the deployment's public endpoint.
#[derive(Debug, Clone, Copy)]
struct ServiceRow {
    case: &'static str,
    region: &'static str,
    name: &'static str,
    /// The containers the deployment declares. Empty means the service is created
    /// with no deployment at all, so nothing ever runs on it.
    containers: &'static [&'static str],
    /// Whether the deployment fronts its first container with a public endpoint.
    public_endpoint: bool,
}

/// The table of container services.
const SERVICE_ROWS: &[ServiceRow] = &[
    ServiceRow {
        case: "one container, fronted by a public endpoint",
        region: "us-east-1",
        name: "log-service",
        containers: &["web"],
        public_endpoint: true,
    },
    ServiceRow {
        case: "three containers and no public endpoint, on the shortest name the \
               modelled pattern admits",
        region: "us-west-2",
        name: "ab",
        containers: &["api", "sidecar", "worker"],
        public_endpoint: false,
    },
    ServiceRow {
        case: "a single-character container name on a name carrying digits",
        region: "eu-west-1",
        name: "logs-2026",
        containers: &["a"],
        public_endpoint: false,
    },
    ServiceRow {
        case: "two containers named after their images",
        region: "ap-northeast-1",
        name: "r",
        containers: &["nginx", "redis"],
        public_endpoint: true,
    },
    ServiceRow {
        case: "no deployment at all, so nothing ever ran",
        region: "us-east-2",
        name: "never-deployed",
        containers: &[],
        public_endpoint: false,
    },
];

/// The extra request members a log read may carry. The rows differ along what the
/// rule generalises over: which ends of the interval are bounded, how wide and
/// where the interval is, and the FORM of the filter pattern — each of the five
/// the modelled `filterPattern` documentation lists ("To return all log events,
/// specify a filter pattern of \"\"", `-ERROR`, `ERROR`, `ERROR Exception`,
/// `?ERROR ?Exception`) — alone and together with an interval.
#[derive(Debug, Clone, Copy)]
struct ReadRow {
    case: &'static str,
    start_time: Option<i64>,
    end_time: Option<i64>,
    filter_pattern: Option<&'static str>,
}

/// The table of reads.
const READ_ROWS: &[ReadRow] = &[
    ReadRow {
        case: "no interval and no filter at all",
        start_time: None,
        end_time: None,
        filter_pattern: None,
    },
    ReadRow {
        case: "a bounded interval one second wide",
        start_time: Some(WINDOW_START),
        end_time: Some(WINDOW_START + 1),
        filter_pattern: None,
    },
    ReadRow {
        case: "an interval bounded at its start only",
        start_time: Some(WINDOW_START),
        end_time: None,
        filter_pattern: None,
    },
    ReadRow {
        case: "an interval bounded at its end only",
        start_time: None,
        end_time: Some(WINDOW_START),
        filter_pattern: None,
    },
    ReadRow {
        case: "an interval a day wide",
        start_time: Some(WINDOW_START),
        end_time: Some(WINDOW_START + 86_400),
        filter_pattern: None,
    },
    ReadRow {
        case: "an interval entirely in the future",
        start_time: Some(WINDOW_START + 86_400),
        end_time: Some(WINDOW_START + 172_800),
        filter_pattern: None,
    },
    ReadRow {
        case: "the empty filter pattern, which returns all log events",
        start_time: None,
        end_time: None,
        filter_pattern: Some(""),
    },
    ReadRow {
        case: "a filter pattern excluding a term",
        start_time: None,
        end_time: None,
        filter_pattern: Some("-ERROR"),
    },
    ReadRow {
        case: "a filter pattern requiring a term",
        start_time: None,
        end_time: None,
        filter_pattern: Some("ERROR"),
    },
    ReadRow {
        case: "a filter pattern requiring two terms",
        start_time: None,
        end_time: None,
        filter_pattern: Some("ERROR Exception"),
    },
    ReadRow {
        case: "a filter pattern accepting either term",
        start_time: None,
        end_time: None,
        filter_pattern: Some("?ERROR ?Exception"),
    },
    ReadRow {
        case: "a filter pattern and an interval together",
        start_time: Some(WINDOW_START - 86_400),
        end_time: Some(WINDOW_START),
        filter_pattern: Some("ERROR"),
    },
];

/// The extra members `row` asks for, as a request body fragment.
fn read_body(row: &ReadRow) -> Value {
    let mut extra = json!({});
    if let Some(start) = row.start_time {
        extra["startTime"] = json!(start);
    }
    if let Some(end) = row.end_time {
        extra["endTime"] = json!(end);
    }
    if let Some(pattern) = row.filter_pattern {
        extra["filterPattern"] = json!(pattern);
    }
    extra
}

/// The create body `row` describes.
fn create_body(row: &ServiceRow) -> Value {
    let mut body = json!({"serviceName": row.name, "power": "nano", "scale": 1});
    if row.containers.is_empty() {
        return body;
    }
    let mut containers = json!({});
    for container in row.containers {
        containers[*container] = json!({"image": "nginx:latest", "ports": {"80": "HTTP"}});
    }
    let mut deployment = json!({"containers": containers});
    if row.public_endpoint {
        deployment["publicEndpoint"] =
            json!({"containerName": row.containers[0], "containerPort": 80});
    }
    body["deployment"] = deployment;
    body
}

/// Create every row's container service on `emulator` and wait for each to settle.
async fn settle(emulator: &Emulator) {
    for row in SERVICE_ROWS {
        emulator.create(row.region, create_body(row)).await;
    }
    for row in SERVICE_ROWS {
        let want = if row.containers.is_empty() {
            READY
        } else {
            RUNNING
        };
        wait_for_state(emulator, row.region, row.name, want).await;
    }
}

// ---------------------------------------------------------------------------
// What a container that ran reports
// ---------------------------------------------------------------------------

/// RULE: a container of a deployment that became active is one this service can be
/// asked about, and its log reports the events the store holds for it — none, for
/// every interval and every filter pattern, because no container runtime started
/// the deployed image — with no next page token.
#[tokio::test]
async fn a_container_that_ran_reports_an_empty_log_for_every_interval_and_filter() {
    let emulator = Emulator::new();
    settle(&emulator).await;

    for row in SERVICE_ROWS {
        for container in row.containers {
            for read in READ_ROWS {
                let case = format!("{} / {container} / {}", row.case, read.case);
                let (status, answered) = emulator
                    .log(row.region, row.name, container, read_body(read))
                    .await;
                assert_empty_log(&case, status, &answered);
            }
        }
    }
}

/// RULE: the read is a report — it writes nothing a later caller can see, so the
/// container service record is unchanged by it and a second read answers the same.
#[tokio::test]
async fn reading_a_container_log_changes_nothing_a_later_caller_sees() {
    let emulator = Emulator::new();
    settle(&emulator).await;

    for row in SERVICE_ROWS {
        let before = emulator.service(row.region, row.name).await;
        let mut answers: Vec<Value> = Vec::new();
        for container in row.containers {
            for _ in 0..3 {
                let (status, answered) = emulator
                    .log(row.region, row.name, container, json!({}))
                    .await;
                assert_empty_log(&format!("{} / {container}", row.case), status, &answered);
                answers.push(answered);
            }
        }
        // Every repeat of the same read answered the same thing.
        assert!(
            answers.windows(2).all(|pair| pair[0] == pair[1]),
            "case {}: expected every repeated read to answer the same, got {answers:?}",
            row.case
        );
        let after = emulator.service(row.region, row.name).await;
        assert_eq!(
            before, after,
            "case {}: reading a container log must not change the stored record",
            row.case
        );
    }
}

// ---------------------------------------------------------------------------
// What is refused
// ---------------------------------------------------------------------------

/// RULE: a container name no deployment of the service has launched names no log
/// on it, so it is the service's `DoesNotExist` refusal — whatever its form, and
/// including a container of ANOTHER service of the same store — and the message
/// names the container the request carried.
#[tokio::test]
async fn a_container_that_never_ran_on_the_service_is_refused() {
    let emulator = Emulator::new();
    settle(&emulator).await;

    for row in SERVICE_ROWS {
        // (case, container name) — a name nothing declared, a prefix and a suffix
        // of one that did, a differently-cased one, the empty name the modelled
        // `containerName` admits (it carries no length constraint), and every
        // container of every OTHER row, which ran somewhere else.
        let mut names: Vec<(String, String)> = vec![
            ("a name no deployment declared".to_string(), "absent".to_string()),
            ("the empty container name".to_string(), String::new()),
            (
                "a container name in the wrong case".to_string(),
                row.containers
                    .first()
                    .map_or_else(|| "WEB".to_string(), |first| first.to_uppercase()),
            ),
        ];
        if let Some(first) = row.containers.first() {
            names.push((
                "a prefix of a container that ran".to_string(),
                first[..first.len() - 1].to_string(),
            ));
            names.push((
                "a suffix added to a container that ran".to_string(),
                format!("{first}-2"),
            ));
        }
        for other in SERVICE_ROWS {
            if other.name == row.name {
                continue;
            }
            for container in other.containers {
                if row.containers.contains(container) {
                    continue;
                }
                names.push((
                    format!("a container that ran on {} instead", other.name),
                    (*container).to_string(),
                ));
            }
        }

        for (name_case, container) in names {
            let case = format!("{} / {name_case}", row.case);
            let (status, refused) = emulator
                .log(row.region, row.name, &container, json!({}))
                .await;
            assert_does_not_exist(&case, status, &refused);
            assert!(
                refused["message"]
                    .as_str()
                    .is_some_and(|message| message.contains(&container)
                        && message.contains(row.name)),
                "case {case}: expected the message to name the container and the service \
                 the request carried, got {refused:?}"
            );
        }
    }
}

/// RULE: the containers a service can be asked about are the ones a deployment
/// that BECAME ACTIVE declared — so a service whose first deployment is still
/// waiting on the clock has none yet, and the same name is refused before
/// activation and answered after it.
#[tokio::test]
async fn a_container_of_a_deployment_that_has_not_activated_yet_is_refused() {
    let emulator = Emulator::new();
    let row = ServiceRow {
        case: "a deployment still waiting on the clock",
        region: "eu-central-1",
        name: "activating",
        containers: &["web", "sidecar"],
        public_endpoint: true,
    };
    let created = emulator.create(row.region, create_body(&row)).await;

    // Only assert the early refusal while the deployment really has not become
    // the current one yet: the activation is owed by the clock, and this read
    // must not race it.
    if created["currentDeployment"].is_null() {
        for container in row.containers {
            let case = format!("{} / {container} before activation", row.case);
            let (status, refused) = emulator
                .log(row.region, row.name, container, json!({}))
                .await;
            assert_does_not_exist(&case, status, &refused);
            assert!(
                refused["message"]
                    .as_str()
                    .is_some_and(|message| message.contains("no container has run on it")),
                "case {case}: expected the message to say nothing has run on the service yet, \
                 got {refused:?}"
            );
        }
    }

    wait_for_state(&emulator, row.region, row.name, RUNNING).await;
    for container in row.containers {
        let case = format!("{} / {container} after activation", row.case);
        let (status, answered) = emulator
            .log(row.region, row.name, container, json!({}))
            .await;
        assert_empty_log(&case, status, &answered);
    }
}

/// RULE: a service created with no deployment never runs a container, so every
/// container name is refused with a message saying no deployment of it has become
/// active.
#[tokio::test]
async fn a_service_with_no_deployment_has_no_container_to_report() {
    let emulator = Emulator::new();
    let row = ServiceRow {
        case: "no deployment at all",
        region: "us-east-1",
        name: "bare",
        containers: &[],
        public_endpoint: false,
    };
    emulator.create(row.region, create_body(&row)).await;
    wait_for_state(&emulator, row.region, row.name, READY).await;

    for container in ["web", "api", "a"] {
        let case = format!("{} / {container}", row.case);
        let (status, refused) = emulator
            .log(row.region, row.name, container, json!({}))
            .await;
        assert_does_not_exist(&case, status, &refused);
        assert!(
            refused["message"]
                .as_str()
                .is_some_and(|message| message.contains("no container has run on it")),
            "case {case}: expected the message to say nothing has run on the service yet, \
             got {refused:?}"
        );
    }
}

/// RULE: the log belongs to a container service of ONE region, so a well-formed
/// service name that names no container service in the region the request is made
/// in — including one created in another region only — is the service's
/// `DoesNotExist` refusal, naming the identifier the request carried.
#[tokio::test]
async fn a_service_name_that_names_no_container_service_is_refused() {
    let emulator = Emulator::new();
    settle(&emulator).await;

    for row in SERVICE_ROWS {
        // The same name read from every OTHER region of the table names nothing.
        for other in SERVICE_ROWS {
            if other.region == row.region {
                continue;
            }
            let case = format!("{} read from {}", row.case, other.region);
            let container = row.containers.first().copied().unwrap_or("web");
            let (status, refused) = emulator.log(other.region, row.name, container, json!({})).await;
            assert_does_not_exist(&case, status, &refused);
            assert!(
                refused["message"]
                    .as_str()
                    .is_some_and(|message| message.contains(row.name)),
                "case {case}: expected the message to name the service the request carried, \
                 got {refused:?}"
            );
        }
    }

    for (case, service) in [
        ("a name nothing created", "absent-service"),
        ("a name that is a prefix of one that exists", "log-servic"),
        ("the shortest name the modelled pattern admits", "zz"),
    ] {
        let (status, refused) = emulator.log("us-east-1", service, "web", json!({})).await;
        assert_does_not_exist(case, status, &refused);
    }
}

/// RULE: an interval whose end does not follow its start is no interval at all, so
/// it is refused with the modelled `InvalidInputException` — for a container that
/// ran and for one that never did, since the request is wrong either way.
#[tokio::test]
async fn an_interval_whose_end_does_not_follow_its_start_is_refused() {
    let emulator = Emulator::new();
    settle(&emulator).await;

    // (case, startTime, endTime) — the two instants equal, one second inverted,
    // a day inverted, and an inverted pair straddling the epoch.
    let rows: [(&str, i64, i64); 4] = [
        ("an interval of no width at all", WINDOW_START, WINDOW_START),
        ("an interval inverted by one second", WINDOW_START, WINDOW_START - 1),
        ("an interval inverted by a day", WINDOW_START, WINDOW_START - 86_400),
        ("an inverted interval straddling the epoch", 1, -1),
    ];

    for row in SERVICE_ROWS {
        let containers: Vec<&str> = row
            .containers
            .iter()
            .copied()
            .chain(std::iter::once("absent"))
            .collect();
        for container in containers {
            for (interval_case, start, end) in rows {
                let case = format!("{} / {container} / {interval_case}", row.case);
                let (status, refused) = emulator
                    .log(
                        row.region,
                        row.name,
                        container,
                        json!({"startTime": start, "endTime": end}),
                    )
                    .await;
                assert_invalid_input(&case, status, &refused);
                assert!(
                    refused["message"]
                        .as_str()
                        .is_some_and(|message| message.contains("startTime")
                            && message.contains("endTime")),
                    "case {case}: expected the message to name both members, got {refused:?}"
                );
            }
        }
    }
}

/// RULE: a `pageToken` is the value a previous `GetContainerLog` request reported
/// as its `nextPageToken`. A value that is no such token names no page of a
/// container log and is refused with the modelled `InvalidInputException` —
/// whatever its form, and whether it fails to be a position at all or names a
/// position of a deployment this service never had. An EMPTY token is not a token:
/// it asks for the first page, exactly as an absent one does.
#[tokio::test]
async fn a_page_token_this_log_never_issued_is_refused() {
    let emulator = Emulator::new();
    settle(&emulator).await;

    // The forms a token can take: a decimal position, an opaque word, a base64-ish
    // blob, a very long one, one carrying the container's own name — and the
    // WELL-FORMED positions no read of these services ever reported: a deployment
    // version none of them has had, a version below the first one, a negative
    // version, and a line past the most lines the store keeps for a container.
    let long_token = "t".repeat(512);
    let past_the_ceiling = format!("1/{}", MAX_CONTAINER_LOG_LINES + 1);
    let tokens: [(&str, &str); 9] = [
        ("a decimal position", "1"),
        ("an opaque word", "next"),
        ("a base64-ish blob", "eyJuZXh0IjoxfQ=="),
        ("a very long token", long_token.as_str()),
        ("a token naming the container", "web:0"),
        ("a deployment version this service never had", "7/3"),
        ("the version before the first deployment", "0/0"),
        ("a negative deployment version", "-5/0"),
        ("a line past the store's own ceiling", past_the_ceiling.as_str()),
    ];

    for row in SERVICE_ROWS {
        for container in row.containers {
            for (token_case, token) in tokens {
                let case = format!("{} / {container} / {token_case}", row.case);
                let (status, refused) = emulator
                    .log(row.region, row.name, container, json!({"pageToken": token}))
                    .await;
                assert_invalid_input(&case, status, &refused);
                assert!(
                    refused["message"]
                        .as_str()
                        .is_some_and(|message| message.contains("pageToken")),
                    "case {case}: expected the message to name the member, got {refused:?}"
                );
            }

            // The empty token is the first page, which is the whole log.
            let case = format!("{} / {container} / an empty page token", row.case);
            let (status, answered) = emulator
                .log(row.region, row.name, container, json!({"pageToken": ""}))
                .await;
            assert_empty_log(&case, status, &answered);
        }
    }
}

/// RULE (the table's own source): every service name in the table is inside the
/// modelled `ContainerServiceName` length (1..63), and every row that declares
/// containers declares at most the
/// [`MAX_CONTAINERS_PER_DEPLOYMENT`] one deployment accepts, so each row exercises
/// the handler rather than the boundary walk.
#[tokio::test]
async fn the_table_rows_are_inside_the_modelled_bounds() {
    for row in SERVICE_ROWS {
        assert!(
            (1..=63).contains(&row.name.len()),
            "case {}: service name {:?} is outside the modelled 1..63 length, got {}",
            row.case,
            row.name,
            row.name.len()
        );
        assert!(
            row.containers.len() <= MAX_CONTAINERS_PER_DEPLOYMENT,
            "case {}: expected at most the {MAX_CONTAINERS_PER_DEPLOYMENT} containers one \
             deployment accepts, got {}",
            row.case,
            row.containers.len()
        );
        assert!(
            !row.public_endpoint || !row.containers.is_empty(),
            "case {}: a public endpoint must front a container the deployment declares",
            row.case
        );
    }
    for row in HISTORY_ROWS {
        assert!(
            (1..=63).contains(&row.name.len()),
            "case {}: service name {:?} is outside the modelled 1..63 length, got {}",
            row.case,
            row.name,
            row.name.len()
        );
        for (index, containers) in row.deployments.iter().enumerate() {
            assert!(
                containers.len() <= MAX_CONTAINERS_PER_DEPLOYMENT,
                "case {} / deployment {index}: expected at most the \
                 {MAX_CONTAINERS_PER_DEPLOYMENT} containers one deployment accepts, got {}",
                row.case,
                containers.len()
            );
        }
        assert!(
            row.deployments.len() >= 2,
            "case {}: a deployment history needs at least two deployments to supersede one \
             another, got {}",
            row.case,
            row.deployments.len()
        );
        assert!(
            row.deployments.len() <= MAX_DEPLOYMENTS_PER_SERVICE,
            "case {}: expected at most the {MAX_DEPLOYMENTS_PER_SERVICE} deployments \
             the store keeps, so none of the row's own is forgotten, got {}",
            row.case,
            row.deployments.len()
        );
    }
}

// ---------------------------------------------------------------------------
// The deployments that ran before
// ---------------------------------------------------------------------------

/// One container service whose deployments supersede one another. The rows differ
/// along what the rule generalises over: how many deployments the service has had
/// (two, three, four), whether its first came with the create or from
/// `CreateContainerServiceDeployment`, how many containers each deployment
/// declares, and whether successive deployments share a container name.
#[derive(Debug, Clone, Copy)]
struct HistoryRow {
    case: &'static str,
    region: &'static str,
    name: &'static str,
    /// The containers each deployment declares, in the order the deployments are
    /// created. An EMPTY first entry means the service is created with no
    /// deployment at all, so its first one comes from
    /// `CreateContainerServiceDeployment`.
    deployments: &'static [&'static [&'static str]],
}

/// The table of deployment histories.
const HISTORY_ROWS: &[HistoryRow] = &[
    HistoryRow {
        case: "a second deployment declaring a different container",
        region: "us-east-1",
        name: "superseded",
        deployments: &[&["first-app"], &["second-app"]],
    },
    HistoryRow {
        case: "three deployments, the middle one keeping one container of the first",
        region: "us-west-2",
        name: "three-times",
        deployments: &[&["api", "worker"], &["api"], &["web", "cache", "queue"]],
    },
    HistoryRow {
        case: "four deployments of one container each, on the shortest name the modelled \
               pattern admits",
        region: "eu-west-1",
        name: "qq",
        deployments: &[&["a"], &["b"], &["c"], &["d"]],
    },
    HistoryRow {
        case: "a service created with no deployment, then two of them",
        region: "ap-northeast-1",
        name: "late-start-2026",
        deployments: &[&[], &["bootstrap"], &["steady"]],
    },
];

/// `row`'s first deployment as a [`ServiceRow`], which is what the create carries.
fn history_service_row(row: &HistoryRow) -> ServiceRow {
    ServiceRow {
        case: row.case,
        region: row.region,
        name: row.name,
        containers: row.deployments.first().copied().unwrap_or(&[]),
        public_endpoint: false,
    }
}

/// RULE: the containers a container service can be asked about are the ones
/// declared by every deployment of it that became active — the one active now AND
/// the ones it superseded — so a container that ran under an earlier deployment
/// keeps reporting its (empty) log after a later deployment replaced it, while a
/// name no deployment of the service ever declared is still refused.
#[tokio::test]
async fn a_container_of_a_superseded_deployment_still_reports_its_log() {
    let emulator = Emulator::new();
    // Per row: the version of the newest deployment activated so far (0 while
    // none has), and every container that has run on that service.
    let mut version: Vec<i64> = vec![0; HISTORY_ROWS.len()];
    let mut ran: Vec<Vec<&str>> = vec![Vec::new(); HISTORY_ROWS.len()];

    // Every service is created first, and each round below starts a deployment
    // on every row before waiting for any: the activations the clock owes then
    // overlap instead of running one after another.
    for row in HISTORY_ROWS {
        emulator
            .create(row.region, create_body(&history_service_row(row)))
            .await;
    }

    let rounds = HISTORY_ROWS
        .iter()
        .map(|row| row.deployments.len())
        .max()
        .unwrap_or(0);
    for round in 0..rounds {
        for (index, row) in HISTORY_ROWS.iter().enumerate() {
            let Some(containers) = row.deployments.get(round) else {
                continue;
            };
            if containers.is_empty() {
                // The create carried no deployment, so nothing is deploying in
                // this round and no version was taken.
                continue;
            }
            if round > 0 {
                emulator.deploy(row.region, row.name, containers).await;
            }
            version[index] += 1;
            ran[index].extend(containers.iter().copied());
        }
        for (index, row) in HISTORY_ROWS.iter().enumerate() {
            if version[index] == 0 {
                continue;
            }
            wait_for_current_deployment(&emulator, row.region, row.name, version[index]).await;
        }

        for (index, row) in HISTORY_ROWS.iter().enumerate() {
            if version[index] == 0 {
                continue;
            }
            // Every container of every deployment that became active — the
            // newest one and each it superseded — still reports its log, over
            // each form of read the table covers.
            for container in &ran[index] {
                for read in READ_ROWS {
                    let case = format!(
                        "{} / {container} after deployment {} activated / {}",
                        row.case, version[index], read.case
                    );
                    let (status, answered) = emulator
                        .log(row.region, row.name, container, read_body(read))
                        .await;
                    assert_empty_log(&case, status, &answered);
                }
            }

            // A name no deployment of this service declared is still refused,
            // and the refusal names every container that HAS run on it.
            let case = format!(
                "{} / a name no deployment declared after deployment {} activated",
                row.case, version[index]
            );
            let (status, refused) = emulator
                .log(row.region, row.name, "absent", json!({}))
                .await;
            assert_does_not_exist(&case, status, &refused);
            for container in &ran[index] {
                assert!(
                    refused["message"]
                        .as_str()
                        .is_some_and(|message| message.contains(container)),
                    "case {case}: expected the refusal to name {container:?} among the \
                     containers that have run on the service, got {refused:?}"
                );
            }
        }
    }
}

/// RULE: a deployment that is still WAITING on the clock has run nothing, so its
/// containers are refused until it activates — while the container of the
/// deployment it is about to supersede is answered before AND after, because that
/// one previously ran.
#[tokio::test]
async fn a_container_of_the_waiting_deployment_is_refused_until_it_activates() {
    let emulator = Emulator::new();
    let row = ServiceRow {
        case: "a second deployment still waiting on the clock",
        region: "eu-central-1",
        name: "waiting-next",
        containers: &["first-app"],
        public_endpoint: true,
    };
    emulator.create(row.region, create_body(&row)).await;
    wait_for_current_deployment(&emulator, row.region, row.name, 1).await;

    let deploying = emulator.deploy(row.region, row.name, &["second-app"]).await;
    // Only assert the early refusal while the new deployment really has not
    // become the current one yet: the activation is owed by the clock, and this
    // read must not race it.
    if deploying["currentDeployment"]["version"].as_i64() == Some(1) {
        let case = format!("{} / its container before activation", row.case);
        let (status, refused) = emulator
            .log(row.region, row.name, "second-app", json!({}))
            .await;
        assert_does_not_exist(&case, status, &refused);
        assert!(
            refused["message"]
                .as_str()
                .is_some_and(|message| message.contains("first-app")),
            "case {case}: expected the refusal to name the container that did run, got \
             {refused:?}"
        );
    }

    // The container of the deployment being superseded keeps answering through
    // the whole handover.
    let (status, answered) = emulator
        .log(row.region, row.name, "first-app", json!({}))
        .await;
    assert_empty_log(
        "the container that ran, while the next deployment waits",
        status,
        &answered,
    );

    wait_for_current_deployment(&emulator, row.region, row.name, 2).await;
    for container in ["first-app", "second-app"] {
        let case = format!("{} / {container} after the handover", row.case);
        let (status, answered) = emulator.log(row.region, row.name, container, json!({})).await;
        assert_empty_log(&case, status, &answered);
    }
}

// ---------------------------------------------------------------------------
// The lines a container's own launch command wrote
// ---------------------------------------------------------------------------

/// One container whose deployment declares a launch command, and the lines its log
/// must report.
///
/// The rows differ along what the rule generalises over: whether the command names
/// a shell program or a utility directly, how many lines it writes, which of the
/// deployment's environment variables it expands, and whether part of the command
/// is one this emulator performs nothing of.
#[derive(Debug, Clone, Copy)]
struct OutputRow {
    case: &'static str,
    container: &'static str,
    /// The container's `command` — "the launch command for the container".
    command: &'static [&'static str],
    /// The container's `environment` — "the environment variables of the
    /// container" — as `(name, value)` pairs.
    environment: &'static [(&'static str, &'static str)],
    /// The `message` of each log event the container's log must report, in order.
    expected: &'static [&'static str],
}

/// The table of launch commands.
const OUTPUT_ROWS: &[OutputRow] = &[
    OutputRow {
        case: "a shell command echoing a variable of the deployment's environment",
        container: "printer",
        command: &["/bin/sh", "-c", "echo printed$LINE_TOKEN"],
        environment: &[("LINE_TOKEN", "9f2c4a")],
        expected: &["printed9f2c4a"],
    },
    OutputRow {
        case: "a shell command whose second command is one nothing provides",
        container: "printer-then-sleep",
        command: &["/bin/sh", "-c", "echo printed$LINE_TOKEN; exec sleep 3600"],
        environment: &[("LINE_TOKEN", "d4e17b")],
        expected: &["printedd4e17b"],
    },
    OutputRow {
        case: "a shell command writing several lines from two variables",
        container: "two-liner",
        command: &["/bin/sh", "-c", "echo $FIRST; echo $SECOND"],
        environment: &[("FIRST", "alpha"), ("SECOND", "beta")],
        expected: &["alpha", "beta"],
    },
    OutputRow {
        case: "a utility named directly, with its own operands",
        container: "direct-echo",
        command: &["echo", "hello", "world"],
        environment: &[],
        expected: &["hello world"],
    },
    OutputRow {
        case: "a command whose program this emulator performs nothing of",
        container: "unknown-program",
        command: &["/usr/local/bin/server", "--port", "80"],
        environment: &[("PORT", "80")],
        expected: &[],
    },
    OutputRow {
        case: "no launch command at all, so the image's own entrypoint would run",
        container: "entrypoint-only",
        command: &[],
        environment: &[],
        expected: &[],
    },
];

/// The container service every [`OUTPUT_ROWS`] row is deployed to, and the Region
/// it lives in.
const OUTPUT_SERVICE: &str = "log-output";
/// See [`OUTPUT_SERVICE`].
const OUTPUT_REGION: &str = "us-east-1";

/// The `containers` map of a deployment declaring every row of `rows`.
fn output_containers(rows: &[OutputRow]) -> Value {
    let mut containers = json!({});
    for row in rows {
        let mut container = json!({"image": "public.ecr.aws/alpine:3"});
        if !row.command.is_empty() {
            container["command"] = json!(row.command);
        }
        if !row.environment.is_empty() {
            let mut environment = json!({});
            for (name, value) in row.environment {
                environment[*name] = json!(value);
            }
            container["environment"] = environment;
        }
        containers[row.container] = container;
    }
    containers
}

/// The `message` of each event of `answered`, in the order the answer reports them.
fn messages(case: &str, answered: &Value) -> Vec<String> {
    answered["logEvents"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: expected a logEvents list, got {answered:?}"))
        .iter()
        .map(|event| {
            event["message"]
                .as_str()
                .unwrap_or("<no message>")
                .to_string()
        })
        .collect()
}

/// Stand the service of [`OUTPUT_ROWS`] up and wait for its deployment to become
/// the current one, so every container it declares has run.
async fn deploy_output_service(emulator: &Emulator) {
    emulator
        .create(
            OUTPUT_REGION,
            json!({
                "serviceName": OUTPUT_SERVICE,
                "power": "nano",
                "scale": 1,
                "deployment": {"containers": output_containers(OUTPUT_ROWS)},
            }),
        )
        .await;
    wait_for_current_deployment(emulator, OUTPUT_REGION, OUTPUT_SERVICE, 1).await;
}

/// RULE: a log event is a LINE the container wrote on standard output, so the log
/// of a container reports exactly the lines its deployment's launch command
/// produces with that deployment's environment — and nothing for a container that
/// declares no command or names a program this emulator performs nothing of.
#[tokio::test]
async fn a_containers_log_reports_the_lines_its_launch_command_wrote() {
    let emulator = Emulator::new();
    deploy_output_service(&emulator).await;

    for row in OUTPUT_ROWS {
        let case = row.case;
        let (status, answered) = emulator
            .log(OUTPUT_REGION, OUTPUT_SERVICE, row.container, json!({}))
            .await;
        assert_eq!(
            status, 200,
            "case {case}: expected HTTP 200, got {status} {answered:?}"
        );
        assert_eq!(
            messages(case, &answered),
            row.expected
                .iter()
                .map(|line| (*line).to_string())
                .collect::<Vec<String>>(),
            "case {case}: expected the lines the launch command wrote, got {answered:?}"
        );
        // "If your results are paginated, the response will return a next page
        // token": a page that reported events names where the ones after them
        // start, so a caller picks up whatever the container writes next, while a
        // page that reported none has nothing to continue from.
        let token = answered["nextPageToken"].as_str().map(str::to_string);
        assert_eq!(
            token.is_some(),
            !row.expected.is_empty(),
            "case {case}: expected a next page token exactly when the page reported an event, \
             got {answered:?}"
        );
        // The token resumes THIS container's log: everything it holds was already
        // reported, so the page it opens carries no event — and nothing to
        // continue from.
        if let Some(token) = token {
            let (status, beyond) = emulator
                .log(
                    OUTPUT_REGION,
                    OUTPUT_SERVICE,
                    row.container,
                    json!({"pageToken": token}),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case}: expected the reported token to be served, got {status} {beyond:?}"
            );
            assert_eq!(
                messages(case, &beyond),
                Vec::<String>::new(),
                "case {case}: expected no event after the whole log, got {beyond:?}"
            );
            assert!(
                beyond["nextPageToken"].is_null(),
                "case {case}: a page that reported no event names no next page, got {beyond:?}"
            );
        }

        // Every event carries the instant the container was launched, which is a
        // real instant of this run rather than an absent member.
        for event in answered["logEvents"]
            .as_array()
            .unwrap_or(&Vec::new())
            .iter()
        {
            assert!(
                event["createdAt"].as_f64().is_some_and(|at| at > 0.0),
                "case {case}: expected every event to carry when it was written, got {event:?}"
            );
        }

        // The read is a report: a second one answers the same events.
        let (_, again) = emulator
            .log(OUTPUT_REGION, OUTPUT_SERVICE, row.container, json!({}))
            .await;
        assert_eq!(
            messages(case, &again),
            messages(case, &answered),
            "case {case}: expected a repeated read to answer the same log"
        );
    }
}

/// The container whose log the filter cases below select among, and the lines it
/// writes: one carrying both published example terms, one carrying only the first,
/// and one carrying neither.
const FILTER_CONTAINER: &str = "filtered";
/// See [`FILTER_CONTAINER`].
const FILTER_ROW: OutputRow = OutputRow {
    case: "a container writing three distinguishable lines",
    container: FILTER_CONTAINER,
    command: &[
        "/bin/sh",
        "-c",
        "echo ERROR Exception $TAG; echo ERROR only $TAG; echo all is well",
    ],
    environment: &[("TAG", "t1")],
    expected: &[
        "ERROR Exception t1",
        "ERROR only t1",
        "all is well",
    ],
};

/// RULE: `filterPattern` selects among the events the log holds, in each of the
/// forms its own documentation publishes — every event for the empty pattern, the
/// events containing a bare term, the events NOT containing a `-` term, the events
/// containing every bare term of a pattern naming two, and the events containing at
/// least one `?` term.
#[tokio::test]
async fn a_filter_pattern_selects_among_the_lines_the_container_wrote() {
    let emulator = Emulator::new();
    emulator
        .create(
            OUTPUT_REGION,
            json!({
                "serviceName": "log-filter",
                "power": "nano",
                "scale": 1,
                "deployment": {"containers": output_containers(&[FILTER_ROW])},
            }),
        )
        .await;
    wait_for_current_deployment(&emulator, OUTPUT_REGION, "log-filter", 1).await;

    // (case, filterPattern, the messages it must select) — the five forms the
    // modelled `filterPattern` documentation publishes, a term no line carries,
    // and a term only the environment-filled part of a line carries.
    let cases: &[(&str, &str, &[&str])] = &[
        ("the empty pattern returns all log events", "", FILTER_ROW.expected),
        (
            "a bare term returns the events containing it",
            "ERROR",
            &["ERROR Exception t1", "ERROR only t1"],
        ),
        (
            "a -term excludes the events containing it",
            "-ERROR",
            &["all is well"],
        ),
        (
            "two bare terms return the events containing both",
            "ERROR Exception",
            &["ERROR Exception t1"],
        ),
        (
            "?terms return the events containing either",
            "?Exception ?well",
            &["ERROR Exception t1", "all is well"],
        ),
        ("a term no line carries selects nothing", "Timeout", &[]),
        (
            "a term whose first character is multi-byte",
            "é",
            &[],
        ),
        (
            "an excluded term whose first character is multi-byte",
            "-é",
            FILTER_ROW.expected,
        ),
        (
            "a term the environment filled in selects the lines carrying it",
            "t1",
            &["ERROR Exception t1", "ERROR only t1"],
        ),
    ];

    for (case, pattern, expected) in cases {
        let (status, answered) = emulator
            .log(
                OUTPUT_REGION,
                "log-filter",
                FILTER_CONTAINER,
                json!({"filterPattern": pattern}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case}: expected HTTP 200, got {status} {answered:?}"
        );
        assert_eq!(
            messages(case, &answered),
            expected
                .iter()
                .map(|line| (*line).to_string())
                .collect::<Vec<String>>(),
            "case {case}: expected the events the pattern {pattern:?} selects, got {answered:?}"
        );
    }
}

/// RULE: the interval selects by WHEN the line was written, so an interval that
/// holds the instant the container was launched reports its lines and one entirely
/// before or after it reports none.
#[tokio::test]
async fn an_interval_selects_the_lines_written_inside_it() {
    let emulator = Emulator::new();
    deploy_output_service(&emulator).await;

    let (_, answered) = emulator
        .log(OUTPUT_REGION, OUTPUT_SERVICE, "printer", json!({}))
        .await;
    let written_at = answered["logEvents"][0]["createdAt"]
        .as_f64()
        .unwrap_or_else(|| panic!("case reading the launch instant: got {answered:?}"));
    #[allow(clippy::cast_possible_truncation)]
    let written_at = written_at as i64;

    // (case, startTime, endTime, whether the line is reported) — an interval
    // around the launch, one open at each end, one entirely before it and one
    // entirely after it.
    let cases: &[(&str, Option<i64>, Option<i64>, bool)] = &[
        (
            "an interval holding the launch instant",
            Some(written_at - 60),
            Some(written_at + 60),
            true,
        ),
        (
            "an interval open at its end",
            Some(written_at - 60),
            None,
            true,
        ),
        (
            "an interval open at its start",
            None,
            Some(written_at + 60),
            true,
        ),
        (
            "an interval entirely before the launch",
            Some(written_at - 86_400),
            Some(written_at - 60),
            false,
        ),
        (
            "an interval entirely after the launch",
            Some(written_at + 60),
            Some(written_at + 86_400),
            false,
        ),
    ];

    for (case, start, end, reported) in cases {
        let mut body = json!({});
        if let Some(start) = start {
            body["startTime"] = json!(start);
        }
        if let Some(end) = end {
            body["endTime"] = json!(end);
        }
        let (status, answered) = emulator
            .log(OUTPUT_REGION, OUTPUT_SERVICE, "printer", body)
            .await;
        assert_eq!(
            status, 200,
            "case {case}: expected HTTP 200, got {status} {answered:?}"
        );
        let want: Vec<String> = if *reported {
            vec!["printed9f2c4a".to_string()]
        } else {
            Vec::new()
        };
        assert_eq!(
            messages(case, &answered),
            want,
            "case {case}: expected the interval to select {} event(s), got {answered:?}",
            want.len()
        );
    }
}

/// RULE (containment, the other half of the rule above): the command is READ in
/// this process and nothing of the HOST is reachable through it — no host file,
/// no host environment variable, no host program and no network — so a command
/// that names one of those writes nothing from the host, while the commands
/// beside it in the same program still write their own lines.
#[tokio::test]
async fn nothing_of_the_host_is_reachable_from_a_containers_command() {
    let emulator = Emulator::new();
    let service = "log-contained";

    // (container, command, the messages its log must report) — one row per host
    // primitive a command could try to reach: a host file read, a host
    // environment variable, a host program by path, a network fetch, and a write
    // to a host path. Each row ends by writing a line of its own, so a row that
    // reported nothing because the whole program was abandoned is told apart from
    // one that reported nothing because the host is unreachable.
    const MARKER: &str = "still-here";
    let rows: &[(&str, Vec<&str>, Vec<&str>)] = &[
        (
            "host-file",
            vec!["/bin/sh", "-c", "cat /etc/passwd; echo still-here"],
            vec![MARKER],
        ),
        (
            "host-environment",
            vec![
                "/bin/sh",
                "-c",
                "echo [$HOME$PATH$AWS_SECRET_ACCESS_KEY]; echo still-here",
            ],
            vec!["[]", MARKER],
        ),
        (
            "host-program",
            vec!["/usr/bin/python3", "-c", "print('reached')"],
            vec![],
        ),
        (
            "network",
            vec![
                "/bin/sh",
                "-c",
                "curl http://169.254.169.254/latest/meta-data/; echo still-here",
            ],
            vec![MARKER],
        ),
        (
            "host-write",
            vec![
                "/bin/sh",
                "-c",
                "echo secret > /tmp/container-log-probe; cat /tmp/container-log-probe",
            ],
            vec!["secret"],
        ),
    ];

    let mut containers = json!({});
    for (name, command, _) in rows {
        containers[*name] = json!({
            "image": "public.ecr.aws/alpine:3",
            "command": command,
        });
    }
    emulator
        .create(
            OUTPUT_REGION,
            json!({
                "serviceName": service,
                "power": "nano",
                "scale": 1,
                "deployment": {"containers": containers},
            }),
        )
        .await;
    wait_for_current_deployment(&emulator, OUTPUT_REGION, service, 1).await;

    for (name, _, expected) in rows {
        let case = format!("a command reaching for {name}");
        let (status, answered) = emulator.log(OUTPUT_REGION, service, name, json!({})).await;
        assert_eq!(
            status, 200,
            "case {case}: expected HTTP 200, got {status} {answered:?}"
        );
        assert_eq!(
            messages(&case, &answered),
            expected
                .iter()
                .map(|line| (*line).to_string())
                .collect::<Vec<String>>(),
            "case {case}: expected nothing of the host in the log, got {answered:?}"
        );
    }
}

/// RULE: the containers of a SUPERSEDED deployment previously ran, so each keeps
/// reporting the lines it wrote — a later deployment's container reports its own,
/// and neither reports the other's.
#[tokio::test]
async fn each_deployments_container_reports_its_own_lines() {
    let emulator = Emulator::new();
    let service = "log-history";
    let first = OutputRow {
        case: "the container of the first deployment",
        container: "first-app",
        command: &["/bin/sh", "-c", "echo $WHICH deployment"],
        environment: &[("WHICH", "first")],
        expected: &["first deployment"],
    };
    let second = OutputRow {
        case: "the container of the second deployment",
        container: "second-app",
        command: &["/bin/sh", "-c", "echo $WHICH deployment"],
        environment: &[("WHICH", "second")],
        expected: &["second deployment"],
    };
    emulator
        .create(
            OUTPUT_REGION,
            json!({
                "serviceName": service,
                "power": "nano",
                "scale": 1,
                "deployment": {"containers": output_containers(&[first])},
            }),
        )
        .await;
    wait_for_current_deployment(&emulator, OUTPUT_REGION, service, 1).await;
    emulator
        .ok(
            OUTPUT_REGION,
            "CreateContainerServiceDeployment",
            json!({"serviceName": service, "containers": output_containers(&[second])}),
            200,
        )
        .await;
    wait_for_current_deployment(&emulator, OUTPUT_REGION, service, 2).await;

    for row in [first, second] {
        let (status, answered) = emulator
            .log(OUTPUT_REGION, service, row.container, json!({}))
            .await;
        assert_eq!(
            status, 200,
            "case {}: expected HTTP 200, got {status} {answered:?}",
            row.case
        );
        assert_eq!(
            messages(row.case, &answered),
            row.expected
                .iter()
                .map(|line| (*line).to_string())
                .collect::<Vec<String>>(),
            "case {}: expected the lines that container wrote, got {answered:?}",
            row.case
        );
    }
}

// ---------------------------------------------------------------------------
// Walking a log that is longer than one page
// ---------------------------------------------------------------------------

/// One container whose launch command writes a known number of lines, so the walk
/// over its log crosses a chosen number of page boundaries.
///
/// The rows differ along what the paging rule generalises over: how many lines
/// there are to report next to the size of one page — fewer than one page,
/// one short of it, exactly it, one past it, and the most lines the store keeps
/// for one container.
#[derive(Debug, Clone, Copy)]
struct PagingRow {
    case: &'static str,
    container: &'static str,
    /// How many lines the container writes.
    lines: usize,
}

/// The table of line counts, written against the page size the store serves
/// ([`MAX_CONTAINER_LOG_EVENTS_PER_PAGE`]) and the per-container ceiling it keeps
/// ([`MAX_CONTAINER_LOG_LINES`]).
const PAGING_ROWS: &[PagingRow] = &[
    PagingRow {
        case: "one line, far inside one page",
        container: "paged-one",
        lines: 1,
    },
    PagingRow {
        case: "one line short of a full page",
        container: "paged-short",
        lines: MAX_CONTAINER_LOG_EVENTS_PER_PAGE - 1,
    },
    PagingRow {
        case: "exactly one full page",
        container: "paged-exact",
        lines: MAX_CONTAINER_LOG_EVENTS_PER_PAGE,
    },
    PagingRow {
        case: "one line past a full page",
        container: "paged-over",
        lines: MAX_CONTAINER_LOG_EVENTS_PER_PAGE + 1,
    },
    PagingRow {
        case: "every line the store keeps for one container",
        container: "paged-full",
        lines: MAX_CONTAINER_LOG_LINES,
    },
];

/// The container service the paging rows are deployed to.
const PAGING_SERVICE: &str = "log-paged";

impl PagingRow {
    /// The lines this row's container writes: the integers `1..=lines`, one per
    /// line, which its launch command prints.
    fn expected(self) -> Vec<String> {
        (1..=self.lines).map(|line| line.to_string()).collect()
    }
}

/// RULE: a log read reports one PAGE of the events it selected — at most
/// [`MAX_CONTAINER_LOG_EVENTS_PER_PAGE`] of them — and names where the events
/// after them start, so following the reported `nextPageToken` walks the whole log
/// exactly once, in order, however many pages it takes; the page that reports no
/// event ends the walk and names no next page.
#[tokio::test]
async fn a_log_is_walked_one_page_at_a_time_by_the_token_each_page_reports() {
    let emulator = Emulator::new();
    let mut containers = json!({});
    for row in PAGING_ROWS {
        containers[row.container] = json!({
            "image": "public.ecr.aws/alpine:3",
            // `seq` prints the integers of a range, one per line.
            "command": ["/bin/sh", "-c", format!("seq 1 {}", row.lines)],
        });
    }
    emulator
        .create(
            OUTPUT_REGION,
            json!({
                "serviceName": PAGING_SERVICE,
                "power": "nano",
                "scale": 1,
                "deployment": {"containers": containers},
            }),
        )
        .await;
    wait_for_current_deployment(&emulator, OUTPUT_REGION, PAGING_SERVICE, 1).await;

    for row in PAGING_ROWS {
        let case = row.case;
        let expected = row.expected();
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0usize;
        loop {
            let body = match &token {
                Some(token) => json!({"pageToken": token}),
                None => json!({}),
            };
            let (status, answered) = emulator
                .log(OUTPUT_REGION, PAGING_SERVICE, row.container, body)
                .await;
            assert_eq!(
                status, 200,
                "case {case}: expected HTTP 200, got {status} {answered:?}"
            );
            let page = messages(case, &answered);
            assert!(
                page.len() <= MAX_CONTAINER_LOG_EVENTS_PER_PAGE,
                "case {case}: expected at most {MAX_CONTAINER_LOG_EVENTS_PER_PAGE} events in one \
                 page, got {}",
                page.len()
            );
            seen.extend(page.iter().cloned());
            pages = pages.saturating_add(1);
            match answered["nextPageToken"].as_str() {
                None => {
                    assert!(
                        page.is_empty(),
                        "case {case}: a page that reported events names where the next ones \
                         start, got {answered:?}"
                    );
                    break;
                }
                Some(next) => {
                    assert!(
                        !page.is_empty(),
                        "case {case}: a page that reported no event names no next page, got \
                         {answered:?}"
                    );
                    token = Some(next.to_string());
                }
            }
            assert!(
                pages <= expected.len().saturating_add(2),
                "case {case}: expected the walk to end, got {pages} page(s) for {} line(s)",
                expected.len()
            );
        }
        assert_eq!(
            seen, expected,
            "case {case}: expected every line the container wrote, once and in order, got \
             {seen:?}"
        );
        // One page per [`MAX_CONTAINER_LOG_EVENTS_PER_PAGE`] events, and the page
        // that reported none and ended the walk.
        let want = expected
            .len()
            .div_ceil(MAX_CONTAINER_LOG_EVENTS_PER_PAGE)
            .saturating_add(1);
        assert_eq!(
            pages, want,
            "case {case}: expected {want} page(s) for {} line(s), got {pages}",
            expected.len()
        );
    }
}

/// RULE (the paging table's own source): every line count in the table is one the
/// store keeps for a container ([`MAX_CONTAINER_LOG_LINES`]), so each row's log
/// holds the lines it writes and the walk above is over the whole of them.
#[tokio::test]
async fn the_paging_rows_are_inside_the_stores_own_ceiling() {
    for row in PAGING_ROWS {
        assert!(
            (1..=MAX_CONTAINER_LOG_LINES).contains(&row.lines),
            "case {}: expected a line count the store keeps (1..={MAX_CONTAINER_LOG_LINES}), got \
             {}",
            row.case,
            row.lines
        );
    }
}
