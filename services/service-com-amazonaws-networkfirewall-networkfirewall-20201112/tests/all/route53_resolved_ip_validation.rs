// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the configuration errors a firewall policy reports
//! about Route 53 resolved IP validation, and for the policy-level
//! `Route53ResolvedIPValidation` configuration itself.
//!
//! The rule under test: a firewall policy's `Errors` reports the configuration
//! errors the stored policy and the rule groups it names add up to, so a policy
//! whose associated stateful rule groups match Route 53 resolved domains while
//! the policy configures no resolved IP validation reports
//! `ROUTE53_RESOLVED_IP_VALIDATION_MISSING`, and reports it for as long as that
//! is true of the stored state.
//!
//! Every test drives the service the way a client does, through the shared
//! [`Harness`] in `crate::harness`, and every assertion names its row and the
//! actual value.

use serde_json::{json, Value};

use crate::harness::{string_at, Harness};

/// The `FirewallPolicyErrorCode` member a policy with no resolved IP validation
/// reports (`smithy_query(query="shape",shape="FirewallPolicyErrorCode")`).
const RESOLVED_IP_VALIDATION_MISSING: &str = "ROUTE53_RESOLVED_IP_VALIDATION_MISSING";

/// The `TargetType` member a domain list matches Route 53 resolved domains with
/// (`smithy_query(query="shape",shape="TargetType")`), the entry this suite
/// pins beside the two the service already served.
const TARGET_TYPE_RESOLVED_DOMAIN: &str = "AWS_ROUTE_53_RESOLVED_DOMAIN";

/// A `Route53ResolvedIPValidation` document, with each member spelled as the
/// model constrains it: an `Route53ResolvedIPValidationAction`, a
/// `DNSFirewallRuleGroupId` matching `^rslvr-frg-[0-9a-f]+$`, a
/// `DNSExpiryExceptionPolicy`, and the two optional address scopes.
fn resolved_ip_validation() -> Value {
    json!({
        "Action": "ALERT",
        "DNSFirewallRuleGroupId": "rslvr-frg-0123456789abcdef",
        "DNSExpiryExceptionPolicy": "CONTINUE",
        "SourceIPRanges": [{ "AddressDefinition": "10.0.0.0/16" }],
        "BypassDestinationValidationIPRanges": [{ "AddressDefinition": "192.0.2.0/24" }],
    })
}

/// One stateful rule group document, named for the way it does or does not match
/// Route 53 resolved domains.
struct GroupCase {
    label: &'static str,
    name: &'static str,
    group_type: &'static str,
    capacity: i64,
    document: Value,
    /// Whether this rule group matches Route 53 resolved domains, and so makes a
    /// policy that references it report the missing-validation error.
    matching: bool,
}

