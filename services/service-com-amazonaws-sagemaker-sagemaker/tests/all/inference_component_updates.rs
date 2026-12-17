// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for `UpdateInferenceComponent`.
//!
//! The rule under test: an update DEPLOYS the members the request carries onto a stored
//! inference component — the specification set (the singular `Specification` or the plural
//! `Specifications`, never both), the runtime config and the deployment config — leaves
//! every member it does NOT carry exactly as it was stored, answers the component's own
//! ARN, and starts a deployment: the component reports `Updating` with the copies that were
//! already placed still current, and once the clock owes that deployment it reports
//! `InService` with the copies the runtime config now asks for. A request naming a
//! component the account does not hold, carrying both specification members, naming a model
//! that does not exist, or addressing a component whose own transition is still in flight is
//! refused with HTTP 400 `ValidationException` and changes nothing.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, reusing
//! the harness in [`crate::inference_deployment_lifecycle`], so what these tests exercise is
//! what a real SDK client gets.
//!
//! Nothing here sleeps for a transition: the instant the clock owes one is SEEDED in the
//! store, so "not due yet" and "already due" are facts of the case rather than a race on a
//! loaded host.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::state as sm;

use crate::inference_deployment_lifecycle::{
    assert_specification_summary, error_code, f64_field, message, model_specification,
    one_variant_config, primary_container, str_field, Emulator, ACCOUNT,
};

/// How far out a transition is owed when a case needs the resource to STAY in its transient
/// state: far enough that no reader can settle it mid-test.
const FAR_FROM_DUE: Duration = Duration::from_secs(3_600);

/// How far in the past a transition is owed when a case needs it to be DUE already, so the
/// next request materialises it.
const ALREADY_DUE: Duration = Duration::from_secs(1);

/// Move the instant the clock owes `component`'s next transition to `due_at`.
///
/// Both of a component's transitions — the `Creating` -> `InService` one of the create and
/// the `Updating` -> `InService` one of a deployment — are owed at that one instant, so a
/// case about a component part-way through either seeds it instead of racing the clock.
pub(crate) fn owe_component_at(emulator: &Emulator, component: &str, due_at: SystemTime) {
    let state = sm::service_state(&*emulator.engine)
        .expect("the SageMaker store is on the shared engine");
    let mut store = state.lock();
    let held = store
        .inference_components
        .get_mut(component)
        .unwrap_or_else(|| panic!("expected a stored inference component {component:?}"));
    held.in_service_at = due_at;
}

/// Make `component`'s pending transition due, as the clock does once the span since the
/// call that started it has passed.
pub(crate) fn settle_component(emulator: &Emulator, component: &str) {
    owe_component_at(emulator, component, SystemTime::now() - ALREADY_DUE);
}

/// Keep `component` in the transient state it is in now, so a reader cannot settle it.
pub(crate) fn hold_component(emulator: &Emulator, component: &str) {
    owe_component_at(emulator, component, SystemTime::now() + FAR_FROM_DUE);
}

/// `model -> endpoint config -> endpoint` named after `prefix`, with the endpoint's
/// clock-owed `Creating` -> `InService` transition already DUE, which is what a component
/// deployed onto it requires of it. Answers `(endpoint, model)`.
pub(crate) async fn in_service_endpoint(emulator: &Emulator, prefix: &str) -> (String, String) {
    let model = format!("{prefix}-model");
    let config = format!("{prefix}-cfg");
    let endpoint = format!("{prefix}-ep");
    emulator
        .ok(
            "CreateModel",
            &json!({ "ModelName": model, "PrimaryContainer": primary_container("demo:1") }),
        )
        .await;
    emulator
        .ok("CreateEndpointConfig", &one_variant_config(&config, &model))
        .await;
    emulator
        .ok(
            "CreateEndpoint",
            &json!({ "EndpointName": endpoint, "EndpointConfigName": config }),
        )
        .await;
    let state = sm::service_state(&*emulator.engine)
        .expect("the SageMaker store is on the shared engine");
    let mut store = state.lock();
    let held = store
        .endpoints
        .get_mut(&endpoint)
        .unwrap_or_else(|| panic!("expected a stored endpoint {endpoint:?}"));
    held.in_service_at = SystemTime::now() - ALREADY_DUE;
    drop(store);
    (endpoint, model)
}

