// SPDX-License-Identifier: CC0-1.0

//! The controls the catalog publishes over the AWS Config managed rules that check whether
//! a resource is TAGGED — one published control per governed surface.
//!
//! The rule under test: `ListControls` "[r]eturns a paginated list of all available
//! controls in the Control Catalog library", and its `Implementations.Types` filter narrows
//! that library to the controls one surface implements — "[f]or example, you can filter for
//! controls implemented as Amazon Web Services Config Rules by specifying
//! AWS::Config::ConfigRule as a type"
//! (`smithy_query(query="operation", operation="ListControls",
//! model_path="services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json")`).
//! So a page narrowed to an implementation type has to carry EVERY control the catalog
//! publishes with that implementation type, each as a full `ControlSummary` under its
//! published record, however many pages the walk takes: a published control is a member of
//! the catalog whether or not a recorded page happened to show it, and a short page carries
//! no signal that a row is missing.
//!
//! The tagging family is where that rule bites hardest, because the catalog publishes one
//! control per SURFACE a rule governs: the rule over the tags on a load balancer and the
//! rule over the tags on that load balancer's listeners are two published controls, under
//! two designators, two identities and two governed resource types — a table that holds
//! only one of them serves a well-formed page that silently lacks the other.
//!
//! The rows below differ along what the rule generalises over: the service whose resource
//! is tagged, the resource type governed, the published designator namespace, the published
//! release instant, and the length of the opaque identifier the published ARN carries. Each
//! row is checked four ways — in the unfiltered walk, in the type-filtered walk at four page
//! sizes, through the `Implementations.Identifiers` filter, and read back through
//! `GetControl` under the ARN the page handed out.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::control_catalog::{catalog_arn, drain, strings, Emulator};

/// The AWS Config implementation type, as the catalog spells it.
const CONFIG_RULE: &str = "AWS::Config::ConfigRule";

/// Page sizes the type-filtered walk is driven with: the service's own default, one control
/// per page, a partial page, and the modeled maximum of `MaxListControlsResults`
/// (`@range 1..100`).
const PAGE_SIZES: [Option<u32>; 4] = [None, Some(1), Some(7), Some(100)];

/// What every control of this family summarises its parameter requirement as: the
/// implementing rule takes the tag keys to look for as an input and defaults it to any tag
/// at all, so the caller MAY supply it (`ControlParameterRequirement`).
const OPTIONAL: &str = "OPTIONAL";

/// One control the catalog publishes over an AWS Config managed rule of the tagging family.
///
/// Source: the catalog's own published content for the control — the implementing managed
/// rule's identifier (what `Implementation.Identifier` reports and an
/// `Implementations.Identifiers` filter names), the designator the catalog publishes the
/// control under, the opaque identifier its published ARN carries, the instant published as
/// its release time, its published title and severity, and the resource type the rule
/// evaluates, which is what the control publishes as `GovernedResources`
/// (`smithy_query(query="shape", shape="ControlSummary",
/// model_path="services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json")`).
struct TaggingControl {
    rule: &'static str,
    designator: &'static str,
    identifier: &'static str,
    /// Seconds since the Unix epoch, as `CreateTime` carries them.
    release_time: i64,
    /// The control's published name, which is the first sentence of its published text.
    name: &'static str,
    severity: &'static str,
    governed_resource: &'static str,
}