/// The rule groups the rule is asserted over. The rows differ along what the
/// rule generalises over: the FORM the matching takes (a domain list's target
/// type, a structured rule's option, a Suricata rules string's option, with and
/// without a value), and whether the group matches resolved domains at all —
/// including a rules string that only MENTIONS the keyword inside another
/// option's value, which states no option and so matches nothing.
fn group_cases() -> Vec<GroupCase> {
    vec![
        GroupCase {
            label: "a domain list targeting Route 53 resolved domains",
            name: "r53-domain-list",
            group_type: "STATEFUL_DOMAIN",
            capacity: 20,
            document: json!({
                "RulesSource": {
                    "RulesSourceList": {
                        "Targets": [".example.com"],
                        "TargetTypes": [TARGET_TYPE_RESOLVED_DOMAIN],
                        "GeneratedRulesType": "ALLOWLIST",
                    },
                },
            }),
            matching: true,
        },
        GroupCase {
            label: "a domain list targeting the server name only",
            name: "r53-sni-list",
            group_type: "STATEFUL_DOMAIN",
            capacity: 20,
            document: json!({
                "RulesSource": {
                    "RulesSourceList": {
                        "Targets": [".example.com"],
                        "TargetTypes": ["TLS_SNI"],
                        "GeneratedRulesType": "ALLOWLIST",
                    },
                },
            }),
            matching: false,
        },
        GroupCase {
            label: "a structured stateful rule stating the resolved-domain option",
            name: "r53-structured",
            group_type: "STATEFUL",
            capacity: 10,
            document: json!({
                "RulesSource": {
                    "StatefulRules": [{
                        "Action": "PASS",
                        "Header": {
                            "Protocol": "TCP",
                            "Source": "ANY",
                            "SourcePort": "ANY",
                            "Direction": "ANY",
                            "Destination": "ANY",
                            "DestinationPort": "ANY",
                        },
                        "RuleOptions": [
                            { "Keyword": "sid", "Settings": ["1"] },
                            { "Keyword": "aws_route_53_resolved_domain", "Settings": [".example.com"] },
                        ],
                    }],
                },
            }),
            matching: true,
        },
        GroupCase {
            label: "a structured stateful rule stating no such option",
            name: "r53-structured-plain",
            group_type: "STATEFUL",
            capacity: 10,
            document: json!({
                "RulesSource": {
                    "StatefulRules": [{
                        "Action": "PASS",
                        "Header": {
                            "Protocol": "TCP",
                            "Source": "ANY",
                            "SourcePort": "ANY",
                            "Direction": "ANY",
                            "Destination": "ANY",
                            "DestinationPort": "ANY",
                        },
                        "RuleOptions": [{ "Keyword": "sid", "Settings": ["1"] }],
                    }],
                },
            }),
            matching: false,
        },
        GroupCase {
            label: "a rules string stating the resolved-domain option with a value",
            name: "r53-rules-string-valued",
            group_type: "STATEFUL",
            capacity: 10,
            document: json!({
                "RulesSource": {
                    "RulesString":
                        "pass tcp any any -> any any \
                         (aws_route_53_resolved_domain:.example.com; sid:1;)",
                },
            }),
            matching: true,
        },
        GroupCase {
            label: "a rules string stating the resolved-domain option with no value",
            name: "r53-rules-string-bare",
            group_type: "STATEFUL",
            capacity: 10,
            document: json!({
                "RulesSource": {
                    "RulesString":
                        "pass tcp any any -> any any (aws_route_53_resolved_domain; sid:1;)",
                },
            }),
            matching: true,
        },
        GroupCase {
            label: "a rules string naming the resolved-domain option inside a message",
            name: "r53-rules-string-message",
            group_type: "STATEFUL",
            capacity: 10,
            document: json!({
                "RulesSource": {
                    "RulesString":
                        "pass tcp any any -> any any \
                         (msg:\"aws_route_53_resolved_domain\"; sid:1;)",
                },
            }),
            matching: false,
        },
    ]
}

/// A first-generation policy document referencing the stateful rule group `arn`,
/// carrying `validation` as its `Route53ResolvedIPValidation` when it is given.
fn policy_document(arn: &str, validation: Option<Value>) -> Value {
    let mut document = json!({
        "StatelessDefaultActions": ["aws:forward_to_sfe"],
        "StatelessFragmentDefaultActions": ["aws:forward_to_sfe"],
        "StatefulRuleGroupReferences": [{ "ResourceArn": arn }],
    });
    if let Some(validation) = validation {
        document["Route53ResolvedIPValidation"] = validation;
    }
    document
}

