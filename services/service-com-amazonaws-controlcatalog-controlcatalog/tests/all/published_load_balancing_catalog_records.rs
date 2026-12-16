// SPDX-License-Identifier: CC0-1.0

//! What a published control's IDENTITY on the wire has to be.
//!
//! The rule under test: a control the Control Catalog publishes is served under the
//! catalog's own published record for it — the opaque identifier its ARN carries, the
//! designators it is published under, the instant the catalog publishes as its release
//! time and the published text that names and describes it — so every one of those is
//! catalog content read from the published record, never minted from the emulator's own
//! row or re-worded. `ListControls` "[r]eturns a paginated list of all available controls
//! in the Control Catalog library" and the aliases it carries are the control's
//! "human-readable designator[s]" (`smithy_query(query="operation",
//! operation="ListControls", model_path="services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json")`,
//! `smithy_query(query="doc", shape="ControlSummary", member="Aliases")`); the catalog is
//! an Amazon Web Services-published, account- and Region-independent read-only dataset, so
//! one ARN, one alias set, one release instant and one wording name the control for every
//! caller and on every run, and a client that resolved a control from a page can address
//! it afterwards by the ARN the page handed back.
//!
//! The table below is the family of controls the catalog publishes over the AWS Config
//! managed rules that govern Elastic Load Balancing whose published record this crate
//! records. Its rows differ along what the rule generalises over: the designator number
//! the catalog publishes the control under, the load balancer generation and resource kind
//! the rule evaluates (Classic load balancer, Application / Network load balancer, and a
//! listener), the length of the opaque identifier the published ARN carries (24 and 25
//! characters), the published severity (LOW, MEDIUM and HIGH), the parameter requirement
//! the control's published parameter list summarises, and the published release instant.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::control_catalog::{catalog_arn, drain, strings, Emulator};

/// The AWS Config implementation type, as the catalog spells it.
const CONFIG_RULE: &str = "AWS::Config::ConfigRule";

/// Page sizes the walks are driven with: the service's own default, one control per page,
/// and a partial page (`MaxListControlsResults` is `@range 1..100`).
const PAGE_SIZES: [Option<u32>; 3] = [None, Some(1), Some(7)];

/// One control the catalog publishes, with the published record the catalog serves it
/// under.
///
/// Source: the catalog's own published content for the control — the implementing AWS
/// Config managed rule's identifier (what `Implementation.Identifier` reports and an
/// `Implementations.Identifiers` filter names), the `CONFIG.ELASTICLOADBALANCING.…`
/// designator it is published under, the opaque identifier its published ARN carries, the
/// instant published as its release time, its published title, severity, parameter
/// requirement and the resource type it governs
/// (`smithy_query(query="shape", shape="ControlSummary",
/// model_path="services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json")`).
struct PublishedRecord {
    rule: &'static str,
    designator: &'static str,
    identifier: &'static str,
    /// Seconds since the Unix epoch, as `CreateTime` carries them.
    release_time: i64,
    /// The control's published name, which is the first sentence of its published text.
    name: &'static str,
    severity: &'static str,
    parameter_requirement_summary: &'static str,
    governed_resources: &'static [&'static str],
}

