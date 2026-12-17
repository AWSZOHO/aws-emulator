// SPDX-License-Identifier: CC0-1.0

//! What a conformance pack's deployment does with a template whose declared Config rule
//! carries a value no `ConfigRule` may carry, end to end over the wire.
//!
//! The rule pinned here: a conformance pack's deployment can create only a resource this
//! account could create DIRECTLY, and a rule a caller writes directly is held to the bounds
//! the model puts on every member of the definition — `Description`'s `@length(0, 256)`,
//! `InputParameters`' `@length(1, 1024)` and "a string, in JSON format",
//! `Source$SourceIdentifier`'s `@length(1, 256)`, the `Scope` members' own lengths and the
//! two requirements those members document ("if you specify a resource ID, you must specify
//! one resource type for `ComplianceResourceTypes`", "if you specify a value for `TagValue`,
//! you must also specify a value for `TagKey`") — before `PutConfigRule` ever runs. A
//! declaration in a TEMPLATE
//! passes no request boundary, so a template declaring any of those declares a rule the
//! deployment cannot create: the pack settles in the modelled `CREATE_FAILED` state carrying
//! the reason, no CloudFormation stack is created and none of the template's rules is
//! written. So does a template declaring ONE rule name twice, because the two would be
//! deployed as one rule and the pack would report a rule the account does not hold. A
//! template whose declarations are all values Config accepts deploys: the pack settles
//! `CREATE_COMPLETE` with a stack ARN and no reason, and its rules are reported.
//!
//! The rows differ along what the rule generalises over: WHICH member carries the value
//! (the name, the description, the input parameters, the source identifier, the scope's
//! resource id, tag key and tag value), whether the value is past a published bound or
//! against the requirement the member documents, and — for each bound — the longest value
//! that still fits beside one character past it. The bounds themselves are read off the
//! model (`smithy_query(query="shape", shape="ConfigRule")` and `shape="Scope"`), and every
//! case drives the emulator the way a client does, an `awsJson1_1` `POST /` through the same
//! `MultiServiceRouter` the production router builds.
//!
//! The members a declaration shares with [`crate::conformance_pack_declared_rule_is_creatable`]
//! — the owner, the evaluator a rule is identified by, a scope naming both dimensions — are
//! pinned there; this suite is about the VALUES those members carry.

use serde_json::{json, Value};
use service_com_amazonaws_configservice_starlingdoveservice::state::{
    CONFORMANCE_PACK_STATE_CREATE_COMPLETE, CONFORMANCE_PACK_STATE_CREATE_FAILED,
};

use crate::config_setup_and_rule_loop::Emulator;
use crate::conformance_pack_rule_names::rule_names;
use crate::conformance_pack_type_and_stack_identity::settled;

/// The resource type a conformance pack template declares a Config rule as, from
/// `PutConformancePack`'s own model doc.
const CONFIG_RULE_TYPE: &str = "AWS::Config::ConfigRule";

/// The `Owner` of a rule that is an instance of one of Config's own managed rules.
const OWNER_AWS: &str = "AWS";

/// A Config managed rule identifier a well-formed declaration names.
const MANAGED_IDENTIFIER: &str = "S3_BUCKET_VERSIONING_ENABLED";

/// A resource type a scope narrows a rule to.
const RESOURCE_TYPE: &str = "AWS::S3::Bucket";
/// A second resource type, for a scope that names more than one beside a resource id.
const OTHER_RESOURCE_TYPE: &str = "AWS::SQS::Queue";

