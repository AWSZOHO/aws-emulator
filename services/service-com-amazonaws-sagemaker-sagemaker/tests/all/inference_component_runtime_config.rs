// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for `UpdateInferenceComponentRuntimeConfig`.
//!
//! The rule under test: the call replaces a stored inference component's runtime settings
//! with the `DesiredRuntimeConfig` the request carries — the number of runtime copies of the
//! model container — leaves everything the component DEPLOYS (its specification set, the
//! images those containers resolved to, the deployment settings its last deployment
//! assigned) exactly as stored, answers the component's own ARN, and starts a deployment:
//! the component reports `Updating` with the copies that were already placed still current,
//! and once the clock owes that deployment it reports `InService` with the copies the new
//! runtime config asks for. A request naming a component the account does not hold, or one
//! whose own transition is still in flight, is refused with HTTP 400 `ValidationException`
//! and changes nothing.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, reusing
//! the harness in [`crate::inference_deployment_lifecycle`] and the component helpers in
//! [`crate::inference_component_updates`], so what these tests exercise is what a real SDK
//! client gets.
//!
//! Nothing here sleeps for a transition: the instant the clock owes one is SEEDED in the
//! store, so "not due yet" and "already due" are facts of the case rather than a race on a
//! loaded host.

use serde_json::{json, Value};

use crate::inference_component_updates::{
    describe, hold_component, in_service_endpoint, placed_component, settle_component,
};
use crate::inference_deployment_lifecycle::{
    error_code, message, model_specification, str_field, Emulator, ACCOUNT,
};

/// One row of the table: what the component was created with, the copy count the runtime
/// config update desires, and how many copies were placed before it started.
struct Row {
    case: &'static str,
    created: Value,
    /// The value of `InferenceComponentRuntimeConfig$CopyCount` the update desires
    /// (`range min 0`, per
    /// `smithy_query(query="shape",shape="InferenceComponentRuntimeConfig")`).
    desired: i64,
    /// How many copies were placed before the update started, which keep serving while the
    /// deployment is in flight.
    placed_before: i64,
}

/// Read the `DesiredCopyCount` / `CurrentCopyCount` pair a describe reports.
fn copy_counts(case: &str, described: &Value) -> (Option<i64>, Option<i64>) {
    let runtime = described
        .get("RuntimeConfig")
        .unwrap_or_else(|| panic!("case {case}: RuntimeConfig must be reported in {described:?}"));
    (
        runtime.get("DesiredCopyCount").and_then(Value::as_i64),
        runtime.get("CurrentCopyCount").and_then(Value::as_i64),
    )
}

