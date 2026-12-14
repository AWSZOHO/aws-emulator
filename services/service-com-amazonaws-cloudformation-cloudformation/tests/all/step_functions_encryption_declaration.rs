// SPDX-License-Identifier: CC0-1.0

//! What AWS Step Functions reports for the `EncryptionConfiguration` a stack declared, read
//! back through that service's own wire with Step Functions and AWS KMS mounted beside
//! CloudFormation on one engine.
//!
//! RULE under test: **a resource a stack declares with a customer managed key reads back
//! from the owning service with the encryption configuration it is IN FORCE at — the key the
//! declaration named and the data-key reuse period, which is the one the declaration stated
//! or, where it stated none, the documented default of 300 seconds.** A client that deployed
//! the stack and then reads the resource to verify the deployment, to compute drift or to
//! decide whether a change needs a replacement reads the period in force rather than a
//! configuration with a member missing.
//!
//! The rows differ along what the rule generalises over: whether the declaration states a
//! reuse period at all, which period it states, and the `Type` the configuration carries
//! (the Amazon Web Services owned key carries neither KMS member, the period applying only
//! to customer managed keys). Every row is declared as both Step Functions types that carry
//! the property — `AWS::StepFunctions::Activity` and `AWS::StepFunctions::StateMachine` —
//! and read back through that service's own API.
//!
//! Every expected value is computed from what the row declares plus the key ARN KMS itself
//! minted, which the stack publishes as an output, never read back out of the answer being
//! checked.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::stack_lifecycle::{
    call, create_stack, member, output_value, resource_event_reason, router, xml_text, ACCOUNT_ID,
    REGION,
};
use crate::stack_owned_secret_teardown::poll_to_terminal;
use crate::step_functions_state_machine_replacement::sfn_json;

/// The stack every row is deployed in: each row is a resource of its own in it, so the whole
/// table is asserted against one settled deployment.
const STACK: &str = "step-functions-encryption-declaration";

/// The status a completed create reports.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The two values Step Functions' `EncryptionType` declares, which this type's
/// `EncryptionConfiguration.Type` states
/// (`smithy_query(query="shape",shape="EncryptionType")`).
const AWS_OWNED_KEY: &str = "AWS_OWNED_KEY";
const CUSTOMER_MANAGED_KMS_KEY: &str = "CUSTOMER_MANAGED_KMS_KEY";

/// The reuse period in force on a customer-managed configuration that states none: the
/// default the Step Functions API reference documents for `kmsDataKeyReusePeriodSeconds`
/// ("default is 300 seconds"). Spelled out here rather than imported from that service, so
/// this assertion cannot follow its implementation if it drifts.
const DOCUMENTED_DEFAULT_PERIOD: i64 = 300;

/// A period a declaration states instead, inside the modelled 60..900 range and not the
/// default, so no row passes on another's value.
const DECLARED_PERIOD: i64 = 600;

/// The workflow every declared state machine runs, and the role it runs it as — the two
/// members that type requires beside its name.
const DEFINITION: &str = r#"{"StartAt":"Done","States":{"Done":{"Type":"Pass","End":true}}}"#;

/// One row: the `EncryptionConfiguration` a declaration states, and the period the resources
/// it declares are then in force at.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    /// The suffix the row's two resources are named by.
    suffix: &'static str,
    /// The `Type` the declaration states.
    encryption_type: &'static str,
    /// The `KmsDataKeyReusePeriodSeconds` the declaration states, if any.
    declared_period: Option<i64>,
    /// The `kmsDataKeyReusePeriodSeconds` every read must report, if any.
    period_in_force: Option<i64>,
}

const ROWS: &[Row] = &[
    Row {
        case: "a customer managed key declared with no reuse period",
        suffix: "Default",
        encryption_type: CUSTOMER_MANAGED_KMS_KEY,
        declared_period: None,
        period_in_force: Some(DOCUMENTED_DEFAULT_PERIOD),
    },
    Row {
        case: "a customer managed key declared with a reuse period of its own",
        suffix: "Stated",
        encryption_type: CUSTOMER_MANAGED_KMS_KEY,
        declared_period: Some(DECLARED_PERIOD),
        period_in_force: Some(DECLARED_PERIOD),
    },
    Row {
        case: "the Amazon Web Services owned key, which the period does not apply to",
        suffix: "Owned",
        encryption_type: AWS_OWNED_KEY,
        declared_period: None,
        period_in_force: None,
    },
];

/// The logical id of the row's activity and of its state machine.
fn activity_logical_id(row: &Row) -> String {
    format!("Activity{}", row.suffix)
}
fn machine_logical_id(row: &Row) -> String {
    format!("Machine{}", row.suffix)
}

