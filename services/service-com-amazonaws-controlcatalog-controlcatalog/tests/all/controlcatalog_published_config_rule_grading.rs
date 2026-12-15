// SPDX-License-Identifier: CC0-1.0

//! How severely the Control Catalog grades a published AWS Config managed-rule control,
//! and under which identity it publishes it.
//!
//! The rule under test: **a published control's grading members are the catalog's own
//! published facts for that control, carried from the published catalog entry per
//! implementation identifier rather than assigned by the reader** — `ControlSummary$Arn`
//! is `@required` and "[t]he Amazon Resource Name (ARN) of the control",
//! `ControlSummary$Severity` targets the `ControlSeverity` enum whose values are exactly
//! `LOW`, `MEDIUM`, `HIGH` and `CRITICAL`, `Aliases` holds the "human-readable
//! designators", `GovernedResources` the "resource types that are governed by this
//! control" (empty only when they "cannot be represented by available resource types"),
//! and `ParameterRequirementSummary` summarises "whether the control requires parameters,
//! accepts optional parameters, or does not support parameters"
//! (`smithy_query(query="shape", shape="ControlSummary,ControlSeverity",
//! model_path="services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/\
//! com-amazonaws-controlcatalog-controlcatalog.json")`). `ListControls` and `GetControl`
//! are both `@readonly`, and the `Implementations` filter only "narrows the results", so
//! neither the reader, the filter nor the page size may change what a control is graded.
//!
//! The sibling `published_catalog_coverage.rs` reads the published grading per
//! implementation identifier out of the unfiltered and the filtered listing; what this suite
//! adds is the published IDENTITY the grading is carried under — the catalog-assigned ARN
//! and designators — and that one record comes back whichever of the three readers serves
//! it. The rows span what the rule generalises over: every value of the severity enum, both
//! designator families a Config-implemented control is published under (`AWS-GR_…` and
//! `CONFIG.…`), both parameter summaries such a control can have, and governed-resource
//! lists of three, one and no resource types; four of them are controls this project already
//! graded correctly, so the table is not the set of rows one report named.
//!
//! The designator a control is published under is also a LOOKUP key a client joins on, so
//! the second test reads each row back by its designator out of the listing of every control
//! the same implementation type serves: a control served without the catalog's designators
//! is unreachable that way even when its other members are right.
//!
//! The session, the ARN form, the page sizes and the paginated walk come from the sibling
//! `controlcatalog_published_asset_library` suite rather than a second copy of them.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::controlcatalog_published_asset_library::{
    catalog_arn, emulator, listed_by_arn, PAGE_SIZES,
};

/// The implementation type of a control an AWS Config managed rule implements, as the
/// catalog spells it.
const CONFIG_RULE: &str = "AWS::Config::ConfigRule";

/// Every value the modeled `ControlSeverity` enum admits
/// (`smithy_query(query="shape", shape="ControlSeverity")`): a control is graded with one
/// of these or with nothing at all.
const CONTROL_SEVERITIES: [&str; 4] = ["LOW", "MEDIUM", "HIGH", "CRITICAL"];

/// One published control an AWS Config managed rule implements, as the catalog publishes
/// it.
///
/// Source: the Control Catalog's own published control list, which names the control
/// `arn:{PARTITION}:controlcatalog:::control/{identifier}`, publishes the designators it is
/// known by, grades it with one `ControlSeverity` value, names the resource types it
/// governs, and summarises the input parameters of the managed rule named in `rule`.
struct PublishedControl {
    /// The `Implementation.Identifier` the control reports: the AWS Config managed rule
    /// identifier, which is also what an `Implementations.Identifiers` filter selects it
    /// by.
    rule: &'static str,
    /// The opaque identifier the control's published catalog ARN carries.
    identifier: &'static str,
    /// Every designator the catalog publishes the control under.
    aliases: &'static [&'static str],
    severity: &'static str,
    parameter_requirement_summary: &'static str,
    governed_resources: &'static [&'static str],
}