/// RULE: a runtime-config update deploys the desired copy count onto the stored component,
/// leaves everything else it deploys as stored, answers the component's own ARN, and reports
/// `Updating` with the copies already placed until the clock owes the deployment, then
/// `InService` with the copies now asked for.
#[tokio::test]
async fn a_runtime_config_update_deploys_the_desired_copy_count_and_changes_nothing_else() {
    let emulator = Emulator::new();
    let (endpoint, model) = in_service_endpoint(&emulator, "icrc").await;

    let base = model_specification(&model, "ml.m5.large");
    let two_specifications = json!([
        model_specification(&model, "ml.m5.large"),
        model_specification(&model, "ml.g5.xlarge"),
    ]);
    let container_specification = json!({
        "Container": { "Image": "demo-image:3", "Environment": { "WORKERS": "2" } },
        "ComputeResourceRequirements": { "MinMemoryRequiredInMb": 1024 },
    });

    // Rows differ along the direction the copy count moves (up, down, unchanged), the value
    // it moves to (the published `range min 0` minimum, one, many), the specification member
    // the component was created with (singular, plural, a container rather than a model),
    // and whether the component carried a runtime config at all before the call.
    let rows = [
        Row {
            case: "copy-count-up",
            created: json!({ "Specification": base, "RuntimeConfig": { "CopyCount": 1 } }),
            desired: 4,
            placed_before: 1,
        },
        Row {
            case: "copy-count-down",
            created: json!({ "Specification": base, "RuntimeConfig": { "CopyCount": 5 } }),
            desired: 2,
            placed_before: 5,
        },
        Row {
            case: "copy-count-down-to-the-range-minimum",
            created: json!({ "Specification": base, "RuntimeConfig": { "CopyCount": 3 } }),
            desired: 0,
            placed_before: 3,
        },
        Row {
            case: "copy-count-up-from-the-range-minimum",
            created: json!({ "Specification": base, "RuntimeConfig": { "CopyCount": 0 } }),
            desired: 1,
            placed_before: 0,
        },
        Row {
            case: "copy-count-unchanged",
            created: json!({ "Specification": base, "RuntimeConfig": { "CopyCount": 2 } }),
            desired: 2,
            placed_before: 2,
        },
        Row {
            case: "a-component-created-with-no-runtime-config-gains-one",
            created: json!({ "Specification": base }),
            desired: 3,
            placed_before: 0,
        },
        Row {
            case: "a-component-deploying-a-list-of-specifications",
            created: json!({
                "Specifications": two_specifications,
                "RuntimeConfig": { "CopyCount": 1 },
            }),
            desired: 6,
            placed_before: 1,
        },
        Row {
            case: "a-component-deploying-a-container-image",
            created: json!({
                "Specification": container_specification,
                "RuntimeConfig": { "CopyCount": 2 },
            }),
            desired: 9,
            placed_before: 2,
        },
    ];


    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let name = format!("icrc-component{index}");
        placed_component(&emulator, &endpoint, &name, &row.created).await;
        let arn = format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:inference-component/{name}");

        // The state the update deploys over: every requested copy is placed.
        let before = describe(&emulator, &name).await;
        assert_eq!(
            str_field(&before, "InferenceComponentStatus"),
            "InService",
            "case {case}: the component serves before the update, got {before:?}"
        );
        let created_at = before.get("CreationTime").cloned();
        let specification_before = before.get("Specification").cloned();
        let specifications_before = before.get("Specifications").cloned();

        let output = emulator
            .ok(
                "UpdateInferenceComponentRuntimeConfig",
                &json!({
                    "InferenceComponentName": name,
                    "DesiredRuntimeConfig": { "CopyCount": row.desired },
                }),
            )
            .await;
        assert_eq!(
            str_field(&output, "InferenceComponentArn"),
            arn,
            "case {case}: the call answers the component's own ARN, got {output:?}"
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
        assert_eq!(
            copy_counts(case, &deploying),
            (Some(row.desired), Some(row.placed_before)),
            "case {case}: the desired count is the one asked for and the copies placed \
             before the deployment keep serving, got {deploying:?}"
        );
        assert_eq!(
            deploying.get("Specification").cloned(),
            specification_before,
            "case {case}: the stored singular specification is left as it was, \
             got {deploying:?}"
        );
        assert_eq!(
            deploying.get("Specifications").cloned(),
            specifications_before,
            "case {case}: the stored specification list is left as it was, got {deploying:?}"
        );
        assert!(
            deploying.get("LastDeploymentConfig").is_none(),
            "case {case}: this call assigns no deployment configuration, got {deploying:?}"
        );

        // Once the clock owes the deployment, the copies now asked for are placed.
        settle_component(&emulator, &name);
        let settled = describe(&emulator, &name).await;
        assert_eq!(
            str_field(&settled, "InferenceComponentStatus"),
            "InService",
            "case {case}: after the due span the deployment is complete, got {settled:?}"
        );
        assert_eq!(
            copy_counts(case, &settled),
            (Some(row.desired), Some(row.desired)),
            "case {case}: every copy the update asked for is current once placed, \
             got {settled:?}"
        );
        assert_eq!(
            settled.get("Specification").cloned(),
            specification_before,
            "case {case}: the specification the component deploys never moved, \
             got {settled:?}"
        );
        assert_eq!(
            settled.get("Specifications").cloned(),
            specifications_before,
            "case {case}: the specification list the component deploys never moved, \
             got {settled:?}"
        );
        assert_eq!(
            str_field(&settled, "EndpointName"),
            endpoint,
            "case {case}: the component still names the endpoint it was deployed to, \
             got {settled:?}"
        );
        assert_eq!(
            settled.get("CreationTime").cloned(),
            created_at,
            "case {case}: an update does not change when the component was created, \
             got {settled:?}"
        );
    }
}

