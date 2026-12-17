// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for how SageMaker states that a notebook instance lifecycle
//! configuration is NOT THERE.
//!
//! RULE: every call addressing a notebook instance lifecycle configuration that no record
//! is stored under is refused with HTTP 400 `ValidationException` and the sentence
//! `Unable to <action> Notebook Instance Lifecycle Config '<arn>'. (Details: Notebook
//! Instance Lifecycle Config does not exist<closing>)`, where `<action>` is the call's own
//! (a reporting call reports the describe it could not complete; the change reports the
//! update) and `<arn>` is the configuration's ARN in the Region the request signed for,
//! single-quoted. The `(Details: …)` clause is what distinguishes "the configuration is
//! gone" from any other failure of the same call, so it is present whichever call was made.
//!
//! Neither operation models a not-found error of its own
//! (`smithy_query(query="operation",operation="DeleteNotebookInstanceLifecycleConfig")`
//! lists none, the describe likewise), so the refusal is the service-common
//! `ValidationException` and the sentence is recorded behaviour.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, on the
//! shared `Emulator` harness in `inference_deployment_lifecycle`.

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, message, Emulator, ACCOUNT};

/// A base64 `OnStart` script, so a create carries a hook a later read can report.
const SCRIPT: &str = "IyEvYmluL2Jhc2gKZWNobyBoaQo=";

/// The ARN the name `name` resolves to in `region`.
fn config_arn(region: &str, name: &str) -> String {
    format!("arn:aws:sagemaker:{region}:{ACCOUNT}:notebook-instance-lifecycle-config/{name}")
}

/// The sentence a call whose `action` could not be completed answers, with the
/// `(Details: …)` clause closed the way that call closes it.
fn absent(action: &str, region: &str, name: &str, closing: &str) -> String {
    let arn = config_arn(region, name);
    format!(
        "Unable to {action} Notebook Instance Lifecycle Config '{arn}'. (Details: Notebook \
         Instance Lifecycle Config does not exist{closing})"
    )
}

/// The three calls addressed by `NotebookInstanceLifecycleConfigName`, with the action each
/// one's refusal names and how that call closes the `(Details: …)` clause: the reporting
/// call and the delete report the describe they could not complete, and the update reports
/// the update — whose clause carries no closing period.
fn calls() -> [(&'static str, &'static str, &'static str, Value); 3] {
    [
        ("DescribeNotebookInstanceLifecycleConfig", "describe", ".", json!({})),
        ("DeleteNotebookInstanceLifecycleConfig", "describe", ".", json!({})),
        (
            "UpdateNotebookInstanceLifecycleConfig",
            "update",
            "",
            json!({ "OnStart": [{ "Content": SCRIPT }] }),
        ),
    ]
}

/// RULE (see the module docs): a name nothing is stored under is refused with the service's
/// absence sentence for the call's own action, over the ARN the name resolves to.
#[tokio::test]
async fn every_call_states_an_absent_lifecycle_config_the_same_way() {
    // Rows differ along what the rule generalises over: the signed Region the ARN names
    // and the shape of the name — one character, a hyphenated name, and the longest the
    // modelled `len 0..63` admits.
    let longest = format!("a{}", "b".repeat(62));
    let names: [(&str, &str, &str); 4] = [
        ("shortest-name", "us-east-1", "a"),
        ("hyphenated-name", "us-east-1", "never-created-config"),
        ("another-region", "eu-west-3", "absent-in-another-region"),
        ("longest-name", "ap-southeast-2", longest.as_str()),
    ];

    let emulator = Emulator::new();
    // One configuration that DOES exist, so every refusal below is about the name that
    // misses rather than about an empty store.
    emulator
        .ok(
            "CreateNotebookInstanceLifecycleConfig",
            &json!({
                "NotebookInstanceLifecycleConfigName": "present-config",
                "OnStart": [{ "Content": SCRIPT }],
            }),
        )
        .await;

    for (case, region, name) in names {
        for (operation, action, closing, extra) in calls() {
            let mut body = extra
                .as_object()
                .expect("every call's extra members are an object")
                .clone();
            body.insert(
                "NotebookInstanceLifecycleConfigName".to_string(),
                json!(name),
            );
            let (status, refused) = emulator
                .call_in(region, operation, &Value::Object(body))
                .await;
            assert_eq!(
                status, 400,
                "case {case}/{operation}: a name nothing is stored under must be refused, \
                 got {status} {refused}"
            );
            assert_eq!(
                error_code(&refused),
                "ValidationException",
                "case {case}/{operation}: error code, got {refused:?}"
            );
            assert_eq!(
                message(&refused),
                absent(action, region, name, closing),
                "case {case}/{operation}: the refusal sentence, got {refused:?}"
            );
        }
    }
}

/// RULE (see the module docs): the sentence states what the store HOLDS, so it answers a
/// configuration released by `DeleteNotebookInstanceLifecycleConfig` exactly as it answers
/// one that was never created — and the configuration that stays is still readable.
#[tokio::test]
async fn a_released_lifecycle_config_is_absent_in_the_same_words() {
    let emulator = Emulator::new();
    for name in ["released-config", "kept-config"] {
        emulator
            .ok(
                "CreateNotebookInstanceLifecycleConfig",
                &json!({
                    "NotebookInstanceLifecycleConfigName": name,
                    "OnStart": [{ "Content": SCRIPT }],
                }),
            )
            .await;
    }
    emulator
        .ok(
            "DeleteNotebookInstanceLifecycleConfig",
            &json!({ "NotebookInstanceLifecycleConfigName": "released-config" }),
        )
        .await;

    for (operation, action, closing, extra) in calls() {
        let mut body = extra
            .as_object()
            .expect("every call's extra members are an object")
            .clone();
        body.insert(
            "NotebookInstanceLifecycleConfigName".to_string(),
            json!("released-config"),
        );
        let (status, refused) = emulator.call(operation, &Value::Object(body)).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case released/{operation}: a released name must be refused, got {status} {refused}"
        );
        assert_eq!(
            message(&refused),
            absent(action, "us-east-1", "released-config", closing),
            "case released/{operation}: the refusal sentence, got {refused:?}"
        );
    }

    // The configuration the delete did not name is untouched.
    let described = emulator
        .ok(
            "DescribeNotebookInstanceLifecycleConfig",
            &json!({ "NotebookInstanceLifecycleConfigName": "kept-config" }),
        )
        .await;
    assert_eq!(
        described
            .get("NotebookInstanceLifecycleConfigArn")
            .and_then(Value::as_str),
        Some(config_arn("us-east-1", "kept-config").as_str()),
        "case kept: the surviving configuration must still read back, got {described:?}"
    );
}
