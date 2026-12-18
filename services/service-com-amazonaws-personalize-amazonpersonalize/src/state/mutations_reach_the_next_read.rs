// SPDX-License-Identifier: CC0-1.0

//! What a mutation this service accepts leaves behind for the read that follows it.
//!
//! RULE: a mutation Amazon Personalize accepts is applied to the stored resource before it
//! answers, so the next read of that resource serves the mutated state and nothing else —
//! a deleted solution and every version of it stop resolving and are refused as absent, a
//! solution version whose creation was stopped reports the stopped status for ever, and an
//! updated solution reports both the configuration the update submitted and a summary of
//! that update.
//!
//! Every case drives the production `MultiServiceRouter` with a buffered awsJson1_1
//! request (`POST /`, `X-Amz-Target: AmazonPersonalize.<Operation>`), so what is asserted
//! is what a signing AWS client would see — routing, deserialization, constraint
//! validation, the handler and serialization included.
//!
//! The tables below are rows of the class the rule generalises over: which mutation was
//! accepted, how many resources it reached, whether the version it names was created under
//! a name of its own or a generated id, what the solution's configuration held before the
//! mutation, and how many times the mutation was repeated.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The region the test's SigV4 credential scope names; every minted ARN is scoped to it.
const REGION: &str = "us-east-1";

/// A recipe the service publishes, so a solution is created for a recipe that exists.
/// Source: the recipe ARNs `CreateSolution` resolves `recipeArn` against
/// ([`super::pipeline::RECIPES`]).
const RECIPE: &str = "arn:aws:personalize:::recipe/aws-user-personalization";

/// The terminal status of a create in this emulator, and of an accepted update.
const STATUS_ACTIVE: &str = "ACTIVE";

/// The terminal status of a solution version whose creation was stopped. Written out here
/// rather than read from [`super::STATUS_CREATE_STOPPED`]: a test that asserted the
/// handler's own constant would pass whatever that constant said. Source:
/// `smithy_query(query="doc", shape="SolutionVersion", member="status")`, which lists
/// `CREATE STOPPED` among the states a solution version can be in.
const STATUS_CREATE_STOPPED: &str = "CREATE STOPPED";

/// The Avro document a dataset schema of the Interactions type is written with: exactly
/// the fields that type requires ([`super::REQUIRED_SCHEMA_FIELDS`]), in the Avro JSON
/// form `CreateSchema` documents.
const INTERACTIONS_SCHEMA: &str = r#"{"type":"record","name":"Interactions",
     "namespace":"com.amazonaws.personalize.schema",
     "fields":[{"name":"USER_ID","type":"string"},{"name":"ITEM_ID","type":"string"},
               {"name":"TIMESTAMP","type":"long"}],"version":"1.0"}"#;

