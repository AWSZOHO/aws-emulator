// SPDX-License-Identifier: CC0-1.0

//! `AWS::Backup::LegalHold` — the AWS Backup hold that prevents the deletion of the recovery
//! points it selects — is a resource type a template may DECLARE: every operation that submits a
//! template admits a body declaring one, and the catalogue entries behind that say what a
//! resource of it reports.
//!
//! The rule under test: **a resource type Amazon Web Services publishes belongs to the catalogue
//! a submitted template is held to, so a body declaring it is admitted and the type reports the
//! identity and the return values its own "Return values" section publishes**. It is the mirror
//! of `unrecognized_resource_types.rs`, which pins the other direction: a type CloudFormation
//! does NOT know is refused `Template format error: Unrecognized resource types: [<types>]`, and
//! that refusal must never be the answer for a type AWS publishes.
//!
//! What a stack then DOES with the declaration — the `CreateLegalHold` AWS Backup serves, the
//! identity that service mints, the hold's release when the stack is deleted and the refusal it
//! answers for a selection it will not accept — needs that service mounted beside this one, so it
//! lives in the router's own cross-service suite
//! (`core/router/tests/all/cloudformation_provisions_backup_legal_holds.rs`). This suite asserts
//! admission and the catalogue alone, which is what a client sees before any resource is
//! attempted.
//!
//! The rows differ along what the rule generalises over: which members the declaration states
//! (the two required texts alone, those plus a selection by vault name, by resource identifier
//! and by date range, plus the type's tag set in either spelling and the window a released
//! hold's record is kept for), the template spelling (JSON and YAML), how many holds one body
//! declares, and whether the declaration stands beside a resource of another type.

use service_com_amazonaws_cloudformation_cloudformation::state::primary_identifier;
use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized, AWS_RESOURCE_TYPES,
};
use service_com_amazonaws_cloudformation_cloudformation::state::template::{
    identity_is_service_assigned, published_attribute_names, replacement_properties,
};

use crate::harness::{call, create_stack, member, router, xml_text};

/// The fixed form of the refusal a type CloudFormation does not know is answered with, which no
/// row here may ever see.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// The type this suite is about, as a template spells it.
const LEGAL_HOLD: &str = "AWS::Backup::LegalHold";

/// One row: a template body declaring one or more holds, and the name of the stack it is
/// submitted under.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: String,
}

fn rows() -> Vec<Row> {
    vec![
        // The reported case: a hold with the two members `CreateLegalHold` requires, with the
        // published return values read back through `Outputs`.
        Row {
            case: "a hold with its required members, reading its return values",
            stack_name: "legal-hold-admitted",
            template: format!(
                r#"{{"AWSTemplateFormatVersion": "2010-09-09",
                     "Resources": {{"Hold": {{"Type": "{LEGAL_HOLD}",
                       "Properties": {{"Title": "quarterly audit",
                         "Description": "held for the quarterly audit"}}}}}},
                     "Outputs": {{"HoldRef": {{"Value": {{"Ref": "Hold"}}}},
                       "HoldId": {{"Value": {{"Fn::GetAtt": ["Hold", "LegalHoldId"]}}}},
                       "HoldArn": {{"Value": {{"Fn::GetAtt": ["Hold", "LegalHoldArn"]}}}},
                       "HoldStatus": {{"Value": {{"Fn::GetAtt": ["Hold", "Status"]}}}}}}}}"#
            ),
        },
        // The same type with a selection narrowed to one vault and the tag LIST the type
        // publishes.
        Row {
            case: "a hold selecting one vault, with the type's tag list",
            stack_name: "legal-hold-vault-scoped",
            template: format!(
                r#"{{"Resources": {{"Hold": {{"Type": "{LEGAL_HOLD}",
                     "Properties": {{"Title": "vault scoped",
                       "Description": "held over one vault",
                       "RecoveryPointSelection": {{"VaultNames": ["audited-vault"]}},
                       "Tags": [{{"Key": "Owner", "Value": "legal"}}]}}}}}}}}"#
            ),
        },
        // A selection by resource identifier and date range, with the record window a released
        // hold is kept for, in YAML.
        Row {
            case: "a hold selecting a resource and a date range, in YAML",
            stack_name: "legal-hold-date-ranged",
            template: "\
Resources:
  Hold:
    Type: AWS::Backup::LegalHold
    Properties:
      Title: date ranged
      Description: held over a window of recovery points
      RetainRecordUntilDays: 30
      RecoveryPointSelection:
        VaultNames:
          - '*'
        ResourceIdentifiers:
          - arn:aws:ec2:us-east-1:000000000000:volume/vol-0123456789abcdef0
        DateRange:
          FromDate: '2020-01-01T00:00:00Z'
          ToDate: '2020-06-01T00:00:00Z'
Outputs:
  HoldStatus:
    Value: !GetAtt Hold.Status
"
            .to_string(),
        },
        // Two holds in one body, beside a resource of another type: the catalogue admits every
        // type a body declares or none of them.
        Row {
            case: "two holds beside a resource of another type",
            stack_name: "legal-hold-pair",
            template: format!(
                r#"{{"Resources": {{
                     "First": {{"Type": "{LEGAL_HOLD}",
                       "Properties": {{"Title": "first", "Description": "the first hold",
                         "Tags": {{"Owner": "legal"}}}}}},
                     "Second": {{"Type": "{LEGAL_HOLD}",
                       "Properties": {{"Title": "second", "Description": "the second hold"}}}},
                     "Topic": {{"Type": "AWS::SNS::Topic",
                       "Properties": {{"TopicName": "legal-hold-pair-topic"}}}}}},
                     "Outputs": {{"FirstRef": {{"Value": {{"Ref": "First"}}}},
                       "SecondRef": {{"Value": {{"Ref": "Second"}}}}}}}}"#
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

