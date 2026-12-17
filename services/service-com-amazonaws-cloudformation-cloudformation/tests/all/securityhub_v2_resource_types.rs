// SPDX-License-Identifier: CC0-1.0

//! The three `AWS::SecurityHub::*V2` types are resource types a template may DECLARE, and a
//! number outside the range one of their properties publishes is a PRE-DEPLOYMENT failure of
//! the accepted stack rather than a refusal of the template.
//!
//! RULE: **a resource type Amazon Web Services publishes is one a submitted template may
//! declare — so `CreateStack` accepts the body, the catalogue entries behind the declaration
//! say what a resource of the type reports, and a property value the type's own schema refuses
//! is reported as that stack's `PROPERTY_VALIDATION` failure, with nothing provisioned, rather
//! than as a `Template format error: Unrecognized resource types` refusal of the submit.** The
//! bound itself is the one the owning API's member carries, which the type's registry schema
//! states and a failure of it quotes in the number type the schema spells it in.
//!
//! Why it matters: a client deploying Security Hub v2 as CloudFormation resources reads a
//! synchronous `ValidationError` at submit instead of a stack it can poll, and a client testing
//! its own guardrails never sees the per-property diagnosis it keys on.
//!
//! The rows differ along what the rule generalises over: which of the three types the body
//! declares, how many of them it declares at once, the template spelling (JSON and YAML), the
//! readers the outputs publish the identifier through, and — for the range — which end of the
//! range the priority breaks, by how much, the form the number takes (a number and the TEXT of
//! one, which is how a value that travelled through a template parameter arrives), and each
//! published bound the range admits.
//!
//! What the stack then DOES with an admitted declaration — the calls to Security Hub's own V2
//! control plane and the resources that service then holds — needs that service mounted beside
//! this one, so it lives in the router's own cross-service suite
//! (`core/router/tests/all/cloudformation_securityhub_v2_resources.rs`).
//!
//! Nothing here waits out a span: every stack is polled to its terminal status.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::primary_identifier;
use service_com_amazonaws_cloudformation_cloudformation::state::property_validation::ranged_properties::{
    SECURITYHUB_MAX_RULE_ORDER, SECURITYHUB_MIN_RULE_ORDER,
};
use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized,
};
use service_com_amazonaws_cloudformation_cloudformation::state::status;
use service_com_amazonaws_cloudformation_cloudformation::state::template::{
    identity_is_service_assigned, published_attribute_names,
};

use crate::harness::{call, create_stack, member, router, settled_stack, xml_text, xml_texts, REGION};
use crate::validation_failure_reported_at_two_levels::validation_results;

/// The three resource types under test, as a template declares them. Source: the names this
/// crate keys their catalogue entries by, which live beside the arms that provision them
/// (`state::provisioner::securityhub_v2`).
const SECURITYHUB_HUB_V2: &str = "AWS::SecurityHub::HubV2";
const SECURITYHUB_AGGREGATOR_V2: &str = "AWS::SecurityHub::AggregatorV2";
const SECURITYHUB_AUTOMATION_RULE_V2: &str = "AWS::SecurityHub::AutomationRuleV2";

/// The attributes each of those types publishes, each spelled as the member Security Hub
/// reports it under — which is how each type's own "Return values" section publishes it.
const SECURITYHUB_HUB_V2_ARN_ATTRIBUTE: &str = "HubV2Arn";
const SECURITYHUB_SUBSCRIBED_AT_ATTRIBUTE: &str = "SubscribedAt";
const SECURITYHUB_AGGREGATOR_V2_ARN_ATTRIBUTE: &str = "AggregatorV2Arn";
const SECURITYHUB_AGGREGATION_REGION_ATTRIBUTE: &str = "AggregationRegion";
const SECURITYHUB_RULE_ARN_ATTRIBUTE: &str = "RuleArn";
const SECURITYHUB_RULE_ID_ATTRIBUTE: &str = "RuleId";
const SECURITYHUB_RULE_CREATED_AT_ATTRIBUTE: &str = "CreatedAt";
const SECURITYHUB_RULE_UPDATED_AT_ATTRIBUTE: &str = "UpdatedAt";

