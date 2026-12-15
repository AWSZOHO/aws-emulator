// SPDX-License-Identifier: CC0-1.0

//! The Control Catalog serves a published control's own text, release instant and governed
//! resource list — verbatim and in published order.
//!
//! The rule under test: **`Name`, `Description`, `CreateTime` and `GovernedResources` are
//! catalog CONTENT for the control the `Arn` names, so each is served exactly as published —
//! the text reproduced word for word and the resource types in the published order — by
//! every reader, at every page size and on every read, never re-worded, re-ordered or
//! derived from anything in the row or the request**. `ControlSummary$Name` is the
//! `@required` "display name of the control", `Description` the `@required` "description of
//! the control, as it may appear in the console", `CreateTime` "notes the time when the
//! control was released (start of its life) as a governance capability" and
//! `GovernedResources` is "[a] list of resource types that are governed by this control …
//! represented as CloudFormation resource types"
//! (`smithy_query(query="shape", shape="ControlSummary",
//! model_path="services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/\
//! com-amazonaws-controlcatalog-controlcatalog.json")`); `ListControls` is `@readonly`, its
//! `Filter` only "narrows the results" and `MaxResults`/`NextToken` only page them, while
//! `GetControl` answers that same record. The catalog carries neither account nor Region in
//! its ARNs, so one ARN carries one such record for every caller and on every run — there is
//! no request- or state-derived variable part in any of the four.
//!
//! The rows span what the rule generalises over: the surface that words the text (the
//! implementing AWS Config managed rule's own title and description, and Amazon Web Services
//! Control Tower's own control text for a control it publishes), the SHAPE of the published
//! description (one restating the name plus a criterion, one stating both the compliant and
//! the non-compliant criterion, one worded as the prohibition itself rather than as a check,
//! and one that introduces an abbreviation its criterion then uses), governed-resource lists
//! of three, one and no resource types, and release instants a control holds alone as well as
//! ones two controls share. Two rows are controls this project already served as published, so
//! the table is not the set of rows one report named.
//!
//! The sibling `controlcatalog_published_config_rule_grading` suite pins the grading members
//! and `controlcatalog_published_config_rule_control_records` the published identity of a
//! different slice of the catalog; what this suite adds is the record TEXT, the release
//! instant and the ORDER of the governed resource types, read through all three readers and
//! twice over, so a value minted per read would show.
//!
//! The session, the ARN form, the signed POST and the paginated walk come from the sibling
//! `controlcatalog_published_asset_library` suite rather than a second copy of them.

use std::collections::BTreeMap;

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::controlcatalog_published_asset_library::{
    catalog_arn, emulator, listed_by_arn, post_ok, PAGE_SIZES,
};

/// One published control, as the catalog's own control list publishes it.
///
/// Source: the Control Catalog's published `ListControls` record for the control named
/// `arn:{PARTITION}:controlcatalog:::control/{identifier}` — the display name and console
/// description published for it, the instant it records as the control's release time in
/// seconds since the Unix epoch, and the CloudFormation resource types it publishes as
/// governed, in the order it publishes them. `rule` is the AWS Config managed rule identifier
/// that implements the control, which is also the value the implementation filter selects it
/// by.
struct PublishedRecord {
    identifier: &'static str,
    rule: &'static str,
    name: &'static str,
    description: &'static str,
    release_time: i64,
    governed_resources: &'static [&'static str],
}

