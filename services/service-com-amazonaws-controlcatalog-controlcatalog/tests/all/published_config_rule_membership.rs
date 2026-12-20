// SPDX-License-Identifier: CC0-1.0

//! What a page filtered by implementation type has to CONTAIN.
//!
//! The rule under test: the control table behind `ListControls` holds one row for every
//! control the Control Catalog publishes, so a page narrowed by implementation type
//! carries each published control of that type under its published identity — the
//! membership of the page is the catalog's own, and the controls one recorded page happens
//! to show are a sample of it rather than its definition. `ListControls` "[r]eturns a
//! paginated list of all available controls in the Control Catalog library" and its
//! `Implementations.Types` filter narrows that library to the controls one surface
//! implements, "[f]or example, you can filter for controls implemented as Amazon Web
//! Services Config Rules by specifying AWS::Config::ConfigRule as a type"
//! (`smithy_query(query="operation", operation="ListControls",
//! model_path="services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json")`);
//! the catalog is an Amazon Web Services-published, account- and Region-independent
//! read-only dataset, so which controls are in it is published content and not an
//! environment-dependent value.
//!
//! Two tests, both tables:
//!
//! * the first walks one whole published FAMILY — every control the catalog publishes over
//!   the AWS Config managed rules that govern a load balancer — and pins each member's
//!   published record, so a family member missing from the catalog fails here rather than
//!   being invisible behind a well-formed short page;
//! * the second needs no hand-written row at all: for each implementation type the catalog
//!   publishes controls over, the type-filtered walk and the controls of that type in the
//!   unfiltered walk have to be the SAME set, at every page size, so a filter can neither
//!   hold rows of its own nor drop rows the catalog publishes.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::control_catalog::{catalog_arn, drain, strings, Emulator};

/// The AWS Config implementation type, as the catalog spells it.
const CONFIG_RULE: &str = "AWS::Config::ConfigRule";

/// The Security Hub implementation type, as the catalog spells it.
const SECURITY_HUB_CONTROL: &str = "AWS::SecurityHub::SecurityControl";

/// The two load balancer resource types the catalog publishes controls over, as
/// `GovernedResources` spells them: the Classic generation and the Application / Network /
/// Gateway generation.
const LOAD_BALANCER_RESOURCES: [&str; 2] = [
    "AWS::ElasticLoadBalancing::LoadBalancer",
    "AWS::ElasticLoadBalancingV2::LoadBalancer",
];

/// Page sizes the walks are driven with: the service's own default, one control per page, a
/// partial page, and the modeled maximum of `MaxListControlsResults` (`@range 1..100`).
const PAGE_SIZES: [Option<u32>; 4] = [None, Some(1), Some(7), Some(100)];

/// One control the catalog publishes over an AWS Config managed rule that governs a load
/// balancer.
///
/// Source: the implementing managed rule's identifier — what `Implementation.Identifier`
/// reports and an `Implementations.Identifiers` filter names — with the designators the
/// catalog publishes the control under, the resource types the rule evaluates (which is
/// what the control publishes as `GovernedResources`), the severity the catalog publishes
/// for it, and the requirement its `ParameterRequirementSummary` summarises over the rule's
/// own input parameters. `identifier` and `release_time` are the catalog's own published
/// facts about the control, held only for a control this crate records them for.
struct FamilyMember {
    rule: &'static str,
    designators: &'static [&'static str],
    severity: &'static str,
    governed_resources: &'static [&'static str],
    parameter_requirement_summary: &'static str,
    /// The opaque identifier the control's published ARN carries, where this crate records
    /// the catalog's record for the control; `None` for one it does not, which is served
    /// under an identifier derived from the row instead.
    identifier: Option<&'static str>,
    /// The instant the catalog publishes as the control's release time, where this crate
    /// records it.
    release_time: Option<i64>,
}