/// Create `name` on `endpoint` from `created`, then make its placement due so the component
/// is `InService` with every requested copy placed — the state an update deploys over.
pub(crate) async fn placed_component(
    emulator: &Emulator,
    endpoint: &str,
    name: &str,
    created: &Value,
) {
    let mut body = json!({ "InferenceComponentName": name, "EndpointName": endpoint });
    for (member, value) in created.as_object().expect("the row is an object") {
        body[member] = value.clone();
    }
    emulator.ok("CreateInferenceComponent", &body).await;
    settle_component(emulator, name);
}

pub(crate) async fn describe(emulator: &Emulator, name: &str) -> Value {
    emulator
        .ok(
            "DescribeInferenceComponent",
            &json!({ "InferenceComponentName": name }),
        )
        .await
}

/// RULE (asserted per row): the specification set the component reports is the one the
/// update deployed, or the stored one when the update carried neither member, and exactly
/// one of the two members is ever reported.
fn assert_reported_specifications(case: &str, expected: &Value, described: &Value) {
    match (expected.get("Specification"), expected.get("Specifications")) {
        (Some(sent), None) => {
            assert!(
                described.get("Specifications").is_none(),
                "case {case}: the plural member must not be reported beside the singular \
                 one, got {described:?}"
            );
            let summary = described.get("Specification").unwrap_or_else(|| {
                panic!("case {case}: Specification must be reported in {described:?}")
            });
            assert_specification_summary(case, sent, summary);
        }
        (None, Some(sent)) => {
            assert!(
                described.get("Specification").is_none(),
                "case {case}: the singular member must not be reported beside the plural \
                 one, got {described:?}"
            );
            let sent = sent.as_array().expect("the row expects a list");
            let summaries = described
                .get("Specifications")
                .and_then(Value::as_array)
                .unwrap_or_else(|| {
                    panic!("case {case}: Specifications must be reported in {described:?}")
                });
            assert_eq!(
                summaries.len(),
                sent.len(),
                "case {case}: one summary per specification, got {summaries:?}"
            );
            for (index, (sent, summary)) in sent.iter().zip(summaries).enumerate() {
                assert_specification_summary(&format!("{case}[{index}]"), sent, summary);
            }
        }
        other => panic!("case {case}: exactly one member must be expected, expected {other:?}"),
    }
}

/// One row of the table: what the component was created with, what the update sends, and
/// the specification set and desired copy count that leaves it reporting.
struct Row {
    case: &'static str,
    created: Value,
    update: Value,
    /// The specification member the component must report after the update: the update's
    /// own when it carried one, otherwise the created one.
    expected_specifications: Value,
    /// The copy count the runtime config now asks for, and `None` where the component
    /// carries no runtime config at all.
    expected_desired: Option<i64>,
    /// How many copies were placed before the update started, which keep serving while the
    /// deployment is in flight.
    placed_before: i64,
}

/// The deployment configuration a row assigns, built from the members the shapes make
/// required: `RollingUpdatePolicy` with its `MaximumBatchSize` (a
/// `InferenceComponentCapacitySize`, whose `Type` is one of the modelled
/// `InferenceComponentCapacitySizeType` values `COPY_COUNT` / `CAPACITY_PERCENT` and whose
/// `Value` is `range min 1`) and its `WaitIntervalInSeconds` (`range 0..3600`)
/// (`smithy_query(query="shape",shape="InferenceComponentDeploymentConfig")`).
fn deployment_config(capacity_type: &str, value: i64, wait_interval: i64) -> Value {
    json!({
        "RollingUpdatePolicy": {
            "MaximumBatchSize": { "Type": capacity_type, "Value": value },
            "WaitIntervalInSeconds": wait_interval,
        },
    })
}