/// The published records this catalog records for the controls over the AWS Config managed
/// rules that govern Elastic Load Balancing.
const PUBLISHED_RECORDS: &[PublishedRecord] = &[
    PublishedRecord {
        rule: "ALB_LISTENER_TAGGED",
        designator: "CONFIG.ELASTICLOADBALANCING.DT.4",
        identifier: "7w3d6udxnacn9hdgrhxu770i",
        release_time: 1_741_132_800,
        name: "Checks if Application Load Balancer listeners have tags",
        severity: "LOW",
        parameter_requirement_summary: "OPTIONAL",
        governed_resources: &["AWS::ElasticLoadBalancingV2::Listener"],
    },
    PublishedRecord {
        rule: "ELB_ACM_CERTIFICATE_REQUIRED",
        designator: "CONFIG.ELASTICLOADBALANCING.DT.10",
        identifier: "1e98pqwnhavm1drjqn1sc8mnr",
        release_time: 1_515_110_400,
        name: "This rule checks whether the Elastic Load Balancer(s) uses SSL certificates \
               provided by AWS Certificate Manager",
        severity: "MEDIUM",
        parameter_requirement_summary: "NONE",
        governed_resources: &["AWS::ElasticLoadBalancing::LoadBalancer"],
    },
    PublishedRecord {
        rule: "ALB_INTERNAL_SCHEME_CHECK",
        designator: "CONFIG.ELASTICLOADBALANCING.DT.6",
        identifier: "5b7z25mxeg9slqbc518xu5sv0",
        release_time: 1_731_283_200,
        name: "Checks if an Application Load Balancer scheme is internal",
        severity: "HIGH",
        parameter_requirement_summary: "NONE",
        governed_resources: &["AWS::ElasticLoadBalancingV2::LoadBalancer"],
    },
    PublishedRecord {
        rule: "ELBV2_ACM_CERTIFICATE_REQUIRED",
        designator: "CONFIG.ELASTICLOADBALANCING.DT.3",
        identifier: "aazzef7lptl5umta6690p6u5c",
        release_time: 1_594_771_200,
        name: "Checks if Application Load Balancers and Network Load Balancers are \
               configured to use certificates from Amazon Certificate Manager (ACM)",
        severity: "MEDIUM",
        parameter_requirement_summary: "OPTIONAL",
        governed_resources: &["AWS::ElasticLoadBalancingV2::LoadBalancer"],
    },
    PublishedRecord {
        rule: "ELB_TLS_HTTPS_LISTENERS_ONLY",
        designator: "CONFIG.ELASTICLOADBALANCING.DT.16",
        identifier: "7laz29268m0wkplaj7z2fxxl",
        release_time: 1_594_166_400,
        name: "Checks if your Classic Load Balancer is configured with SSL or HTTPS \
               listeners",
        severity: "MEDIUM",
        parameter_requirement_summary: "NONE",
        governed_resources: &["AWS::ElasticLoadBalancing::LoadBalancer"],
    },
];

/// The request body that narrows `ListControls` to one implementation type.
fn type_filter(implementation_type: &str) -> String {
    format!(r#"{{"Filter":{{"Implementations":{{"Types":["{implementation_type}"]}}}}}}"#)
}

/// The request body that narrows `ListControls` to one implementation identifier.
fn identifier_filter(identifier: &str) -> String {
    format!(r#"{{"Filter":{{"Implementations":{{"Identifiers":["{identifier}"]}}}}}}"#)
}

/// The one control of `walked` whose implementation identifier is `rule`, failing when the
/// walk carries none or several.
fn one_control<'a>(walked: &'a [Value], rule: &str, case: &str) -> &'a Value {
    let carried: Vec<&Value> = walked
        .iter()
        .filter(|control| control["Implementation"]["Identifier"].as_str() == Some(rule))
        .collect();
    assert_eq!(
        carried.len(),
        1,
        "case {case}: expected the walk to carry the one control the catalog publishes \
         over {rule}, got {carried:?} among its {} control(s)",
        walked.len()
    );
    carried[0]
}

