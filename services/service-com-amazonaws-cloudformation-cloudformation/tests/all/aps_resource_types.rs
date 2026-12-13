// SPDX-License-Identifier: CC0-1.0

//! The four `AWS::APS::*` types are resource types a template may DECLARE: every operation that
//! submits a template admits a body declaring one, and the catalogue entries behind that say
//! what a resource of each reports.
//!
//! The rule under test: **a resource type Amazon Web Services publishes belongs to the
//! catalogue a submitted template is held to, so a body declaring it is admitted and the type
//! reports the identity and the return values its own "Return values" section publishes** —
//! the half of the rule this crate owns on its own. It is the mirror of
//! `unrecognized_resource_types.rs`, which pins the other direction: a type CloudFormation does
//! NOT know is refused `Template format error: Unrecognized resource types: [<types>]`, and
//! that refusal must never be the answer for a type AWS publishes.
//!
//! What the stack then DOES with the declaration — the calls to Amazon Managed Service for
//! Prometheus' own control plane, the identities it mints, the removal of the resources with the
//! stack and the refusals it answers — needs that service mounted beside this one, so it lives
//! in the router's own cross-service suite
//! (`core/router/tests/all/cloudformation_provisions_aps_workspaces.rs`). This suite asserts
//! admission alone, which is what a client sees before any resource is attempted.
//!
//! The rows differ along what the rule generalises over: WHICH of the four types a body
//! declares and how many of them at once, the declared properties (none at all, an alias, an
//! alias with tags, a child naming its workspace through an intrinsic), the template spelling
//! (JSON and YAML), and whether the declaration stands beside a resource of another type.

use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized, AWS_RESOURCE_TYPES,
};
use service_com_amazonaws_cloudformation_cloudformation::state::template::{
    identity_is_service_assigned, published_attribute_names, replacement_properties,
    APS_ANOMALY_DETECTOR, APS_RESOURCE_POLICY, APS_RULE_GROUPS_NAMESPACE, APS_WORKSPACE,
};

use crate::stack_lifecycle::{call, create_stack, member, router, xml_text};

/// The fixed form of the refusal a type CloudFormation does not know is answered with, which no
/// row here may ever see.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// One row: a template body declaring one or more of the types, and the name of the stack it is
/// submitted under.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: String,
}

