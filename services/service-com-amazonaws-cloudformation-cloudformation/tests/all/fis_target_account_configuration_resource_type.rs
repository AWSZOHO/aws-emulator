// SPDX-License-Identifier: CC0-1.0

//! `AWS::FIS::TargetAccountConfiguration` is a resource type a template may DECLARE: every
//! operation that submits a template admits a body declaring one, and the catalogue entries
//! behind that say how a resource of the type is identified.
//!
//! The rule under test: **a resource type Amazon Web Services publishes belongs to the
//! catalogue a submitted template is held to, so a body declaring it is admitted, and a type
//! whose owning API addresses one resource by SEVERAL values is identified by those values
//! together** — the half of the rule this crate owns on its own. It is the mirror of
//! `unrecognized_resource_types.rs`, which pins the other direction: a type CloudFormation does
//! NOT know is refused `Template format error: Unrecognized resource types: [<types>]`, and
//! that refusal must never be the answer for a type AWS publishes.
//!
//! What the stack then DOES with the declaration — the call to that service's own
//! `CreateTargetAccountConfiguration`, the configuration FIS holds afterwards, the in-place
//! change of its role and its removal with the stack — needs AWS FIS mounted beside this one, so
//! it lives in the router's own cross-service suite
//! (`core/router/tests/all/cloudformation_provisions_fis_experiment_templates.rs`). This suite
//! asserts admission alone, which is what a client sees before any resource is attempted.
//!
//! The rows differ along what the rule generalises over: how the experiment template is named (a
//! literal id and a `Ref` to a declared template), whether the optional description is stated,
//! the template spelling (JSON and YAML), how many accounts one body configures, and whether the
//! declaration stands beside a resource of another type.

use service_com_amazonaws_cloudformation_cloudformation::state::primary_identifier;
use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized, AWS_RESOURCE_TYPES,
};
use service_com_amazonaws_cloudformation_cloudformation::state::template::{
    composite_identity, composite_identity_properties, published_attribute_names,
};

use crate::stack_lifecycle::{call, create_stack, member, router, xml_text};

/// The fixed form of the refusal a type CloudFormation does not know is answered with, which
/// no row here may ever see.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// The type under test, spelled as the "AWS resource and property types reference" spells it.
const CONFIGURATION: &str = "AWS::FIS::TargetAccountConfiguration";

/// The experiment template type a configuration is declared ON, which the rows below declare
/// beside it.
const EXPERIMENT_TEMPLATE: &str = "AWS::FIS::ExperimentTemplate";

/// The properties that identify ONE configuration, which are the two `@httpLabel`s every FIS
/// call on one takes (`smithy_query(query="operation",
/// operation="GetTargetAccountConfiguration")`), in the order the type's primary identifier
/// publishes them.
const IDENTITY_PROPERTIES: &[&str] = &["ExperimentTemplateId", "AccountId"];

/// The role the experiment template itself runs as.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/fis-experiment";

/// One row: a template body declaring the type, and the name of the stack it is submitted
/// under.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: String,
}

fn rows() -> Vec<Row> {
    vec![
        // The issue's own body: one configuration on a template the same body declares, with
        // its identity read back through `Ref`.
        Row {
            case: "a configuration on a declared experiment template, with Ref read back",
            stack_name: "fis-tac-admitted",
            template: format!(
                r#"{{"AWSTemplateFormatVersion": "2010-09-09",
                     "Resources": {{
                       "Experiment": {{"Type": "{EXPERIMENT_TEMPLATE}",
                         "Properties": {{"Description": "a multi-account experiment",
                           "RoleArn": "{ROLE_ARN}",
                           "StopConditions": [{{"Source": "none"}}],
                           "ExperimentOptions": {{"AccountTargeting": "multi-account"}},
                           "Actions": {{"waitAction": {{"ActionId": "aws:fis:wait"}}}}}}}},
                       "TargetAccount": {{"Type": "{CONFIGURATION}",
                         "Properties": {{"AccountId": "111111111111",
                           "ExperimentTemplateId": {{"Ref": "Experiment"}},
                           "RoleArn": "arn:aws:iam::111111111111:role/fis-target",
                           "Description": "the first target account"}}}}}},
                     "Outputs": {{"Identity": {{"Value": {{"Ref": "TargetAccount"}}}}}}}}"#
            ),
        },
        // The experiment template named by a LITERAL id, with no description declared: the
        // optional property is the type's to leave out.
        Row {
            case: "a configuration on a literal template id, with no description",
            stack_name: "fis-tac-literal-template",
            template: format!(
                r#"{{"Resources": {{"TargetAccount": {{"Type": "{CONFIGURATION}",
                     "Properties": {{"AccountId": "222222222222",
                       "ExperimentTemplateId": "EXTabcdef123456",
                       "RoleArn": "arn:aws:iam::222222222222:role/fis-target"}}}}}}}}"#
            ),
        },
        // The YAML spelling, with the short-form intrinsic tag.
        Row {
            case: "the YAML spelling of a configuration on a declared template",
            stack_name: "fis-tac-yaml",
            template: format!(
                "\
Resources:
  Experiment:
    Type: {EXPERIMENT_TEMPLATE}
    Properties:
      Description: a multi-account experiment
      RoleArn: {ROLE_ARN}
      StopConditions:
        - Source: none
      ExperimentOptions:
        AccountTargeting: multi-account
      Actions:
        waitAction:
          ActionId: aws:fis:wait
  TargetAccount:
    Type: {CONFIGURATION}
    Properties:
      AccountId: \"333333333333\"
      ExperimentTemplateId: !Ref Experiment
      RoleArn: arn:aws:iam::333333333333:role/fis-target
Outputs:
  Identity:
    Value: !Ref TargetAccount
"
            ),
        },
        // Two accounts configured on one template, beside a resource of another type: the
        // catalogue admits every type a body declares or none of them.
        Row {
            case: "two configured accounts beside a resource of another type",
            stack_name: "fis-tac-mixed",
            template: format!(
                r#"{{"Resources": {{
                     "First": {{"Type": "{CONFIGURATION}",
                       "Properties": {{"AccountId": "444444444444",
                         "ExperimentTemplateId": "EXTabcdef123456",
                         "RoleArn": "arn:aws:iam::444444444444:role/fis-target"}}}},
                     "Second": {{"Type": "{CONFIGURATION}",
                       "Properties": {{"AccountId": "555555555555",
                         "ExperimentTemplateId": "EXTabcdef123456",
                         "RoleArn": "arn:aws:iam::555555555555:role/fis-target"}}}},
                     "Topic": {{"Type": "AWS::SNS::Topic",
                       "Properties": {{"TopicName": "fis-tac-topic"}}}}}}}}"#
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