/// The bounds the model puts on the members read here, each from the shape that carries it:
/// `ConfigRule$Description` (`EmptiableStringWithCharLimit256`),
/// `ConfigRule$InputParameters` (`StringWithCharLimit1024`), `Source$SourceIdentifier`
/// (`StringWithCharLimit256`), `Scope$ComplianceResourceId` (`BaseResourceId`),
/// `Scope$TagKey` (`StringWithCharLimit128`) and `Scope$TagValue`
/// (`StringWithCharLimit256`).
const DESCRIPTION_MAX: usize = 256;
/// See [`DESCRIPTION_MAX`].
const INPUT_PARAMETERS_MAX: usize = 1_024;
/// See [`DESCRIPTION_MAX`].
const SOURCE_IDENTIFIER_MAX: usize = 256;
/// See [`DESCRIPTION_MAX`].
const COMPLIANCE_RESOURCE_ID_MAX: usize = 768;
/// See [`DESCRIPTION_MAX`].
const TAG_KEY_MAX: usize = 128;
/// See [`DESCRIPTION_MAX`].
const TAG_VALUE_MAX: usize = 256;
/// The most resource types `Scope$ComplianceResourceTypes` carries (`@length(0, 100)`), and
/// the most characters one of its entries carries (`StringWithCharLimit256`).
const COMPLIANCE_RESOURCE_TYPES_MAX: usize = 100;
/// See [`COMPLIANCE_RESOURCE_TYPES_MAX`].
const RESOURCE_TYPE_MAX: usize = 256;

/// `count` distinct resource types a scope narrows to, so a row about the LIST's own bound
/// carries no duplicate entry.
fn resource_types(count: usize) -> Vec<String> {
    (0..count)
        .map(|ordinal| format!("AWS::Service::Resource{ordinal}"))
        .collect()
}

/// One declared rule of a row's template: the name the template gives it and the
/// `Properties` members beside that name.
struct Declared {
    /// `Properties.ConfigRuleName`.
    name: String,
    /// The `Properties` the resource declares beside its name.
    properties: Value,
}

/// One row: the case, the rules the template declares, and whether the deployment can be
/// performed at all.
struct Row {
    case: &'static str,
    declared: Vec<Declared>,
    /// `None` for a template the deployment performs; `Some(name)` for one it cannot, with
    /// the declared rule name the reason has to name.
    unusable: Option<String>,
}

/// A template declaring one resource per entry of `declared`, each under its own logical id
/// so that two entries may declare the same rule NAME.
fn template(declared: &[Declared]) -> String {
    let resources: serde_json::Map<String, Value> = declared
        .iter()
        .enumerate()
        .map(|(index, rule)| {
            let mut properties = rule.properties.clone();
            properties["ConfigRuleName"] = json!(rule.name);
            (
                format!("Rule{index}"),
                json!({ "Type": CONFIG_RULE_TYPE, "Properties": properties }),
            )
        })
        .collect();
    json!({ "Resources": resources }).to_string()
}

/// An Amazon Web Services-owned rule naming one of Config's managed rules, with `extra`
/// merged into its `Properties`.
fn declared(name: &str, extra: Value) -> Declared {
    let mut properties = json!({
        "Source": { "Owner": OWNER_AWS, "SourceIdentifier": MANAGED_IDENTIFIER },
    });
    if let Some(members) = extra.as_object() {
        for (member, value) in members {
            properties[member] = value.clone();
        }
    }
    Declared {
        name: name.to_string(),
        properties,
    }
}

/// `width` characters of a value a member carries.
fn text(width: usize) -> String {
    "a".repeat(width)
}

/// A row whose template declares one rule.
fn row(case: &'static str, rule: Declared, unusable: bool) -> Row {
    let name = rule.name.clone();
    Row {
        case,
        declared: vec![rule],
        unusable: unusable.then_some(name),
    }
}