/// The `Errors` member of a policy projection, as a list — empty when the
/// projection carries no `Errors` at all.
fn reported_errors(body: &Value, member: &str) -> Vec<Value> {
    body.get(member)
        .and_then(|response| response.get("Errors"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// Assert that `body`'s policy projection reports exactly the missing-validation
/// error, or none at all, and that a reported entry is spelled as the model
/// constrains `FirewallPolicyError`.
fn assert_errors(body: &Value, member: &str, case: &str, expected_missing: bool) {
    let errors = reported_errors(body, member);
    if !expected_missing {
        assert!(
            errors.is_empty(),
            "case {case:?}: expected no configuration errors, got {errors:?}"
        );
        return;
    }
    assert_eq!(
        errors.len(),
        1,
        "case {case:?}: expected exactly one configuration error, got {errors:?}"
    );
    let error = &errors[0];
    let code = error.get("Code").and_then(Value::as_str).unwrap_or_default();
    assert_eq!(
        code, RESOLVED_IP_VALIDATION_MISSING,
        "case {case:?}: expected the missing-validation code, got {error:?}"
    );
    let message = error
        .get("Message")
        .and_then(Value::as_str)
        .unwrap_or_default();
    // `FirewallPolicyError$Message` targets `StatusReason`, whose `@pattern` is
    // `^[a-zA-Z0-9- ]+$` over a length of 1..256: the message has to state the
    // problem within that alphabet.
    assert!(
        (1..=256).contains(&message.len())
            && message.chars().all(|character| {
                character.is_ascii_alphanumeric() || character == '-' || character == ' '
            }),
        "case {case:?}: expected a StatusReason-shaped message, got {message:?}"
    );
    assert!(
        error.get("ResourceId").is_none(),
        "case {case:?}: expected no ResourceId on a policy-level error, got {error:?}"
    );
}

/// Create the rule group `case` describes and return its ARN.
async fn create_group(harness: &Harness, case: &GroupCase) -> String {
    let created = harness
        .ok(
            "CreateRuleGroup",
            &json!({
                "RuleGroupName": case.name,
                "Type": case.group_type,
                "Capacity": case.capacity,
                "RuleGroup": case.document,
            }),
        )
        .await;
    string_at(&created, &["RuleGroupResponse", "RuleGroupArn"]).to_string()
}

#[tokio::test]
async fn a_policy_reports_the_missing_validation_error_for_every_matching_rule_group() {
    let harness = Harness::new();
    for case in group_cases() {
        let arn = create_group(&harness, &case).await;

        let bare = format!("{}-bare", case.name);
        let created = harness
            .ok(
                "CreateFirewallPolicy",
                &json!({
                    "FirewallPolicyName": bare,
                    "FirewallPolicy": policy_document(&arn, None),
                }),
            )
            .await;
        assert_errors(
            &created,
            "FirewallPolicyResponse",
            &format!("{} created with no validation", case.label),
            case.matching,
        );

        let described = harness
            .ok(
                "DescribeFirewallPolicy",
                &json!({ "FirewallPolicyName": bare }),
            )
            .await;
        assert_errors(
            &described,
            "FirewallPolicyResponse",
            &format!("{} described with no validation", case.label),
            case.matching,
        );

        // The same reference under a policy that DOES configure resolved IP
        // validation reports nothing: the error is about the pair, not about the
        // rule group alone.
        let configured = format!("{}-configured", case.name);
        let created = harness
            .ok(
                "CreateFirewallPolicy",
                &json!({
                    "FirewallPolicyName": configured,
                    "FirewallPolicy": policy_document(&arn, Some(resolved_ip_validation())),
                }),
            )
            .await;
        assert_errors(
            &created,
            "FirewallPolicyResponse",
            &format!("{} created with validation", case.label),
            false,
        );

        let described = harness
            .ok(
                "DescribeFirewallPolicy",
                &json!({ "FirewallPolicyName": configured }),
            )
            .await;
        assert_errors(
            &described,
            "FirewallPolicyResponse",
            &format!("{} described with validation", case.label),
            false,
        );
        assert_eq!(
            described.get("FirewallPolicy").and_then(|policy| policy
                .get("Route53ResolvedIPValidation")
                .cloned()),
            Some(resolved_ip_validation()),
            "case {:?}: expected the stored validation document back, got {described:?}",
            case.label
        );
    }
}

#[tokio::test]
async fn the_error_follows_the_stored_policy_through_its_updates() {
    let harness = Harness::new();
    let case = GroupCase {
        label: "a domain list targeting Route 53 resolved domains",
        name: "r53-lifecycle-group",
        group_type: "STATEFUL_DOMAIN",
        capacity: 20,
        document: json!({
            "RulesSource": {
                "RulesSourceList": {
                    "Targets": [".example.com"],
                    "TargetTypes": [TARGET_TYPE_RESOLVED_DOMAIN],
                    "GeneratedRulesType": "ALLOWLIST",
                },
            },
        }),
        matching: true,
    };
    let arn = create_group(&harness, &case).await;
    let name = "r53-lifecycle";

    // (case, the document the policy is left holding, whether the error applies)
    let rows: [(&str, Option<Value>, bool); 3] = [
        ("created without validation", None, true),
        (
            "validation added by an update",
            Some(resolved_ip_validation()),
            false,
        ),
        ("validation dropped by an update", None, true),
    ];

    let created = harness
        .ok(
            "CreateFirewallPolicy",
            &json!({
                "FirewallPolicyName": name,
                "FirewallPolicy": policy_document(&arn, None),
            }),
        )
        .await;
    let mut token = string_at(&created, &["UpdateToken"]).to_string();
    assert_errors(&created, "FirewallPolicyResponse", rows[0].0, rows[0].2);

    for (case, validation, expected_missing) in rows.into_iter().skip(1) {
        let updated = harness
            .ok(
                "UpdateFirewallPolicy",
                &json!({
                    "FirewallPolicyName": name,
                    "UpdateToken": token,
                    "FirewallPolicy": policy_document(&arn, validation),
                }),
            )
            .await;
        token = string_at(&updated, &["UpdateToken"]).to_string();
        assert_errors(&updated, "FirewallPolicyResponse", case, expected_missing);

        let described = harness
            .ok(
                "DescribeFirewallPolicy",
                &json!({ "FirewallPolicyName": name }),
            )
            .await;
        assert_errors(
            &described,
            "FirewallPolicyResponse",
            &format!("{case} and read back"),
            expected_missing,
        );
    }

    // A policy that names no stateful rule group at all has nothing to report,
    // whatever the store holds beside it.
    let created = harness.create_policy("r53-no-references").await;
    assert_errors(
        &created,
        "FirewallPolicyResponse",
        "a policy with no stateful rule group reference",
        false,
    );
}

#[tokio::test]
async fn a_next_generation_policy_reports_the_error_for_its_embedded_rule_groups() {
    // (case, the Next Generation document's sections, whether the error applies)
    let rows: [(&str, Value, bool); 4] = [
        (
            "an embedded firewall rule group stating the resolved-domain option",
            json!({
                "FirewallRuleGroupEntries": [{
                    "Priority": 1,
                    "InlineRuleGroup": { "RulesSource": { "RulesString":
                        "pass tcp any any -> any any \
                         (aws_route_53_resolved_domain:.example.com; sid:1;)" } },
                }],
            }),
            true,
        ),
        (
            "an embedded firewall rule group whose structured rule states it",
            json!({
                "FirewallRuleGroupEntries": [{
                    "Priority": 1,
                    "InlineRuleGroup": { "RulesSource": { "FirewallRules": [{
                        "Action": "ACCEPT",
                        "ActionScope": "FLOW",
                        "Hook": "TCP_PRE_STREAM",
                        "Protocol": "TCP",
                        "RuleOptions": [
                            { "Keyword": "sid", "Settings": ["1"] },
                            { "Keyword": "aws_route_53_resolved_domain" },
                        ],
                    }] } },
                }],
            }),
            true,
        ),
        (
            "an embedded IPS rule group stating the resolved-domain option",
            json!({
                "IpsRuleGroupEntries": [{
                    "InlineRuleGroup": { "RulesSource": { "RulesString":
                        "alert tcp any any -> any any \
                         (aws_route_53_resolved_domain:.example.com; sid:1;)" } },
                }],
            }),
            true,
        ),
        (
            "embedded rule groups stating no such option",
            json!({
                "FirewallRuleGroupEntries": [{
                    "Priority": 1,
                    "InlineRuleGroup": { "RulesSource": { "RulesString":
                        "pass tcp any any -> any any (sid:1;)" } },
                }],
                "IpsRuleGroupEntries": [{
                    "InlineRuleGroup": { "RulesSource": { "RulesString":
                        "alert tcp any any -> any any (sid:1;)" } },
                }],
            }),
            false,
        ),
    ];

    let harness = Harness::new();
    for (index, (case, sections, expected_missing)) in rows.into_iter().enumerate() {
        let bare = format!("ng-r53-bare-{index}");
        let created = harness
            .ok(
                "CreateFirewallPolicyV2",
                &json!({ "FirewallPolicyV2Name": bare, "FirewallPolicyV2": sections }),
            )
            .await;
        assert_errors(
            &created,
            "FirewallPolicyV2Response",
            &format!("{case} with no validation"),
            expected_missing,
        );

        let described = harness
            .ok(
                "DescribeFirewallPolicyV2",
                &json!({ "FirewallPolicyV2Name": bare }),
            )
            .await;
        assert_errors(
            &described,
            "FirewallPolicyV2Response",
            &format!("{case} read back with no validation"),
            expected_missing,
        );

        let mut configured_document = sections.clone();
        configured_document["Route53ResolvedIPValidation"] = resolved_ip_validation();
        let configured = format!("ng-r53-configured-{index}");
        let created = harness
            .ok(
                "CreateFirewallPolicyV2",
                &json!({
                    "FirewallPolicyV2Name": configured,
                    "FirewallPolicyV2": configured_document,
                }),
            )
            .await;
        assert_errors(
            &created,
            "FirewallPolicyV2Response",
            &format!("{case} with validation"),
            false,
        );

        let described = harness
            .ok(
                "DescribeFirewallPolicyV2",
                &json!({ "FirewallPolicyV2Name": configured }),
            )
            .await;
        assert_eq!(
            described.get("FirewallPolicyV2").and_then(|policy| policy
                .get("Route53ResolvedIPValidation")
                .cloned()),
            Some(resolved_ip_validation()),
            "case {case:?}: expected the stored validation document back, got {described:?}"
        );
    }
}