/// The fixed form of the refusal a type CloudFormation does not know is answered with, which no
/// row here may ever see.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// The logical id the rule is declared under in the range rows below.
const RULE_LOGICAL_ID: &str = "Rule";

/// The property whose number the schema bounds.
const RULE_ORDER: &str = "RuleOrder";

/// The validation CloudFormation names for the check that holds a declaration's properties to
/// its type's contract. Source: `state::property_validation::PROPERTY_VALIDATION`.
const PROPERTY_VALIDATION: &str = "PROPERTY_VALIDATION";

/// The `EventType` a validation result is reported under, from the model's `EventType` enum
/// (`smithy_query(query="shape", shape="EventType")`).
const VALIDATION_ERROR: &str = "VALIDATION_ERROR";

/// How the schema validator words a number below the `minimum` the property's schema states.
/// The bound is quoted as the schema spells it: `RuleOrder` is typed as a NUMBER
/// (`RuleOrderValueV2`, `@range(min: 1.0, max: 1000.0)`), so its bounds are decimals.
fn below_the_floor(value: &str) -> String {
    format!("#/{RULE_ORDER}: {value} is not greater or equal to {SECURITYHUB_MIN_RULE_ORDER}.0")
}

/// The same sentence for the other end of the range.
fn above_the_ceiling(value: &str) -> String {
    format!("#/{RULE_ORDER}: {value} is not less or equal to {SECURITYHUB_MAX_RULE_ORDER}.0")
}

/// A well-formed `AWS::SecurityHub::AutomationRuleV2` property document carrying `order` as the
/// rule's priority: the members the owning API marks required, which is what the type publishes.
fn rule_properties(name: &str, order: Value) -> Value {
    json!({
        "RuleName": name,
        "Description": format!("{name} description"),
        RULE_ORDER: order,
        "Criteria": {"OcsfFindingCriteria": {"CompositeOperator": "AND", "CompositeFilters": [
            {"Operator": "AND", "StringFilters": [
                {"FieldName": "finding_info.title",
                 "Filter": {"Value": name, "Comparison": "EQUALS"}}]}]}},
        "Actions": [{"Type": "FINDING_FIELDS_UPDATE",
                     "FindingFieldsUpdate": {"SeverityId": 1, "Comment": "raised"}}],
    })
}

/// Assert one answer ADMITTED the body rather than refusing its resource types.
fn assert_admitted(case: &str, code: u16, body: &str) {
    let message = xml_text(body, "Message").unwrap_or_default();
    assert!(
        !message.contains(UNRECOGNIZED_PREFIX),
        "case {case:?}: expected a published resource type to be admitted, got {message:?}"
    );
    assert_eq!(
        code, 200,
        "case {case:?}: expected CreateStack to answer 200, got {code} {body}"
    );
    assert!(
        xml_text(body, "StackId").is_some_and(|id| !id.is_empty()),
        "case {case:?}: expected an accepted stack to report a StackId, got {body}"
    );
}

/// One row of the SUBMIT table: a template body declaring one or more of the three types, and
/// the stack it is submitted under.
struct Submitted {
    case: &'static str,
    stack: &'static str,
    template: String,
}