/// The published records read here.
const PUBLISHED_RECORDS: &[PublishedRecord] = &[
    PublishedRecord {
        identifier: "dekrrxbiux86m6jdowdsbamze",
        rule: "DMS_REPLICATION_NOT_PUBLIC",
        name: "Detect whether replication instances for AWS Database Migration Service are \
               public",
        description: "Detects whether AWS Database Migration Service replication instances \
                      are public. The rule is NON_COMPLIANT if the value of the \
                      PubliclyAccessible field is set as True.",
        release_time: 1_638_230_400,
        governed_resources: &["AWS::DMS::ReplicationInstance"],
    },
    PublishedRecord {
        identifier: "dfanrd8y5p7oj8fjyugqnakfr",
        rule: "SSM_DOCUMENT_NOT_PUBLIC",
        name: "Detect whether AWS Systems Manager documents owned by the account are public",
        description: "Detects whether AWS Systems Manager (SSM) documents owned by the \
                      account are public. This rule is NON_COMPLIANT if any documents with \
                      owner 'Self' are public.",
        release_time: 1_638_230_400,
        governed_resources: &["AWS::SSM::Document"],
    },
    PublishedRecord {
        identifier: "8c3i4catfgmyy1e19476v06rr",
        rule: "EC2_VOLUME_INUSE_CHECK",
        name: "Disallow EBS volumes that are unattached to an EC2 instance",
        description: "Do not allow an Amazon EBS volume, a durable, block-level storage \
                      device that you can attach to a single EC2 instance, to persist \
                      independently from the running life of an EC2 instance.",
        release_time: 1_564_444_800,
        governed_resources: &["AWS::EC2::Volume"],
    },
    PublishedRecord {
        identifier: "dapfipucxch2ujdmluzeiunbb",
        rule: "GUARDDUTY_NON_ARCHIVED_FINDINGS",
        name: "Checks if Amazon GuardDuty has findings that are non-archived",
        description: "Checks if Amazon GuardDuty has findings that are non-archived. The \
                      rule is NON_COMPLIANT if GuardDuty has non-archived low/medium/high \
                      severity findings older than the specified number in the \
                      daysLowSev/daysMediumSev/daysHighSev parameter.",
        release_time: 1_575_936_000,
        governed_resources: &["AWS::GuardDuty::Detector"],
    },
    PublishedRecord {
        identifier: "bi738zni6ovf9d6dagobqtk6g",
        rule: "IAM_NO_INLINE_POLICY_CHECK",
        name: "Checks if the inline policy feature is not in use",
        description: "Checks if the inline policy feature is not in use. The rule is \
                      NON_COMPLIANT if an AWS Identity and Access Management (IAM) user, \
                      IAM role or IAM group has any inline policy.",
        release_time: 1_594_166_400,
        // Three governed resource types, in the order the catalog publishes them.
        governed_resources: &["AWS::IAM::Group", "AWS::IAM::Role", "AWS::IAM::User"],
    },
    PublishedRecord {
        identifier: "1y2qzm1bd1pnickalkqh0613s",
        rule: "IAM_POLICY_NO_STATEMENTS_WITH_FULL_ACCESS",
        name: "Checks if AWS Identity and Access Management (IAM) policies grant permissions \
               to all actions on individual AWS resources",
        description: "Checks if AWS Identity and Access Management (IAM) policies grant \
                      permissions to all actions on individual AWS resources. The rule is \
                      NON_COMPLIANT if the managed IAM policy allows full access to at \
                      least 1 AWS service.",
        release_time: 1_594_771_200,
        governed_resources: &["AWS::IAM::Policy"],
    },
    PublishedRecord {
        identifier: "4kbh6euysu0ufxhdzh76kq6rd",
        rule: "KMS_CMK_NOT_SCHEDULED_FOR_DELETION",
        name: "Checks if AWS Key Management Service (AWS KMS) keys are not scheduled for \
               deletion in AWS KMS",
        description: "Checks if AWS Key Management Service (AWS KMS) keys are not scheduled \
                      for deletion in AWS KMS. The rule is NON_COMPLIANT if KMS keys are \
                      scheduled for deletion.",
        release_time: 1_559_174_400,
        governed_resources: &["AWS::KMS::Key"],
    },
    PublishedRecord {
        identifier: "cyhjhc3mpovjzguuvlzsneso3",
        rule: "SECRETSMANAGER_SECRET_UNUSED",
        name: "Checks if AWS Secrets Manager secrets have been accessed in the past 90 days",
        description: "Checks if AWS Secrets Manager secrets have been accessed in the past \
                      90 days. This rule is NON_COMPLIANT if a secret has not been accessed \
                      in 90 days.",
        release_time: 1_779_840_000,
        governed_resources: &["AWS::SecretsManager::Secret"],
    },
    PublishedRecord {
        identifier: "1klk5z4sby5l0cfx65dmq2dsk",
        rule: "SECURITYHUB_ENABLED",
        name: "Checks if AWS Security Hub is enabled for an AWS Account",
        description: "Checks if AWS Security Hub is enabled for an AWS Account. The rule is \
                      NON_COMPLIANT if AWS Security Hub is not enabled.",
        release_time: 1_590_364_800,
        governed_resources: &["AWS::SecurityHub::Hub"],
    },
    PublishedRecord {
        identifier: "50z1ot237wl8u1lv5ufau6qqo",
        rule: "SUBNET_AUTO_ASSIGN_PUBLIC_IP_DISABLED",
        name: "Detect whether any Amazon VPC subnets are assigned a public IP address",
        description: "Detects whether Amazon Virtual Private Cloud (Amazon VPC) subnets are \
                      assigned a public IP address. The rule is COMPLIANT if Amazon VPC \
                      does not have subnets that are assigned a public IP address. The rule \
                      is NON_COMPLIANT if Amazon VPC has subnets that are assigned a public \
                      IP address.",
        release_time: 1_638_230_400,
        governed_resources: &["AWS::EC2::Subnet"],
    },
    // Controls this project already served as the catalog publishes them: the rule is read
    // over the published class, not over the rows one report listed.
    PublishedRecord {
        identifier: "5cnql6so7p7bs0khdjodjr9e2",
        rule: "EMR_MASTER_NO_PUBLIC_IP",
        name: "Detect whether any Amazon EMR cluster master nodes have public IP addresses",
        description: "Detects whether any Amazon Elastic MapReduce (EMR) cluster master \
                      nodes have public IP addresses. The rule is NON_COMPLIANT if a master \
                      node has a public IP. This guardrail checks clusters that are in \
                      RUNNING or WAITING state.",
        release_time: 1_638_230_400,
        governed_resources: &["AWS::EMR::Cluster"],
    },
    PublishedRecord {
        identifier: "24izmu4k16gv9tvd7sexnyrfy",
        rule: "ROOT_ACCOUNT_MFA_ENABLED",
        name: "Enable MFA for the root user",
        description: "Reduce vulnerability from weak authentication by using Multi-Factor \
                      Authentication (MFA), which adds an extra authentication code on top \
                      of a user name and password.",
        release_time: 1_542_240_000,
        // "If GovernedResources cannot be represented by available resource types, it's
        // returned as an empty list."
        governed_resources: &[],
    },
];

