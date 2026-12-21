// SPDX-License-Identifier: CC0-1.0

//! Which EVALUATION MODES a Config rule may be enabled in, end to end over the wire.
//!
//! The rule under test: **a rule owned by Amazon Web Services is an instance of one of
//! Config's own managed rules, and the modes it may be enabled in are the ones that
//! managed rule is evaluated in — so `PutConfigRule` refuses a rule enabled in a mode its
//! managed rule is not evaluated in, 400 `InvalidParameterValueException` with the fixed
//! unsupported-evaluation-modes sentence, and nothing is created or changed: a create
//! leaves the account holding no rule under that name, and an update leaves the rule it
//! named enabled in exactly the modes it already was.** A rule the account's own evaluator
//! runs — a Config Custom Policy rule — is not held to a managed rule's modes at all.
//!
//! Every case drives the emulator the way a client does, through the same
//! `MultiServiceRouter` the production router builds, over a TABLE of inputs rather than
//! one recorded call: the rows differ along which managed rule the definition names (a
//! periodic one, ones about what is attached to the resource they judge, one this emulator
//! evaluates itself, and ones outside the detective-only catalogue), along which modes the
//! rule enables and in which order, along whether the write creates the rule or updates one
//! the account already holds, and along who owns the rule at all.

use serde_json::{json, Value};

use crate::config_setup_and_rule_loop::{with_recorder_and_channel, Emulator};

/// How Config words the refusal of a rule enabled in a mode its managed rule is not
/// evaluated in: FIXED text carrying no part of the request.
const UNSUPPORTED_MODES_MESSAGE: &str =
    "The AWS Config rule you are enabling does not support the specified evaluation \
     modes. Confirm the evaluation modes for the rule are valid and try again.";

/// The two published `EvaluationMode` values, from
/// `smithy_query(query="shape", shape="EvaluationMode")`: `DETECTIVE`, `PROACTIVE`.
const DETECTIVE: &str = "DETECTIVE";
/// See [`DETECTIVE`].
const PROACTIVE: &str = "PROACTIVE";

/// One row of the table: the managed rule a definition names, the modes it enables, and
/// whether Config can take the write.
struct Row {
    case: &'static str,
    /// The `Source$SourceIdentifier` of the managed rule, or `None` for a rule the
    /// account's own policy evaluates (`CUSTOM_POLICY`).
    managed_rule: Option<&'static str>,
    /// The `EvaluationModes` the rule is written with; `None` leaves the member out, which
    /// is the detective mode only ("By default, the value is Detective evaluation mode
    /// only").
    modes: Option<&'static [&'static str]>,
    accepted: bool,
}

/// The `PutConfigRule` body for the rule `name` of `row`.
fn put_body(name: &str, row: &Row) -> Value {
    let source = match row.managed_rule {
        Some(identifier) => json!({ "Owner": "AWS", "SourceIdentifier": identifier }),
        // A Config Custom Policy rule is evaluated by the Guard policy it carries
        // ("Required when owner is set to CUSTOM_POLICY").
        None => json!({
            "Owner": "CUSTOM_POLICY",
            "CustomPolicyDetails": {
                "PolicyRuntime": "guard-2.x.x",
                "PolicyText": "rule check { true }",
            },
        }),
    };
    let mut config_rule = json!({ "ConfigRuleName": name, "Source": source });
    if let Some(modes) = row.modes {
        config_rule["EvaluationModes"] =
            Value::Array(modes.iter().map(|mode| json!({ "Mode": mode })).collect());
    }
    json!({ "ConfigRule": config_rule })
}

/// The `EvaluationModes` a read of the rule `name` reports, or the refusal code of a read
/// that found no such rule.
async fn described_modes(emulator: &Emulator, name: &str) -> Result<Value, String> {
    let (status, parsed) = emulator
        .call("DescribeConfigRules", &json!({ "ConfigRuleNames": [name] }))
        .await;
    if status == 200 {
        return Ok(parsed["ConfigRules"][0]["EvaluationModes"].clone());
    }
    Err(parsed
        .get("__type")
        .and_then(Value::as_str)
        .map(|wire| wire.rsplit('#').next().unwrap_or(wire).to_string())
        .unwrap_or_else(|| format!("<no __type in {parsed}>")))
}

/// `modes` as `DescribeConfigRules` reports them.
fn reported_modes(modes: &[&str]) -> Value {
    Value::Array(modes.iter().map(|mode| json!({ "Mode": mode })).collect())
}