fn rows() -> Vec<Row> {
    vec![
        // The reported case: a workspace with its alias, with every return value read back.
        Row {
            case: "a workspace with an alias, with every return value read back",
            stack_name: "aps-workspace-admitted",
            template: format!(
                r#"{{"AWSTemplateFormatVersion": "2010-09-09",
                     "Resources": {{"Workspace": {{"Type": "{APS_WORKSPACE}",
                       "Properties": {{"Alias": "metrics"}}}}}},
                     "Outputs": {{"Ref": {{"Value": {{"Ref": "Workspace"}}}},
                       "Arn": {{"Value": {{"Fn::GetAtt": ["Workspace", "Arn"]}}}},
                       "Id": {{"Value": {{"Fn::GetAtt": ["Workspace", "WorkspaceId"]}}}},
                       "Endpoint": {{"Value": {{"Fn::GetAtt": ["Workspace", "PrometheusEndpoint"]}}}}}}}}"#
            ),
        },
        // A workspace declaring NO property at all: every property of the type is optional.
        Row {
            case: "a workspace whose declaration states no property",
            stack_name: "aps-workspace-bare",
            template: format!(
                r#"{{"Resources": {{"Workspace": {{"Type": "{APS_WORKSPACE}"}}}}}}"#
            ),
        },
        // The workspace with each of its three children, each naming the workspace through an
        // intrinsic, beside a resource of another type.
        Row {
            case: "all four types in one body, beside a resource of another type",
            stack_name: "aps-estate-admitted",
            template: format!(
                r#"{{"Resources": {{
                     "Workspace": {{"Type": "{APS_WORKSPACE}",
                       "Properties": {{"Alias": "metrics",
                         "Tags": [{{"Key": "team", "Value": "observability"}}]}}}},
                     "Rules": {{"Type": "{APS_RULE_GROUPS_NAMESPACE}",
                       "Properties": {{"Name": "alerts",
                         "Workspace": {{"Fn::GetAtt": ["Workspace", "Arn"]}},
                         "Data": "groups: []\n"}}}},
                     "Policy": {{"Type": "{APS_RESOURCE_POLICY}",
                       "Properties": {{"WorkspaceArn": {{"Fn::GetAtt": ["Workspace", "Arn"]}},
                         "PolicyDocument": "{{}}"}}}},
                     "Detector": {{"Type": "{APS_ANOMALY_DETECTOR}",
                       "Properties": {{"Workspace": {{"Fn::GetAtt": ["Workspace", "Arn"]}},
                         "Alias": "up-detector",
                         "Configuration": {{"RandomCutForest": {{"Query": "sum(up)"}}}}}}}},
                     "Topic": {{"Type": "AWS::SNS::Topic",
                       "Properties": {{"TopicName": "aps-estate-topic"}}}}}}}}"#
            ),
        },
        // The YAML spelling, with the short-form intrinsic tags and two namespaces in one
        // workspace.
        Row {
            case: "the YAML spelling, with two rule groups namespaces",
            stack_name: "aps-estate-yaml",
            template: format!(
                "\
Resources:
  Workspace:
    Type: {APS_WORKSPACE}
    Properties:
      Alias: metrics
  Alerts:
    Type: {APS_RULE_GROUPS_NAMESPACE}
    Properties:
      Name: alerts
      Workspace: !GetAtt Workspace.Arn
      Data: |
        groups: []
  Recording:
    Type: {APS_RULE_GROUPS_NAMESPACE}
    Properties:
      Name: recording
      Workspace: !GetAtt Workspace.Arn
      Data: |
        groups: []
Outputs:
  AlertsArn:
    Value: !GetAtt Alerts.Arn
"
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

/// Every operation that submits a template for deployment admits a body declaring the types,
/// and so does the operation whose whole answer is a verdict on the body.
#[tokio::test]
async fn every_operation_that_takes_a_template_admits_the_prometheus_types() {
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

/// The catalogue entries the rule rests on: each type is published and recognised, a near-miss
/// spelling of one still is not, and each type reports the identity and the return values its
/// own "Return values" section publishes.
#[test]
fn the_catalogue_publishes_the_prometheus_types_and_what_they_return() {
    for resource_type in [
        APS_WORKSPACE,
        APS_ANOMALY_DETECTOR,
        APS_RESOURCE_POLICY,
        APS_RULE_GROUPS_NAMESPACE,
    ] {
        assert!(
            AWS_RESOURCE_TYPES.contains(&resource_type),
            "expected {resource_type:?} in the published catalogue, it is absent"
        );
        assert!(
            is_published(resource_type) && is_recognized(resource_type),
            "expected {resource_type:?} to be a type a template may declare, it is not"
        );
    }
    // The catalogue is a list of names, not a shape test: a name it does not carry stays
    // unrecognised however close it is to one it does.
    for misspelled in [
        "AWS::APS::Workspaces",
        "AWS::APS::RuleGroupNamespace",
        "AWS::APS::Scraper",
        "AWS::Prometheus::Workspace",
    ] {
        assert!(
            !is_recognized(misspelled),
            "expected {misspelled:?} to stay unrecognised, it is recognised"
        );
    }
    // That service mints the `ws-` and `ad-` identifiers its ARNs carry, so the identity in
    // force for those three is the one it answered rather than a name computed from the
    // template; a RESOURCE POLICY is identified by the `WorkspaceArn` its declaration states.
    for resource_type in [
        APS_WORKSPACE,
        APS_ANOMALY_DETECTOR,
        APS_RULE_GROUPS_NAMESPACE,
    ] {
        assert!(
            identity_is_service_assigned(resource_type),
            "expected the identity of {resource_type:?} to be the one that service assigns, it \
             is not"
        );
    }
    assert!(
        !identity_is_service_assigned(APS_RESOURCE_POLICY),
        "expected a resource policy to be identified by the workspace its declaration states, \
         it is not"
    );

    // (the type, the attributes its "Return values" section publishes, its create-only
    // properties beside its name)
    let catalogued: [(&str, &[&str], &[&str]); 4] = [
        (
            APS_WORKSPACE,
            &["Arn", "PrometheusEndpoint", "WorkspaceId"],
            &["KmsKeyArn"],
        ),
        (
            APS_ANOMALY_DETECTOR,
            &["AnomalyDetectorId", "Arn"],
            &["Alias", "Workspace"],
        ),
        (APS_RULE_GROUPS_NAMESPACE, &["Arn"], &["Workspace"]),
        (APS_RESOURCE_POLICY, &[], &[]),
    ];
    for (resource_type, attributes, create_only) in catalogued {
        assert_eq!(
            published_attribute_names(resource_type),
            attributes,
            "case {resource_type:?}: expected the published attributes {attributes:?}, got {:?}",
            published_attribute_names(resource_type)
        );
        assert_eq!(
            replacement_properties(resource_type),
            create_only,
            "case {resource_type:?}: expected the create-only properties {create_only:?}, got \
             {:?}",
            replacement_properties(resource_type)
        );
    }
}