/// Every operation that submits a template for deployment admits a body declaring the type,
/// and so does the operation whose whole answer is a verdict on the body.
#[tokio::test]
async fn every_operation_that_takes_a_template_admits_a_target_account_configuration() {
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

/// The catalogue entries the rule rests on: the type is published and recognised, a near-miss
/// spelling of it still is not, and the type is identified by the two values AWS FIS addresses
/// one configuration by.
#[test]
fn the_catalogue_publishes_the_target_account_configuration_type_and_how_it_is_identified() {
    for published in [CONFIGURATION, EXPERIMENT_TEMPLATE] {
        assert!(
            AWS_RESOURCE_TYPES.contains(&published),
            "expected {published:?} in the published catalogue, it is absent"
        );
        assert!(
            is_published(published) && is_recognized(published),
            "expected {published:?} to be a type a template may declare, it is not"
        );
    }
    // The catalogue is a list of names, not a shape test: a name it does not carry stays
    // unrecognised however close it is to one it does. Each is a spelling the resource
    // reference does NOT publish: a plural of this type, the experiment's own per-account
    // record, and this type under the namespace of a service that publishes no such type.
    for misspelled in [
        "AWS::FIS::TargetAccountConfigurations",
        "AWS::FIS::ExperimentTargetAccountConfiguration",
        "AWS::Fis::TargetAccountConfiguration",
    ] {
        assert!(
            !is_recognized(misspelled),
            "expected {misspelled:?} to stay unrecognised, it is recognised"
        );
    }
    // Every call of the owning API on one configuration binds those two values as the labels
    // of its URI, so they are what a client names an existing configuration by.
    assert_eq!(
        primary_identifier::properties(CONFIGURATION),
        IDENTITY_PROPERTIES
            .iter()
            .map(|property| (*property).to_string())
            .collect::<Vec<String>>(),
        "expected the configuration to be identified by the values AWS FIS keys one by, got {:?}",
        primary_identifier::properties(CONFIGURATION)
    );
    assert_eq!(
        composite_identity_properties(CONFIGURATION),
        IDENTITY_PROPERTIES,
        "expected the type's composite identifier to be {IDENTITY_PROPERTIES:?}, got {:?}",
        composite_identity_properties(CONFIGURATION)
    );
    // The type publishes no `Fn::GetAtt` attribute at all — its `Ref` is the whole of what a
    // stack reports for one.
    assert!(
        published_attribute_names(CONFIGURATION).is_empty(),
        "expected the type to publish no Fn::GetAtt attribute, got {:?}",
        published_attribute_names(CONFIGURATION)
    );
}

/// RULE: the physical id of a resource whose identifier is composite is its declared parts
/// joined, whatever the parts are — and a declaration that leaves one of them out names no
/// configuration at all, so it keeps the identity the naming rules computed.
#[test]
fn the_physical_id_is_the_declared_parts_joined() {
    // (case, the declared properties, the identity they make).
    let cases: &[(&str, serde_json::Value, Option<&str>)] = &[
        (
            "one account on one template",
            serde_json::json!({
                "AccountId": "111111111111",
                "ExperimentTemplateId": "EXTabcdef123456",
                "RoleArn": "arn:aws:iam::111111111111:role/fis-target",
            }),
            Some("EXTabcdef123456|111111111111"),
        ),
        (
            "another account on another template",
            serde_json::json!({
                "AccountId": "222222222222",
                "ExperimentTemplateId": "EXTzzz999zzz00",
                "Description": "the second target account",
            }),
            Some("EXTzzz999zzz00|222222222222"),
        ),
        (
            "a declaration naming no account",
            serde_json::json!({ "ExperimentTemplateId": "EXTabcdef123456" }),
            None,
        ),
        (
            "a declaration naming no experiment template",
            serde_json::json!({ "AccountId": "111111111111" }),
            None,
        ),
        (
            "a declaration whose template id is not a scalar",
            serde_json::json!({
                "AccountId": "111111111111",
                "ExperimentTemplateId": ["EXTabcdef123456"],
            }),
            None,
        ),
        (
            "a declaration with no properties at all",
            serde_json::Value::Null,
            None,
        ),
    ];
    for (case, properties, expected) in cases {
        let identity = composite_identity(CONFIGURATION, properties);
        assert_eq!(
            identity.as_deref(),
            *expected,
            "case {case:?}: expected the identity {expected:?}, got {identity:?}"
        );
    }
}