/// RULE: a runtime-config update addresses only the runtime settings, so the deployment and
/// rollback settings a previous deployment assigned the component — which this operation
/// models no member for — are still the ones it reports afterwards.
#[tokio::test]
async fn a_runtime_config_update_keeps_the_settings_the_last_deployment_assigned() {
    let emulator = Emulator::new();
    let (endpoint, model) = in_service_endpoint(&emulator, "icrd").await;
    let base = model_specification(&model, "ml.m5.large");
    let name = "icrd-component";
    placed_component(
        &emulator,
        &endpoint,
        name,
        &json!({ "Specification": base, "RuntimeConfig": { "CopyCount": 1 } }),
    )
    .await;

    // The deployment settings a deployment assigns, built from the members the shapes make
    // required: `RollingUpdatePolicy` with its `MaximumBatchSize` (an
    // `InferenceComponentCapacitySize`, whose `Type` is one of the modelled
    // `InferenceComponentCapacitySizeType` values and whose `Value` is `range min 1`) and its
    // `WaitIntervalInSeconds` (`range 0..3600`)
    // (`smithy_query(query="shape",shape="InferenceComponentDeploymentConfig")`).
    let assigned = json!({
        "RollingUpdatePolicy": {
            "MaximumBatchSize": { "Type": "COPY_COUNT", "Value": 1 },
            "WaitIntervalInSeconds": 120,
        },
    });
    emulator
        .ok(
            "UpdateInferenceComponent",
            &json!({
                "InferenceComponentName": name,
                "DeploymentConfig": assigned,
                "RuntimeConfig": { "CopyCount": 2 },
            }),
        )
        .await;
    settle_component(&emulator, name);
    let before = describe(&emulator, name).await;
    assert_eq!(
        before.get("LastDeploymentConfig"),
        Some(&assigned),
        "the deployment assigned its settings, got {before:?}"
    );

    emulator
        .ok(
            "UpdateInferenceComponentRuntimeConfig",
            &json!({
                "InferenceComponentName": name,
                "DesiredRuntimeConfig": { "CopyCount": 5 },
            }),
        )
        .await;
    settle_component(&emulator, name);
    let after = describe(&emulator, name).await;
    assert_eq!(
        after.get("LastDeploymentConfig"),
        Some(&assigned),
        "a runtime-config update assigns no deployment settings, so the ones the last \
         deployment assigned are still reported, got {after:?}"
    );
    assert_eq!(
        copy_counts("kept-deployment-settings", &after),
        (Some(5), Some(5)),
        "the runtime-config update still deployed the copies it desired, got {after:?}"
    );
}

