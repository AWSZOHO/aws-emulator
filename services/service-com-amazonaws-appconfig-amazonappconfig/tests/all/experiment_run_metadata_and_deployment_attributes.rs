// SPDX-License-Identifier: CC0-1.0

//! `UpdateExperimentRun` takes a run's METADATA or its DEPLOYMENT attributes, never both in one
//! request.
//!
//! RULE: an update that states the run's description together with any member that changes what
//! the run delivers — the share of the audience it exposes, the entity assignments that bypass
//! random assignment, or the parameters its delivery deploys with
//! (`smithy_query(query="operation",operation="UpdateExperimentRun")`) — is refused HTTP 400
//! `BadRequestException`, in the validation envelope this service words a cross-field rule in,
//! and writes NOTHING; a request stating either side on its own is applied.
//!
//! The rows span what that rule generalises over rather than the one recorded request: WHICH
//! deployment member travels beside the description (each of the three alone and all of them
//! together), the DESCRIPTION the message is rendered from (an ordinary sentence, the empty
//! string at the member's lower length bound, one carrying punctuation), and the accepting side
//! — the description alone, and each deployment member alone. What the refusal left the run
//! holding is read back through `GetExperimentRun`, so a refusal that wrote half the request
//! would fail the case.

use serde_json::{json, Value};

use crate::appconfig_workflow::router;
use crate::experiment_definitions::scope;
use crate::start_experiment_run::{assert_refused, get_run, id_of, start_run,
    create_test_definition};
use crate::update_experiment_run::update_run;

/// The run every row is asserted over: a description and an exposure, so each refusal and each
/// accepted update has something to leave alone or to move.
fn started_run() -> Value {
    json!({
        "Description": "as started",
        "ExposurePercentage": 20.0,
        "TreatmentOverrides": { "Inline": { "entity-1": "t1" } }
    })
}

/// The message AWS words for this refusal, rendered from the request: the fixed envelope and
/// constraint sentence around the description the request submitted, which is the only variable
/// part of it (the member name is fixed for this member).
fn expected_message(description: &str) -> String {
    format!(
        "1 validation error detected: Value {description} at 'description' failed to satisfy \
         constraint: Cannot update metadata and deployment attributes in the same request"
    )
}

/// THE RULE, over the refusing side: a request carrying the description and a deployment
/// attribute is refused and the run keeps every value it held.
#[tokio::test]
async fn metadata_and_a_deployment_attribute_in_one_update_are_refused() {
    let router = router();
    let scope = scope(&router, "run-metadata-split").await;

    // (case, the description the request states, the deployment members beside it)
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "a description beside the exposure",
            "wider cohort",
            json!({ "ExposurePercentage": 55.0 }),
        ),
        (
            "a description beside the treatment overrides",
            "reassigned cohort",
            json!({ "TreatmentOverrides": { "Inline": { "entity-2": "c" } } }),
        ),
        (
            "a description beside the deployment parameters",
            "re-deployed cohort",
            json!({ "DeploymentParameters": { "Tags": { "owner": "experiments" } } }),
        ),
        (
            "the empty description at the member's lower length bound",
            "",
            json!({ "ExposurePercentage": 60.0 }),
        ),
        (
            "a description carrying punctuation, beside every deployment member",
            "cohort 2 (payments, beta)",
            json!({
                "ExposurePercentage": 65.0,
                "TreatmentOverrides": { "Inline": { "entity-3": "t1" } },
                "DeploymentParameters": { "Tags": { "owner": "experiments" } }
            }),
        ),
    ];

    for (index, (case, description, deployment)) in rows.iter().enumerate() {
        let definition = create_test_definition(&router, &scope, &format!("split-{index}")).await;
        let definition_id = id_of(case, &definition);
        let created = start_run(&router, &scope.application, &definition_id, &started_run()).await;
        assert_eq!(
            created.status,
            201,
            "case {case:?}: the run under test must be started, got {} / {}",
            created.status,
            String::from_utf8_lossy(&created.body)
        );
        let started = created.json();

        let mut patch = deployment.clone();
        patch
            .as_object_mut()
            .expect("the patch is an object")
            .insert("Description".to_string(), json!(description));
        let refused = update_run(&router, &scope.application, &definition_id, 1, &patch).await;
        assert_refused(case, &refused, 400, "BadRequestException");
        let message = refused.json();
        let message = message
            .get("message")
            .or_else(|| message.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            message,
            expected_message(description),
            "case {case:?}: expected {:?}, got {message:?}",
            expected_message(description)
        );

        // Nothing was written for it: the run reads back exactly as the start left it.
        let read = get_run(&router, &scope.application, &definition_id, 1).await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: expected GetExperimentRun to answer 200, got {} / {}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        assert_eq!(
            read.json(),
            started,
            "case {case:?}: expected the refused update to leave the run as it was, got {:?}",
            read.json()
        );
    }
}

/// THE OTHER SIDE of the rule: either side ALONE is applied, so the refusal above is about the
/// two travelling together and not about any one member.
#[tokio::test]
async fn either_side_of_the_rule_on_its_own_is_applied() {
    let router = router();
    let scope = scope(&router, "run-metadata-alone").await;

    // (case, the patch, the member it moves, what the run must then report for it)
    let rows: Vec<(&str, Value, &str, Value)> = vec![
        (
            "the description alone",
            json!({ "Description": "renamed cohort" }),
            "Description",
            json!("renamed cohort"),
        ),
        (
            "the exposure alone",
            json!({ "ExposurePercentage": 75.0 }),
            "ExposurePercentage",
            json!(75.0),
        ),
        (
            "the treatment overrides alone",
            json!({ "TreatmentOverrides": { "Inline": { "entity-9": "c" } } }),
            "TreatmentOverrides",
            json!({ "Inline": { "entity-9": "c" } }),
        ),
        (
            "the deployment parameters alone, which move no reported member",
            json!({ "DeploymentParameters": { "Tags": { "owner": "experiments" } } }),
            "Description",
            json!("as started"),
        ),
    ];

    for (index, (case, patch, member, expected)) in rows.iter().enumerate() {
        let definition = create_test_definition(&router, &scope, &format!("alone-{index}")).await;
        let definition_id = id_of(case, &definition);
        let created = start_run(&router, &scope.application, &definition_id, &started_run()).await;
        assert_eq!(
            created.status,
            201,
            "case {case:?}: the run under test must be started, got {} / {}",
            created.status,
            String::from_utf8_lossy(&created.body)
        );

        let answered = update_run(&router, &scope.application, &definition_id, 1, patch).await;
        assert_eq!(
            answered.status,
            200,
            "case {case:?}: expected the update to be applied, got {} / {}",
            answered.status,
            String::from_utf8_lossy(&answered.body)
        );

        // What the update wrote is what the read reports.
        let read = get_run(&router, &scope.application, &definition_id, 1).await;
        let reported = read.json();
        let actual = reported.get(*member).cloned().unwrap_or(Value::Null);
        let matches = match (&actual, expected) {
            (Value::Number(got), Value::Number(want)) => {
                (got.as_f64().unwrap_or_default() - want.as_f64().unwrap_or_default()).abs() < 1e-6
            }
            (got, want) => got == want,
        };
        assert!(
            matches,
            "case {case:?}: expected {member} {expected:?}, got {actual:?} in {reported:?}"
        );
    }
}
