// SPDX-License-Identifier: CC0-1.0

//! The eleven `AWS::MediaLive::*` types this emulator provisions are resource types a template
//! may DECLARE, and a value outside the set one of their `enum` properties admits fails THAT
//! RESOURCE rather than the template.
//!
//! The rule under test: **a resource type Amazon Web Services publishes belongs to the catalogue
//! a submitted template is held to, so a body declaring it is admitted; a declared property whose
//! value set the type's registry schema states is then held to that set per resource, and a value
//! outside it is the stack's `PROPERTY_VALIDATION` failure — never a template-format refusal of
//! the whole body.** It is the mirror of `unrecognized_resource_types.rs`, which pins the other
//! direction: a type CloudFormation does NOT know is refused `Template format error: Unrecognized
//! resource types: [<types>]`, and that refusal must never be the answer for a type AWS
//! publishes.
//!
//! What a stack then DOES with the declarations — the calls to MediaLive's own `CreateNetwork`,
//! `CreateCluster`, `CreateChannelPlacementGroup`, `CreateSdiSource`, `CreateInput`,
//! `CreateSignalMap` and the four monitoring-template creates, the identities it reports for
//! them and their removal with the stack — is
//! `core/router/tests/all/cloudformation_medialive_estate.rs`, which needs that service mounted
//! beside this one. This suite asserts admission, the catalogue and the pre-deployment property
//! validation alone, which is what a client sees before any resource is attempted.
//!
//! The rows differ along what the rule generalises over: WHICH of the eleven types a body
//! declares and how deep in an estate it sits, the template spelling (JSON and YAML), how many
//! resources
//! of the family one body declares, whether the declarations stand beside a resource of another
//! type, and — for the validation table — which type's property is judged, how the declared value
//! differs from one the schema states (a name the set does not carry at all, a spelling differing
//! only in case) and whether the type is one whose schema states no `enum` for the property at
//! all.

use service_com_amazonaws_cloudformation_cloudformation::state::property_validation::enum_properties::{
    enum_failure_reason, MEDIALIVE_ALARM_COMPARISON_OPERATOR_VALUES,
    MEDIALIVE_ALARM_TREAT_MISSING_DATA_VALUES, MEDIALIVE_CLUSTER_TYPE_VALUES,
    MEDIALIVE_RULE_TEMPLATE_EVENT_TYPE_VALUES, MEDIALIVE_SDI_SOURCE_TYPE_VALUES,
};
use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized, AWS_RESOURCE_TYPES,
};
use service_com_amazonaws_cloudformation_cloudformation::state::template::{
    identity_is_service_assigned, name_is_create_only, replacement_properties,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, member, router, settled_stack, xml_blocks, xml_text, REGION,
};

/// The fixed form of the refusal a type CloudFormation does not know is answered with, which no
/// row here may ever see.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// The validation CloudFormation names for the check that holds a declaration's properties to
/// its type's schema. Source: `state::property_validation::PROPERTY_VALIDATION`.
const PROPERTY_VALIDATION: &str = "PROPERTY_VALIDATION";

/// The `EventType` a validation result is reported under, from the model's `EventType` enum
/// (`smithy_query(query="shape", shape="EventType")`).
const VALIDATION_ERROR: &str = "VALIDATION_ERROR";

/// `OperationEvent$ValidationFailureMode` for a validation whose failure was handled by FAILING
/// the operation, and `OperationEvent$ValidationStatus` for one the declaration did not pass.
const FAIL: &str = "FAIL";
/// See [`FAIL`].
const FAILED: &str = "FAILED";