/// The name the row's activity and state machine are declared under, so the ARN Step
/// Functions holds each under is computed rather than read back.
fn activity_name(row: &Row) -> String {
    format!("{STACK}-activity-{}", row.suffix)
}
fn machine_name(row: &Row) -> String {
    format!("{STACK}-machine-{}", row.suffix)
}

/// The ARN Step Functions holds a resource of `name` under, which is a total function of the
/// Region, the account and the name.
fn states_arn(resource: &str, name: &str) -> String {
    format!("arn:aws:states:{REGION}:{ACCOUNT_ID}:{resource}:{name}")
}

/// The `EncryptionConfiguration` a row declares, naming the key the stack itself creates.
fn encryption_configuration(row: &Row) -> Value {
    let mut configuration = json!({ "Type": row.encryption_type });
    if row.encryption_type == CUSTOMER_MANAGED_KMS_KEY {
        configuration["KmsKeyId"] = json!({"Fn::GetAtt": ["EncryptionKey", "Arn"]});
    }
    if let Some(period) = row.declared_period {
        configuration["KmsDataKeyReusePeriodSeconds"] = json!(period);
    }
    configuration
}

/// The template every row is deployed by: the KMS key the configurations name, and per row
/// an activity and a state machine declaring that configuration.
fn template() -> String {
    let mut resources = serde_json::Map::new();
    resources.insert(
        "EncryptionKey".to_string(),
        json!({
            "Type": "AWS::KMS::Key",
            "Properties": {"Description": "the key the declared workflows are encrypted under"},
        }),
    );
    for row in ROWS {
        resources.insert(
            activity_logical_id(row),
            json!({
                "Type": "AWS::StepFunctions::Activity",
                "Properties": {
                    "Name": activity_name(row),
                    "EncryptionConfiguration": encryption_configuration(row),
                },
            }),
        );
        resources.insert(
            machine_logical_id(row),
            json!({
                "Type": "AWS::StepFunctions::StateMachine",
                "Properties": {
                    "StateMachineName": machine_name(row),
                    "DefinitionString": DEFINITION,
                    "RoleArn": format!("arn:aws:iam::{ACCOUNT_ID}:role/StatesExecutionRole"),
                    "EncryptionConfiguration": encryption_configuration(row),
                },
            }),
        );
    }
    json!({
        "Resources": resources,
        "Outputs": {"KeyArn": {"Value": {"Fn::GetAtt": ["EncryptionKey", "Arn"]}}},
    })
    .to_string()
}

/// What Step Functions answers for one resource, which it must hold.
async fn described(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    request: &Value,
) -> Value {
    let (status_code, answered) = sfn_json(router, operation, request).await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: expected Step Functions to answer {operation} for {request}, got \
         {status_code} {answered}"
    );
    answered
}

/// Assert that `answered` reports the configuration the row's declaration is in force at.
fn assert_in_force(case: &str, reader: &str, answered: &Value, key_arn: &str, row: &Row) {
    let configuration = answered
        .get("encryptionConfiguration")
        .unwrap_or_else(|| panic!("case {case:?}: no encryptionConfiguration in {answered}"));
    assert_eq!(
        configuration.get("type"),
        Some(&json!(row.encryption_type)),
        "case {case:?}: expected {reader} to report the declared encryption type, got \
         {configuration}"
    );
    let expected_key =
        (row.encryption_type == CUSTOMER_MANAGED_KMS_KEY).then(|| json!(key_arn));
    assert_eq!(
        configuration.get("kmsKeyId"),
        expected_key.as_ref(),
        "case {case:?}: expected {reader} to report the key the declaration named, got \
         {configuration}"
    );
    assert_eq!(
        configuration.get("kmsDataKeyReusePeriodSeconds"),
        row.period_in_force.map(Value::from).as_ref(),
        "case {case:?}: expected {reader} to report the reuse period in force, got \
         {configuration}"
    );
}