/// The deployments this suite reads back: for each member, the longest value it carries and
/// one character past it, and each requirement the member documents.
fn rows() -> Vec<Row> {
    let mut rows = vec![
        row(
            "a declaration Config accepts whole",
            declared("accepted-rule", json!({})),
            false,
        ),
        row(
            "a rule named by whitespace alone",
            declared("   ", json!({})),
            true,
        ),
        row(
            "a Description of the longest the member carries",
            declared(
                "described-rule",
                json!({ "Description": text(DESCRIPTION_MAX) }),
            ),
            false,
        ),
        row(
            "a Description one character past the member's bound",
            declared(
                "over-described-rule",
                json!({ "Description": text(DESCRIPTION_MAX + 1) }),
            ),
            true,
        ),
        row(
            "InputParameters that are the JSON document the member carries",
            declared(
                "parameterised-rule",
                // A parameter the managed rule the declaration names DECLARES
                // (`s3-bucket-versioning-enabled` takes `isMfaDeleteEnabled`): a rule
                // stating one its managed rule does not declare is refused by its own
                // reading, which `managed_rule_input_parameters` pins.
                json!({ "InputParameters": json!({ "isMfaDeleteEnabled": "false" }).to_string() }),
            ),
            false,
        ),
        row(
            "InputParameters that are not a JSON document",
            declared(
                "unparseable-rule",
                json!({ "InputParameters": "isMfaDeleteEnabled = false" }),
            ),
            true,
        ),
        row(
            "InputParameters the member carries none of",
            declared("parameterless-rule", json!({ "InputParameters": "" })),
            true,
        ),
        row(
            // A rule owned by Amazon Web Services states the parameters its managed rule
            // DECLARES, so a template declaring one that rule does not declare declares a
            // rule no `PutConfigRule` would create either (pinned end to end in
            // `managed_rule_input_parameters`).
            "InputParameters stating a parameter the managed rule does not declare",
            declared(
                "undeclared-parameter-rule",
                json!({ "InputParameters": json!({ "mfaDelete": "true" }).to_string() }),
            ),
            true,
        ),
        row(
            "InputParameters one character past the member's bound",
            declared(
                "over-parameterised-rule",
                // A JSON document of exactly one character past the bound, so the length is
                // what refuses it rather than the document.
                json!({
                    "InputParameters":
                        format!("\"{}\"", text(INPUT_PARAMETERS_MAX - 1)),
                }),
            ),
            true,
        ),
        row(
            "a SourceIdentifier one character past the member's bound",
            Declared {
                name: "over-identified-rule".to_string(),
                properties: json!({
                    "Source": {
                        "Owner": OWNER_AWS,
                        "SourceIdentifier": text(SOURCE_IDENTIFIER_MAX + 1),
                    },
                }),
            },
            true,
        ),
        row(
            "a scope naming one resource id and the one type that resource is of",
            declared(
                "scoped-rule",
                json!({
                    "Scope": {
                        "ComplianceResourceTypes": [RESOURCE_TYPE],
                        "ComplianceResourceId": "bucket-one",
                    },
                }),
            ),
            false,
        ),
        row(
            "a scope naming a resource id and no resource type",
            declared(
                "typeless-scope-rule",
                json!({ "Scope": { "ComplianceResourceId": "bucket-one" } }),
            ),
            true,
        ),
        row(
            "a scope naming a resource id and two resource types",
            declared(
                "many-typed-scope-rule",
                json!({
                    "Scope": {
                        "ComplianceResourceTypes": [RESOURCE_TYPE, OTHER_RESOURCE_TYPE],
                        "ComplianceResourceId": "bucket-one",
                    },
                }),
            ),
            true,
        ),
        row(
            "a scope naming a tag key and its value",
            declared(
                "tag-scoped-rule",
                json!({ "Scope": { "TagKey": "owner", "TagValue": "platform" } }),
            ),
            false,
        ),
        row(
            "a scope naming a tag value with no key",
            declared(
                "keyless-tag-rule",
                json!({ "Scope": { "TagValue": "platform" } }),
            ),
            true,
        ),
        row(
            "a scope whose TagKey is one character past the member's bound",
            declared(
                "over-keyed-rule",
                json!({ "Scope": { "TagKey": text(TAG_KEY_MAX + 1) } }),
            ),
            true,
        ),
        row(
            "a scope whose TagValue is one character past the member's bound",
            declared(
                "over-valued-rule",
                json!({
                    "Scope": { "TagKey": "owner", "TagValue": text(TAG_VALUE_MAX + 1) },
                }),
            ),
            true,
        ),
        row(
            "a scope whose ComplianceResourceId is one character past the member's bound",
            declared(
                "over-identified-scope-rule",
                json!({
                    "Scope": {
                        "ComplianceResourceTypes": [RESOURCE_TYPE],
                        "ComplianceResourceId": text(COMPLIANCE_RESOURCE_ID_MAX + 1),
                    },
                }),
            ),
            true,
        ),
        row(
            "a scope naming the most resource types the member carries",
            declared(
                "widely-scoped-rule",
                json!({
                    "Scope": {
                        "ComplianceResourceTypes":
                            resource_types(COMPLIANCE_RESOURCE_TYPES_MAX),
                    },
                }),
            ),
            false,
        ),
        row(
            "a scope naming one resource type past the member's bound",
            declared(
                "over-scoped-rule",
                json!({
                    "Scope": {
                        "ComplianceResourceTypes":
                            resource_types(COMPLIANCE_RESOURCE_TYPES_MAX + 1),
                    },
                }),
            ),
            true,
        ),
        row(
            "a scope whose resource type is one character past the member's bound",
            declared(
                "over-typed-rule",
                json!({
                    "Scope": {
                        "ComplianceResourceTypes": [text(RESOURCE_TYPE_MAX + 1)],
                    },
                }),
            ),
            true,
        ),
    ];
    // Two declarations of ONE rule name, and the control that two DIFFERENT names deploy.
    rows.push(Row {
        case: "one rule name declared twice",
        declared: vec![
            declared("twice-declared-rule", json!({})),
            declared("twice-declared-rule", json!({ "Description": "the second" })),
        ],
        unusable: Some("twice-declared-rule".to_string()),
    });
    rows.push(Row {
        case: "two rule names declared once each",
        declared: vec![
            declared("once-declared-rule", json!({})),
            declared("other-declared-rule", json!({})),
        ],
        unusable: None,
    });
    rows
}