/// The eleven resource types under test.
const ALARM_TEMPLATE_GROUP: &str = "AWS::MediaLive::CloudWatchAlarmTemplateGroup";
const ALARM_TEMPLATE: &str = "AWS::MediaLive::CloudWatchAlarmTemplate";
const RULE_TEMPLATE_GROUP: &str = "AWS::MediaLive::EventBridgeRuleTemplateGroup";
const RULE_TEMPLATE: &str = "AWS::MediaLive::EventBridgeRuleTemplate";
const SIGNAL_MAP: &str = "AWS::MediaLive::SignalMap";
const NETWORK: &str = "AWS::MediaLive::Network";
const CLUSTER: &str = "AWS::MediaLive::Cluster";
const CHANNEL_PLACEMENT_GROUP: &str = "AWS::MediaLive::ChannelPlacementGroup";
const SDI_SOURCE: &str = "AWS::MediaLive::SdiSource";
const INPUT: &str = "AWS::MediaLive::Input";
const CHANNEL: &str = "AWS::MediaLive::Channel";

/// Every type this suite covers, in the order the catalogue table below reads them.
const OWNED_TYPES: &[&str] = &[
    ALARM_TEMPLATE_GROUP,
    ALARM_TEMPLATE,
    RULE_TEMPLATE_GROUP,
    RULE_TEMPLATE,
    SIGNAL_MAP,
    NETWORK,
    CLUSTER,
    CHANNEL_PLACEMENT_GROUP,
    SDI_SOURCE,
    INPUT,
    CHANNEL,
];

/// One catalogue row: a type, the properties a declaration restating one of them REPLACES the
/// resource over, and whether MediaLive can RENAME the resource in place.
struct Catalogued {
    resource_type: &'static str,
    replacement: &'static [&'static str],
    renamable: bool,
}

fn catalogued() -> Vec<Catalogued> {
    vec![
        // The two GROUPS: `UpdateCloudWatchAlarmTemplateGroup` and
        // `UpdateEventBridgeRuleTemplateGroup` each take a group's description and nothing else,
        // so a declaration that renames one asks for a group only a create can make.
        Catalogued {
            resource_type: ALARM_TEMPLATE_GROUP,
            replacement: &[],
            renamable: false,
        },
        Catalogued {
            resource_type: RULE_TEMPLATE_GROUP,
            replacement: &[],
            renamable: false,
        },
        // The two TEMPLATES and the SIGNAL MAP: each type's update takes every property of the
        // type, its name included.
        Catalogued {
            resource_type: ALARM_TEMPLATE,
            replacement: &[],
            renamable: true,
        },
        Catalogued {
            resource_type: RULE_TEMPLATE,
            replacement: &[],
            renamable: true,
        },
        Catalogued {
            resource_type: SIGNAL_MAP,
            replacement: &[],
            renamable: true,
        },
        // A NETWORK: `UpdateNetwork` takes its name, its pools and its routes.
        Catalogued {
            resource_type: NETWORK,
            replacement: &[],
            renamable: true,
        },
        // A CLUSTER keeps the kind of cluster it is and the role its instances assume.
        Catalogued {
            resource_type: CLUSTER,
            replacement: &["ClusterType", "InstanceRoleArn"],
            renamable: true,
        },
        // A CHANNEL PLACEMENT GROUP keeps the cluster it was created in.
        Catalogued {
            resource_type: CHANNEL_PLACEMENT_GROUP,
            replacement: &["ClusterId"],
            renamable: true,
        },
        // An SDI SOURCE: `UpdateSdiSource` takes its mode, its name and its type.
        Catalogued {
            resource_type: SDI_SOURCE,
            replacement: &[],
            renamable: true,
        },
        // An INPUT keeps what it was made as: its kind, the VPC it answers in and whether it is
        // reached on premises.
        Catalogued {
            resource_type: INPUT,
            replacement: &["InputNetworkLocation", "Type", "Vpc"],
            renamable: true,
        },
        // A CHANNEL keeps the class it was made in and the VPC it egresses through.
        Catalogued {
            resource_type: CHANNEL,
            replacement: &["ChannelClass", "Vpc"],
            renamable: true,
        },
    ]
}

/// One admission row: a template body declaring one or more of the types, and the name of the
/// stack it is submitted under.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: String,
}