/// The controls the catalog publishes over the tagging rules, with the published record it
/// serves each under.
const PUBLISHED_TAGGING_CONTROLS: &[TaggingControl] = &[
    TaggingControl {
        rule: "ACMPCA_CERTIFICATE_AUTHORITY_TAGGED",
        designator: "CONFIG.ACM-PCA.DT.2",
        identifier: "6yl9xxuky13vzaxi3n6lm73k5",
        release_time: 1_779_840_000,
        name: "Checks if AWS Private CA certificate authorities have tags",
        severity: "LOW",
        governed_resource: "AWS::ACMPCA::CertificateAuthority",
    },
    TaggingControl {
        rule: "ALB_LISTENER_TAGGED",
        designator: "CONFIG.ELASTICLOADBALANCING.DT.4",
        identifier: "7w3d6udxnacn9hdgrhxu770i",
        release_time: 1_741_132_800,
        name: "Checks if Application Load Balancer listeners have tags",
        severity: "LOW",
        governed_resource: "AWS::ElasticLoadBalancingV2::Listener",
    },
    // The other surface of the same load balancer: the rule over the tags on the load
    // balancer itself, published beside the rule over the tags on its listeners.
    TaggingControl {
        rule: "ALB_TAGGED",
        designator: "CONFIG.ELASTICLOADBALANCING.DT.7",
        identifier: "a47tzg7i4roo5rk94ibqzs34i",
        release_time: 1_745_884_800,
        name: "Checks if Application Load Balancers have tags",
        severity: "LOW",
        governed_resource: "AWS::ElasticLoadBalancingV2::LoadBalancer",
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

/// Every control of the published tagging family is carried by the page its implementation
/// type selects — at every page size, under its published designator, severity, governed
/// resource type, parameter requirement, ARN and release instant — and is reachable by the
/// identifier filter, by its designator and through `GetControl` afterwards.
#[tokio::test]
async fn the_config_rule_page_carries_every_published_tagging_control() {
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

        for row in PUBLISHED_TAGGING_CONTROLS {
            let case = format!("{} at page size {page_size:?}", row.rule);
            let control = one_control(&walked, row.rule, &case);
            let expected_arn = catalog_arn(row.identifier);

            assert_eq!(
                control["Implementation"]["Type"].as_str(),
                Some(CONFIG_RULE),
                "case {case}: expected the implementing surface {CONFIG_RULE}, got {:?}",
                control["Implementation"]
            );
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
            // The published text opens with the published name and states the rule's own
            // compliance criterion after it, so a description that does not restate the
            // name is not the published one.
            let description = control["Description"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case}: a control carries its description"));
            assert!(
                description.starts_with(row.name) && description.len() > row.name.len(),
                "case {case}: expected a description opening with the published name {:?}, \
                 got {description:?}",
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
                control["Behavior"].as_str(),
                Some("DETECTIVE"),
                "case {case}: expected a control that reports on existing resources, got {:?}",
                control["Behavior"]
            );
            assert_eq!(
                control["ParameterRequirementSummary"].as_str(),
                Some(OPTIONAL),
                "case {case}: expected ParameterRequirementSummary {OPTIONAL}, got {:?}",
                control["ParameterRequirementSummary"]
            );
            assert_eq!(
                strings(control, "GovernedResources"),
                [row.governed_resource],
                "case {case}: expected the governed resource type {}, got {:?}",
                row.governed_resource,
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

    // A designator is what a client joins the catalog on, so it has to resolve to the one
    // published control that carries it.
    let mut by_designator: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for control in &unfiltered {
        let arn = control["Arn"].as_str().unwrap_or_default().to_string();
        for alias in strings(control, "Aliases") {
            by_designator.entry(alias).or_default().push(arn.clone());
        }
    }

    for row in PUBLISHED_TAGGING_CONTROLS {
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
            "case {case}: the control read back must carry the published designator, got {:?}",
            strings(&read_back, "Aliases")
        );
    }

    // The rows span what the rule generalises over, so the assertions above are not read off
    // one shape of published control.
    let resources: BTreeSet<&str> = PUBLISHED_TAGGING_CONTROLS
        .iter()
        .map(|row| row.governed_resource)
        .collect();
    let namespaces: BTreeSet<&str> = PUBLISHED_TAGGING_CONTROLS
        .iter()
        .filter_map(|row| row.designator.split('.').nth(1))
        .collect();
    let identifier_lengths: BTreeSet<usize> = PUBLISHED_TAGGING_CONTROLS
        .iter()
        .map(|row| row.identifier.chars().count())
        .collect();
    let release_instants: BTreeSet<i64> = PUBLISHED_TAGGING_CONTROLS
        .iter()
        .map(|row| row.release_time)
        .collect();
    assert_eq!(
        resources.len(),
        PUBLISHED_TAGGING_CONTROLS.len(),
        "case table: each row must govern a surface of its own, saw {resources:?}"
    );
    assert!(
        namespaces.len() >= 2,
        "case table: the rows must span more than one published designator namespace, saw \
         {namespaces:?}"
    );
    assert_eq!(
        identifier_lengths.len(),
        2,
        "case table: the rows must span the published identifier lengths the catalog serves, \
         saw {identifier_lengths:?}"
    );
    assert_eq!(
        release_instants.len(),
        PUBLISHED_TAGGING_CONTROLS.len(),
        "case table: each row must carry its own published release instant, saw \
         {release_instants:?}"
    );
}

/// Two surfaces of one resource are two published controls: the control over the tags on a
/// load balancer and the control over the tags on its listeners are both in the catalog,
/// under different identities, and neither hides the other.
///
/// The check is written off the catalog rather than off a hand-written list: every published
/// control whose implementing rule is of the tagging family has to carry its own ARN, its own
/// governed resource type and the tag-keys parameter requirement that family publishes.
#[tokio::test]
async fn each_tagged_surface_is_published_as_its_own_control() {
    /// The suffix the identifier of an AWS Config managed rule of this family ends with.
    const TAGGED_SUFFIX: &str = "_TAGGED";

    let emulator = Emulator::new();
    let walked = drain(
        &emulator,
        "/list-controls",
        "Controls",
        Some(1),
        &type_filter(CONFIG_RULE),
    )
    .await;

    let family: Vec<&Value> = walked
        .iter()
        .filter(|control| {
            control["Implementation"]["Identifier"]
                .as_str()
                .is_some_and(|rule| rule.ends_with(TAGGED_SUFFIX))
        })
        .collect();
    assert!(
        family.len() >= PUBLISHED_TAGGING_CONTROLS.len(),
        "case family: expected at least the {} published tagging control(s), got {}",
        PUBLISHED_TAGGING_CONTROLS.len(),
        family.len()
    );

    let mut arns: BTreeSet<&str> = BTreeSet::new();
    let mut surfaces: BTreeSet<String> = BTreeSet::new();
    for control in &family {
        let rule = control["Implementation"]["Identifier"]
            .as_str()
            .unwrap_or_default();
        let arn = control["Arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {rule}: a control carries its ARN"));
        assert!(
            arns.insert(arn),
            "case {rule}: every published control carries an identity of its own, saw {arn} \
             twice"
        );
        assert_eq!(
            control["ParameterRequirementSummary"].as_str(),
            Some(OPTIONAL),
            "case {rule}: a control over a tagging rule publishes that rule's tag-keys \
             input, so its requirement is {OPTIONAL}, got {:?}",
            control["ParameterRequirementSummary"]
        );
        let governed = strings(control, "GovernedResources");
        assert_eq!(
            governed.len(),
            1,
            "case {rule}: a tagging rule governs the one resource type it checks, got \
             {governed:?}"
        );
        assert!(
            surfaces.insert(governed[0].clone()),
            "case {rule}: two published controls must not report the same governed surface, \
             saw {} twice",
            governed[0]
        );
    }

    // The load balancer and its listener are two of those surfaces, each under its own ARN.
    let load_balancer = one_control(&walked, "ALB_TAGGED", "two surfaces");
    let listener = one_control(&walked, "ALB_LISTENER_TAGGED", "two surfaces");
    assert_ne!(
        load_balancer["Arn"], listener["Arn"],
        "case two surfaces: the control over a load balancer's tags and the control over \
         its listeners' tags are two published controls, got one ARN {:?}",
        load_balancer["Arn"]
    );
    assert_ne!(
        strings(load_balancer, "GovernedResources"),
        strings(listener, "GovernedResources"),
        "case two surfaces: expected two governed surfaces, got {:?}",
        strings(load_balancer, "GovernedResources")
    );
}
