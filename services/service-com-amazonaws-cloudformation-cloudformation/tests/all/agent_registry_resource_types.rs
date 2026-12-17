// SPDX-License-Identifier: CC0-1.0

//! `AWS::AgentRegistry::Registry` and `AWS::AgentRegistry::RegistryRecord` are resource types a
//! template may DECLARE: every operation that submits a template admits a body declaring them,
//! and the catalogue entries behind that say what a resource of either type reports.
//!
//! The rule under test: **a resource type Amazon Web Services publishes belongs to the catalogue
//! a submitted template is held to, so a body declaring it is admitted and the type reports the
//! identity and the return values its own "Return values" section publishes** — the half of the
//! rule this crate owns on its own. It is the mirror of `unrecognized_resource_types.rs`, which
//! pins the other direction: a type CloudFormation does NOT know is refused `Template format
//! error: Unrecognized resource types: [<types>]`, and that refusal must never be the answer for
//! a type AWS publishes.
//!
//! What the stack then DOES with either declaration — the calls to the Agent Registry control
//! plane's own `CreateRegistry` and `CreateRegistryRecord`, the ARNs that service mints, the
//! removal of both with the stack and the refusals it answers — needs that service mounted
//! beside this one, so it lives in this crate's own provisioning suite
//! (`agent_registry_provisioning.rs`, which mounts it on a router of its own). This suite
//! asserts admission alone, which is what a client sees before any resource is attempted.
//!
//! The rows differ along what the rule generalises over: which of the two types the body
//! declares, the declared properties (a name alone; a description, a discovery configuration and
//! an auto-detection configuration; a record naming its registry by `Ref` and one naming it by
//! `Fn::GetAtt`), the template spelling (JSON and YAML), how many resources one body declares,
//! and whether the declaration stands beside a resource of another type.

use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized, AWS_RESOURCE_TYPES,
};
use service_com_amazonaws_cloudformation_cloudformation::state::template::{
    identity_is_service_assigned, published_attribute_names, replacement_properties,
};

use crate::stack_lifecycle::{call, create_stack, member, router, xml_text};

/// The fixed form of the refusal a type CloudFormation does not know is answered with, which no
/// row here may ever see.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// The two resource types under test, as a template spells them.
const REGISTRY: &str = "AWS::AgentRegistry::Registry";
const RECORD: &str = "AWS::AgentRegistry::RegistryRecord";

/// The MCP server descriptor content a declared record carries, which is a JSON document the
/// record's own descriptor is validated against by the owning service rather than here.
const MCP_DATA: &str =
    r#"{\"name\":\"com.example/checkout\",\"description\":\"Checkout tools\",\"version\":\"1.4.2\"}"#;

/// One row: a template body declaring one or both types, and the name of the stack it is
/// submitted under.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: String,
}