/// RULE: a runtime-config update is refused with HTTP 400 `ValidationException` when the
/// request cannot be satisfied — a component the account does not hold, or one whose own
/// transition is still in flight — and the stored component is left exactly as it was.
#[tokio::test]
async fn a_runtime_config_update_that_cannot_be_satisfied_is_refused_and_changes_nothing() {
    let emulator = Emulator::new();
    let (endpoint, model) = in_service_endpoint(&emulator, "icrr").await;
    let base = model_specification(&model, "ml.m5.large");

    // One component that serves, so every refusal below has a stored record to leave alone.
    let serving = "icrr-serving";
    placed_component(
        &emulator,
        &endpoint,
        serving,
        &json!({ "Specification": base, "RuntimeConfig": { "CopyCount": 2 } }),
    )
    .await;

    // One component whose placement is NOT yet due, so it is still `Creating`.
    let creating = "icrr-creating";
    emulator
        .ok(
            "CreateInferenceComponent",
            &json!({
                "InferenceComponentName": creating,
                "EndpointName": endpoint,
                "Specification": base,
                "RuntimeConfig": { "CopyCount": 1 },
            }),
        )
        .await;
    hold_component(&emulator, creating);
    let creating_arn =
        format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:inference-component/{creating}");

    // One component whose own deployment is in flight, so it is still `Updating`.
    let updating = "icrr-updating";
    placed_component(
        &emulator,
        &endpoint,
        updating,
        &json!({ "Specification": base, "RuntimeConfig": { "CopyCount": 1 } }),
    )
    .await;
    emulator
        .ok(
            "UpdateInferenceComponentRuntimeConfig",
            &json!({
                "InferenceComponentName": updating,
                "DesiredRuntimeConfig": { "CopyCount": 2 },
            }),
        )
        .await;
    hold_component(&emulator, updating);
    let updating_arn =
        format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:inference-component/{updating}");

    // Rows differ along WHICH part of the request cannot be satisfied, and the names differ
    // in shape (a plain name, a name carrying the hyphens the `InferenceComponentName`
    // pattern allows) so the refusal is keyed on the lookup rather than on one spelling.
    let cases: Vec<(&str, Value, String)> = vec![
        (
            "unknown-component",
            json!({
                "InferenceComponentName": "icrrnosuchcomponent",
                "DesiredRuntimeConfig": { "CopyCount": 1 },
            }),
            format!(
                "Could not find inference component \
                 \"arn:aws:sagemaker:us-east-1:{ACCOUNT}:inference-component/\
                 icrrnosuchcomponent\"."
            ),
        ),
        (
            "unknown-component-with-a-hyphenated-name",
            json!({
                "InferenceComponentName": "icrr-no-such-component",
                "DesiredRuntimeConfig": { "CopyCount": 0 },
            }),
            format!(
                "Could not find inference component \
                 \"arn:aws:sagemaker:us-east-1:{ACCOUNT}:inference-component/\
                 icrr-no-such-component\"."
            ),
        ),
        (
            "a-component-whose-placement-is-still-owed",
            json!({
                "InferenceComponentName": creating,
                "DesiredRuntimeConfig": { "CopyCount": 2 },
            }),
            format!("Cannot update in-progress inference component \"{creating_arn}\"."),
        ),
        (
            "a-component-whose-deployment-is-in-flight",
            json!({
                "InferenceComponentName": updating,
                "DesiredRuntimeConfig": { "CopyCount": 3 },
            }),
            format!("Cannot update in-progress inference component \"{updating_arn}\"."),
        ),
    ];

    for (case, body, expected) in cases {
        let (status, parsed) = emulator
            .call("UpdateInferenceComponentRuntimeConfig", &body)
            .await;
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

    // Nothing above reached state: the serving component still deploys the copy count it was
    // created with, the creating one is still `Creating`, and the in-flight one still
    // deploys its own pending copy count.
    let described = describe(&emulator, serving).await;
    assert_eq!(
        str_field(&described, "InferenceComponentStatus"),
        "InService",
        "a refused update must leave the component serving, got {described:?}"
    );
    assert_eq!(
        copy_counts("serving-after-refusals", &described),
        (Some(2), Some(2)),
        "a refused update must leave the stored copy count alone, got {described:?}"
    );

    let still_creating = describe(&emulator, creating).await;
    assert_eq!(
        str_field(&still_creating, "InferenceComponentStatus"),
        "Creating",
        "a refused update must not start a deployment, got {still_creating:?}"
    );
    assert_eq!(
        copy_counts("creating-after-refusals", &still_creating),
        (Some(1), Some(0)),
        "the component still waiting for its placement keeps the count it was created \
         with, got {still_creating:?}"
    );

    let still_updating = describe(&emulator, updating).await;
    assert_eq!(
        str_field(&still_updating, "InferenceComponentStatus"),
        "Updating",
        "a refused update must not disturb the deployment in flight, got {still_updating:?}"
    );
    assert_eq!(
        copy_counts("updating-after-refusals", &still_updating),
        (Some(2), Some(1)),
        "the in-flight deployment still deploys its own copy count, got {still_updating:?}"
    );

    // A component that serves again accepts the next runtime-config update, so the refusal
    // above is about the deployment in flight and not about the component itself.
    settle_component(&emulator, updating);
    let settled = describe(&emulator, updating).await;
    assert_eq!(
        str_field(&settled, "InferenceComponentStatus"),
        "InService",
        "the in-flight deployment completes once the clock owes it, got {settled:?}"
    );
    let output = emulator
        .ok(
            "UpdateInferenceComponentRuntimeConfig",
            &json!({
                "InferenceComponentName": updating,
                "DesiredRuntimeConfig": { "CopyCount": 7 },
            }),
        )
        .await;
    assert_eq!(
        str_field(&output, "InferenceComponentArn"),
        updating_arn,
        "the second update answers the component's own ARN, got {output:?}"
    );
    hold_component(&emulator, updating);
    let deploying = describe(&emulator, updating).await;
    assert_eq!(
        copy_counts("second-update", &deploying),
        (Some(7), Some(2)),
        "the second update deploys its own count over the copies the first placed, \
         got {deploying:?}"
    );

    // The component the refusals never reached still deploys what it was created with.
    let unchanged = describe(&emulator, serving).await;
    assert_eq!(
        unchanged.pointer("/Specification/ModelName").cloned(),
        Some(json!(model)),
        "a refused update must leave the stored specification alone, got {unchanged:?}"
    );
}