fn submitted_rows() -> Vec<Submitted> {
    vec![
        // The reported body: the subscription, the aggregator and a rule in one template, with
        // the rule's identity published through `Ref` and through the type's own ARN attribute.
        Submitted {
            case: "the subscription, the aggregator and a rule in one body",
            stack: "securityhub-v2-estate",
            template: json!({
                "AWSTemplateFormatVersion": "2010-09-09",
                "Resources": {
                    "Hub": {"Type": SECURITYHUB_HUB_V2, "Properties": {}},
                    "Aggregator": {
                        "Type": SECURITYHUB_AGGREGATOR_V2,
                        "DependsOn": "Hub",
                        "Properties": {"RegionLinkingMode": "ALL_REGIONS"},
                    },
                    RULE_LOGICAL_ID: {
                        "Type": SECURITYHUB_AUTOMATION_RULE_V2,
                        "DependsOn": "Hub",
                        "Properties": rule_properties("estate-rule", json!(5)),
                    },
                },
                "Outputs": {
                    "RuleRef": {"Value": {"Ref": RULE_LOGICAL_ID}},
                    "RuleArn": {"Value": {"Fn::GetAtt": [RULE_LOGICAL_ID, SECURITYHUB_RULE_ARN_ATTRIBUTE]}},
                },
            })
            .to_string(),
        },
        // The subscription on its own, with no properties at all.
        Submitted {
            case: "the subscription alone, with no properties",
            stack: "securityhub-v2-hub-only",
            template: json!({
                "Resources": {"Hub": {"Type": SECURITYHUB_HUB_V2}},
                "Outputs": {"HubArn": {"Value": {"Fn::GetAtt": ["Hub", SECURITYHUB_HUB_V2_ARN_ATTRIBUTE]}}},
            })
            .to_string(),
        },
        // The aggregator with the Regions it links, read back through `Fn::Sub`.
        Submitted {
            case: "the aggregator with linked Regions, read through Fn::Sub",
            stack: "securityhub-v2-aggregator",
            template: json!({
                "Resources": {
                    "Hub": {"Type": SECURITYHUB_HUB_V2, "Properties": {"Tags": {"owner": "soc"}}},
                    "Aggregator": {
                        "Type": SECURITYHUB_AGGREGATOR_V2,
                        "DependsOn": "Hub",
                        "Properties": {
                            "RegionLinkingMode": "SPECIFIED_REGIONS",
                            "LinkedRegions": ["eu-west-2", "ap-south-1"],
                        },
                    },
                },
                "Outputs": {"AggregatorRef": {"Value": {"Fn::Sub": "${Aggregator}"}}},
            })
            .to_string(),
        },
        // The YAML spelling with short-form intrinsics.
        Submitted {
            case: "the YAML spelling",
            stack: "securityhub-v2-yaml",
            template: format!(
                "\
Resources:
  Hub:
    Type: {SECURITYHUB_HUB_V2}
  Rule:
    Type: {SECURITYHUB_AUTOMATION_RULE_V2}
    DependsOn: Hub
    Properties:
      RuleName: yaml-rule
      Description: a rule declared in YAML
      RuleOrder: {SECURITYHUB_MAX_RULE_ORDER}
      Criteria:
        OcsfFindingCriteria:
          CompositeOperator: AND
      Actions:
        - Type: FINDING_FIELDS_UPDATE
          FindingFieldsUpdate:
            SeverityId: 1
Outputs:
  RuleId:
    Value: !GetAtt Rule.{SECURITYHUB_RULE_ID_ATTRIBUTE}
"
            ),
        },
        // Two rules beside a resource of another type: the catalogue admits every type a body
        // declares or none of them.
        Submitted {
            case: "two rules beside a resource of another type",
            stack: "securityhub-v2-mixed",
            template: json!({
                "Resources": {
                    "Hub": {"Type": SECURITYHUB_HUB_V2},
                    "First": {
                        "Type": SECURITYHUB_AUTOMATION_RULE_V2,
                        "Properties": rule_properties("first-rule", json!(SECURITYHUB_MIN_RULE_ORDER)),
                    },
                    "Second": {
                        "Type": SECURITYHUB_AUTOMATION_RULE_V2,
                        "Properties": rule_properties("second-rule", json!(2)),
                    },
                    "Topic": {"Type": "AWS::SNS::Topic",
                              "Properties": {"TopicName": "securityhub-v2-topic"}},
                },
            })
            .to_string(),
        },
    ]
}

