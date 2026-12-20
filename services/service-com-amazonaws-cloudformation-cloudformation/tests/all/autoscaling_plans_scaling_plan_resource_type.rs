// SPDX-License-Identifier: CC0-1.0

//! `AWS::AutoScalingPlans::ScalingPlan` is a type a template may DECLARE: every operation that
//! submits a template admits a body declaring one, and the catalogue entries behind that say what
//! a resource of the type is identified by, what it reports and which of its properties no
//! handler of the type takes.
//!
//! The rule under test: **a resource type Amazon Web Services publishes belongs to the catalogue
//! a submitted template is held to, so a body declaring it is admitted and the type reports the
//! identity and the return values its own schema publishes** — the half of the rule this crate
//! owns on its own. It is the mirror of `unrecognized_resource_types.rs`, which pins the other
//! direction: a type CloudFormation does NOT know is refused `Template format error:
//! Unrecognized resource types: [<types>]`, and that refusal must never be the answer for a type
//! AWS publishes.
//!
//! What the stack then DOES with the declaration — the `CreateScalingPlan`, `UpdateScalingPlan`
//! and `DeleteScalingPlan` calls, the plan a client reads back, its removal with the stack and
//! the refusals it answers — needs AWS Auto Scaling mounted beside this one, so it lives in the
//! router's own cross-service suite
//! (`core/router/tests/all/cloudformation_provisions_autoscaling_plans.rs`). This suite asserts
//! admission and the per-type catalogue entries, which is what a client sees before any resource
//! is attempted.
//!
//! The rows differ along what the rule generalises over: how many scaling instructions the
//! declaration carries and which namespace each names, how the application source identifies the
//! application, the template spelling (JSON and YAML), how many plans one body declares, and
//! whether the declaration stands beside a resource of another type.

use service_com_amazonaws_cloudformation_cloudformation::state::primary_identifier;
use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized, AWS_RESOURCE_TYPES,
};
use service_com_amazonaws_cloudformation_cloudformation::state::template::{
    name_property_candidates, published_attribute_names, read_only_properties,
    IMPLEMENTED_RESOURCE_TYPES,
};

use crate::stack_lifecycle::{call, create_stack, member, router, xml_text};

/// The resource type under test, spelled as AWS's own resource-type reference publishes it (the
/// middle segment is that service model's `awsService.cloudFormationName`).
const SCALING_PLAN: &str = "AWS::AutoScalingPlans::ScalingPlan";

/// The fixed form of the refusal a type CloudFormation does not know is answered with, which no
/// row here may ever see.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// One row: a template body declaring at least one plan, and the name of the stack it is
/// submitted under.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: String,
}

/// One scaling instruction as a template spells it: the owning API's own members, which a
/// resource type publishes under exactly those names.
fn instruction_json(namespace: &str, resource_id: &str, dimension: &str, metric: &str) -> String {
    format!(
        r#"{{"ServiceNamespace": "{namespace}",
             "ResourceId": "{resource_id}",
             "ScalableDimension": "{dimension}",
             "MinCapacity": 3,
             "MaxCapacity": 6,
             "TargetTrackingConfigurations": [{{
               "PredefinedScalingMetricSpecification": {{
                 "PredefinedScalingMetricType": "{metric}"}},
               "TargetValue": 70.0}}]}}"#
    )
}

/// The DynamoDB instruction every row but the two-namespace one carries.
fn dynamodb_instruction() -> String {
    instruction_json(
        "dynamodb",
        "table/asp-orders",
        "dynamodb:table:ReadCapacityUnits",
        "DynamoDBReadCapacityUtilization",
    )
}

/// The Amazon ECS instruction the two-namespace row carries beside it.
fn ecs_instruction() -> String {
    instruction_json(
        "ecs",
        "service/default/asp-webapp",
        "ecs:service:DesiredCount",
        "ECSServiceAverageCPUUtilization",
    )
}

