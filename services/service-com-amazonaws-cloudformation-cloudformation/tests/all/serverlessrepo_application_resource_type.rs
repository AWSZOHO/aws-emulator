// SPDX-License-Identifier: CC0-1.0

//! `AWS::ServerlessRepo::Application` is a resource type a template may DECLARE: every
//! operation that submits a template admits a body declaring one, and the catalogue entries
//! behind that say what a resource of the type reports.
//!
//! The rule under test: **a resource type Amazon Web Services publishes belongs to the
//! catalogue a submitted template is held to, so a body declaring it is admitted and the type
//! reports the identity its own "Return values" section publishes** — the half of the rule
//! this crate owns on its own. It is the mirror of `unrecognized_resource_types.rs`, which
//! pins the other direction: a type CloudFormation does NOT know is refused
//! `Template format error: Unrecognized resource types: [<types>]`, and that refusal must
//! never be the answer for a type AWS publishes.
//!
//! What the stack then DOES with the declaration — the call to that service's own
//! `CreateApplication`, the application it publishes, its removal with the stack and the
//! refusal a `Name` outside the application-name pattern draws — needs that service mounted
//! beside this one, so it lives in the router's own cross-service suite
//! (`core/router/tests/all/cloudformation_provisions_serverlessrepo_applications.rs`). This
//! suite asserts admission alone, which is what a client sees before any resource is attempted.
//!
//! The rows differ along what the rule generalises over: which of the type's properties the
//! declaration carries (the three required ones alone, those plus the published artefacts and
//! a first `SemanticVersion`, those plus the discovery `Labels`), the template spelling (JSON
//! and YAML), how many applications one body declares, and whether the declaration stands
//! beside a resource of another type.

use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized, AWS_RESOURCE_TYPES,
};
use service_com_amazonaws_cloudformation_cloudformation::state::template::{
    identity_is_service_assigned, name_is_create_only, published_attribute_names,
    replacement_properties,
};

use crate::stack_lifecycle::{call, create_stack, member, router, xml_text};

/// The resource type under test, spelled as the AWS resource and property types reference
/// publishes it. The constant the crate itself keys this type by lives beside the arms that
/// provision it (`state::provisioner::serverlessrepo_applications`), which this crate does not
/// export, so the name is spelled here and the catalogue assertions below are what hold the two
/// to the same spelling.
const SERVERLESSREPO_APPLICATION: &str = "AWS::ServerlessRepo::Application";

/// The fixed form of the refusal a type CloudFormation does not know is answered with, which
/// no row here may ever see.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// One row: a template body declaring the type, and the name of the stack it is submitted
/// under.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: String,
}