/// The WHOLE family of controls the catalog publishes over the AWS Config managed rules
/// that govern Elastic Load Balancing — every member, not the ones one page showed.
///
/// The rows differ along what the rule generalises over: the load balancer generation the
/// rule governs (Classic, Application / Network, and one control governing both), governed
/// resource lists of one and of two types, both published severities the family carries,
/// all three requirements a Config-implemented control's `ParameterRequirementSummary` can
/// state, a control published under a `CONFIG.…` designator against controls published
/// under none this crate records, and controls whose published identifier and release
/// instant this crate records against controls it does not.
const PUBLISHED_LOAD_BALANCER_FAMILY: &[FamilyMember] = &[
    FamilyMember {
        rule: "ALB_WAF_ENABLED",
        designators: &["CONFIG.ELASTICLOADBALANCING.DT.1"],
        severity: "MEDIUM",
        governed_resources: &["AWS::ElasticLoadBalancingV2::LoadBalancer"],
        parameter_requirement_summary: "OPTIONAL",
        identifier: Some("cbjkljv39xm9pnuitpntsm4xd"),
        release_time: Some(1_594_166_400),
    },
    FamilyMember {
        rule: "ELBV2_ACM_CERTIFICATE_REQUIRED",
        designators: &["CONFIG.ELASTICLOADBALANCING.DT.3"],
        severity: "MEDIUM",
        governed_resources: &["AWS::ElasticLoadBalancingV2::LoadBalancer"],
        parameter_requirement_summary: "OPTIONAL",
        identifier: Some("aazzef7lptl5umta6690p6u5c"),
        release_time: Some(1_594_771_200),
    },
    FamilyMember {
        rule: "ALB_HTTP_DROP_INVALID_HEADER_ENABLED",
        designators: &["CONFIG.ELASTICLOADBALANCING.DT.5"],
        severity: "MEDIUM",
        governed_resources: &["AWS::ElasticLoadBalancingV2::LoadBalancer"],
        parameter_requirement_summary: "NONE",
        identifier: Some("3zmcr7k70jd9p67y5h1gksa26"),
        release_time: Some(1_594_166_400),
    },
    // The member a recorded page showed the catalog publishing between the fifth and the
    // eighth of its detective controls over Elastic Load Balancing.
    FamilyMember {
        rule: "ALB_INTERNAL_SCHEME_CHECK",
        designators: &["CONFIG.ELASTICLOADBALANCING.DT.6"],
        severity: "HIGH",
        governed_resources: &["AWS::ElasticLoadBalancingV2::LoadBalancer"],
        parameter_requirement_summary: "NONE",
        identifier: Some("5b7z25mxeg9slqbc518xu5sv0"),
        release_time: Some(1_731_283_200),
    },
    FamilyMember {
        rule: "ALB_HTTP_TO_HTTPS_REDIRECTION_CHECK",
        designators: &["CONFIG.ELASTICLOADBALANCING.DT.8"],
        severity: "MEDIUM",
        governed_resources: &["AWS::ElasticLoadBalancingV2::LoadBalancer"],
        parameter_requirement_summary: "NONE",
        identifier: Some("al4qqb9eufjozqgn8bbxxwg1p"),
        release_time: Some(1_559_520_000),
    },
    FamilyMember {
        rule: "ELB_LOGGING_ENABLED",
        designators: &["CONFIG.ELASTICLOADBALANCING.DT.12"],
        severity: "MEDIUM",
        governed_resources: &[
            "AWS::ElasticLoadBalancing::LoadBalancer",
            "AWS::ElasticLoadBalancingV2::LoadBalancer",
        ],
        parameter_requirement_summary: "OPTIONAL",
        identifier: Some("8abhdcvu10syqrdyfgr2300px"),
        release_time: Some(1_534_896_000),
    },
    FamilyMember {
        rule: "ELB_TLS_HTTPS_LISTENERS_ONLY",
        designators: &["CONFIG.ELASTICLOADBALANCING.DT.16"],
        severity: "MEDIUM",
        governed_resources: &["AWS::ElasticLoadBalancing::LoadBalancer"],
        parameter_requirement_summary: "NONE",
        identifier: Some("7laz29268m0wkplaj7z2fxxl"),
        release_time: Some(1_594_166_400),
    },
    // The member the catalog publishes as the tenth of its detective controls over Elastic
    // Load Balancing, under the published record the recorded page showed.
    FamilyMember {
        rule: "ELB_ACM_CERTIFICATE_REQUIRED",
        designators: &["CONFIG.ELASTICLOADBALANCING.DT.10"],
        severity: "MEDIUM",
        governed_resources: &["AWS::ElasticLoadBalancing::LoadBalancer"],
        parameter_requirement_summary: "NONE",
        identifier: Some("1e98pqwnhavm1drjqn1sc8mnr"),
        release_time: Some(1_515_110_400),
    },
    // The member the catalog publishes over the tags on the load balancer itself, beside
    // the member over the tags on its listeners: one surface per published control.
    FamilyMember {
        rule: "ALB_TAGGED",
        designators: &["CONFIG.ELASTICLOADBALANCING.DT.7"],
        severity: "LOW",
        governed_resources: &["AWS::ElasticLoadBalancingV2::LoadBalancer"],
        parameter_requirement_summary: "OPTIONAL",
        identifier: Some("a47tzg7i4roo5rk94ibqzs34i"),
        release_time: Some(1_745_884_800),
    },
    // The members the catalog publishes whose `CONFIG.…` designator and published record
    // this crate does not record: the control is published either way, so it is in the
    // catalog either way, and what this crate does not hold is left ABSENT rather than
    // invented.
    FamilyMember {
        rule: "ELB_PREDEFINED_SECURITY_POLICY_SSL_CHECK",
        designators: &[],
        severity: "MEDIUM",
        governed_resources: &["AWS::ElasticLoadBalancing::LoadBalancer"],
        parameter_requirement_summary: "REQUIRED",
        identifier: None,
        release_time: None,
    },
    FamilyMember {
        rule: "ELB_CUSTOM_SECURITY_POLICY_SSL_CHECK",
        designators: &[],
        severity: "MEDIUM",
        governed_resources: &["AWS::ElasticLoadBalancing::LoadBalancer"],
        parameter_requirement_summary: "REQUIRED",
        identifier: None,
        release_time: None,
    },
    FamilyMember {
        rule: "ALB_DESYNC_MODE_CHECK",
        designators: &[],
        severity: "MEDIUM",
        governed_resources: &["AWS::ElasticLoadBalancingV2::LoadBalancer"],
        parameter_requirement_summary: "REQUIRED",
        identifier: None,
        release_time: None,
    },
    FamilyMember {
        rule: "CLB_DESYNC_MODE_CHECK",
        designators: &[],
        severity: "MEDIUM",
        governed_resources: &["AWS::ElasticLoadBalancing::LoadBalancer"],
        parameter_requirement_summary: "REQUIRED",
        identifier: None,
        release_time: None,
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

/// The ARN of every control in `walked`, as a set.
fn arns(walked: &[Value]) -> BTreeSet<String> {
    walked
        .iter()
        .filter_map(|control| control["Arn"].as_str().map(str::to_string))
        .collect()
}

/// Every member of the published load-balancer family is IN the page its implementation
/// type selects — under its published designators, severity, governed resource types and
/// parameter requirement, and under the catalog's own ARN and release instant where this
/// crate records them — at every page size, and the family the walk carries is exactly the
/// published one: no member absent, and no control over a load balancer the catalog does
/// not publish.
#[tokio::test]
async fn the_config_rule_page_carries_every_published_load_balancer_control() {
    let emulator = Emulator::new();
    let unfiltered = drain(&emulator, "/list-controls", "Controls", None, "{}").await;
    let published = arns(&unfiltered);
    assert!(
        !published.is_empty(),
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

        for row in PUBLISHED_LOAD_BALANCER_FAMILY {
            let case = format!("{} at page size {page_size:?}", row.rule);
            let control = one_control(&walked, row.rule, &case);
            let arn = control["Arn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case}: a control carries its ARN"))
                .to_string();

            assert_eq!(
                control["Implementation"]["Type"].as_str(),
                Some(CONFIG_RULE),
                "case {case}: expected the implementing surface {CONFIG_RULE}, got {:?}",
                control["Implementation"]
            );
            assert_eq!(
                strings(control, "Aliases"),
                row.designators,
                "case {case}: expected the published designators {:?}, got {:?}",
                row.designators,
                strings(control, "Aliases")
            );
            assert_eq!(
                control["Severity"].as_str(),
                Some(row.severity),
                "case {case}: expected the published severity {}, got {:?}",
                row.severity,
                control["Severity"]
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
            assert_eq!(
                control["ParameterRequirementSummary"].as_str(),
                Some(row.parameter_requirement_summary),
                "case {case}: expected ParameterRequirementSummary {}, got {:?}",
                row.parameter_requirement_summary,
                control["ParameterRequirementSummary"]
            );
            // A control's published name is the first sentence of the published text, so a
            // record whose description does not restate it is not the published one.
            let name = control["Name"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case}: a control carries its name"));
            let description = control["Description"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case}: a control carries its description"));
            assert!(
                description.starts_with(name) && description.len() > name.len(),
                "case {case}: expected a description opening with the published name \
                 {name:?}, got {description:?}"
            );
            if let Some(identifier) = row.identifier {
                assert_eq!(
                    arn,
                    catalog_arn(identifier),
                    "case {case}: expected the catalog's published ARN {}, got {arn}",
                    catalog_arn(identifier)
                );
            }
            if let Some(release_time) = row.release_time {
                assert_eq!(
                    control["CreateTime"].as_f64(),
                    Some(release_time as f64),
                    "case {case}: expected the published release instant {release_time}, \
                     got {:?}",
                    control["CreateTime"]
                );
            }
            assert!(
                published.contains(&arn),
                "case {case}: the unfiltered walk must publish {arn} too"
            );
        }

        // The family the walk carries is exactly the published one: a control over a load
        // balancer that no row names would be a record the catalog does not publish.
        let carried: BTreeSet<&str> = walked
            .iter()
            .filter(|control| {
                strings(control, "GovernedResources")
                    .iter()
                    .any(|resource| LOAD_BALANCER_RESOURCES.contains(&resource.as_str()))
            })
            .filter_map(|control| control["Implementation"]["Identifier"].as_str())
            .collect();
        let expected: BTreeSet<&str> = PUBLISHED_LOAD_BALANCER_FAMILY
            .iter()
            .map(|row| row.rule)
            .collect();
        assert_eq!(
            carried, expected,
            "case page size {page_size:?}: expected the published load balancer family, \
             got {carried:?}"
        );
    }

    // What a client does with what it walked: narrow to the one rule it wants, then read
    // the control back by the ARN the page carried.
    for row in PUBLISHED_LOAD_BALANCER_FAMILY {
        let case = row.rule;
        let selected = drain(
            &emulator,
            "/list-controls",
            "Controls",
            Some(1),
            &identifier_filter(row.rule),
        )
        .await;
        let control = one_control(&selected, row.rule, case).clone();
        assert_eq!(
            selected.len(),
            1,
            "case {case}: expected the Identifiers filter to select the one published \
             control, got {selected:?}"
        );
        let arn = control["Arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: a control carries its ARN"));
        let read_back = emulator
            .ok("/get-control", &format!(r#"{{"ControlArn":"{arn}"}}"#))
            .await;
        for member in ["Arn", "Name", "Description", "Severity", "CreateTime"] {
            assert_eq!(
                read_back[member], control[member],
                "case {case}: GetControl and ListControls must report one {member}, got \
                 {:?} and {:?}",
                read_back[member], control[member]
            );
        }
    }

    // The rows span what the rule generalises over, so the assertions above are not read
    // off one shape of published control.
    let generations: BTreeSet<&str> = PUBLISHED_LOAD_BALANCER_FAMILY
        .iter()
        .flat_map(|row| row.governed_resources.iter().copied())
        .collect();
    let summaries: BTreeSet<&str> = PUBLISHED_LOAD_BALANCER_FAMILY
        .iter()
        .map(|row| row.parameter_requirement_summary)
        .collect();
    let severities: BTreeSet<&str> = PUBLISHED_LOAD_BALANCER_FAMILY
        .iter()
        .map(|row| row.severity)
        .collect();
    let designator_states: BTreeSet<bool> = PUBLISHED_LOAD_BALANCER_FAMILY
        .iter()
        .map(|row| row.designators.is_empty())
        .collect();
    let record_states: BTreeSet<bool> = PUBLISHED_LOAD_BALANCER_FAMILY
        .iter()
        .map(|row| row.identifier.is_some())
        .collect();
    assert_eq!(
        generations,
        BTreeSet::from(LOAD_BALANCER_RESOURCES),
        "case table: the rows must span both load balancer resource types, saw \
         {generations:?}"
    );
    assert_eq!(
        summaries,
        BTreeSet::from(["NONE", "OPTIONAL", "REQUIRED"]),
        "case table: the rows must span every requirement a Config-implemented control \
         summarises, saw {summaries:?}"
    );
    assert!(
        severities.len() >= 2,
        "case table: the rows must span more than one published severity, saw \
         {severities:?}"
    );
    assert_eq!(
        designator_states.len(),
        2,
        "case table: the rows must span controls published under a recorded designator and \
         controls published under none, saw {designator_states:?}"
    );
    assert_eq!(
        record_states.len(),
        2,
        "case table: the rows must span controls whose published record this crate holds \
         and controls whose record it does not, saw {record_states:?}"
    );
}

/// A filter narrows the catalog; it neither holds rows of its own nor drops rows the
/// catalog publishes. For each implementation type the catalog publishes controls over, the
/// type-filtered walk carries exactly the controls of that type the unfiltered walk
/// carries — the same records, member for member — at every page size, and the types
/// together account for the whole catalog.
#[tokio::test]
async fn a_type_filtered_walk_carries_exactly_the_catalogs_controls_of_that_type() {
    let emulator = Emulator::new();
    let unfiltered = drain(&emulator, "/list-controls", "Controls", None, "{}").await;
    assert!(
        !unfiltered.is_empty(),
        "case catalog: ListControls must publish the catalog's controls"
    );

    // Every implementation type the catalog publishes a control over, read off the catalog
    // rather than written here, so a type this emulator starts publishing is covered too.
    let types: BTreeSet<String> = unfiltered
        .iter()
        .filter_map(|control| control["Implementation"]["Type"].as_str().map(str::to_string))
        .collect();
    for required in [CONFIG_RULE, SECURITY_HUB_CONTROL] {
        assert!(
            types.contains(required),
            "case catalog: the catalog must publish a control implemented as {required} \
             for the rule to be tested, saw {types:?}"
        );
    }

    let mut accounted: BTreeSet<String> = BTreeSet::new();
    for implementation_type in &types {
        let expected: BTreeMap<String, &Value> = unfiltered
            .iter()
            .filter(|control| {
                control["Implementation"]["Type"].as_str() == Some(implementation_type.as_str())
            })
            .map(|control| {
                (
                    control["Arn"].as_str().unwrap_or_default().to_string(),
                    control,
                )
            })
            .collect();
        assert!(
            !expected.is_empty(),
            "case {implementation_type}: the catalog publishes controls of this type"
        );

        for page_size in PAGE_SIZES {
            let walked = drain(
                &emulator,
                "/list-controls",
                "Controls",
                page_size,
                &type_filter(implementation_type),
            )
            .await;
            let case = format!("{implementation_type} at page size {page_size:?}");
            assert_eq!(
                arns(&walked),
                expected.keys().cloned().collect::<BTreeSet<String>>(),
                "case {case}: expected the {} control(s) the catalog publishes of this \
                 type, got {} control(s)",
                expected.len(),
                walked.len()
            );
            for control in &walked {
                let arn = control["Arn"].as_str().unwrap_or_default().to_string();
                assert_eq!(
                    Some(control),
                    expected.get(&arn).copied(),
                    "case {case}: expected the record the catalog publishes for {arn}, got \
                     {control:?}"
                );
            }
        }
        accounted.extend(expected.keys().cloned());
    }

    assert_eq!(
        accounted,
        arns(&unfiltered),
        "case catalog: the type-filtered walks must account for every published control"
    );
}