/// The table every case in this suite is driven from.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a rule about what is attached to the resource it judges, proactively",
            managed_rule: Some("EIP_ATTACHED"),
            modes: Some(&[PROACTIVE]),
            accepted: false,
        },
        Row {
            case: "the same rule, both modes with the detective one first",
            managed_rule: Some("EIP_ATTACHED"),
            modes: Some(&[DETECTIVE, PROACTIVE]),
            accepted: false,
        },
        Row {
            case: "another rule about what is attached to the resource it judges, proactively",
            managed_rule: Some("EC2_INSTANCE_MULTIPLE_ENI_CHECK"),
            modes: Some(&[PROACTIVE]),
            accepted: false,
        },
        Row {
            case: "a managed rule this emulator evaluates itself, proactively",
            managed_rule: Some("S3_BUCKET_VERSIONING_ENABLED"),
            modes: Some(&[PROACTIVE]),
            accepted: false,
        },
        Row {
            case: "a periodic managed rule, proactively",
            managed_rule: Some("IAM_PASSWORD_POLICY"),
            modes: Some(&[PROACTIVE]),
            accepted: false,
        },
        Row {
            case: "another periodic managed rule, proactively",
            managed_rule: Some("ACM_CERTIFICATE_RSA_CHECK"),
            modes: Some(&[PROACTIVE]),
            accepted: false,
        },
        Row {
            case: "a detective-only managed rule, detectively",
            managed_rule: Some("EIP_ATTACHED"),
            modes: Some(&[DETECTIVE]),
            accepted: true,
        },
        Row {
            case: "a detective-only managed rule, no modes at all",
            managed_rule: Some("EIP_ATTACHED"),
            modes: None,
            accepted: true,
        },
        Row {
            case: "a managed rule outside the detective-only catalogue, proactively",
            managed_rule: Some("REQUIRED_TAGS"),
            modes: Some(&[PROACTIVE]),
            accepted: true,
        },
        Row {
            case: "a managed rule outside the detective-only catalogue, both modes",
            managed_rule: Some("REQUIRED_TAGS"),
            modes: Some(&[PROACTIVE, DETECTIVE]),
            accepted: true,
        },
        Row {
            case: "another managed rule outside the catalogue, proactively",
            managed_rule: Some("RDS_STORAGE_ENCRYPTED"),
            modes: Some(&[PROACTIVE]),
            accepted: true,
        },
        Row {
            case: "a rule the account's own policy evaluates, proactively",
            managed_rule: None,
            modes: Some(&[PROACTIVE]),
            accepted: true,
        },
    ]
}

#[tokio::test]
async fn a_rule_is_created_only_in_the_modes_its_managed_rule_is_evaluated_in() {
    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        // One account per row: a rule a row creates must not reach the next one.
        let emulator = Emulator::new();
        with_recorder_and_channel(&emulator).await;

        let name = format!("mode-rule-{index}");
        let (status, parsed) = emulator
            .call("PutConfigRule", &put_body(&name, row))
            .await;

        if row.accepted {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the write to be taken, got {status} {parsed}"
            );
            let expected = reported_modes(row.modes.unwrap_or(&[DETECTIVE]));
            let reported = described_modes(&emulator, &name).await;
            assert_eq!(
                reported,
                Ok(expected.clone()),
                "case {case:?}: expected the rule to be enabled in {expected}, got {reported:?}"
            );
            continue;
        }

        let code = parsed
            .get("__type")
            .and_then(Value::as_str)
            .map(|wire| wire.rsplit('#').next().unwrap_or(wire).to_string())
            .unwrap_or_else(|| format!("<no __type in {parsed}>"));
        let message = parsed
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(
            (status, code.as_str(), message),
            (400, "InvalidParameterValueException", UNSUPPORTED_MODES_MESSAGE),
            "case {case:?}: expected the modelled refusal, got {status} {parsed}"
        );

        // Nothing was created: the account holds no rule under that name at all.
        let reported = described_modes(&emulator, &name).await;
        assert_eq!(
            reported,
            Err("NoSuchConfigRuleException".to_string()),
            "case {case:?}: a refused create must leave the account holding no such rule, \
             got {reported:?}"
        );
    }
}

#[tokio::test]
async fn a_refused_update_leaves_the_rule_in_the_modes_it_was_already_enabled_in() {
    // Rows differ along the rule the update widens and along what it widens it to: a
    // managed rule evaluated detectively alone cannot be widened at all, while one outside
    // that catalogue can.
    let rows: [(&str, &str, &[&str], bool); 4] = [
        (
            "widening a detective-only managed rule to both modes",
            "S3_BUCKET_VERSIONING_ENABLED",
            &[DETECTIVE, PROACTIVE],
            false,
        ),
        (
            "widening a detective-only managed rule to the proactive mode",
            "EIP_ATTACHED",
            &[PROACTIVE],
            false,
        ),
        (
            "widening a rule outside that catalogue to both modes",
            "REQUIRED_TAGS",
            &[DETECTIVE, PROACTIVE],
            true,
        ),
        (
            "moving a rule outside that catalogue to the proactive mode",
            "RDS_STORAGE_ENCRYPTED",
            &[PROACTIVE],
            true,
        ),
    ];

    for (case, identifier, widened_to, accepted) in rows {
        let emulator = Emulator::new();
        with_recorder_and_channel(&emulator).await;
        let name = "widened-rule";

        // The rule as it stands: enabled in the detective mode only.
        let created = Row {
            case,
            managed_rule: Some(identifier),
            modes: None,
            accepted: true,
        };
        emulator
            .ok("PutConfigRule", &put_body(name, &created))
            .await;
        assert_eq!(
            described_modes(&emulator, name).await,
            Ok(reported_modes(&[DETECTIVE])),
            "case {case:?}: the rule starts out enabled in the detective mode only"
        );

        let update = Row {
            case,
            managed_rule: Some(identifier),
            modes: Some(widened_to),
            accepted,
        };
        let (status, parsed) = emulator.call("PutConfigRule", &put_body(name, &update)).await;
        let expected_modes = if accepted {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the update to be taken, got {status} {parsed}"
            );
            reported_modes(widened_to)
        } else {
            assert_eq!(
                (
                    status,
                    parsed["__type"].as_str().unwrap_or_default(),
                    parsed["message"].as_str().unwrap_or_default(),
                ),
                (
                    400,
                    "InvalidParameterValueException",
                    UNSUPPORTED_MODES_MESSAGE
                ),
                "case {case:?}: expected the modelled refusal, got {status} {parsed}"
            );
            reported_modes(&[DETECTIVE])
        };

        let reported = described_modes(&emulator, name).await;
        assert_eq!(
            reported,
            Ok(expected_modes.clone()),
            "case {case:?}: expected the rule to be enabled in {expected_modes}, got \
             {reported:?}"
        );
    }
}