fn rows() -> Vec<Row> {
    vec![
        // The three properties the type requires and nothing else, with the published identity
        // read back through `Outputs`.
        Row {
            case: "the required author, description and name, with Ref read back",
            stack_name: "sar-application-admitted",
            template: format!(
                r#"{{"AWSTemplateFormatVersion": "2010-09-09",
                     "Resources": {{"App": {{"Type": "{SERVERLESSREPO_APPLICATION}",
                       "Properties": {{"Author": "emulator", "Description": "an application",
                         "Name": "sar-admitted"}}}}}},
                     "Outputs": {{"AppRef": {{"Value": {{"Ref": "App"}}}}}}}}"#
            ),
        },
        // The same type carrying the artefacts a publish names and a first semantic version,
        // which is what makes the publish create the application's first version too.
        Row {
            case: "a declaration carrying the published artefacts and a first version",
            stack_name: "sar-application-versioned",
            template: format!(
                r#"{{"Resources": {{"App": {{"Type": "{SERVERLESSREPO_APPLICATION}",
                     "Properties": {{"Author": "emulator", "Description": "a versioned app",
                       "Name": "sar-versioned", "SemanticVersion": "1.0.0",
                       "LicenseUrl": "https://example.invalid/license.txt",
                       "ReadmeUrl": "https://example.invalid/README.md",
                       "SpdxLicenseId": "Apache-2.0",
                       "SourceCodeUrl": "https://example.invalid/src",
                       "TemplateUrl": "https://example.invalid/template.yaml"}}}}}}}}"#
            ),
        },
        // The YAML spelling, with the discovery `Labels` and a short-form intrinsic.
        Row {
            case: "the YAML spelling, with the discovery labels",
            stack_name: "sar-application-yaml",
            template: format!(
                "\
Resources:
  App:
    Type: {SERVERLESSREPO_APPLICATION}
    Properties:
      Author: emulator
      Description: a labelled app
      Name: sar-labelled
      HomePageUrl: https://example.invalid/home
      Labels:
        - serverless
        - emulator
Outputs:
  AppId:
    Value: !Ref App
"
            ),
        },
        // Two applications in one body, beside a resource of another type: the catalogue
        // admits every type a body declares or none of them.
        Row {
            case: "two applications beside a resource of another type",
            stack_name: "sar-application-mixed",
            template: format!(
                r#"{{"Resources": {{
                     "First": {{"Type": "{SERVERLESSREPO_APPLICATION}",
                       "Properties": {{"Author": "emulator", "Description": "first",
                         "Name": "sar-first"}}}},
                     "Second": {{"Type": "{SERVERLESSREPO_APPLICATION}",
                       "Properties": {{"Author": "emulator", "Description": "second",
                         "Name": "sar-second"}}}},
                     "Topic": {{"Type": "AWS::SNS::Topic",
                       "Properties": {{"TopicName": "sar-application-topic"}}}}}}}}"#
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
async fn every_operation_that_takes_a_template_admits_a_serverlessrepo_application() {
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
/// spelling of it still is not, and the type reports the identity its own "Return values"
/// section publishes.
#[test]
fn the_catalogue_publishes_the_serverlessrepo_application_type() {
    assert!(
        AWS_RESOURCE_TYPES.contains(&SERVERLESSREPO_APPLICATION),
        "expected {SERVERLESSREPO_APPLICATION:?} in the published catalogue, it is absent"
    );
    assert!(
        is_published(SERVERLESSREPO_APPLICATION) && is_recognized(SERVERLESSREPO_APPLICATION),
        "expected {SERVERLESSREPO_APPLICATION:?} to be a type a template may declare, it is not"
    );
    // The catalogue is a list of names, not a shape test: a name it does not carry stays
    // unrecognised however close it is to one it does.
    for misspelled in [
        "AWS::ServerlessRepo::Applications",
        "AWS::ServerlessRepo::App",
        "AWS::ServerlessRepo::ApplicationVersion",
    ] {
        assert!(
            !is_recognized(misspelled),
            "expected {misspelled:?} to stay unrecognised, it is recognised"
        );
    }
    // The `ApplicationId` is the ARN built around the published name, so the identity in force
    // is the one these naming rules compute rather than one that service mints.
    assert!(
        !identity_is_service_assigned(SERVERLESSREPO_APPLICATION),
        "expected the identity to be the ARN computed from the declared name, it is not"
    );
    // The type publishes no `Fn::GetAtt` attribute at all: its one return value is the `Ref`.
    assert_eq!(
        published_attribute_names(SERVERLESSREPO_APPLICATION),
        &[] as &[&str],
        "expected the type to publish no attribute, got {:?}",
        published_attribute_names(SERVERLESSREPO_APPLICATION)
    );
    // `UpdateApplication` takes no new name and no licence, so a declaration restating either
    // asks for an application this stack can only make by publishing it again.
    assert!(
        name_is_create_only(SERVERLESSREPO_APPLICATION),
        "expected the published name to be create-only, it is not"
    );
    assert_eq!(
        replacement_properties(SERVERLESSREPO_APPLICATION),
        &["LicenseUrl", "SpdxLicenseId"],
        "expected the licence pair to be the type's create-only properties, got {:?}",
        replacement_properties(SERVERLESSREPO_APPLICATION)
    );
}