/// One emulator over one shared engine, driven through the same `dispatch` the served
/// socket path uses.
///
/// The Amazon Personalize Events data plane is mounted beside the control plane, because a
/// dataset group holds the records a solution is fitted to and one way they arrive is the
/// stream an event tracker takes ([`super::holds_records`]).
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The suite drives unsigned requests, so signature verification is off; the
        // `Authorization` header below is still what routes the request and names the
        // region, exactly as a signed client's would.
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            ::service_com_amazonaws_personalizeevents_amazonpersonalizeevents::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router }
    }

    /// One ingestion call (`POST <route>` on the `personalize-events` endpoint, which is
    /// signed for the same name and told apart by its path).
    async fn ingest(&self, route: &str, body: Value) -> (u16, Value) {
        let host = format!("personalize-events.{REGION}.amazonaws.com");
        let request = ::http::Request::builder()
            .method("POST")
            .uri(route)
            .header("host", host)
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}\
                     /personalize/aws4_request, SignedHeaders=host, Signature=0"
                ),
            )
            .body(::bytes::Bytes::from(
                ::serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            ::serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Call `operation` with `body`, returning the HTTP status and the parsed response.
    async fn call(&self, operation: &str, body: Value) -> (u16, Value) {
        let request = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("AmazonPersonalize.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}\
                     /personalize/aws4_request, SignedHeaders=host, Signature=0"
                ),
            )
            .body(::bytes::Bytes::from(
                ::serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            ::serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, parsed)
    }
}

/// The `__type` discriminator an awsJson error body carries, or `""`.
fn error_code(body: &Value) -> &str {
    body.get("__type").and_then(Value::as_str).unwrap_or("")
}

/// The `message` an awsJson error body carries, or `""`.
fn error_message(body: &Value) -> &str {
    body.get("message").and_then(Value::as_str).unwrap_or("")
}

/// What a lookup of a SOLUTION that resolves to nothing answers. Written out here rather
/// than read from [`super::resource_not_found_message`] for the reason above.
fn solution_not_found_message(arn: &str) -> String {
    format!("The given solution does not exist: {arn}")
}

/// The same, for a lookup of a solution VERSION, which Amazon Personalize words
/// Arn-generically.
fn version_not_found_message(arn: &str) -> String {
    format!("Resource Arn {arn} does not exist.")
}

/// Assert `operation` answered 200, and return the body it answered with.
async fn ok(emulator: &Emulator, operation: &str, body: Value, case: &str) -> Value {
    let (status, answered) = emulator.call(operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to answer 200, got {status} {answered:?}"
    );
    answered
}

/// Create a dataset group HOLDING RECORDS and return its ARN.
///
/// A solution is fitted to the records of its dataset group, so a group nothing has been
/// loaded into takes no solution at all ([`super::holds_records`]). This suite is about
/// what a mutation leaves behind rather than about that precondition, so each group is
/// given records the way a group with no object storage can be: an Interactions dataset
/// and an event tracker, with one interaction streamed in through it.
async fn create_group(emulator: &Emulator, name: &str, case: &str) -> String {
    let body = ok(emulator, "CreateDatasetGroup", json!({"name": name}), case).await;
    let group = body["datasetGroupArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a datasetGroupArn, got {body:?}"))
        .to_string();

    let schema = ok(
        emulator,
        "CreateSchema",
        json!({"name": format!("{name}-schema"), "schema": INTERACTIONS_SCHEMA}),
        case,
    )
    .await["schemaArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a schemaArn"))
        .to_string();
    ok(
        emulator,
        "CreateDataset",
        json!({
            "name": format!("{name}-interactions"),
            "datasetGroupArn": group,
            "datasetType": "Interactions",
            "schemaArn": schema,
        }),
        case,
    )
    .await;
    let tracking_id = ok(
        emulator,
        "CreateEventTracker",
        json!({"name": format!("{name}-tracker"), "datasetGroupArn": group}),
        case,
    )
    .await["trackingId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a trackingId"))
        .to_string();
    let (status, answered) = emulator
        .ingest(
            "/events",
            json!({
                "trackingId": tracking_id,
                "sessionId": "session-1",
                "userId": "user-1",
                "eventList": [{"eventType": "click", "sentAt": 1_764_000_000.0, "itemId": "item-1"}],
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutEvents to answer 200, got {status} {answered:?}"
    );

    group
}

/// Create a solution in `group_arn`, optionally with `solution_config`, and return its ARN.
async fn create_solution(
    emulator: &Emulator,
    group_arn: &str,
    name: &str,
    solution_config: Option<Value>,
    case: &str,
) -> String {
    let mut request = json!({
        "name": name,
        "datasetGroupArn": group_arn,
        "recipeArn": RECIPE,
    });
    if let Some(config) = solution_config {
        request["solutionConfig"] = config;
    }
    let body = ok(emulator, "CreateSolution", request, case).await;
    body["solutionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a solutionArn, got {body:?}"))
        .to_string()
}

/// Create a version of `solution_arn`, under `name` when the row gives one, and return its
/// ARN.
async fn create_version(
    emulator: &Emulator,
    solution_arn: &str,
    name: Option<&str>,
    case: &str,
) -> String {
    let mut request = json!({"solutionArn": solution_arn});
    if let Some(name) = name {
        request["name"] = json!(name);
    }
    let body = ok(emulator, "CreateSolutionVersion", request, case).await;
    body["solutionVersionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a solutionVersionArn, got {body:?}"))
        .to_string()
}

/// Assert a read of `arn` through `operation` is refused as absent with exactly `message`.
async fn assert_absent(
    emulator: &Emulator,
    operation: &str,
    member: &str,
    arn: &str,
    message: &str,
    case: &str,
) {
    let (status, body) = emulator.call(operation, json!({ member: arn })).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected {operation} to answer HTTP 400 once the resource is gone, got \
         {status} {body:?}"
    );
    let code = error_code(&body);
    assert!(
        code.contains("ResourceNotFoundException"),
        "case {case:?}: expected {operation} to answer ResourceNotFoundException, got {code:?} in \
         {body:?}"
    );
    let answered = error_message(&body);
    assert_eq!(
        answered, message,
        "case {case:?}: expected {operation} to answer {message:?}, got {answered:?}"
    );
}

/// One row of the delete table: how many versions the deleted solution had created, and
/// whether each was named by the request or by a generated id.
struct DeleteRow {
    case: &'static str,
    versions: &'static [Option<&'static str>],
}