/// The published controls read here: every severity the enum admits, both designator
/// families, both parameter summaries, and three, one and no governed resource types.
const PUBLISHED_CONTROLS: &[PublishedControl] = &[
    // Control Tower publishes these three under its own `AWS-GR_…` designator.
    PublishedControl {
        rule: "DMS_REPLICATION_NOT_PUBLIC",
        identifier: "dekrrxbiux86m6jdowdsbamze",
        aliases: &["AWS-GR_DMS_REPLICATION_NOT_PUBLIC"],
        severity: "CRITICAL",
        parameter_requirement_summary: "NONE",
        governed_resources: &["AWS::DMS::ReplicationInstance"],
    },
    PublishedControl {
        rule: "SSM_DOCUMENT_NOT_PUBLIC",
        identifier: "dfanrd8y5p7oj8fjyugqnakfr",
        aliases: &["AWS-GR_SSM_DOCUMENT_NOT_PUBLIC"],
        severity: "CRITICAL",
        parameter_requirement_summary: "NONE",
        governed_resources: &["AWS::SSM::Document"],
    },
    PublishedControl {
        rule: "EC2_VOLUME_INUSE_CHECK",
        identifier: "8c3i4catfgmyy1e19476v06rr",
        aliases: &["AWS-GR_EC2_VOLUME_INUSE_CHECK"],
        severity: "HIGH",
        parameter_requirement_summary: "OPTIONAL",
        governed_resources: &["AWS::EC2::Volume"],
    },
    // The catalog publishes these four under a `CONFIG.…` designator of its own.
    PublishedControl {
        rule: "GUARDDUTY_NON_ARCHIVED_FINDINGS",
        identifier: "dapfipucxch2ujdmluzeiunbb",
        aliases: &["CONFIG.GUARDDUTY.DT.1"],
        severity: "MEDIUM",
        parameter_requirement_summary: "OPTIONAL",
        governed_resources: &["AWS::GuardDuty::Detector"],
    },
    PublishedControl {
        rule: "SECURITYHUB_ENABLED",
        identifier: "1klk5z4sby5l0cfx65dmq2dsk",
        aliases: &["CONFIG.SECURITYHUB.DT.1"],
        severity: "HIGH",
        parameter_requirement_summary: "NONE",
        governed_resources: &["AWS::SecurityHub::Hub"],
    },
    PublishedControl {
        rule: "IAM_NO_INLINE_POLICY_CHECK",
        identifier: "bi738zni6ovf9d6dagobqtk6g",
        aliases: &["CONFIG.IAM.DT.5"],
        severity: "LOW",
        parameter_requirement_summary: "NONE",
        governed_resources: &["AWS::IAM::Group", "AWS::IAM::Role", "AWS::IAM::User"],
    },
    PublishedControl {
        rule: "IAM_POLICY_NO_STATEMENTS_WITH_FULL_ACCESS",
        identifier: "1y2qzm1bd1pnickalkqh0613s",
        aliases: &["CONFIG.IAM.DT.10"],
        severity: "LOW",
        parameter_requirement_summary: "OPTIONAL",
        governed_resources: &["AWS::IAM::Policy"],
    },
    // Controls this project already graded as the catalog does: the rule is read over the
    // published class, not over the rows one report listed.
    PublishedControl {
        rule: "ROOT_ACCOUNT_MFA_ENABLED",
        identifier: "24izmu4k16gv9tvd7sexnyrfy",
        aliases: &["AWS-GR_ROOT_ACCOUNT_MFA_ENABLED"],
        severity: "CRITICAL",
        parameter_requirement_summary: "NONE",
        // The root user's own credentials, which no available resource type represents.
        governed_resources: &[],
    },
    PublishedControl {
        rule: "MULTI_REGION_CLOUD_TRAIL_ENABLED",
        identifier: "d5kdbugbadk3r481vtwnvoynv",
        aliases: &["CONFIG.CLOUDTRAIL.DT.10"],
        severity: "HIGH",
        parameter_requirement_summary: "OPTIONAL",
        governed_resources: &["AWS::CloudTrail::Trail"],
    },
    PublishedControl {
        rule: "S3_BUCKET_LEVEL_PUBLIC_ACCESS_PROHIBITED",
        identifier: "2i4ram4ies12xq8qqfu4sj959",
        aliases: &["CONFIG.S3.DT.13"],
        severity: "HIGH",
        parameter_requirement_summary: "OPTIONAL",
        governed_resources: &["AWS::S3::Bucket"],
    },
    PublishedControl {
        rule: "RDS_ENHANCED_MONITORING_ENABLED",
        identifier: "do409wxz0xclk1rdfnmfnvshi",
        aliases: &["CONFIG.RDS.DT.49"],
        severity: "LOW",
        parameter_requirement_summary: "OPTIONAL",
        governed_resources: &["AWS::RDS::DBInstance"],
    },
    // Further controls the catalog publishes under a `CONFIG.…` designator of its own,
    // across the governed services the designator families above do not reach (AWS Backup,
    // CloudTrail, Amazon EC2, IAM, AWS Lambda, Amazon OpenSearch Service and Amazon
    // SageMaker), including a control the catalog grades CRITICAL and one it publishes with
    // no governed resource type at all.
    PublishedControl {
        rule: "BACKUP_RECOVERY_POINT_ENCRYPTED",
        identifier: "f2z4q47tqvr1h0ovoy5klwp7o",
        aliases: &["CONFIG.BACKUP.DT.1"],
        severity: "MEDIUM",
        parameter_requirement_summary: "NONE",
        // "If GovernedResources cannot be represented by available resource types, it's
        // returned as an empty list."
        governed_resources: &[],
    },
    PublishedControl {
        rule: "CLOUD_TRAIL_ENCRYPTION_ENABLED",
        identifier: "b5uo2i5cg3b32u00h3fx6fbrt",
        aliases: &["CONFIG.CLOUDTRAIL.DT.7"],
        severity: "MEDIUM",
        parameter_requirement_summary: "NONE",
        governed_resources: &["AWS::CloudTrail::Trail"],
    },
    PublishedControl {
        rule: "EC2_EBS_ENCRYPTION_BY_DEFAULT",
        identifier: "do2podvuuqioqdro24fny7tbf",
        aliases: &["CONFIG.EC2.DT.40"],
        severity: "MEDIUM",
        parameter_requirement_summary: "NONE",
        governed_resources: &["AWS::EC2::Volume"],
    },
    PublishedControl {
        rule: "EC2_SECURITY_GROUP_ATTACHED_TO_ENI",
        identifier: "96ojkxif5ixxv48cgnmbd6486",
        aliases: &["CONFIG.EC2.DT.11"],
        severity: "MEDIUM",
        parameter_requirement_summary: "NONE",
        governed_resources: &["AWS::EC2::SecurityGroup"],
    },
    PublishedControl {
        rule: "IAM_USER_NO_POLICIES_CHECK",
        identifier: "edlyctp7fji2loww5ndk0ym5w",
        aliases: &["CONFIG.IAM.DT.11"],
        severity: "LOW",
        parameter_requirement_summary: "NONE",
        governed_resources: &["AWS::IAM::User"],
    },
    PublishedControl {
        rule: "LAMBDA_INSIDE_VPC",
        identifier: "jy5yd51dcuq7lndh6tzq1odh",
        aliases: &["CONFIG.LAMBDA.DT.4"],
        severity: "LOW",
        parameter_requirement_summary: "OPTIONAL",
        governed_resources: &["AWS::Lambda::Function"],
    },
    PublishedControl {
        rule: "OPENSEARCH_IN_VPC_ONLY",
        identifier: "eii6ethb01dgch5ruy0ycag5g",
        aliases: &["CONFIG.OPENSEARCH.DT.11"],
        severity: "CRITICAL",
        parameter_requirement_summary: "NONE",
        governed_resources: &["AWS::OpenSearchService::Domain"],
    },
    PublishedControl {
        rule: "OPENSEARCH_NODE_TO_NODE_ENCRYPTION_CHECK",
        identifier: "6zhndmw4dunmhrc0kgb7hbs4q",
        aliases: &["CONFIG.OPENSEARCH.DT.13"],
        severity: "MEDIUM",
        parameter_requirement_summary: "NONE",
        governed_resources: &["AWS::OpenSearchService::Domain"],
    },
    PublishedControl {
        rule: "SAGEMAKER_ENDPOINT_CONFIGURATION_KMS_KEY_CONFIGURED",
        identifier: "i4cdcl01auws2k0z9x9nt0ka",
        aliases: &["CONFIG.SAGEMAKER.DT.2"],
        severity: "MEDIUM",
        parameter_requirement_summary: "OPTIONAL",
        governed_resources: &["AWS::SageMaker::EndpointConfig"],
    },
];