/// Every operation that submits a template for deployment admits a body declaring a legal hold,
/// and so does the operation whose whole answer is a verdict on the body.
#[tokio::test]
async fn every_operation_that_takes_a_template_admits_the_legal_hold_type() {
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
/// spelling of it still is not, and it reports the identity and the return values its own "Return
/// values" section publishes.
#[test]
fn the_catalogue_publishes_the_legal_hold_type_and_what_it_returns() {
    assert!(
        AWS_RESOURCE_TYPES.contains(&LEGAL_HOLD),
        "case {LEGAL_HOLD:?}: expected it in the published catalogue, it is absent"
    );
    assert!(
        is_published(LEGAL_HOLD) && is_recognized(LEGAL_HOLD),
        "case {LEGAL_HOLD:?}: expected a type a template may declare, it is not"
    );
    // The three read-only properties its schema declares, in the sorted order a resource's own
    // attribute map holds them in.
    let attributes: &[&str] = &["LegalHoldArn", "LegalHoldId", "Status"];
    assert_eq!(
        published_attribute_names(LEGAL_HOLD),
        attributes,
        "case {LEGAL_HOLD:?}: expected the type's published return values {attributes:?}, got {:?}",
        published_attribute_names(LEGAL_HOLD)
    );
    // A hold is identified by the `LegalHoldArn` AWS Backup MINTED for it: `CreateLegalHold`
    // takes no identifier at all, so the identity is that service's to assign.
    assert_eq!(
        primary_identifier::properties(LEGAL_HOLD),
        vec!["LegalHoldArn".to_string()],
        "case {LEGAL_HOLD:?}: expected the type's primary identifier to be its minted ARN, got {:?}",
        primary_identifier::properties(LEGAL_HOLD)
    );
    assert!(
        identity_is_service_assigned(LEGAL_HOLD),
        "case {LEGAL_HOLD:?}: expected the identity to be the one AWS Backup assigns, it is not"
    );
    // Everything about a hold but its tags is fixed when it is created — that service publishes
    // no update of one — so every other property replaces the hold.
    let create_only: &[&str] = &[
        "Description",
        "RecoveryPointSelection",
        "RetainRecordUntilDays",
        "Title",
    ];
    assert_eq!(
        replacement_properties(LEGAL_HOLD),
        create_only,
        "case {LEGAL_HOLD:?}: expected the type's create-only properties {create_only:?}, got {:?}",
        replacement_properties(LEGAL_HOLD)
    );

    // The catalogue is a list of names, not a shape test: a name it does not carry stays
    // unrecognised however close it is to one it does.
    for misspelled in [
        "AWS::Backup::LegalHolds",
        "AWS::Backup::Legalhold",
        "AWS::Backup::Hold",
        "AWS::Backup::LegalHoldSelection",
    ] {
        assert!(
            !is_recognized(misspelled),
            "expected {misspelled:?} to stay unrecognised, it is recognised"
        );
    }
}