/// A template declaring the Security Hub v2 types is ADMITTED at submit: the types are ones
/// CloudFormation publishes, so the body is never answered with the unrecognized-types refusal.
#[tokio::test]
async fn a_template_declaring_the_v2_types_is_admitted() {
    let router = router();
    for row in submitted_rows() {
        let (code, body) = create_stack(&router, row.stack, &row.template, &[]).await;
        assert_admitted(row.case, code, &body);
    }
}

/// The catalogue entries behind the declaration: each of the three types is published and
/// recognised, its identity is the one Security Hub assigns, and its published attributes are
/// the values that service reports for the resource.
#[tokio::test]
async fn the_catalogue_describes_the_three_v2_types() {
    let cases: &[(&str, &[&str], &str)] = &[
        (
            SECURITYHUB_HUB_V2,
            &[
                SECURITYHUB_HUB_V2_ARN_ATTRIBUTE,
                SECURITYHUB_SUBSCRIBED_AT_ATTRIBUTE,
            ],
            SECURITYHUB_HUB_V2_ARN_ATTRIBUTE,
        ),
        (
            SECURITYHUB_AGGREGATOR_V2,
            &[
                SECURITYHUB_AGGREGATION_REGION_ATTRIBUTE,
                SECURITYHUB_AGGREGATOR_V2_ARN_ATTRIBUTE,
            ],
            SECURITYHUB_AGGREGATOR_V2_ARN_ATTRIBUTE,
        ),
        (
            SECURITYHUB_AUTOMATION_RULE_V2,
            &[
                SECURITYHUB_RULE_CREATED_AT_ATTRIBUTE,
                SECURITYHUB_RULE_ARN_ATTRIBUTE,
                SECURITYHUB_RULE_ID_ATTRIBUTE,
                SECURITYHUB_RULE_UPDATED_AT_ATTRIBUTE,
            ],
            SECURITYHUB_RULE_ARN_ATTRIBUTE,
        ),
    ];
    for (resource_type, attributes, identifier) in cases {
        assert!(
            is_published(resource_type) && is_recognized(resource_type),
            "case {resource_type:?}: expected the catalogue to publish the type, it does not"
        );
        assert!(
            identity_is_service_assigned(resource_type),
            "case {resource_type:?}: expected the identity to be the one Security Hub assigns, \
             it is not"
        );
        assert_eq!(
            published_attribute_names(resource_type),
            *attributes,
            "case {resource_type:?}: expected the published attributes {attributes:?}, got {:?}",
            published_attribute_names(resource_type)
        );
        assert_eq!(
            primary_identifier::properties(resource_type),
            vec![(*identifier).to_string()],
            "case {resource_type:?}: expected {identifier:?} to be the primary identifier, got \
             {:?}",
            primary_identifier::properties(resource_type)
        );
        // A near miss of a published type is still unrecognized: the catalogue is compared byte
        // for byte.
        for near_miss in [
            format!("{resource_type}s"),
            resource_type.to_ascii_lowercase(),
            resource_type.replace("V2", "V3"),
        ] {
            assert!(
                !is_recognized(&near_miss),
                "case {near_miss:?}: expected a near miss of a published type to be \
                 unrecognized, it is recognized"
            );
        }
    }
}

/// What the range owes one declared priority.
enum Expected {
    /// The pre-deployment validation refuses the declaration with this sentence.
    Refused(String),
    /// The range admits the number, so nothing of this stage is reported for it.
    Admitted,
}

/// One row of the RANGE table: the priority the template states, and what must come of it.
struct RangeRow {
    case: &'static str,
    stack: String,
    declared: Value,
    expected: Expected,
}