#[tokio::test]
async fn a_pack_declaring_a_value_no_config_rule_carries_settles_in_the_failed_state() {
    for row in rows() {
        let emulator = Emulator::new();
        let pack = "declaration-bounds-pack";
        emulator
            .ok(
                "PutConformancePack",
                &json!({
                    "ConformancePackName": pack,
                    "TemplateBody": template(&row.declared),
                }),
            )
            .await;
        let detail = settled(row.case, &emulator, pack).await;
        let reported = rule_names(row.case, &emulator).await;

        match row.unusable.as_deref() {
            None => {
                assert_eq!(
                    detail["ConformancePackState"].as_str(),
                    Some(CONFORMANCE_PACK_STATE_CREATE_COMPLETE),
                    "case {:?}: a deployment Config can perform completes, got {detail}",
                    row.case
                );
                assert!(
                    detail["ConformancePackStatusReason"].is_null()
                        && detail["StackArn"].as_str().is_some(),
                    "case {:?}: a performed deployment carries a stack and no reason, got \
                     {detail}",
                    row.case
                );
                assert_eq!(
                    reported.len(),
                    row.declared.len(),
                    "case {:?}: expected the {} declared rule(s) to be created, got \
                     {reported:?}",
                    row.case,
                    row.declared.len()
                );
            }
            Some(unusable) => {
                assert_eq!(
                    detail["ConformancePackState"].as_str(),
                    Some(CONFORMANCE_PACK_STATE_CREATE_FAILED),
                    "case {:?}: a deployment Config cannot perform is \
                     {CONFORMANCE_PACK_STATE_CREATE_FAILED}, got {detail}",
                    row.case
                );
                let reason = detail["ConformancePackStatusReason"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {:?}: expected a failure reason, got {detail}", row.case)
                    });
                assert!(
                    reason.contains(unusable.trim()) || unusable.trim().is_empty(),
                    "case {:?}: the reason names what the template declared, got {reason:?}",
                    row.case
                );
                assert!(
                    detail.get("StackArn").is_none(),
                    "case {:?}: a deployment that created no stack reports no StackArn member \
                     at all, got {detail}",
                    row.case
                );
                assert!(
                    reported.is_empty(),
                    "case {:?}: a deployment that failed creates no Config rule, got \
                     {reported:?}",
                    row.case
                );
            }
        }
    }
}