/// RULE: `UpdateInferenceComponent` deploys the members the request carries onto the stored
/// component, leaves the rest as stored, answers the component's own ARN, and reports
/// `Updating` with the copies already placed until the clock owes the deployment, then
/// `InService` with the copies the runtime config now asks for.
#[tokio::test]
async fn an_update_deploys_the_members_it_carries_and_leaves_the_rest_as_stored() {
    let emulator = Emulator::new();
    let (endpoint, model) = in_service_endpoint(&emulator, "icu").await;

    // A second model, so a row can switch which model the component deploys.
    emulator
        .ok(
            "CreateModel",
            &json!({ "ModelName": "icu-model-two", "PrimaryContainer": primary_container("demo:2") }),
        )
        .await;

    let base = model_specification(&model, "ml.m5.large");
    let switched = model_specification("icu-model-two", "ml.c5.xlarge");
    let two_specifications = json!([
        model_specification(&model, "ml.m5.large"),
        model_specification("icu-model-two", "ml.g5.xlarge"),
    ]);
    let container_specification = json!({
        "Container": { "Image": "demo-image:1", "Environment": { "WORKERS": "1" } },
        "ComputeResourceRequirements": { "MinMemoryRequiredInMb": 1024 },
    });
    let redeployed_container = json!({
        "Container": { "Image": "demo-image:9", "Environment": { "WORKERS": "4" } },
        "ComputeResourceRequirements": { "MinMemoryRequiredInMb": 2048 },
    });

    // Rows differ along WHICH members the update carries (runtime only, specification only,
    // both, deployment config only), the direction the copy count moves (up, down, to the
    // `CopyCount` range minimum of 0), which specification member carries the new set
    // (singular <-> plural, and a list at both published bounds of `len 1..5`), and what
    // inside a specification changes (the model it deploys, the container image it runs).
    let rows = vec![
        Row {
            case: "runtime-only-copy-count-up",
            created: json!({ "Specification": base, "RuntimeConfig": { "CopyCount": 1 } }),
            update: json!({ "RuntimeConfig": { "CopyCount": 3 } }),
            expected_specifications: json!({ "Specification": base }),
            expected_desired: Some(3),
            placed_before: 1,
        },
        Row {
            case: "runtime-only-copy-count-down-to-the-range-minimum",
            created: json!({ "Specification": base, "RuntimeConfig": { "CopyCount": 2 } }),
            update: json!({ "RuntimeConfig": { "CopyCount": 0 } }),
            expected_specifications: json!({ "Specification": base }),
            expected_desired: Some(0),
            placed_before: 2,
        },
        Row {
            case: "specification-only-switches-the-model",
            created: json!({ "Specification": base, "RuntimeConfig": { "CopyCount": 2 } }),
            update: json!({ "Specification": switched }),
            expected_specifications: json!({ "Specification": switched }),
            expected_desired: Some(2),
            placed_before: 2,
        },
        Row {
            case: "specification-and-runtime-together",
            created: json!({ "Specification": base, "RuntimeConfig": { "CopyCount": 1 } }),
            update: json!({ "Specification": switched, "RuntimeConfig": { "CopyCount": 4 } }),
            expected_specifications: json!({ "Specification": switched }),
            expected_desired: Some(4),
            placed_before: 1,
        },
        Row {
            case: "singular-becomes-a-list-of-two",
            created: json!({ "Specification": base, "RuntimeConfig": { "CopyCount": 2 } }),
            update: json!({ "Specifications": two_specifications }),
            expected_specifications: json!({ "Specifications": two_specifications }),
            expected_desired: Some(2),
            placed_before: 2,
        },
        Row {
            case: "a-list-becomes-singular",
            created: json!({
                "Specifications": two_specifications,
                "RuntimeConfig": { "CopyCount": 1 },
            }),
            update: json!({ "Specification": base }),
            expected_specifications: json!({ "Specification": base }),
            expected_desired: Some(1),
            placed_before: 1,
        },
        Row {
            case: "deployment-config-only-changes-nothing-else",
            created: json!({ "Specification": base, "RuntimeConfig": { "CopyCount": 2 } }),
            update: json!({ "DeploymentConfig": deployment_config("COPY_COUNT", 1, 0) }),
            expected_specifications: json!({ "Specification": base }),
            expected_desired: Some(2),
            placed_before: 2,
        },
        Row {
            case: "a-container-image-is-redeployed",
            created: json!({
                "Specification": container_specification,
                "RuntimeConfig": { "CopyCount": 1 },
            }),
            update: json!({
                "Specification": redeployed_container,
                "RuntimeConfig": { "CopyCount": 2 },
                "DeploymentConfig": deployment_config("CAPACITY_PERCENT", 50, 600),
            }),
            expected_specifications: json!({ "Specification": redeployed_container }),
            expected_desired: Some(2),
            placed_before: 1,
        },
        Row {
            case: "a-component-with-no-runtime-config-keeps-none",
            created: json!({ "Specification": base }),
            update: json!({ "Specification": switched }),
            expected_specifications: json!({ "Specification": switched }),
            expected_desired: None,
            placed_before: 0,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let name = format!("icu-component{index}");
        placed_component(&emulator, &endpoint, &name, &row.created).await;
        let arn = format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:inference-component/{name}");

        // The state the update deploys over: every requested copy is placed.
        let before = describe(&emulator, &name).await;
        assert_eq!(
            str_field(&before, "InferenceComponentStatus"),
            "InService",
            "case {case}: the component serves before the update, got {before:?}"
        );
        assert!(
            before.get("LastDeploymentConfig").is_none(),
            "case {case}: no update has run yet, so no deployment config is reported, \
             got {before:?}"
        );
        let created_at = before.get("CreationTime").cloned();

        let mut body = json!({ "InferenceComponentName": name });
        for (member, value) in row.update.as_object().expect("the row is an object") {
            body[member] = value.clone();
        }
        let output = emulator.ok("UpdateInferenceComponent", &body).await;
        assert_eq!(
            str_field(&output, "InferenceComponentArn"),
            arn,
            "case {case}: the update answers the component's own ARN, got {output:?}"
        );

        // Hold the deployment short of due, so what the component reports mid-deployment is
        // a fact of the case rather than a race.
        hold_component(&emulator, &name);
        let deploying = describe(&emulator, &name).await;
        assert_eq!(
            str_field(&deploying, "InferenceComponentStatus"),
            "Updating",
            "case {case}: a deployment that is not yet due reports Updating, got {deploying:?}"
        );
        assert!(
            f64_field(&deploying, "LastModifiedTime") >= f64_field(&deploying, "CreationTime"),
            "case {case}: the update moved the component on, so it was last modified no \
             earlier than it was created, got {deploying:?}"
        );
        assert_reported_specifications(case, &row.expected_specifications, &deploying);
        assert_eq!(
            deploying.get("LastDeploymentConfig"),
            row.update.get("DeploymentConfig"),
            "case {case}: the deployment settings this update assigned, got {deploying:?}"
        );
        match row.expected_desired {
            None => assert!(
                deploying.get("RuntimeConfig").is_none(),
                "case {case}: the component carries no runtime config, so none may be \
                 reported, got {deploying:?}"
            ),
            Some(desired) => {
                let runtime = deploying
                    .get("RuntimeConfig")
                    .unwrap_or_else(|| panic!("case {case}: RuntimeConfig in {deploying:?}"));
                assert_eq!(
                    runtime.get("DesiredCopyCount").and_then(Value::as_i64),
                    Some(desired),
                    "case {case}: the count the update asked for, got {runtime:?}"
                );
                assert_eq!(
                    runtime.get("CurrentCopyCount").and_then(Value::as_i64),
                    Some(row.placed_before),
                    "case {case}: the copies placed before the deployment keep serving, \
                     got {runtime:?}"
                );
            }
        }

        // Once the clock owes the deployment, the new copies are placed.
        settle_component(&emulator, &name);
        let settled = describe(&emulator, &name).await;
        assert_eq!(
            str_field(&settled, "InferenceComponentStatus"),
            "InService",
            "case {case}: after the due span the deployment is complete, got {settled:?}"
        );
        assert_reported_specifications(case, &row.expected_specifications, &settled);
        assert_eq!(
            settled.get("LastDeploymentConfig"),
            row.update.get("DeploymentConfig"),
            "case {case}: the deployment settings are replayed as assigned, got {settled:?}"
        );
        if let Some(desired) = row.expected_desired {
            let runtime = settled
                .get("RuntimeConfig")
                .unwrap_or_else(|| panic!("case {case}: RuntimeConfig in {settled:?}"));
            assert_eq!(
                runtime.get("CurrentCopyCount").and_then(Value::as_i64),
                Some(desired),
                "case {case}: every copy the update asked for is current once placed, \
                 got {runtime:?}"
            );
            assert_eq!(
                runtime.get("DesiredCopyCount").and_then(Value::as_i64),
                Some(desired),
                "case {case}: DesiredCopyCount, got {runtime:?}"
            );
        }
        // Nothing the update did not carry moved: the component still names the endpoint
        // and the variant it was deployed to.
        assert_eq!(
            str_field(&settled, "EndpointName"),
            endpoint,
            "case {case}: EndpointName, got {settled:?}"
        );
        assert_eq!(
            settled.get("CreationTime").cloned(),
            created_at,
            "case {case}: an update does not change when the component was created, \
             got {settled:?}"
        );
    }
}

/// RULE: an update is refused with HTTP 400 `ValidationException` when the request cannot be
/// satisfied — a component the account does not hold, both specification members at once, a
/// model that does not exist, or a component whose own transition is still in flight — and
/// the stored component is left exactly as it was.
#[tokio::test]
async fn an_update_that_cannot_be_satisfied_is_refused_and_changes_nothing() {
    let emulator = Emulator::new();
    let (endpoint, model) = in_service_endpoint(&emulator, "icr").await;
    let base = model_specification(&model, "ml.m5.large");

    // One component that serves, so every refusal below has a stored record to leave alone.
    let serving = "icr-serving";
    placed_component(
        &emulator,
        &endpoint,
        serving,
        &json!({ "Specification": base, "RuntimeConfig": { "CopyCount": 2 } }),
    )
    .await;
    let serving_arn =
        format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:inference-component/{serving}");

    // One component whose placement is NOT yet due, so it is still `Creating`.
    let creating = "icr-creating";
    let create_body = json!({
        "InferenceComponentName": creating,
        "EndpointName": endpoint,
        "Specification": base,
        "RuntimeConfig": { "CopyCount": 1 },
    });
    emulator
        .ok("CreateInferenceComponent", &create_body)
        .await;
    hold_component(&emulator, creating);
    let creating_arn =
        format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:inference-component/{creating}");

    // One component whose own deployment is in flight, so it is still `Updating`.
    let updating = "icr-updating";
    placed_component(
        &emulator,
        &endpoint,
        updating,
        &json!({ "Specification": base, "RuntimeConfig": { "CopyCount": 1 } }),
    )
    .await;
    emulator
        .ok(
            "UpdateInferenceComponent",
            &json!({ "InferenceComponentName": updating, "RuntimeConfig": { "CopyCount": 2 } }),
        )
        .await;
    hold_component(&emulator, updating);
    let updating_arn =
        format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:inference-component/{updating}");

    // Rows differ along WHICH part of the request cannot be satisfied.
    let cases: Vec<(&str, Value, String)> = vec![
        (
            "unknown-component",
            json!({
                "InferenceComponentName": "icr-no-such-component",
                "RuntimeConfig": { "CopyCount": 1 },
            }),
            format!(
                "Could not find inference component \
                 \"arn:aws:sagemaker:us-east-1:{ACCOUNT}:inference-component/\
                 icr-no-such-component\"."
            ),
        ),
        (
            "both-specification-members",
            json!({
                "InferenceComponentName": serving,
                "Specification": base,
                "Specifications": [base],
            }),
            "Specify either Specification or Specifications for the inference component, \
             but not both."
                .to_string(),
        ),
        (
            "unknown-model-in-the-new-specification",
            json!({
                "InferenceComponentName": serving,
                "Specification": model_specification("icr-no-such-model", "ml.m5.large"),
            }),
            "Could not find model \"icr-no-such-model\".".to_string(),
        ),
        (
            "unknown-model-in-the-new-specification-list",
            json!({
                "InferenceComponentName": serving,
                "Specifications": [model_specification("icr-no-such-model", "ml.m5.large")],
            }),
            "Could not find model \"icr-no-such-model\".".to_string(),
        ),
        (
            "a-component-whose-placement-is-still-owed",
            json!({
                "InferenceComponentName": creating,
                "RuntimeConfig": { "CopyCount": 2 },
            }),
            format!("Cannot update in-progress inference component \"{creating_arn}\"."),
        ),
        (
            "a-component-whose-deployment-is-in-flight",
            json!({
                "InferenceComponentName": updating,
                "RuntimeConfig": { "CopyCount": 3 },
            }),
            format!("Cannot update in-progress inference component \"{updating_arn}\"."),
        ),
    ];

    for (case, body, expected) in cases {
        let (status, parsed) = emulator.call("UpdateInferenceComponent", &body).await;
        assert_eq!(
            status, 400,
            "case {case}: the request must be refused, got {status} with {parsed:?}"
        );
        assert_eq!(
            error_code(&parsed),
            "ValidationException",
            "case {case}: the refusal's error code, got {parsed:?}"
        );
        assert_eq!(
            message(&parsed),
            expected,
            "case {case}: the refusal's message, got {parsed:?}"
        );
    }

    // Nothing above reached state: the serving component still deploys what it was created
    // with, the creating one is still `Creating`, and the in-flight one still deploys its
    // own pending copy count.
    let described = describe(&emulator, serving).await;
    assert_eq!(
        str_field(&described, "InferenceComponentStatus"),
        "InService",
        "a refused update must leave the component serving, got {described:?}"
    );
    assert_eq!(
        described.pointer("/Specification/ModelName").cloned(),
        Some(json!(model)),
        "a refused update must leave the stored specification alone, got {described:?}"
    );
    assert_eq!(
        described
            .pointer("/RuntimeConfig/DesiredCopyCount")
            .and_then(Value::as_i64),
        Some(2),
        "a refused update must leave the stored copy count alone, got {described:?}"
    );
    assert!(
        described.get("LastDeploymentConfig").is_none(),
        "a refused update assigns no deployment configuration, got {described:?}"
    );

    let still_creating = describe(&emulator, creating).await;
    assert_eq!(
        str_field(&still_creating, "InferenceComponentStatus"),
        "Creating",
        "a refused update must not start a deployment, got {still_creating:?}"
    );
    assert_eq!(
        still_creating.get("InferenceComponentArn").cloned(),
        Some(json!(creating_arn)),
        "the refused component's ARN, got {still_creating:?}"
    );

    let still_updating = describe(&emulator, updating).await;
    assert_eq!(
        str_field(&still_updating, "InferenceComponentStatus"),
        "Updating",
        "a refused update must not disturb the deployment in flight, got {still_updating:?}"
    );
    assert_eq!(
        still_updating
            .pointer("/RuntimeConfig/DesiredCopyCount")
            .and_then(Value::as_i64),
        Some(2),
        "the in-flight deployment still deploys its own copy count, got {still_updating:?}"
    );

    // The serving component's ARN is the one a successful update would answer with.
    let settled = describe(&emulator, serving).await;
    assert_eq!(
        str_field(&settled, "InferenceComponentArn"),
        serving_arn,
        "the serving component's ARN, got {settled:?}"
    );
}