fn rows() -> Vec<Row> {
    vec![
        // The reported case: a monitoring group plus the template whose `GroupIdentifier` is a
        // `Ref` to it, with the published return values read back as outputs.
        Row {
            case: "an alarm template group and the template inside it",
            stack_name: "medialive-alarm-template-admitted",
            template: format!(
                r#"{{"AWSTemplateFormatVersion": "2010-09-09",
                     "Resources": {{
                       "AlarmGroup": {{"Type": "{ALARM_TEMPLATE_GROUP}",
                         "Properties": {{"Name": "medialive-admitted-group"}}}},
                       "AlarmTemplate": {{"Type": "{ALARM_TEMPLATE}",
                         "Properties": {{"Name": "medialive-admitted-template",
                           "GroupIdentifier": {{"Ref": "AlarmGroup"}},
                           "ComparisonOperator": "GreaterThanThreshold",
                           "EvaluationPeriods": 5, "MetricName": "4xxErrorRate",
                           "Period": 60, "Statistic": "Average",
                           "TargetResourceType": "CLOUDFRONT_DISTRIBUTION",
                           "Threshold": 10.0, "TreatMissingData": "notBreaching"}}}}}},
                     "Outputs": {{
                       "GroupRef": {{"Value": {{"Ref": "AlarmGroup"}}}},
                       "TemplateRef": {{"Value": {{"Ref": "AlarmTemplate"}}}},
                       "TemplateArn": {{"Value": {{"Fn::GetAtt": ["AlarmTemplate", "Arn"]}}}}}}}}"#
            ),
        },
        // The MediaLive Anywhere estate: a network, the cluster whose interface mapping names it,
        // and the placement group inside that cluster.
        Row {
            case: "a network, a cluster on it and a placement group in that cluster",
            stack_name: "medialive-anywhere-admitted",
            template: format!(
                r#"{{"Resources": {{
                     "Net": {{"Type": "{NETWORK}",
                       "Properties": {{"Name": "medialive-admitted-network",
                         "IpPools": [{{"Cidr": "10.0.0.0/24"}}],
                         "Routes": [{{"Cidr": "0.0.0.0/0", "Gateway": "10.0.0.1"}}]}}}},
                     "Cluster": {{"Type": "{CLUSTER}",
                       "Properties": {{"Name": "medialive-admitted-cluster",
                         "ClusterType": "ON_PREMISES",
                         "NetworkSettings": {{"DefaultRoute": "default",
                           "InterfaceMappings": [{{"LogicalInterfaceName": "primary",
                             "NetworkId": {{"Ref": "Net"}}}}]}}}}}},
                     "Placement": {{"Type": "{CHANNEL_PLACEMENT_GROUP}",
                       "Properties": {{"Name": "medialive-admitted-placement",
                         "ClusterId": {{"Ref": "Cluster"}}}}}}}},
                     "Outputs": {{
                       "NetworkRef": {{"Value": {{"Ref": "Net"}}}},
                       "ClusterRef": {{"Value": {{"Ref": "Cluster"}}}},
                       "PlacementRef": {{"Value": {{"Ref": "Placement"}}}}}}}}"#
            ),
        },
        // The YAML spelling with the short-form intrinsics, the rule-template family, the signal
        // map over it, an SDI source and an input — beside a resource of another service's type,
        // because the catalogue admits every type a body declares or none of them.
        Row {
            case: "the rule templates, a signal map, an SDI source and an input in YAML",
            stack_name: "medialive-monitoring-yaml",
            template: format!(
                "\
Resources:
  RuleGroup:
    Type: {RULE_TEMPLATE_GROUP}
    Properties:
      Name: medialive-yaml-rule-group
  RuleTemplate:
    Type: {RULE_TEMPLATE}
    Properties:
      Name: medialive-yaml-rule-template
      GroupIdentifier: !Ref RuleGroup
      EventType: MEDIALIVE_CHANNEL_STATE_CHANGE
      EventTargets:
        - Arn: arn:aws:sns:{REGION}:000000000000:medialive-yaml-topic
  Map:
    Type: {SIGNAL_MAP}
    Properties:
      Name: medialive-yaml-signal-map
      Description: the yaml signal map
      DiscoveryEntryPointArn: arn:aws:medialive:{REGION}:000000000000:channel:1
  Sdi:
    Type: {SDI_SOURCE}
    Properties:
      Name: medialive-yaml-sdi
      Mode: QUADRANT
      Type: QUAD
  Video:
    Type: {INPUT}
    Properties:
      Name: medialive-yaml-input
      Type: MP4_FILE
      Sources:
        - Url: s3://medialive-yaml/a.mp4
  Live:
    Type: {CHANNEL}
    Properties:
      Name: medialive-yaml-channel
      ChannelClass: SINGLE_PIPELINE
      InputAttachments:
        - InputAttachmentName: feed
          InputId: !Ref Video
      EncoderSettings:
        AudioDescriptions: []
        OutputGroups: []
        TimecodeConfig:
          Source: EMBEDDED
        VideoDescriptions: []
  Topic:
    Type: AWS::SNS::Topic
    Properties:
      TopicName: medialive-yaml-topic
Outputs:
  InputRef:
    Value: !Ref Video
  InputArn:
    Value: !GetAtt Video.Arn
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

/// Every operation that submits a template for deployment admits a body declaring the types, and
/// so does the operation whose whole answer is a verdict on the body.
#[tokio::test]
async fn every_operation_that_takes_a_template_admits_the_medialive_types() {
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
/// spelling of one still is not, the identity in force is the one MediaLive mints, and the
/// properties a restatement replaces the resource over are the ones no update of that type
/// carries.
#[test]
fn the_catalogue_publishes_the_medialive_types_and_what_they_keep() {
    for row in catalogued() {
        let resource_type = row.resource_type;
        assert!(
            AWS_RESOURCE_TYPES.contains(&resource_type),
            "case {resource_type:?}: expected it in the published catalogue, it is absent"
        );
        assert!(
            is_published(resource_type) && is_recognized(resource_type),
            "case {resource_type:?}: expected a type a template may declare, it is not"
        );
        // Every identifier of this family is one MediaLive MINTS: each create takes the
        // resource's name and no identifier of its own, and answers the id it assigned.
        assert!(
            identity_is_service_assigned(resource_type),
            "case {resource_type:?}: expected the identity to be the owning service's, it is \
             computed from the declaration"
        );
        assert_eq!(
            replacement_properties(resource_type),
            row.replacement,
            "case {resource_type:?}: expected the create-only properties beside the name, got \
             {:?}",
            replacement_properties(resource_type)
        );
        assert_eq!(
            !name_is_create_only(resource_type),
            row.renamable,
            "case {resource_type:?}: expected renamable-in-place to be {}, it is not",
            row.renamable
        );
    }
    // The catalogue covers every type this suite claims, and an `AWS::MediaLive::*` type AWS
    // publishes that no provisioner here owns is still declarable.
    let covered: Vec<&str> = catalogued().iter().map(|row| row.resource_type).collect();
    for resource_type in OWNED_TYPES {
        assert!(
            covered.contains(resource_type),
            "case {resource_type:?}: expected the catalogue table to carry it, it is absent"
        );
    }
    let also_published = "AWS::MediaLive::InputSecurityGroup";
    assert!(
        is_recognized(also_published),
        "expected {also_published:?} to stay recognised, it is not"
    );
    // The catalogue is a list of names, not a shape test: a name it does not carry stays
    // unrecognised however close it is to one it does.
    for misspelled in [
        "AWS::MediaLive::Networks",
        "AWS::MediaLive::SdiSources",
        "AWS::MediaLive::SignalMaps",
        "AWS::MediaLive::AlarmTemplate",
        "AWS::Medialive::Network",
    ] {
        assert!(
            !is_recognized(misspelled),
            "expected {misspelled:?} to stay unrecognised, it is recognised"
        );
    }
}

/// One validation result as a client reads it off `DescribeEvents`.
type ValidationRow = (String, String, String, String, String, String, String);

/// The validation RESULTS `DescribeEvents` reports for `stack`: one tuple per event whose
/// `EventType` is `VALIDATION_ERROR`, paged over the whole operation log.
async fn validation_results(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> Vec<ValidationRow> {
    let mut found = Vec::new();
    let mut next: Option<String> = None;
    loop {
        let mut members = vec![member("StackName", stack)];
        if let Some(token) = &next {
            members.push(member("NextToken", token));
        }
        let (code, body) = call(router, "DescribeEvents", &members).await;
        assert_eq!(
            code, 200,
            "case {case:?}: the operation's events must be readable, got {code} {body}"
        );
        found.extend(
            xml_blocks(&body, "member")
                .iter()
                .filter(|event| xml_text(event, "EventType").as_deref() == Some(VALIDATION_ERROR))
                .map(|event| {
                    (
                        xml_text(event, "LogicalResourceId").unwrap_or_default(),
                        xml_text(event, "EventType").unwrap_or_default(),
                        xml_text(event, "ValidationName").unwrap_or_default(),
                        xml_text(event, "ValidationStatus").unwrap_or_default(),
                        xml_text(event, "ValidationFailureMode").unwrap_or_default(),
                        xml_text(event, "ValidationStatusReason").unwrap_or_default(),
                        xml_text(event, "ValidationPath").unwrap_or_default(),
                    )
                }),
        );
        next = xml_text(&body, "NextToken");
        if next.is_none() {
            return found;
        }
    }
}

/// The logical id every validation row declares its subject under.
const SUBJECT: &str = "Subject";

/// One validation row: the type declared, the property document it carries, and the property and
/// value the schema validation must refuse — `None` for a declaration this question admits.
struct Judged {
    case: &'static str,
    stack: &'static str,
    resource_type: &'static str,
    properties: serde_json::Value,
    refused: Option<(&'static str, &'static str, &'static [&'static str])>,
}

fn judged() -> Vec<Judged> {
    vec![
        // The reported case: an alarm template whose comparison is a CloudWatch operator
        // MediaLive's own enum does not carry.
        Judged {
            case: "an alarm template comparison the schema does not state",
            stack: "medialive-alarm-comparison",
            resource_type: ALARM_TEMPLATE,
            properties: serde_json::json!({
                "Name": "medialive-bad-comparison",
                "GroupIdentifier": "a-group",
                "ComparisonOperator": "EqualToThreshold",
                "EvaluationPeriods": 5,
                "MetricName": "4xxErrorRate",
                "Period": 60,
                "Statistic": "Average",
                "TargetResourceType": "CLOUDFRONT_DISTRIBUTION",
                "Threshold": 10.0,
                "TreatMissingData": "notBreaching"
            }),
            refused: Some((
                "ComparisonOperator",
                "EqualToThreshold",
                MEDIALIVE_ALARM_COMPARISON_OPERATOR_VALUES,
            )),
        },
        // ...the same type's missing-data setting, differing from a value the schema states only
        // in CASE: the set is the schema's spelling, so this is as much outside it as a name it
        // does not carry at all.
        Judged {
            case: "an alarm template missing-data setting differing only in case",
            stack: "medialive-alarm-missing-data",
            resource_type: ALARM_TEMPLATE,
            properties: serde_json::json!({
                "Name": "medialive-bad-missing-data",
                "GroupIdentifier": "a-group",
                "ComparisonOperator": "GreaterThanThreshold",
                "EvaluationPeriods": 5,
                "MetricName": "4xxErrorRate",
                "Period": 60,
                "Statistic": "Average",
                "TargetResourceType": "CLOUDFRONT_DISTRIBUTION",
                "Threshold": 10.0,
                "TreatMissingData": "NotBreaching"
            }),
            refused: Some((
                "TreatMissingData",
                "NotBreaching",
                MEDIALIVE_ALARM_TREAT_MISSING_DATA_VALUES,
            )),
        },
        // Another type's property entirely: the kind of event a rule template matches.
        Judged {
            case: "a rule template event type the schema does not state",
            stack: "medialive-rule-event-type",
            resource_type: RULE_TEMPLATE,
            properties: serde_json::json!({
                "Name": "medialive-bad-event-type",
                "GroupIdentifier": "a-group",
                "EventType": "MEDIALIVE_CHANNEL_STATE_CHANGED"
            }),
            refused: Some((
                "EventType",
                "MEDIALIVE_CHANNEL_STATE_CHANGED",
                MEDIALIVE_RULE_TEMPLATE_EVENT_TYPE_VALUES,
            )),
        },
        // ...and two more, on the SDI source and the cluster: the same question over sets of two
        // and of one.
        Judged {
            case: "an SDI source type the schema does not state",
            stack: "medialive-sdi-type",
            resource_type: SDI_SOURCE,
            properties: serde_json::json!({
                "Name": "medialive-bad-sdi",
                "Mode": "QUADRANT",
                "Type": "DUAL"
            }),
            refused: Some(("Type", "DUAL", MEDIALIVE_SDI_SOURCE_TYPE_VALUES)),
        },
        Judged {
            case: "a cluster type the schema does not state",
            stack: "medialive-cluster-type",
            resource_type: CLUSTER,
            properties: serde_json::json!({
                "Name": "medialive-bad-cluster",
                "ClusterType": "IN_CLOUD"
            }),
            refused: Some(("ClusterType", "IN_CLOUD", MEDIALIVE_CLUSTER_TYPE_VALUES)),
        },
        // A declaration whose every stated value IS in its set passes this question, so the
        // operation records no validation result about it at all.
        Judged {
            case: "a rule template whose event type the schema states",
            stack: "medialive-rule-event-type-valid",
            resource_type: RULE_TEMPLATE,
            properties: serde_json::json!({
                "Name": "medialive-good-event-type",
                "GroupIdentifier": "a-group",
                "EventType": "SIGNAL_MAP_ACTIVE_ALARM"
            }),
            refused: None,
        },
        // A type whose schema states no `enum` for the property it declares carries no value for
        // this question to judge: a network's name is free text, so nothing is reported about it.
        Judged {
            case: "a network, whose properties carry no schema-stated value set",
            stack: "medialive-network-no-enum",
            resource_type: NETWORK,
            properties: serde_json::json!({
                "Name": "medialive-no-enum-network",
                "IpPools": [{"Cidr": "10.0.0.0/24"}]
            }),
            refused: None,
        },
    ]
}

/// Every judged row: a value outside the set its type's schema states fails the operation at the
/// pre-deployment stage, reported as the one `VALIDATION_ERROR` naming the resource, the rejected
/// value, the set and the property's own pointer — while a declaration whose values are in their
/// sets records no validation result at all.
#[tokio::test]
async fn a_medialive_property_outside_its_schemas_enum_fails_that_resource() {
    for row in judged() {
        let case = row.case;
        // A router of its own per row: what each case is about is its own declaration, not what
        // another row left behind.
        let router = router();
        let template = serde_json::json!({
            "Resources": {
                SUBJECT: {"Type": row.resource_type, "Properties": row.properties},
            },
        })
        .to_string();

        let (code, created) = create_stack(&router, row.stack, &template, &[]).await;
        assert!(
            !created.contains("Unrecognized resource types"),
            "case {case:?}: expected the type to be recognised, got {created}"
        );
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 — the request is valid and the stack \
             exists — got {code} {created}"
        );

        let described = settled_stack(case, &router, REGION, row.stack).await;
        let results = validation_results(&router, case, row.stack).await;
        let expected: Vec<ValidationRow> = row
            .refused
            .map(|(property, value, values)| {
                vec![(
                    SUBJECT.to_string(),
                    VALIDATION_ERROR.to_string(),
                    PROPERTY_VALIDATION.to_string(),
                    FAILED.to_string(),
                    FAIL.to_string(),
                    enum_failure_reason(value, values),
                    format!("/Resources/{SUBJECT}/Properties/{property}"),
                )]
            })
            .unwrap_or_default();
        assert_eq!(
            results, expected,
            "case {case:?}: expected the validation results {expected:?}, got {results:?} \
             ({described})"
        );
    }
}