fn rows() -> Vec<Row> {
    let dynamodb = dynamodb_instruction();
    let ecs = ecs_instruction();
    vec![
        // One instruction, the stack itself as the application source, with every return value
        // the type publishes read back through `Outputs`.
        Row {
            case: "one instruction sourced from the stack, with every return value read back",
            stack_name: "asp-scaling-plan-admitted",
            template: format!(
                r#"{{"AWSTemplateFormatVersion": "2010-09-09",
                     "Resources": {{"BoundPlan": {{"Type": "{SCALING_PLAN}",
                       "Properties": {{
                         "ApplicationSource": {{"CloudFormationStackARN": {{"Ref": "AWS::StackId"}}}},
                         "ScalingInstructions": [{dynamodb}]}}}}}},
                     "Outputs": {{"PlanRef": {{"Value": {{"Ref": "BoundPlan"}}}},
                       "PlanArn": {{"Value":
                         {{"Fn::GetAtt": ["BoundPlan", "ScalingPlanArn"]}}}},
                       "PlanName": {{"Value":
                         {{"Fn::GetAtt": ["BoundPlan", "ScalingPlanName"]}}}},
                       "PlanVersion": {{"Value":
                         {{"Fn::GetAtt": ["BoundPlan", "ScalingPlanVersion"]}}}}}}}}"#
            ),
        },
        // Two instructions over two namespaces, with a tag set as the application source.
        Row {
            case: "two instructions over two namespaces, sourced from a tag set",
            stack_name: "asp-scaling-plan-tagged",
            template: format!(
                r#"{{"Resources": {{"TaggedPlan": {{"Type": "{SCALING_PLAN}",
                     "Properties": {{
                       "ApplicationSource": {{"TagFilters": [
                         {{"Key": "asp-suite", "Values": ["tagged"]}}]}},
                       "ScalingInstructions": [{dynamodb}, {ecs}]}}}}}}}}"#
            ),
        },
        // The YAML spelling, with a short-form intrinsic reading a published attribute.
        Row {
            case: "the YAML spelling, with a short-form intrinsic",
            stack_name: "asp-scaling-plan-yaml",
            template: "\
Resources:
  YamlPlan:
    Type: AWS::AutoScalingPlans::ScalingPlan
    Properties:
      ApplicationSource:
        CloudFormationStackARN: !Ref AWS::StackId
      ScalingInstructions:
        - ServiceNamespace: dynamodb
          ResourceId: table/asp-orders
          ScalableDimension: dynamodb:table:ReadCapacityUnits
          MinCapacity: 3
          MaxCapacity: 6
          TargetTrackingConfigurations:
            - PredefinedScalingMetricSpecification:
                PredefinedScalingMetricType: DynamoDBReadCapacityUtilization
              TargetValue: 70.0
Outputs:
  PlanName:
    Value: !GetAtt YamlPlan.ScalingPlanName
"
            .to_string(),
        },
        // Two plans in one body, beside a resource of another type: the catalogue admits every
        // type a body declares or none of them.
        Row {
            case: "two plans beside a resource of another type",
            stack_name: "asp-scaling-plan-mixed",
            template: format!(
                r#"{{"Resources": {{
                     "First": {{"Type": "{SCALING_PLAN}",
                       "Properties": {{
                         "ApplicationSource": {{"TagFilters": [
                           {{"Key": "asp-suite", "Values": ["first"]}}]}},
                         "ScalingInstructions": [{dynamodb}]}}}},
                     "Second": {{"Type": "{SCALING_PLAN}",
                       "Properties": {{
                         "ApplicationSource": {{"TagFilters": [
                           {{"Key": "asp-suite", "Values": ["second"]}}]}},
                         "ScalingInstructions": [{ecs}]}}}},
                     "Topic": {{"Type": "AWS::SNS::Topic",
                       "Properties": {{"TopicName": "asp-scaling-plan-topic"}}}}}}}}"#
            ),
        },
    ]
}

/// Assert one answer admitted the body rather than refusing its resource types.
fn assert_admitted(case: &str, status: u16, body: &str) {
    let message = xml_text(body, "Message").unwrap_or_default();
    assert!(
        !message.starts_with(UNRECOGNIZED_PREFIX),
        "case {case:?}: expected a type Amazon Web Services publishes to be recognised, got \
         {message:?}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 for a body declaring a published type, got {status} \
         with body {body}"
    );
}