#[tokio::test]
async fn a_declared_encryption_configuration_reads_back_at_the_values_it_is_in_force_at() {
    let router = router();
    let (status_code, body) = create_stack(&router, STACK, &template(), &[]).await;
    assert_eq!(
        status_code, 200,
        "CreateStack must answer 200, got {status_code} {body}"
    );
    let settled = poll_to_terminal(&router, "the declared workflows", STACK).await;
    let stack_status = xml_text(&settled, "StackStatus").unwrap_or_default();
    if stack_status != CREATE_COMPLETE {
        // What a resource the deployment could not create failed with, so a refusal the
        // owning service answered is diagnosed rather than merely counted.
        let mut refusals = Vec::new();
        for row in ROWS {
            for logical_id in [activity_logical_id(row), machine_logical_id(row)] {
                let reason =
                    resource_event_reason(&router, STACK, &logical_id, "CREATE_FAILED").await;
                if !reason.is_empty() {
                    refusals.push(format!("{logical_id}: {reason}"));
                }
            }
        }
        panic!(
            "expected the stack to complete, got {stack_status:?} with {refusals:?} in {settled}"
        );
    }

    // The key the configurations name is the one KMS really minted, which the stack
    // publishes: the expected `kmsKeyId` of every customer-managed row.
    let key_arn = output_value(&settled, "KeyArn")
        .unwrap_or_else(|| panic!("the stack published no KeyArn in {settled}"));
    assert!(
        key_arn.starts_with(&format!("arn:aws:kms:{REGION}:{ACCOUNT_ID}:key/")),
        "expected the published KeyArn to be a KMS key ARN, got {key_arn:?}"
    );

    for row in ROWS {
        let case = row.case;

        let answered = described(
            &router,
            case,
            "DescribeActivity",
            &json!({"activityArn": states_arn("activity", &activity_name(row))}),
        )
        .await;
        assert_in_force(case, "DescribeActivity", &answered, &key_arn, row);

        let answered = described(
            &router,
            case,
            "DescribeStateMachine",
            &json!({"stateMachineArn": states_arn("stateMachine", &machine_name(row))}),
        )
        .await;
        assert_in_force(case, "DescribeStateMachine", &answered, &key_arn, row);
    }
}

// ---------------------------------------------------------------------------
// A CHANGED declaration of an activity
// ---------------------------------------------------------------------------

// The rule below is the other half of the same hand-off the suite header states: what a stack
// does with a declaration that asks an activity for a configuration Step Functions does not
// change on one that already exists.

/// The reuse period an activity is deployed with, and the one the second deployment declares
/// instead — both inside the modelled 60..900 range and neither the documented default, so no
/// assertion below can pass on a defaulted value.
const PERIOD_BEFORE: i64 = 120;
const PERIOD_AFTER: i64 = 240;

/// One row of the update table: whether the declaration NAMES the activity itself, and what
/// the deployment of the changed declaration must therefore do.
#[derive(Debug, Clone, Copy)]
struct UpdateRow {
    case: &'static str,
    /// The stack the row is deployed in — one per row, each deployed and then updated.
    stack: &'static str,
    /// The `Name` the declaration states, or `""` for the declaration that states none and so
    /// is deployed under the name CloudFormation generates.
    declared_name: &'static str,
    /// Whether the changed declaration is deployed by REPLACING the activity: an activity
    /// CloudFormation named itself is replaced under a name of its own, where one the template
    /// names is asked of Step Functions under the name it already holds — which that service
    /// refuses, an activity of that name existing already.
    replaced: bool,
}

const UPDATE_ROWS: &[UpdateRow] = &[
    UpdateRow {
        case: "an activity the template names itself",
        stack: "step-functions-activity-named-change",
        declared_name: "step-functions-activity-named-change-worker",
        replaced: false,
    },
    UpdateRow {
        case: "an activity under the name CloudFormation generated",
        stack: "step-functions-activity-generated-change",
        declared_name: "",
        replaced: true,
    },
];

/// The activity a row declares, encrypted under the stack's own key with `period` as its reuse
/// period.
fn activity_only_template(row: &UpdateRow, period: i64) -> String {
    let mut properties = serde_json::Map::new();
    if !row.declared_name.is_empty() {
        properties.insert("Name".to_string(), json!(row.declared_name));
    }
    properties.insert(
        "EncryptionConfiguration".to_string(),
        json!({
            "Type": CUSTOMER_MANAGED_KMS_KEY,
            "KmsKeyId": {"Fn::GetAtt": ["EncryptionKey", "Arn"]},
            "KmsDataKeyReusePeriodSeconds": period,
        }),
    );
    json!({
        "Resources": {
            "EncryptionKey": {
                "Type": "AWS::KMS::Key",
                "Properties": {"Description": "the key the declared activity is encrypted under"},
            },
            "Worker": {"Type": "AWS::StepFunctions::Activity", "Properties": properties},
        },
    })
    .to_string()
}

/// The physical id the stack publishes for its `Worker` resource, which for this type is the
/// activity's ARN.
async fn activity_physical_id(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let (status_code, body) = call(
        router,
        "DescribeStackResource",
        &[
            member("StackName", stack),
            member("LogicalResourceId", "Worker"),
        ],
    )
    .await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: expected DescribeStackResource to answer, got {status_code} {body}"
    );
    xml_text(&body, "PhysicalResourceId").unwrap_or_default()
}