/// The `ListControls` body that narrows the listing to one implementation identifier.
fn identifier_filter(rule: &str) -> String {
    format!(r#"{{"Filter":{{"Implementations":{{"Identifiers":["{rule}"]}}}}}}"#)
}

/// The `ListControls` body that narrows the listing to one implementation type.
fn type_filter(implementation_type: &str) -> String {
    format!(r#"{{"Filter":{{"Implementations":{{"Types":["{implementation_type}"]}}}}}}"#)
}

/// Walk `/list-controls` to its end and return every control it served, keyed by `Arn`.
async fn controls(
    router: &MultiServiceRouter,
    page_size: Option<u32>,
    body: &str,
    case: &str,
) -> BTreeMap<String, Value> {
    listed_by_arn(router, "/list-controls", "Controls", page_size, body, case).await
}

/// Read one control back through `GetControl` and require the modeled 200.
async fn get_control(router: &MultiServiceRouter, arn: &str, case: &str) -> Value {
    let body = format!(r#"{{"ControlArn":"{arn}"}}"#);
    let request = http::Request::builder()
        .method("POST")
        .uri("http://localhost/get-control")
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20240101/us-east-1/controlcatalog/aws4_request, \
             SignedHeaders=host, Signature=not-verified",
        )
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(body.clone()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    assert_eq!(
        status, 200,
        "case {case}: expected 200 from /get-control with {body}, got {status} and {parsed}"
    );
    parsed
}

/// The string list a member holds, as owned strings.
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

/// A member of a served control, as a string, or a panic naming the case.
fn member<'a>(control: &'a Value, path: &[&str], case: &str) -> &'a str {
    let mut cursor = control;
    for step in path {
        cursor = &cursor[*step];
    }
    cursor.as_str().unwrap_or_else(|| {
        panic!("case {case}: {path:?} is missing or not a string in {control:?}")
    })
}

/// Every published control is served under its published ARN, with the catalog's
/// designators, severity, parameter summary and governed resource types — through the
/// unfiltered listing, through the filter that names its implementation, and through
/// `GetControl` — at every page size.
#[tokio::test]
async fn every_published_config_rule_control_carries_the_catalogs_grading() {
    let router = emulator();

    for page_size in PAGE_SIZES {
        let listing_case = format!("catalog maxResults={page_size:?}");
        let whole = controls(&router, page_size, "{}", &listing_case).await;
        assert!(
            !whole.is_empty(),
            "case {listing_case}: ListControls must publish the catalog's controls"
        );

        for row in PUBLISHED_CONTROLS {
            let arn = catalog_arn("control", row.identifier);
            let case = format!("{} maxResults={page_size:?}", row.rule);
            let selected = controls(
                &router,
                page_size,
                &identifier_filter(row.rule),
                &case,
            )
            .await;
            let fetched = get_control(&router, &arn, &case).await;

            for (reader, served) in [
                ("unfiltered listing", whole.get(&arn)),
                ("identifier filter", selected.get(&arn)),
                ("GetControl", Some(&fetched)),
            ] {
                let case = format!("{case} {reader}");
                let control = served.unwrap_or_else(|| {
                    panic!(
                        "case {case}: expected the published control {arn}, got {:?}",
                        selected.keys().chain(whole.keys()).collect::<Vec<_>>()
                    )
                });

                assert_eq!(
                    member(control, &["Arn"], &case),
                    arn,
                    "case {case}: expected the catalog-assigned ARN {arn}, got {:?}",
                    control["Arn"]
                );
                assert_eq!(
                    member(control, &["Implementation", "Identifier"], &case),
                    row.rule,
                    "case {case}: expected the implementing rule {}, got {:?}",
                    row.rule,
                    control["Implementation"]
                );
                assert_eq!(
                    member(control, &["Implementation", "Type"], &case),
                    CONFIG_RULE,
                    "case {case}: expected the implementation type {CONFIG_RULE}, got {:?}",
                    control["Implementation"]
                );
                assert_eq!(
                    member(control, &["Severity"], &case),
                    row.severity,
                    "case {case}: expected the published severity {}, got {:?}",
                    row.severity,
                    control["Severity"]
                );
                assert_eq!(
                    strings(control, "Aliases"),
                    row.aliases,
                    "case {case}: expected the published designators {:?}, got {:?}",
                    row.aliases,
                    control["Aliases"]
                );
                assert_eq!(
                    member(control, &["ParameterRequirementSummary"], &case),
                    row.parameter_requirement_summary,
                    "case {case}: expected the parameter summary {}, got {:?}",
                    row.parameter_requirement_summary,
                    control["ParameterRequirementSummary"]
                );
                assert_eq!(
                    strings(control, "GovernedResources"),
                    row.governed_resources,
                    "case {case}: expected the governed resource types {:?}, got {:?}",
                    row.governed_resources,
                    control["GovernedResources"]
                );
            }

            // One record, three readers: a filtered read and a direct read report the same
            // control the unfiltered listing publishes.
            assert_eq!(
                selected.get(&arn),
                whole.get(&arn),
                "case {case}: the filtered and the unfiltered listing must report one record"
            );
            assert_eq!(
                selected.len(),
                1,
                "case {case}: the published catalog publishes one control over this rule, \
                 got {:?}",
                selected.keys()
            );
        }
    }
}

/// Every designator the catalog publishes a control under resolves to that control: the
/// designator a client joins on leads to the published ARN, and the record it finds there is
/// the one `GetControl` answers for the same ARN.
#[tokio::test]
async fn a_published_designator_resolves_to_the_control_it_names() {
    let router = emulator();
    let case = "the published AWS Config managed-rule controls";
    let config_rule = controls(&router, None, &type_filter(CONFIG_RULE), case).await;

    // alias -> the ARN of the control the catalog publishes it for.
    let mut by_alias: BTreeMap<String, String> = BTreeMap::new();
    for (arn, control) in &config_rule {
        for alias in strings(control, "Aliases") {
            by_alias.insert(alias, arn.clone());
        }
    }

    for row in PUBLISHED_CONTROLS {
        let arn = catalog_arn("control", row.identifier);
        for alias in row.aliases {
            let case = format!("{} designator {alias}", row.rule);
            assert_eq!(
                by_alias.get(*alias).map(String::as_str),
                Some(arn.as_str()),
                "case {case}: expected the designator to name {arn}, got {:?}",
                by_alias.get(*alias)
            );
            let listed = config_rule.get(&arn).unwrap_or_else(|| {
                panic!("case {case}: the listing must publish {arn}")
            });
            let fetched = get_control(&router, &arn, &case).await;
            assert_eq!(
                strings(&fetched, "Aliases"),
                row.aliases,
                "case {case}: expected GetControl to serve the published designators {:?}, \
                 got {:?}",
                row.aliases,
                fetched["Aliases"]
            );
            for reported in ["Severity", "CreateTime", "Name", "Description"] {
                assert_eq!(
                    fetched[reported], listed[reported],
                    "case {case}: ListControls and GetControl must report one {reported}, \
                     got {:?} and {:?}",
                    listed[reported], fetched[reported]
                );
            }
        }
    }
}

/// A designator names ONE published control, and the grading a reader sees does not depend
/// on which reader it is: every control the implementation-type filter selects carries a
/// severity the enum admits, and reads back under its own ARN with that same severity and
/// designator set.
#[tokio::test]
async fn a_designator_names_one_control_and_no_reader_regrades_it() {
    let router = emulator();
    let case = "the published AWS Config managed-rule controls";

    let whole = controls(&router, None, "{}", case).await;
    let config_rule = controls(&router, None, &type_filter(CONFIG_RULE), case).await;
    assert!(
        !config_rule.is_empty(),
        "case {case}: the catalog publishes controls over AWS Config managed rules"
    );

    let admitted: BTreeSet<&str> = CONTROL_SEVERITIES.into_iter().collect();
    let mut graded: BTreeMap<String, String> = BTreeMap::new();
    let mut owner_of_alias: BTreeMap<String, String> = BTreeMap::new();

    for (arn, control) in &config_rule {
        let case = format!("{case}: {arn}");
        let severity = member(control, &["Severity"], &case);
        assert!(
            admitted.contains(severity),
            "case {case}: expected one of {CONTROL_SEVERITIES:?}, got {severity:?}"
        );
        graded.insert(arn.clone(), severity.to_string());

        for alias in strings(control, "Aliases") {
            if let Some(first) = owner_of_alias.insert(alias.clone(), arn.clone()) {
                panic!(
                    "case {case}: expected the designator {alias} to name one control, got \
                     both {first} and {arn}"
                );
            }
        }

        assert_eq!(
            whole.get(arn),
            Some(control),
            "case {case}: the unfiltered listing must publish the record the type filter \
             answers"
        );

        let fetched = get_control(&router, arn, &case).await;
        assert_eq!(
            member(&fetched, &["Severity"], &case),
            severity,
            "case {case}: a read must not re-grade the control, got {:?}",
            fetched["Severity"]
        );
        assert_eq!(
            strings(&fetched, "Aliases"),
            strings(control, "Aliases"),
            "case {case}: a read must serve the control's published designators, got {:?}",
            fetched["Aliases"]
        );
    }

    // Every severity the enum admits is published by some control, so the grading above is
    // read over the whole range rather than over one value repeated.
    let published: BTreeSet<String> = graded.into_values().collect();
    for severity in CONTROL_SEVERITIES {
        assert!(
            published.contains(severity),
            "case {case}: expected the catalog to publish a {severity} control, got {published:?}"
        );
    }
    assert!(
        !owner_of_alias.is_empty(),
        "case {case}: a published control carries the designators the catalog publishes it \
         under"
    );
}