fn range_rows() -> Vec<RangeRow> {
    let mut rows: Vec<RangeRow> = Vec::new();
    let mut row = |case: &'static str, declared: Value, expected: Expected| {
        let stack = format!("securityhub-rule-order-{:02}", rows.len() + 1);
        rows.push(RangeRow {
            case,
            stack,
            declared,
            expected,
        });
    };

    row(
        "the reported priority, one below the floor the schema states",
        json!(0),
        Expected::Refused(below_the_floor("0")),
    );
    row(
        "a priority far below that floor",
        json!(-25),
        Expected::Refused(below_the_floor("-25")),
    );
    row(
        "the TEXT of a priority below that floor, as a template parameter delivers one",
        json!("0"),
        Expected::Refused(below_the_floor("0")),
    );
    row(
        "a priority one past the ceiling the schema states",
        json!(SECURITYHUB_MAX_RULE_ORDER + 1),
        Expected::Refused(above_the_ceiling(
            &(SECURITYHUB_MAX_RULE_ORDER + 1).to_string(),
        )),
    );
    row(
        "a priority far past that ceiling",
        json!(100_000),
        Expected::Refused(above_the_ceiling("100000")),
    );
    row(
        "a priority that IS the floor",
        json!(SECURITYHUB_MIN_RULE_ORDER),
        Expected::Admitted,
    );
    row(
        "a priority that IS the ceiling",
        json!(SECURITYHUB_MAX_RULE_ORDER),
        Expected::Admitted,
    );
    row(
        "a priority well inside the range",
        json!(5),
        Expected::Admitted,
    );
    rows
}

/// The logical ids `ListStackResources` reports for `stack`, sorted.
async fn managed_resources(router: &MultiServiceRouter, case: &str, stack: &str) -> Vec<String> {
    let (code, body) = call(router, "ListStackResources", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: ListStackResources must answer 200, got {code} {body}"
    );
    let mut managed = xml_texts(&body, "LogicalResourceId");
    managed.sort();
    managed
}

/// A priority outside the range the type's schema states fails the ACCEPTED stack's
/// pre-deployment validation — reported as that resource's `PROPERTY_VALIDATION` result at the
/// element of the template that declared it, with nothing provisioned — rather than refusing the
/// submit.
#[tokio::test]
async fn a_rule_priority_outside_the_schemas_range_fails_an_accepted_stack() {
    for row in range_rows() {
        let case = row.case;
        // A router of its own per row: what each case is about is its own declaration, not what
        // another row left behind.
        let router = router();
        let stack = row.stack.as_str();
        let template = json!({
            "Resources": {
                RULE_LOGICAL_ID: {
                    "Type": SECURITYHUB_AUTOMATION_RULE_V2,
                    "Properties": rule_properties("ranged-rule", row.declared.clone()),
                },
            },
        })
        .to_string();

        let (code, created) = create_stack(&router, stack, &template, &[]).await;
        assert_admitted(case, code, &created);

        let described = settled_stack(case, &router, REGION, stack).await;
        let settled = xml_text(&described, "StackStatus").unwrap_or_default();
        let results = validation_results(&router, case, stack).await;
        match &row.expected {
            Expected::Refused(reason) => {
                assert_eq!(
                    settled,
                    status::ROLLBACK_COMPLETE,
                    "case {case:?}: expected a refused declaration to roll the stack back, got \
                     {settled:?} ({described})"
                );
                assert_eq!(
                    results,
                    vec![vec![
                        RULE_LOGICAL_ID.to_string(),
                        SECURITYHUB_AUTOMATION_RULE_V2.to_string(),
                        VALIDATION_ERROR.to_string(),
                        PROPERTY_VALIDATION.to_string(),
                        "FAILED".to_string(),
                        "FAIL".to_string(),
                        reason.clone(),
                        format!("/Resources/{RULE_LOGICAL_ID}/Properties/{RULE_ORDER}"),
                    ]],
                    "case {case:?}: expected one validation result carrying {reason:?}, got \
                     {results:?}"
                );
                let managed = managed_resources(&router, case, stack).await;
                assert!(
                    managed.is_empty(),
                    "case {case:?}: a declaration refused before provisioning must leave the \
                     stack managing nothing, got {managed:?}"
                );
            }
            Expected::Admitted => {
                assert!(
                    results.is_empty(),
                    "case {case:?}: expected the range to admit the priority, got {results:?}"
                );
            }
        }
    }
}