fn rows() -> Vec<Row> {
    vec![
        // The reported case: a registry alone, with its published return values read back
        // through `Outputs`.
        Row {
            case: "a registry with every published return value read back",
            stack_name: "agent-registry-admitted",
            template: format!(
                r#"{{"AWSTemplateFormatVersion": "2010-09-09",
                     "Resources": {{"Registry": {{"Type": "{REGISTRY}",
                       "Properties": {{"Name": "catalog-admitted"}}}}}},
                     "Outputs": {{"RegistryRef": {{"Value": {{"Ref": "Registry"}}}},
                       "RegistryArn": {{"Value": {{"Fn::GetAtt": ["Registry", "RegistryArn"]}}}},
                       "RegistryId": {{"Value": {{"Fn::GetAtt": ["Registry", "RegistryId"]}}}},
                       "Status": {{"Value": {{"Fn::GetAtt": ["Registry", "Status"]}}}}}}}}"#
            ),
        },
        // A registry carrying the rest of the properties its type publishes, with a record
        // naming it by `Ref`.
        Row {
            case: "a configured registry with a record naming it by Ref",
            stack_name: "agent-registry-record-admitted",
            template: format!(
                r#"{{"Resources": {{
                     "Registry": {{"Type": "{REGISTRY}",
                       "Properties": {{"Name": "catalog-configured",
                         "Description": "a catalog a template declares",
                         "DiscoveryConfiguration": {{"AuthorizerType": "AWS_IAM"}},
                         "AutoDetectionConfiguration": {{"Scope": "ACCOUNT", "Enabled": true}},
                         "Tags": [{{"Key": "team", "Value": "agents"}}]}}}},
                     "Record": {{"Type": "{RECORD}",
                       "Properties": {{"RegistryId": {{"Ref": "Registry"}},
                         "Name": "checkout-tools", "RecordType": "MCP",
                         "Descriptors": {{"McpServer": {{"Data": "{MCP_DATA}",
                           "DataSchemaVersion": "2025-06-18"}}}}}}}}}},
                     "Outputs": {{"RecordArn": {{"Value": {{"Fn::GetAtt": ["Record", "RecordArn"]}}}},
                       "RecordId": {{"Value": {{"Fn::GetAtt": ["Record", "RecordId"]}}}}}}}}"#
            ),
        },
        // The YAML spelling, with a record naming its registry by `Fn::GetAtt` in the short
        // form, beside a resource of another type: the catalogue admits every type a body
        // declares or none of them.
        Row {
            case: "the YAML spelling beside a resource of another type",
            stack_name: "agent-registry-yaml-admitted",
            template: format!(
                "\
Resources:
  Registry:
    Type: {REGISTRY}
    Properties:
      Name: catalog-yaml
  Record:
    Type: {RECORD}
    Properties:
      RegistryId: !GetAtt Registry.RegistryId
      Name: support-agent
      RecordType: AGENT
      Descriptors:
        A2aAgentCard:
          Data: '{{\"name\":\"checkout\"}}'
          DataSchemaVersion: 0.2.1
  Topic:
    Type: AWS::SNS::Topic
    Properties:
      TopicName: agent-registry-topic
Outputs:
  RecordRef:
    Value: !Ref Record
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

/// Every operation that submits a template for deployment admits a body declaring either type,
/// and so does the operation whose whole answer is a verdict on the body.
#[tokio::test]
async fn every_operation_that_takes_a_template_admits_the_agent_registry_types() {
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

/// The catalogue entries the rule rests on: both types are published and recognised, a near-miss
/// spelling of either still is not, and each type reports the identity and the return values its
/// own "Return values" section publishes.
#[test]
fn the_catalogue_publishes_both_agent_registry_types_and_what_they_return() {
    for resource_type in [REGISTRY, RECORD] {
        assert!(
            AWS_RESOURCE_TYPES.contains(&resource_type),
            "expected {resource_type:?} in the published catalogue, it is absent"
        );
        assert!(
            is_published(resource_type) && is_recognized(resource_type),
            "expected {resource_type:?} to be a type a template may declare, it is not"
        );
        // The Agent Registry control plane mints the ARN each resource is addressed by, so the
        // identifier in force is the one that service answered rather than a name computed from
        // the template.
        assert!(
            identity_is_service_assigned(resource_type),
            "expected {resource_type:?} to take the identity that service assigns, it does not"
        );
    }

    // The catalogue is a list of names, not a shape test: a name it does not carry stays
    // unrecognised however close it is to one it does.
    for misspelled in [
        "AWS::AgentRegistry::Registries",
        "AWS::AgentRegistry::Record",
        "AWS::AgentRegistry::Publisher",
        "AWS::AgentRegistryControl::Registry",
    ] {
        assert!(
            !is_recognized(misspelled),
            "expected {misspelled:?} to stay unrecognised, it is recognised"
        );
    }

    // Each type publishes the values that control plane DECIDES about the resource, sorted as a
    // resource's own attribute map holds them.
    assert_eq!(
        published_attribute_names(REGISTRY),
        &[
            "CreatedAt",
            "RegistryArn",
            "RegistryId",
            "Status",
            "StatusReason",
            "UpdatedAt",
        ],
        "expected the registry's published return values, got {:?}",
        published_attribute_names(REGISTRY)
    );
    assert_eq!(
        published_attribute_names(RECORD),
        &[
            "CreatedAt",
            "CreatedBy",
            "CreatedByAutoDetection",
            "RecordArn",
            "RecordId",
            "RegistryArn",
            "Status",
            "StatusReason",
            "UpdatedAt",
        ],
        "expected the record's published return values, got {:?}",
        published_attribute_names(RECORD)
    );

    // `UpdateRegistry` carries no encryption configuration at all, so a declaration restating
    // the key a registry's content is encrypted with asks for a different registry; every call
    // on a record binds the registry beside the record's own id, so a declaration naming another
    // registry asks for a different record.
    assert_eq!(
        replacement_properties(REGISTRY),
        &["EncryptionConfiguration"],
        "expected the registry's create-only property, got {:?}",
        replacement_properties(REGISTRY)
    );
    assert_eq!(
        replacement_properties(RECORD),
        &["RegistryId"],
        "expected the record's create-only property, got {:?}",
        replacement_properties(RECORD)
    );
}