/// The `kmsDataKeyReusePeriodSeconds` Step Functions reports for the activity `arn`, or `None`
/// where it holds no such activity at all.
async fn reported_period(router: &MultiServiceRouter, arn: &str) -> Option<i64> {
    let (status_code, answered) = sfn_json(router, "DescribeActivity", &json!({"activityArn": arn})).await;
    if status_code != 200 {
        return None;
    }
    answered
        .get("encryptionConfiguration")
        .and_then(|configuration| configuration.get("kmsDataKeyReusePeriodSeconds"))
        .and_then(Value::as_i64)
}

/// RULE: an `EncryptionConfiguration` is Step Functions' to set when it CREATES an activity —
/// that service publishes no call that changes one — so a changed declaration is deployed by
/// creating the activity the declaration describes, and that service decides the outcome: an
/// activity CloudFormation named itself is really replaced, under a name of its own, while one
/// the template names is asked for under the name it already holds and refused, which fails the
/// resource with that service's own refusal and leaves the activity exactly as it was.
#[tokio::test]
async fn a_changed_activity_declaration_is_deployed_through_that_services_own_create() {
    for row in UPDATE_ROWS {
        let case = row.case;
        let router = router();
        let (status_code, body) = create_stack(
            &router,
            row.stack,
            &activity_only_template(row, PERIOD_BEFORE),
            &[],
        )
        .await;
        assert_eq!(
            status_code, 200,
            "case {case:?}: CreateStack must answer 200, got {status_code} {body}"
        );
        let settled = poll_to_terminal(&router, case, row.stack).await;
        let stack_status = xml_text(&settled, "StackStatus").unwrap_or_default();
        assert_eq!(
            stack_status, CREATE_COMPLETE,
            "case {case:?}: expected the stack to complete, got {stack_status:?} in {settled}"
        );
        let before = activity_physical_id(&router, case, row.stack).await;
        assert_eq!(
            reported_period(&router, &before).await,
            Some(PERIOD_BEFORE),
            "case {case:?}: expected Step Functions to hold the activity {before:?} at the \
             declared period"
        );

        let (status_code, body) = call(
            &router,
            "UpdateStack",
            &[
                member("StackName", row.stack),
                member(
                    "TemplateBody",
                    &activity_only_template(row, PERIOD_AFTER),
                ),
            ],
        )
        .await;
        assert_eq!(
            status_code, 200,
            "case {case:?}: UpdateStack must answer 200, got {status_code} {body}"
        );
        let settled = poll_to_terminal(&router, case, row.stack).await;
        let stack_status = xml_text(&settled, "StackStatus").unwrap_or_default();

        if row.replaced {
            assert_eq!(
                stack_status, "UPDATE_COMPLETE",
                "case {case:?}: expected the replacement to complete, got {stack_status:?} in \
                 {settled}"
            );
            // The handle the stack publishes is the activity the create minted, which carries
            // the configuration the declaration now states; the one it replaced is gone.
            let after = activity_physical_id(&router, case, row.stack).await;
            assert_ne!(
                after, before,
                "case {case:?}: expected the replacement to publish an activity of its own"
            );
            assert_eq!(
                reported_period(&router, &after).await,
                Some(PERIOD_AFTER),
                "case {case:?}: expected the replacement to carry the declared period"
            );
            assert_eq!(
                reported_period(&router, &before).await,
                None,
                "case {case:?}: expected the replaced activity {before:?} to be taken down"
            );
        } else {
            assert_ne!(
                stack_status, "UPDATE_COMPLETE",
                "case {case:?}: expected the update to fail, got {stack_status:?} in {settled}"
            );
            // The diagnosis a client reads is the owning service's own refusal, carried in the
            // shape a resource provider reports a failure in.
            let reason = resource_event_reason(&router, row.stack, "Worker", "UPDATE_FAILED").await;
            assert!(
                reason.contains("Resource handler returned message:")
                    && reason.contains("HandlerErrorCode:"),
                "case {case:?}: expected a resource-handler failure, got {reason:?}"
            );
            // ...and nothing of the change reached the activity.
            assert_eq!(
                activity_physical_id(&router, case, row.stack).await,
                before,
                "case {case:?}: expected the stack to keep publishing the activity it had"
            );
            assert_eq!(
                reported_period(&router, &before).await,
                Some(PERIOD_BEFORE),
                "case {case:?}: expected the activity to keep the period it was created with"
            );
        }
    }
}