/// Every operation that submits a template for deployment admits a body declaring the type, and
/// so does the operation whose whole answer is a verdict on the body.
#[tokio::test]
async fn every_operation_that_takes_a_template_admits_the_scaling_plan_type() {
    for row in rows() {
        let router = router();
        let (status, body) = create_stack(&router, row.stack_name, &row.template, &[]).await;
        assert_admitted(row.case, status, &body);
        let stack_id = xml_text(&body, "StackId").unwrap_or_default();
        assert!(
            stack_id.contains(":stack/"),
            "case {:?}: expected CreateStack to answer a stack id, got {body}",
            row.case
        );

        let (status, body) = call(
            &router,
            "ValidateTemplate",
            &[member("TemplateBody", &row.template)],
        )
        .await;
        assert_admitted(row.case, status, &body);

        let (status, body) = call(
            &router,
            "CreateChangeSet",
            &[
                member("StackName", &format!("{}-change-set", row.stack_name)),
                member("ChangeSetName", "a-change-set"),
                member("ChangeSetType", "CREATE"),
                member("TemplateBody", &row.template),
            ],
        )
        .await;
        assert_admitted(row.case, status, &body);
    }
}

/// The catalogue entries the rule rests on: the type is published, recognised and implemented, a
/// near-miss spelling of it still is not, and it reports the identity and the return values its
/// own schema publishes.
#[test]
fn the_catalogue_publishes_the_scaling_plan_type_and_what_it_returns() {
    assert!(
        AWS_RESOURCE_TYPES.contains(&SCALING_PLAN),
        "expected {SCALING_PLAN:?} in the published catalogue, it is absent"
    );
    assert!(
        is_published(SCALING_PLAN) && is_recognized(SCALING_PLAN),
        "expected {SCALING_PLAN:?} to be a type a template may declare, it is not"
    );
    assert!(
        IMPLEMENTED_RESOURCE_TYPES.contains(&SCALING_PLAN),
        "expected {SCALING_PLAN:?} to be a type this emulator publishes return values for, it is \
         absent"
    );

    // The catalogue is a list of names, not a shape test: a name it does not carry stays
    // unrecognised however close it is to one it does.
    for misspelled in [
        "AWS::AutoScalingPlans::ScalingPlans",
        "AWS::AutoScalingPlans::Plan",
        "AWS::AutoscalingPlans::ScalingPlan",
        "AWS::AutoScaling::ScalingPlan",
    ] {
        assert!(
            !is_recognized(misspelled),
            "expected {misspelled:?} to stay unrecognised, it is recognised"
        );
    }

    // A plan publishes the ARN built around the name it was created under — the string its `Ref`
    // returns as well — beside that name and the version AWS Auto Scaling assigned it.
    assert_eq!(
        published_attribute_names(SCALING_PLAN),
        &["ScalingPlanArn", "ScalingPlanName", "ScalingPlanVersion"],
        "expected the ARN, the name and the version to be what a plan publishes, got {:?}",
        published_attribute_names(SCALING_PLAN)
    );
    assert_eq!(
        primary_identifier::properties(SCALING_PLAN),
        vec!["ScalingPlanArn".to_string()],
        "expected the plan's ARN to be its identity, got {:?}",
        primary_identifier::properties(SCALING_PLAN)
    );

    // All three are values no handler of the type takes — `CreateScalingPlan`'s name member is
    // CloudFormation's to decide, its version is that service's to assign and no call of it
    // carries an ARN at all — so a declaration carrying one is deployed as though it had not, and
    // none of them names the resource.
    assert_eq!(
        read_only_properties(SCALING_PLAN),
        published_attribute_names(SCALING_PLAN),
        "expected the plan's read-only properties to be the three it publishes, got {:?}",
        read_only_properties(SCALING_PLAN)
    );
    assert!(
        !name_property_candidates(SCALING_PLAN).contains(&"ScalingPlanName".to_string()),
        "expected the plan's name to be CloudFormation's to generate, got {:?}",
        name_property_candidates(SCALING_PLAN)
    );
}
