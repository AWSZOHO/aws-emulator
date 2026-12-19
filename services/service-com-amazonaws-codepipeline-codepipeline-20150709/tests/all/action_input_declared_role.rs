// SPDX-License-Identifier: CC0-1.0

//! WHICH role an action execution's input names, read back over the wire the service
//! speaks (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: CodePipeline_20150709.ListActionExecutions`).
//!
//! The rule under test: `ActionExecutionInput$roleArn` is "the ARN of the IAM service role
//! that performs the declared action[, which] is assumed through the roleArn for the
//! pipeline" (`smithy_query query="shape" shape="ActionExecutionInput"`), so the member
//! names the role the ACTION's own declaration gave it — the one assumed THROUGH the
//! pipeline's role — and an action whose declaration gave it none reports no such member at
//! all, whatever the action's category. The pipeline's own role is the role that assume is
//! made from, not a role the declaration handed any action, so it is never reported here;
//! `RuleExecutionInput$roleArn` is projected from the rule's own declaration the same way.
//!
//! The rows differ along what the rule generalises over: whether an action declares a
//! `roleArn` of its own, which action of the execution declares it, and the CATEGORY of the
//! action reporting it (a `Source` action that reads an object, a `Deploy` action that
//! delivers one) — with the pipeline's own role held constant across every row, so a record
//! reporting it would be visible.
//!
//! The harness is `tests/all/execution_engine.rs`'s, because an action execution is only
//! recorded for an action an execution has REACHED, which takes the source action's real
//! work against the emulated Amazon S3 service; every assertion goes through the router.

use serde_json::{json, Value};

use crate::execution_engine::{
    action_detail, artifact_bucket, creation_run, declaration, deploy_stage, source_stage,
    wait_for_terminal, Emulator,
};

/// The bucket each row's source object lives in.
const SOURCE_BUCKET: &str = "declared-role-source";

/// The key of that object.
const SOURCE_KEY: &str = "source.zip";

/// The bucket each row's deploy action delivers to.
const DELIVERY_BUCKET: &str = "declared-role-delivery";

/// The artifact the source action produces and the deploy action consumes.
const ARTIFACT: &str = "Bundle";

/// The names the harness's stages give their actions.
const SOURCE_ACTION: &str = "Src";
/// See [`SOURCE_ACTION`].
const DEPLOY_ACTION: &str = "Dep";

/// A role an action may declare as its own, satisfying `RoleArn`'s modelled
/// `^arn:aws(-[\w]+)*:iam::[0-9]{12}:role/` pattern.
const ACTION_ROLE: &str = "arn:aws:iam::123456789012:role/service-role/cp-action";

/// A SECOND such role, so a row that declares one on each action cannot pass by reporting
/// one role twice.
const OTHER_ACTION_ROLE: &str = "arn:aws:iam::123456789012:role/service-role/cp-other";

/// The role every pipeline of this suite runs as, which `execution_engine::declaration`
/// puts on the pipeline — the value no action execution of any row may report.
const PIPELINE_ROLE: &str = "arn:aws:iam::123456789012:role/service-role/cp";

/// One row of the table below: a pipeline and the `roleArn` each of its two actions
/// declares.
struct Row {
    case: &'static str,
    pipeline: &'static str,
    source_role: Option<&'static str>,
    deploy_role: Option<&'static str>,
}

/// The rows: every combination of "declares a role of its own" across the two categories,
/// so the rule is asserted for a `Source` and a `Deploy` action both ways round.
const ROWS: &[Row] = &[
    Row {
        case: "neither action declares a role of its own",
        pipeline: "declared-role-none",
        source_role: None,
        deploy_role: None,
    },
    Row {
        case: "the source action declares a role and the deploy action does not",
        pipeline: "declared-role-source",
        source_role: Some(ACTION_ROLE),
        deploy_role: None,
    },
    Row {
        case: "the deploy action declares a role and the source action does not",
        pipeline: "declared-role-deploy",
        source_role: None,
        deploy_role: Some(ACTION_ROLE),
    },
    Row {
        case: "both actions declare a role of their own",
        pipeline: "declared-role-both",
        source_role: Some(ACTION_ROLE),
        deploy_role: Some(OTHER_ACTION_ROLE),
    },
];

/// The row's pipeline, with its artifact store in place — answering the id of the execution
/// its creation started.
async fn create(emulator: &Emulator, row: &Row) -> String {
    emulator.bucket(&artifact_bucket(row.pipeline)).await;
    let mut source = source_stage(SOURCE_BUCKET, SOURCE_KEY, ARTIFACT);
    if let Some(role) = row.source_role {
        source["actions"][0]["roleArn"] = json!(role);
    }
    let mut deploy = deploy_stage(
        "Deploy",
        ARTIFACT,
        DELIVERY_BUCKET,
        &format!("{}.zip", row.pipeline),
        false,
    );
    if let Some(role) = row.deploy_role {
        deploy["actions"][0]["roleArn"] = json!(role);
    }
    emulator
        .ok(
            "CreatePipeline",
            &declaration(row.pipeline, json!([source, deploy]), None),
        )
        .await;
    creation_run(emulator, row.pipeline).await
}

/// Everything the rule says about ONE reported record: it names the role its own
/// declaration gave it, and nothing where it gave it none.
fn assert_declared_role(case: &str, action: &str, declared: Option<&str>, detail: &Value) {
    assert_eq!(
        detail["input"].get("roleArn").and_then(Value::as_str),
        declared,
        "case {case:?}: {action} reports the role its declaration gave it, got {detail}"
    );
    assert_ne!(
        detail["input"].get("roleArn").and_then(Value::as_str),
        Some(PIPELINE_ROLE),
        "case {case:?}: {action} never reports the pipeline's own role, got {detail}"
    );
}

/// RULE: an action execution's input names the role the action DECLARES, and none where the
/// action declares none.
#[tokio::test]
async fn an_action_execution_reports_the_role_its_declaration_gave_it() {
    let emulator = Emulator::new();
    emulator.bucket(SOURCE_BUCKET).await;
    emulator.bucket(DELIVERY_BUCKET).await;
    emulator
        .put_object(SOURCE_BUCKET, SOURCE_KEY, b"the artifact bytes")
        .await;

    for row in ROWS {
        let execution = create(&emulator, row).await;
        wait_for_terminal(&emulator, row.pipeline, &execution).await;
        for (action, declared) in [
            (SOURCE_ACTION, row.source_role),
            (DEPLOY_ACTION, row.deploy_role),
        ] {
            let detail = action_detail(&emulator, row.pipeline, &execution, action).await;
            assert_declared_role(row.case, action, declared, &detail);
        }
    }
}