/// Every published control is served under the catalog's own published record: the ARN
/// carries the catalog-assigned identifier, the aliases are the designators the catalog
/// publishes it under, `CreateTime` is the published release instant and the text is the
/// published wording — at every page size, under both filters, and read back by
/// `GetControl` with the same record.
#[tokio::test]
async fn a_published_control_is_served_under_its_catalog_record() {
    let emulator = Emulator::new();
    let unfiltered = drain(&emulator, "/list-controls", "Controls", None, "{}").await;
    assert!(
        !unfiltered.is_empty(),
        "case catalog: ListControls must publish the catalog's controls"
    );

    for page_size in PAGE_SIZES {
        let walked = drain(
            &emulator,
            "/list-controls",
            "Controls",
            page_size,
            &type_filter(CONFIG_RULE),
        )
        .await;

        for row in PUBLISHED_RECORDS {
            let case = format!("{} at page size {page_size:?}", row.rule);
            let control = one_control(&walked, row.rule, &case);
            let expected_arn = catalog_arn(row.identifier);
            assert_eq!(
                control["Arn"].as_str(),
                Some(expected_arn.as_str()),
                "case {case}: expected the catalog's published ARN {expected_arn}, got {:?}",
                control["Arn"]
            );
            assert_eq!(
                strings(control, "Aliases"),
                [row.designator],
                "case {case}: expected the published designator {}, got {:?}",
                row.designator,
                strings(control, "Aliases")
            );
            assert_eq!(
                control["CreateTime"].as_f64(),
                Some(row.release_time as f64),
                "case {case}: expected the published release instant {}, got {:?}",
                row.release_time,
                control["CreateTime"]
            );
            assert_eq!(
                control["Name"].as_str(),
                Some(row.name),
                "case {case}: expected the published name {:?}, got {:?}",
                row.name,
                control["Name"]
            );
            let description = control["Description"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case}: a control carries its description"));
            // The published text opens with the published name and goes on past it: a
            // record whose description does not restate the name is not the published one.
            assert!(
                description.starts_with(row.name) && description.len() > row.name.len(),
                "case {case}: expected a description opening with the published name \
                 {:?}, got {description:?}",
                row.name
            );
            assert_eq!(
                control["Severity"].as_str(),
                Some(row.severity),
                "case {case}: expected the published severity {}, got {:?}",
                row.severity,
                control["Severity"]
            );
            assert_eq!(
                control["ParameterRequirementSummary"].as_str(),
                Some(row.parameter_requirement_summary),
                "case {case}: expected ParameterRequirementSummary {}, got {:?}",
                row.parameter_requirement_summary,
                control["ParameterRequirementSummary"]
            );
            assert_eq!(
                strings(control, "GovernedResources"),
                row.governed_resources,
                "case {case}: expected the governed resource types {:?}, got {:?}",
                row.governed_resources,
                strings(control, "GovernedResources")
            );
            assert_eq!(
                strings(control, "GovernedProviders"),
                ["AWS"],
                "case {case}: expected the governing provider AWS, got {:?}",
                strings(control, "GovernedProviders")
            );
        }
    }

    // What a client does with what it walked: resolve the designator to an ARN, narrow to
    // the one rule, and read the control back by the ARN the page handed it.
    let mut by_designator: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for control in &unfiltered {
        let arn = control["Arn"].as_str().unwrap_or_default().to_string();
        for alias in strings(control, "Aliases") {
            by_designator.entry(alias).or_default().push(arn.clone());
        }
    }
    for row in PUBLISHED_RECORDS {
        let case = row.rule;
        let expected_arn = catalog_arn(row.identifier);
        assert_eq!(
            by_designator.get(row.designator),
            Some(&vec![expected_arn.clone()]),
            "case {case}: expected the designator {} to resolve to {expected_arn}, got {:?}",
            row.designator,
            by_designator.get(row.designator)
        );

        let selected = drain(
            &emulator,
            "/list-controls",
            "Controls",
            Some(1),
            &identifier_filter(row.rule),
        )
        .await;
        assert_eq!(
            selected
                .iter()
                .map(|control| control["Arn"].as_str().unwrap_or_default())
                .collect::<Vec<&str>>(),
            vec![expected_arn.as_str()],
            "case {case}: expected the Identifiers filter to select the one published \
             control, got {selected:?}"
        );

        let read_back = emulator
            .ok(
                "/get-control",
                &format!(r#"{{"ControlArn":"{expected_arn}"}}"#),
            )
            .await;
        for member in ["Arn", "Name", "Description", "Severity", "CreateTime"] {
            assert_eq!(
                read_back[member], selected[0][member],
                "case {case}: GetControl and ListControls must report one {member}, got \
                 {:?} and {:?}",
                read_back[member], selected[0][member]
            );
        }
        assert_eq!(
            strings(&read_back, "Aliases"),
            [row.designator],
            "case {case}: the control read back must carry the published designator, got \
             {:?}",
            strings(&read_back, "Aliases")
        );
    }

    // The rows have to span what the rule generalises over for the assertions above not to
    // be read off one shape of published control.
    let resources: BTreeSet<&str> = PUBLISHED_RECORDS
        .iter()
        .flat_map(|row| row.governed_resources.iter().copied())
        .collect();
    let identifier_lengths: BTreeSet<usize> = PUBLISHED_RECORDS
        .iter()
        .map(|row| row.identifier.chars().count())
        .collect();
    let severities: BTreeSet<&str> = PUBLISHED_RECORDS.iter().map(|row| row.severity).collect();
    let summaries: BTreeSet<&str> = PUBLISHED_RECORDS
        .iter()
        .map(|row| row.parameter_requirement_summary)
        .collect();
    let release_instants: BTreeSet<i64> =
        PUBLISHED_RECORDS.iter().map(|row| row.release_time).collect();
    assert_eq!(
        resources.len(),
        3,
        "case table: the rows must span both load balancer generations and a listener, \
         saw {resources:?}"
    );
    assert_eq!(
        identifier_lengths.len(),
        2,
        "case table: the rows must span the published identifier lengths the catalog \
         serves, saw {identifier_lengths:?}"
    );
    assert_eq!(
        severities.len(),
        3,
        "case table: the rows must span the published severities the family carries, saw \
         {severities:?}"
    );
    assert_eq!(
        summaries.len(),
        2,
        "case table: the rows must span the parameter requirements a Config-implemented \
         control summarises, saw {summaries:?}"
    );
    assert_eq!(
        release_instants.len(),
        PUBLISHED_RECORDS.len(),
        "case table: each row must carry its own published release instant, saw \
         {release_instants:?}"
    );
}