/// Walk `/list-controls` to its end and return every control it served, keyed by `Arn`.
async fn controls(
    router: &MultiServiceRouter,
    page_size: Option<u32>,
    body: &str,
    case: &str,
) -> BTreeMap<String, Value> {
    listed_by_arn(router, "/list-controls", "Controls", page_size, body, case).await
}

/// The `ListControls` body that narrows the listing to one implementation identifier
/// (`ImplementationIdentifierFilterList` admits exactly one:
/// `smithy_query(query="shape", shape="ImplementationFilter")`).
fn identifier_filter(rule: &str) -> String {
    format!(r#"{{"Filter":{{"Implementations":{{"Identifiers":["{rule}"]}}}}}}"#)
}

/// The whole-second instant a served control carries as its `CreateTime`.
fn create_time(case: &str, control: &Value) -> i64 {
    let seconds = control
        .get("CreateTime")
        .and_then(Value::as_f64)
        .unwrap_or_else(|| {
            panic!(
                "case {case}: CreateTime must be a timestamp, got {:?}",
                control.get("CreateTime")
            )
        });
    assert!(
        seconds > 0.0 && seconds.fract() == 0.0,
        "case {case}: expected a whole-second instant after the epoch, got {seconds}"
    );
    seconds as i64
}

/// The string list a member holds, in the order served.
fn strings(control: &Value, member: &str) -> Vec<String> {
    control
        .get(member)
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// A served control carries the published text, release instant and governed resource list
/// `row` records for it.
fn assert_published_record(case: &str, control: &Value, row: &PublishedRecord) {
    assert_eq!(
        control.get("Name").and_then(Value::as_str),
        Some(row.name),
        "case {case}: expected the published Name {:?}, got {:?}",
        row.name,
        control.get("Name")
    );
    assert_eq!(
        control.get("Description").and_then(Value::as_str),
        Some(row.description),
        "case {case}: expected the published Description {:?}, got {:?}",
        row.description,
        control.get("Description")
    );
    assert_eq!(
        create_time(case, control),
        row.release_time,
        "case {case}: expected the published release instant {}, got {:?}",
        row.release_time,
        control.get("CreateTime")
    );
    assert_eq!(
        strings(control, "GovernedResources"),
        row.governed_resources,
        "case {case}: expected the governed resource types in published order {:?}, got {:?}",
        row.governed_resources,
        control.get("GovernedResources")
    );
}

/// Read one control back through `GetControl`.
async fn get_control(router: &MultiServiceRouter, arn: &str, case: &str) -> Value {
    post_ok(
        router,
        "/get-control",
        &format!(r#"{{"ControlArn":"{arn}"}}"#),
        case,
    )
    .await
}

/// Every published control carries the catalog's own text, release instant and governed
/// resource order — through the unfiltered listing, through the filter naming its
/// implementation, and through `GetControl` — at every page size.
#[tokio::test]
async fn every_published_control_carries_the_catalogs_own_record() {
    let router = emulator();

    for page_size in PAGE_SIZES {
        let listing_case = format!("catalog maxResults={page_size:?}");
        let whole = controls(&router, page_size, "{}", &listing_case).await;
        assert!(
            !whole.is_empty(),
            "case {listing_case}: ListControls must publish the catalog's controls"
        );

        for row in PUBLISHED_RECORDS {
            let arn = catalog_arn("control", row.identifier);
            let case = format!("{} maxResults={page_size:?}", row.rule);
            let selected = controls(&router, page_size, &identifier_filter(row.rule), &case).await;
            let fetched = get_control(&router, &arn, &case).await;

            for (reader, served) in [
                ("unfiltered listing", whole.get(&arn)),
                ("identifier filter", selected.get(&arn)),
                ("GetControl", Some(&fetched)),
            ] {
                let case = format!("{case} {reader}");
                let control = served.unwrap_or_else(|| {
                    panic!(
                        "case {case}: the catalog must publish {arn}, got {:?}",
                        whole.keys().collect::<Vec<_>>()
                    )
                });
                assert_published_record(&case, control, row);
            }

            assert_eq!(
                selected.get(&arn),
                whole.get(&arn),
                "case {case}: the filtered and the unfiltered listing must report one record"
            );
        }
    }
}

/// The record is published content, not a per-read value: a second read of the same session
/// answers byte for byte what the first read answered, for every reader.
#[tokio::test]
async fn a_second_read_answers_the_same_published_record() {
    let router = emulator();
    let case = "the published control records";

    let first = controls(&router, None, "{}", case).await;
    let second = controls(&router, None, "{}", case).await;

    for row in PUBLISHED_RECORDS {
        let arn = catalog_arn("control", row.identifier);
        let case = format!("{} re-read", row.rule);
        let listed = first.get(&arn).unwrap_or_else(|| {
            panic!("case {case}: the catalog must publish {arn}")
        });
        assert_eq!(
            second.get(&arn),
            Some(listed),
            "case {case}: a second listing must answer the record the first one served, got \
             {:?}",
            second.get(&arn)
        );
        assert_published_record(&case, listed, row);

        let fetched = get_control(&router, &arn, &case).await;
        let refetched = get_control(&router, &arn, &case).await;
        for reported in ["Name", "Description", "CreateTime", "GovernedResources"] {
            assert_eq!(
                fetched[reported], listed[reported],
                "case {case}: ListControls and GetControl must report one {reported}, got \
                 {:?} and {:?}",
                listed[reported], fetched[reported]
            );
            assert_eq!(
                refetched[reported], fetched[reported],
                "case {case}: a second GetControl must report the same {reported}, got {:?} \
                 and {:?}",
                fetched[reported], refetched[reported]
            );
        }
    }
}