/// RULE: `DeleteSolution` "deletes all versions of a solution and the Solution object
/// itself", so after it both the solution and every one of its versions resolve to
/// nothing, while every solution it did not name is left exactly as it was.
#[tokio::test]
async fn a_deleted_solution_takes_its_versions_out_of_every_later_read() {
    let rows: &[DeleteRow] = &[
        DeleteRow {
            case: "a solution nobody trained",
            versions: &[],
        },
        DeleteRow {
            case: "a solution with one generated-id version",
            versions: &[None],
        },
        DeleteRow {
            case: "a solution with one named version",
            versions: &[Some("named-version")],
        },
        DeleteRow {
            case: "a solution with three versions, named and generated",
            versions: &[None, Some("second-version"), None],
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let group = create_group(&emulator, &format!("delete-dsg-{index}"), case).await;
        let doomed = create_solution(
            &emulator,
            &group,
            &format!("doomed-solution-{index}"),
            None,
            case,
        )
        .await;
        let mut doomed_versions: Vec<String> = Vec::new();
        for name in row.versions {
            doomed_versions.push(create_version(&emulator, &doomed, *name, case).await);
        }
        // A SECOND solution in the same group, with a version of its own: the delete must
        // reach what it named and nothing beside it.
        let spared = create_solution(
            &emulator,
            &group,
            &format!("spared-solution-{index}"),
            None,
            case,
        )
        .await;
        let spared_version = create_version(&emulator, &spared, None, case).await;

        ok(
            &emulator,
            "DeleteSolution",
            json!({ "solutionArn": doomed }),
            case,
        )
        .await;

        assert_absent(
            &emulator,
            "DescribeSolution",
            "solutionArn",
            &doomed,
            &solution_not_found_message(&doomed),
            case,
        )
        .await;
        // The solution is addressed by the same ARN by every operation that resolves one,
        // so the listing narrowed to it refuses as well.
        assert_absent(
            &emulator,
            "ListSolutionVersions",
            "solutionArn",
            &doomed,
            &solution_not_found_message(&doomed),
            case,
        )
        .await;
        for version in &doomed_versions {
            assert_absent(
                &emulator,
                "DescribeSolutionVersion",
                "solutionVersionArn",
                version,
                &version_not_found_message(version),
                case,
            )
            .await;
        }

        // The solution the delete did not name, and its version, are still served.
        let body = ok(
            &emulator,
            "DescribeSolution",
            json!({ "solutionArn": spared }),
            case,
        )
        .await;
        assert_eq!(
            body["solution"]["solutionArn"].as_str(),
            Some(spared.as_str()),
            "case {case:?}: expected the solution the delete did not name to be served, got \
             {body:?}"
        );
        let body = ok(
            &emulator,
            "DescribeSolutionVersion",
            json!({ "solutionVersionArn": spared_version }),
            case,
        )
        .await;
        assert_eq!(
            body["solutionVersion"]["solutionVersionArn"].as_str(),
            Some(spared_version.as_str()),
            "case {case:?}: expected the spared solution's version to be served, got {body:?}"
        );
    }
}

/// RULE: a solution that does not exist cannot be deleted — the delete is refused as absent
/// in the same wording a read of it is, and a delete of one that does exist is idempotent in
/// its effect: the second call finds nothing left to remove.
#[tokio::test]
async fn deleting_a_solution_that_is_already_gone_is_refused_as_absent() {
    let emulator = Emulator::new();
    let case = "a solution deleted twice";
    let group = create_group(&emulator, "delete-twice-dsg", case).await;
    let solution = create_solution(&emulator, &group, "delete-twice", None, case).await;
    create_version(&emulator, &solution, None, case).await;

    ok(
        &emulator,
        "DeleteSolution",
        json!({ "solutionArn": solution }),
        case,
    )
    .await;
    assert_absent(
        &emulator,
        "DeleteSolution",
        "solutionArn",
        &solution,
        &solution_not_found_message(&solution),
        case,
    )
    .await;
}

/// One row of the stop table: the name the version was created under (or none, for a
/// generated id), the configuration its solution was created with, and how many times the
/// creation was asked to stop.
struct StopRow {
    case: &'static str,
    version_name: Option<&'static str>,
    solution_config: Option<Value>,
    stops: usize,
}

/// The `eventsConfig` a row configures its solution with, which is what a read of the
/// solution and of its versions must report back.
fn events_config(event_type: &str, weight: f64) -> Value {
    json!({
        "eventParametersList": [
            {"eventType": event_type, "eventValueThreshold": 1.0, "weight": weight},
        ],
    })
}

/// RULE: `StopSolutionVersionCreation` ends the creation of the version it names — "you
/// cannot resume creating a solution version once it has been stopped" — so every later
/// read of that version reports `CREATE STOPPED`, under the name and configuration the
/// version already had, and its solution is left as it was.
#[tokio::test]
async fn a_stopped_solution_version_reports_the_stopped_status_on_every_later_read() {
    let rows: &[StopRow] = &[
        StopRow {
            case: "a named version of a solution with no configuration",
            version_name: Some("stopped-version"),
            solution_config: None,
            stops: 1,
        },
        StopRow {
            case: "a generated-id version of a solution with no configuration",
            version_name: None,
            solution_config: None,
            stops: 1,
        },
        StopRow {
            case: "a version of a solution configured with an events config",
            version_name: Some("stopped-configured"),
            solution_config: Some(json!({"eventsConfig": events_config("click", 0.5)})),
            stops: 1,
        },
        StopRow {
            case: "a version asked to stop twice",
            version_name: Some("stopped-twice"),
            solution_config: None,
            stops: 2,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let group = create_group(&emulator, &format!("stop-dsg-{index}"), case).await;
        let solution_name = format!("stop-solution-{index}");
        let solution = create_solution(
            &emulator,
            &group,
            &solution_name,
            row.solution_config.clone(),
            case,
        )
        .await;
        let version = create_version(&emulator, &solution, row.version_name, case).await;
        // The version's identity INSIDE its solution: the tail its ARN carries after the
        // `solution/` resource prefix, which is the solution's name and the version's own
        // segment joined by `/`.
        let expected_name = version
            .split_once(":solution/")
            .map(|(_, identity)| identity.to_string())
            .unwrap_or_else(|| panic!("case {case:?}: expected a solution/ ARN, got {version:?}"));
        // The configuration a read of the version reports: the solution's own, which is an
        // empty object for a solution created without one.
        let expected_config = row
            .solution_config
            .clone()
            .unwrap_or_else(|| json!({}));

        for stop in 0..row.stops {
            let case = format!("{case} (stop {})", stop + 1);
            ok(
                &emulator,
                "StopSolutionVersionCreation",
                json!({ "solutionVersionArn": version }),
                &case,
            )
            .await;

            let body = ok(
                &emulator,
                "DescribeSolutionVersion",
                json!({ "solutionVersionArn": version }),
                &case,
            )
            .await;
            let reported = &body["solutionVersion"];
            assert_eq!(
                reported["status"].as_str(),
                Some(STATUS_CREATE_STOPPED),
                "case {case:?}: expected the stopped version to report \
                 {STATUS_CREATE_STOPPED:?}, got {body:?}"
            );
            assert_eq!(
                reported["name"].as_str(),
                Some(expected_name.as_str()),
                "case {case:?}: expected the version to report the name {expected_name:?}, got \
                 {body:?}"
            );
            assert_eq!(
                reported["solutionConfig"], expected_config,
                "case {case:?}: expected the version to report the solution configuration \
                 {expected_config:?}, got {body:?}"
            );

            // The listing of the solution's versions agrees with the read of the version.
            let body = ok(
                &emulator,
                "ListSolutionVersions",
                json!({ "solutionArn": solution }),
                &case,
            )
            .await;
            let listed = body["solutionVersions"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: expected a version list, got {body:?}"));
            let statuses: Vec<Option<&str>> = listed
                .iter()
                .map(|summary| summary["status"].as_str())
                .collect();
            assert_eq!(
                statuses,
                vec![Some(STATUS_CREATE_STOPPED)],
                "case {case:?}: expected the listing to report the stopped version, got {body:?}"
            );

            // The SOLUTION is untouched: the stop reached the version it named.
            let body = ok(
                &emulator,
                "DescribeSolution",
                json!({ "solutionArn": solution }),
                &case,
            )
            .await;
            assert_eq!(
                body["solution"]["status"].as_str(),
                Some(STATUS_ACTIVE),
                "case {case:?}: expected the solution to stay {STATUS_ACTIVE:?}, got {body:?}"
            );
        }

        // A stopped version holds no trained model, so nothing may be deployed from it.
        let (status, body) = emulator
            .call(
                "CreateCampaign",
                json!({"name": format!("from-stopped-{index}"), "solutionVersionArn": version}),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a campaign deploying a stopped version to be refused, got \
             {status} {body:?}"
        );
    }
}

/// RULE: a stop of a version that does not exist is refused as absent, in the wording every
/// lookup of a solution version words the class with.
#[tokio::test]
async fn stopping_a_solution_version_that_does_not_exist_is_refused_as_absent() {
    let emulator = Emulator::new();
    let case = "a version no solution ever minted";
    let group = create_group(&emulator, "stop-absent-dsg", case).await;
    let solution = create_solution(&emulator, &group, "stop-absent", None, case).await;
    let absent = format!("{solution}/0000002a");
    assert_absent(
        &emulator,
        "StopSolutionVersionCreation",
        "solutionVersionArn",
        &absent,
        &version_not_found_message(&absent),
        case,
    )
    .await;
}

/// Read `arn` back and return the `solutionVersion` the service reports for it — the whole
/// reported shape, which is a pure function of the stored record, so two reads of a version
/// nothing touched in between are equal member for member.
async fn describe_version(emulator: &Emulator, arn: &str, case: &str) -> Value {
    let body = ok(
        emulator,
        "DescribeSolutionVersion",
        json!({ "solutionVersionArn": arn }),
        case,
    )
    .await;
    body["solutionVersion"].clone()
}

/// One row of the targeted-stop table: the versions the solution is given, in creation
/// order, named by the request (`Some`) or by a generated id (`None`), and the position in
/// that list of the one version the stop names.
struct StopTargetRow {
    case: &'static str,
    versions: &'static [Option<&'static str>],
    stopped: usize,
}

/// RULE: a stop ends the creation of the ONE solution version its `solutionVersionArn`
/// names, so from then on every reader of that version reports it stopped — the read of the
/// version, the listing of its solution's versions, and the latest-version summary its
/// solution carries all agree — while every other version, of that solution and of any
/// other, is reported exactly as it was before the stop.
#[tokio::test]
async fn a_stop_reaches_only_the_version_it_names_and_every_reader_agrees() {
    let rows: &[StopTargetRow] = &[
        StopTargetRow {
            case: "the only version of a solution, created under a name of its own",
            versions: &[Some("only-version")],
            stopped: 0,
        },
        StopTargetRow {
            case: "the only version of a solution, created under a generated id",
            versions: &[None],
            stopped: 0,
        },
        StopTargetRow {
            case: "the first of three versions",
            versions: &[None, None, None],
            stopped: 0,
        },
        StopTargetRow {
            case: "the middle of three versions",
            versions: &[None, None, None],
            stopped: 1,
        },
        StopTargetRow {
            case: "the latest of three versions",
            versions: &[None, None, None],
            stopped: 2,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let group = create_group(&emulator, &format!("stop-target-dsg-{index}"), case).await;
        let solution = create_solution(
            &emulator,
            &group,
            &format!("stop-target-solution-{index}"),
            None,
            case,
        )
        .await;
        let mut versions: Vec<String> = Vec::new();
        for name in row.versions {
            versions.push(create_version(&emulator, &solution, *name, case).await);
        }
        // A SECOND solution in the same group, with a version of its own: the stop must
        // reach the version it named and nothing beside it.
        let spared_solution = create_solution(
            &emulator,
            &group,
            &format!("stop-spared-solution-{index}"),
            None,
            case,
        )
        .await;
        let spared_version = create_version(&emulator, &spared_solution, None, case).await;
        // Every version read back BEFORE the stop, so what is compared afterwards is the
        // difference this stop made rather than the shape of a fresh read.
        let read_order: Vec<&String> = versions.iter().chain([&spared_version]).collect();
        let mut before: Vec<Value> = Vec::new();
        for version in &read_order {
            let reported = describe_version(&emulator, version, case).await;
            assert_eq!(
                reported["status"].as_str(),
                Some(STATUS_ACTIVE),
                "case {case:?}: expected {version:?} to report {STATUS_ACTIVE:?} before any stop, \
                 got {reported:?}"
            );
            before.push(reported);
        }

        let target = versions[row.stopped].clone();
        ok(
            &emulator,
            "StopSolutionVersionCreation",
            json!({ "solutionVersionArn": target }),
            case,
        )
        .await;

        for (position, version) in read_order.iter().enumerate() {
            let named = **version == target;
            let reported = describe_version(&emulator, version, case).await;
            let expected = if named {
                STATUS_CREATE_STOPPED
            } else {
                STATUS_ACTIVE
            };
            assert_eq!(
                reported["status"].as_str(),
                Some(expected),
                "case {case:?}: expected {version:?} to report {expected:?} after the stop of \
                 {target:?}, got {reported:?}"
            );
            if named {
                // The stop ended this version's creation; it did not re-create it, so the
                // version keeps the identity and the creation instant it already had.
                assert_eq!(
                    reported["creationDateTime"], before[position]["creationDateTime"],
                    "case {case:?}: expected the stop to leave the version's creationDateTime \
                     alone, got {reported:?} after {before:?}",
                );
                assert_eq!(
                    reported["name"], before[position]["name"],
                    "case {case:?}: expected the stop to leave the version's name alone, got \
                     {reported:?} after {before:?}",
                );
            } else {
                assert_eq!(
                    reported, before[position],
                    "case {case:?}: expected the stop of {target:?} to leave {version:?} reported \
                     exactly as before, got {reported:?}"
                );
            }
        }

        // The listing of the solution's versions agrees, version by version, with the read
        // of each one.
        let body = ok(
            &emulator,
            "ListSolutionVersions",
            json!({ "solutionArn": solution }),
            case,
        )
        .await;
        let listed = body["solutionVersions"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a version list, got {body:?}"));
        let mut reported: Vec<(&str, &str)> = listed
            .iter()
            .map(|summary| {
                (
                    summary["solutionVersionArn"].as_str().unwrap_or_default(),
                    summary["status"].as_str().unwrap_or_default(),
                )
            })
            .collect();
        reported.sort_unstable();
        let mut expected: Vec<(&str, &str)> = versions
            .iter()
            .map(|version| {
                let status = if *version == target {
                    STATUS_CREATE_STOPPED
                } else {
                    STATUS_ACTIVE
                };
                (version.as_str(), status)
            })
            .collect();
        expected.sort_unstable();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the listing to report {expected:?}, got {body:?}"
        );

        // The solution's own `latestSolutionVersion` summary is a projection of the latest
        // version's record, so it reports the stop exactly as the read of that version does.
        let body = ok(
            &emulator,
            "DescribeSolution",
            json!({ "solutionArn": solution }),
            case,
        )
        .await;
        let newest = versions
            .last()
            .unwrap_or_else(|| panic!("case {case:?}: every row creates at least one version"));
        let latest = &body["solution"]["latestSolutionVersion"];
        assert_eq!(
            latest["solutionVersionArn"].as_str(),
            Some(newest.as_str()),
            "case {case:?}: expected the solution's latest version to be {newest:?}, got {body:?}"
        );
        let expected_latest = if *newest == target {
            STATUS_CREATE_STOPPED
        } else {
            STATUS_ACTIVE
        };
        assert_eq!(
            latest["status"].as_str(),
            Some(expected_latest),
            "case {case:?}: expected the latest version summary to report {expected_latest:?}, \
             got {body:?}"
        );
    }
}

/// One row of the update table: the configuration the solution was created with, and the
/// `UpdateSolution` request applied to it.
struct UpdateRow {
    case: &'static str,
    solution_config: Option<Value>,
    update: Value,
}

/// RULE: `UpdateSolution` applies the configuration it submits to the stored solution, so
/// the next `DescribeSolution` reports a `latestSolutionUpdate` carrying exactly that
/// submission with its own status, reports the solution's own configuration with the
/// members the update named replaced and the rest untouched, and advances the solution's
/// `lastUpdatedDateTime`.
#[tokio::test]
async fn an_updated_solution_reports_the_configuration_the_update_submitted() {
    let rows: &[UpdateRow] = &[
        UpdateRow {
            case: "an events config applied to a solution that had none",
            solution_config: None,
            update: json!({"solutionUpdateConfig": {"eventsConfig": events_config("click", 0.5)}}),
        },
        UpdateRow {
            case: "an events config replacing the one the create supplied",
            solution_config: Some(json!({"eventsConfig": events_config("click", 0.25)})),
            update: json!({"solutionUpdateConfig": {"eventsConfig": events_config("like", 1.0)}}),
        },
        UpdateRow {
            case: "automatic training turned off beside a training schedule",
            solution_config: None,
            update: json!({
                "performAutoTraining": false,
                "solutionUpdateConfig": {"autoTrainingConfig": {"schedulingExpression": "rate(7 days)"}},
            }),
        },
        UpdateRow {
            case: "automatic training turned on with both configuration members",
            solution_config: Some(json!({"eventsConfig": events_config("click", 0.25)})),
            update: json!({
                "performAutoTraining": true,
                "solutionUpdateConfig": {
                    "autoTrainingConfig": {"schedulingExpression": "rate(1 day)"},
                    "eventsConfig": events_config("purchase", 1.0),
                },
            }),
        },
        UpdateRow {
            case: "an update that names no configuration at all",
            solution_config: None,
            update: json!({"performIncrementalUpdate": false}),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let group = create_group(&emulator, &format!("update-dsg-{index}"), case).await;
        let solution = create_solution(
            &emulator,
            &group,
            &format!("update-solution-{index}"),
            row.solution_config.clone(),
            case,
        )
        .await;

        // Before the update there is nothing to summarise: "the latestSolutionUpdate field
        // is only returned" once a solution has been updated.
        let body = ok(
            &emulator,
            "DescribeSolution",
            json!({ "solutionArn": solution }),
            case,
        )
        .await;
        assert!(
            body["solution"]["latestSolutionUpdate"].is_null(),
            "case {case:?}: expected no latestSolutionUpdate before the update, got {body:?}"
        );
        let created_at = body["solution"]["lastUpdatedDateTime"].clone();

        let mut request = row.update.clone();
        request["solutionArn"] = json!(solution);
        let answered = ok(&emulator, "UpdateSolution", request, case).await;
        assert_eq!(
            answered["solutionArn"].as_str(),
            Some(solution.as_str()),
            "case {case:?}: expected the update to answer the solution's own ARN, got {answered:?}"
        );

        let body = ok(
            &emulator,
            "DescribeSolution",
            json!({ "solutionArn": solution }),
            case,
        )
        .await;
        let reported = &body["solution"];
        let update = &reported["latestSolutionUpdate"];
        assert_eq!(
            update["status"].as_str(),
            Some(STATUS_ACTIVE),
            "case {case:?}: expected the update to report {STATUS_ACTIVE:?}, got {body:?}"
        );
        // The configuration the update SUBMITTED, as submitted: an update that named none
        // submitted an empty one.
        let submitted = row
            .update
            .get("solutionUpdateConfig")
            .cloned()
            .unwrap_or_else(|| json!({}));
        assert_eq!(
            update["solutionUpdateConfig"], submitted,
            "case {case:?}: expected the update to carry {submitted:?}, got {body:?}"
        );
        assert_eq!(
            update["performAutoTraining"],
            row.update
                .get("performAutoTraining")
                .cloned()
                .unwrap_or(Value::Null),
            "case {case:?}: expected the update to carry the performAutoTraining it submitted, \
             got {body:?}"
        );

        // The solution's OWN configuration now holds the members the update named, and
        // goes on holding the ones it did not.
        for member in ["eventsConfig", "autoTrainingConfig"] {
            let expected = submitted.get(member).cloned().or_else(|| {
                row.solution_config
                    .as_ref()
                    .and_then(|config| config.get(member).cloned())
            });
            match expected {
                Some(expected) => assert_eq!(
                    reported["solutionConfig"][member], expected,
                    "case {case:?}: expected solutionConfig.{member} to be {expected:?}, got \
                     {body:?}"
                ),
                None => assert!(
                    reported["solutionConfig"][member].is_null(),
                    "case {case:?}: expected no solutionConfig.{member}, got {body:?}"
                ),
            }
        }
        if let Some(perform_auto_training) = row.update.get("performAutoTraining") {
            assert_eq!(
                &reported["performAutoTraining"], perform_auto_training,
                "case {case:?}: expected the solution to report the performAutoTraining the \
                 update asked for, got {body:?}"
            );
        }
        // "The date and time (in Unix time) that the solution was last updated": the
        // update moved it, so it is no earlier than the value the create reported.
        let updated_at = reported["lastUpdatedDateTime"].clone();
        let (before, after) = (
            created_at.as_f64().unwrap_or_default(),
            updated_at.as_f64().unwrap_or_default(),
        );
        assert!(
            after >= before && after > 0.0,
            "case {case:?}: expected lastUpdatedDateTime to advance from {before} to at least \
             the same instant, got {after}"
        );
    }
}

/// RULE: an update of a solution that does not exist is refused as absent, and changes
/// nothing — the wording is the one every lookup of a solution words the class with.
#[tokio::test]
async fn updating_a_solution_that_does_not_exist_is_refused_as_absent() {
    let emulator = Emulator::new();
    let case = "an update of an ARN that holds no solution";
    let absent = format!("arn:aws:personalize:{REGION}:000000000000:solution/absent-update");
    let (status, body) = emulator
        .call(
            "UpdateSolution",
            json!({
                "solutionArn": absent,
                "solutionUpdateConfig": {"eventsConfig": events_config("click", 0.5)},
            }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected UpdateSolution to answer HTTP 400, got {status} {body:?}"
    );
    let code = error_code(&body);
    assert!(
        code.contains("ResourceNotFoundException"),
        "case {case:?}: expected ResourceNotFoundException, got {code:?} in {body:?}"
    );
    let expected = solution_not_found_message(&absent);
    let answered = error_message(&body);
    assert_eq!(
        answered, expected,
        "case {case:?}: expected {expected:?}, got {answered:?}"
    );
}

/// One row of the standing-properties table: the automatic-training setting the create
/// named, the one the update named, and the setting the solution stands at once the update
/// has been applied.
struct StandingRow {
    case: &'static str,
    created_with: Option<bool>,
    updated_with: Option<bool>,
    standing: Option<bool>,
}

/// RULE: the summary of a solution's latest update reports that solution's properties as
/// the solution stands once the update is applied — a property the update did not name is
/// reported with the value the solution already carried, never dropped — so the summary
/// never disagrees with the solution it belongs to.
#[tokio::test]
async fn the_latest_update_summarises_the_solution_as_it_stands_after_the_update() {
    let rows: &[StandingRow] = &[
        StandingRow {
            case: "automatic training the create turned off and the update left alone",
            created_with: Some(false),
            updated_with: None,
            standing: Some(false),
        },
        StandingRow {
            case: "automatic training the create turned on and the update left alone",
            created_with: Some(true),
            updated_with: None,
            standing: Some(true),
        },
        StandingRow {
            case: "automatic training the update turned on",
            created_with: Some(false),
            updated_with: Some(true),
            standing: Some(true),
        },
        StandingRow {
            case: "automatic training the update turned off",
            created_with: Some(true),
            updated_with: Some(false),
            standing: Some(false),
        },
        StandingRow {
            case: "a solution neither call named a setting for",
            created_with: None,
            updated_with: None,
            standing: None,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let group = create_group(&emulator, &format!("standing-dsg-{index}"), case).await;

        let mut create = json!({
            "name": format!("standing-solution-{index}"),
            "datasetGroupArn": group,
            "recipeArn": RECIPE,
        });
        if let Some(created_with) = row.created_with {
            create["performAutoTraining"] = json!(created_with);
        }
        let solution = ok(&emulator, "CreateSolution", create, case).await["solutionArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a solutionArn"))
            .to_string();

        // Every row submits a configuration change, so the update is accepted whether or
        // not it names the automatic-training setting.
        let mut update = json!({
            "solutionArn": solution,
            "solutionUpdateConfig": {"eventsConfig": events_config("click", 0.5)},
        });
        if let Some(updated_with) = row.updated_with {
            update["performAutoTraining"] = json!(updated_with);
        }
        ok(&emulator, "UpdateSolution", update, case).await;

        let body = ok(
            &emulator,
            "DescribeSolution",
            json!({ "solutionArn": solution }),
            case,
        )
        .await;
        let reported = &body["solution"];
        let expected = row.standing.map_or(Value::Null, Value::from);
        let answered = reported["latestSolutionUpdate"]["performAutoTraining"].clone();
        assert_eq!(
            answered, expected,
            "case {case:?}: expected the update summary to report performAutoTraining \
             {expected:?}, got {answered:?} in {body:?}"
        );
        // The summary is a view of the SAME solution, so the two readings agree.
        assert_eq!(
            answered, reported["performAutoTraining"],
            "case {case:?}: expected the summary to agree with the solution's own \
             performAutoTraining, got {body:?}"
        );
    }
}

/// The most event parameters one `eventsConfig` may carry. Source:
/// `smithy_query(query="shape", shape="EventParametersList")` — `@length` 0..10 ("You can
/// specify up to 10 event parameters", `SolutionUpdateConfig$eventsConfig`).
const MAX_EVENT_PARAMETERS: usize = 10;

/// An `eventsConfig` carrying `count` event parameters, each with its own event type and
/// values.
///
/// The values are kept inside what the model admits: `weight` has `@range` 0..1 and is
/// written as an exact binary fraction so it survives the wire unchanged
/// (`smithy_query(query="shape", shape="EventParameters")`).
fn events_config_of(count: usize) -> Value {
    let parameters: Vec<Value> = (0..count)
        .map(|index| {
            json!({
                "eventType": format!("event-{index}"),
                "eventValueThreshold": index as f64 + 0.5,
                "weight": (index as f64 + 1.0) / 16.0,
            })
        })
        .collect();
    json!({ "eventParametersList": parameters })
}

/// RULE: an accepted `UpdateSolution` applies the configuration it submits to the stored
/// solution entry for entry, so the next `DescribeSolution` reports that whole submission
/// both as the solution's own `solutionConfig` member and in the summary of the update —
/// whatever the list it carries holds, up to the length the model admits.
#[tokio::test]
async fn an_updated_solution_reports_every_event_parameter_the_update_submitted() {
    for count in [0usize, 1, 3, MAX_EVENT_PARAMETERS] {
        let case = format!("an events config of {count} event parameter(s)");
        let case = case.as_str();
        let emulator = Emulator::new();
        let group = create_group(&emulator, &format!("events-dsg-{count}"), case).await;
        let solution = create_solution(
            &emulator,
            &group,
            &format!("events-solution-{count}"),
            None,
            case,
        )
        .await;

        let submitted = events_config_of(count);
        ok(
            &emulator,
            "UpdateSolution",
            json!({
                "solutionArn": solution,
                "solutionUpdateConfig": {"eventsConfig": submitted},
            }),
            case,
        )
        .await;

        let body = ok(
            &emulator,
            "DescribeSolution",
            json!({ "solutionArn": solution }),
            case,
        )
        .await;
        let reported = &body["solution"];
        assert_eq!(
            reported["solutionConfig"]["eventsConfig"], submitted,
            "case {case:?}: expected solutionConfig.eventsConfig to be {submitted:?}, got \
             {body:?}"
        );
        assert_eq!(
            reported["latestSolutionUpdate"]["solutionUpdateConfig"]["eventsConfig"], submitted,
            "case {case:?}: expected the update summary to carry {submitted:?}, got {body:?}"
        );
        assert_eq!(
            reported["latestSolutionUpdate"]["status"].as_str(),
            Some(STATUS_ACTIVE),
            "case {case:?}: expected the update to report {STATUS_ACTIVE:?}, got {body:?}"
        );
    }
}

/// RULE: an update carrying more event parameters than the model admits is refused at the
/// boundary, and a refused update changes nothing — the solution goes on reporting the
/// configuration it already had and summarises no update.
#[tokio::test]
async fn an_update_past_the_event_parameter_bound_is_refused_and_changes_nothing() {
    let case = "one event parameter past the bound";
    let emulator = Emulator::new();
    let group = create_group(&emulator, "events-bound-dsg", case).await;
    let created_with = events_config_of(1);
    let solution = create_solution(
        &emulator,
        &group,
        "events-bound-solution",
        Some(json!({ "eventsConfig": created_with })),
        case,
    )
    .await;

    let (status, body) = emulator
        .call(
            "UpdateSolution",
            json!({
                "solutionArn": solution,
                "solutionUpdateConfig": {"eventsConfig": events_config_of(MAX_EVENT_PARAMETERS + 1)},
            }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected the update to be refused with HTTP 400, got {status} {body:?}"
    );
    let code = error_code(&body);
    assert!(
        code.contains("ValidationException"),
        "case {case:?}: expected a ValidationException, got {code:?} in {body:?}"
    );

    let body = ok(
        &emulator,
        "DescribeSolution",
        json!({ "solutionArn": solution }),
        case,
    )
    .await;
    let reported = &body["solution"];
    assert_eq!(
        reported["solutionConfig"]["eventsConfig"], created_with,
        "case {case:?}: expected the refused update to leave {created_with:?} in place, got \
         {body:?}"
    );
    assert!(
        reported["latestSolutionUpdate"].is_null(),
        "case {case:?}: expected a refused update to summarise nothing, got {body:?}"
    );
}
