// SPDX-License-Identifier: CC0-1.0

//! What a Config rule may state as the parameters of the MANAGED rule it is an instance
//! of, end to end over the wire.
//!
//! The rule pinned here: a Config rule OWNED by Amazon Web Services is an instance of one
//! of Config's own managed rules, named by `Source$SourceIdentifier`, and the requirements
//! it may state through `ConfigRule$InputParameters` are the parameters that managed rule
//! DECLARES. A parameter naming none of them is a requirement the managed rule's check
//! never reads, so `PutConfigRule` refuses the write 400 `InvalidParameterValueException`
//! stating the `InputParameters` the request carried, and no rule of that name is created
//! or updated. Which parameters a managed rule declares is stated per managed rule, so a
//! rule naming an identifier this emulator states no parameter set for — and a rule whose
//! owner makes its identifier no managed rule's at all — is written as before.
//!
//! Every case drives the emulator the way a client does — an `awsJson1_1` `POST /`
//! through the same `MultiServiceRouter` the production router builds.

use serde_json::{json, Value};

use crate::config_setup_and_rule_loop::{with_recorder_and_channel, Emulator};

/// One managed rule from *List of Config Managed Rules*, the list
/// `Source$SourceIdentifier` points at, with a parameter that rule's own documentation
/// states it takes and a name it does not state.
struct Catalogued {
    /// The `Source$SourceIdentifier` Config knows the managed rule by.
    identifier: &'static str,
    /// A parameter the rule DECLARES, as a name and a value it may carry — `None` for a
    /// managed rule that declares no parameter at all.
    declared: Option<(&'static str, &'static str)>,
    /// A name that rule declares none of: the misspelling, the differently-cased spelling
    /// or the parameter of ANOTHER managed rule a caller reaches for.
    undeclared: &'static str,
}

/// The managed rules this suite drives, each with a declared parameter and a name that
/// rule does not declare.
///
/// Source: each rule's own entry in *List of Config Managed Rules* —
/// `route53-resolver-resolver-rule-tagged` (`requiredKeyTags`), `required-tags`
/// (`tag1Key` … `tag6Value`), `iam-password-policy` (one parameter per password
/// requirement), `cloudtrail-enabled` (the delivery destinations it checks),
/// `s3-bucket-versioning-enabled` (`isMfaDeleteEnabled`) and
/// `s3-bucket-server-side-encryption-enabled`, which takes no parameter at all.
const CATALOGUED: [Catalogued; 6] = [
    Catalogued {
        identifier: "ROUTE53_RESOLVER_RESOLVER_RULE_TAGGED",
        declared: Some(("requiredKeyTags", "Owner")),
        // The two words the other way round: the parameter a caller reaches for and the
        // rule does not declare.
        undeclared: "requiredTagKeys",
    },
    Catalogued {
        identifier: "REQUIRED_TAGS",
        declared: Some(("tag1Key", "stage")),
        undeclared: "tagKey1",
    },
    Catalogued {
        identifier: "IAM_PASSWORD_POLICY",
        declared: Some(("MinimumPasswordLength", "14")),
        // The same name in another case: a rule's parameters are keyed by name.
        undeclared: "minimumPasswordLength",
    },
    Catalogued {
        identifier: "CLOUD_TRAIL_ENABLED",
        declared: Some(("s3BucketName", "trail-bucket")),
        undeclared: "s3Bucket",
    },
    Catalogued {
        identifier: "S3_BUCKET_VERSIONING_ENABLED",
        declared: Some(("isMfaDeleteEnabled", "true")),
        undeclared: "mfaDelete",
    },
    Catalogued {
        identifier: "S3_BUCKET_SERVER_SIDE_ENCRYPTION_ENABLED",
        declared: None,
        // A member of the bucket's encryption configuration, which the check READS and
        // the rule does not take as a parameter.
        undeclared: "sseAlgorithm",
    },
];

/// How Config states parameters a rule's managed rule does not declare: the sentence
/// carries the `InputParameters` document the request sent, exactly as it was sent.
fn unknown_parameters(input_parameters: &str) -> String {
    format!("Unknown parameters provided in the inputParameters: {input_parameters}.")
}

/// The `PutConfigRule` body for the rule `name`, owned by `owner` and identified by
/// `identifier`, stating `input_parameters` where the case states any.
fn rule(name: &str, owner: &str, identifier: Option<&str>, input_parameters: Option<&str>) -> Value {
    let mut source = json!({ "Owner": owner });
    if let Some(identifier) = identifier {
        source["SourceIdentifier"] = json!(identifier);
    } else {
        source["CustomPolicyDetails"] = json!({
            "PolicyRuntime": "guard-2.x.x",
            "PolicyText": "rule check { true }",
        });
    }
    let mut config_rule = json!({ "ConfigRuleName": name, "Source": source });
    if let Some(parameters) = input_parameters {
        config_rule["InputParameters"] = json!(parameters);
    }
    json!({ "ConfigRule": config_rule })
}

/// A `PutConfigRule` body for an Amazon Web Services-owned rule.
fn managed(name: &str, identifier: &str, input_parameters: Option<&str>) -> Value {
    rule(name, "AWS", Some(identifier), input_parameters)
}

/// The `InputParameters` the rule `name` is stored with, or `None` when the account holds
/// no rule of that name.
async fn stored_parameters(emulator: &Emulator, name: &str) -> Option<String> {
    let (status, parsed) = emulator
        .call("DescribeConfigRules", &json!({ "ConfigRuleNames": [name] }))
        .await;
    if status != 200 {
        return None;
    }
    Some(
        parsed["ConfigRules"][0]["InputParameters"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
    )
}

/// Assert that the account holds NO rule named `name`: `DescribeConfigRules` naming it
/// answers `NoSuchConfigRuleException` rather than a rule.
async fn holds_no_rule(emulator: &Emulator, case: &str, name: &str) {
    let (status, parsed) = emulator
        .call("DescribeConfigRules", &json!({ "ConfigRuleNames": [name] }))
        .await;
    let code = parsed["__type"]
        .as_str()
        .map(|wire| wire.rsplit('#').next().unwrap_or(wire))
        .unwrap_or("<none>");
    assert_eq!(
        (status, code),
        (400, "NoSuchConfigRuleException"),
        "case {case:?}: a refused PutConfigRule must leave the account holding no rule \
         {name:?}, got {status} {parsed}"
    );
}

#[tokio::test]
async fn a_parameter_the_managed_rule_does_not_declare_is_refused_and_stored_nowhere() {
    let emulator = Emulator::new();
    with_recorder_and_channel(&emulator).await;

    // One row per managed rule the catalogue states a parameter set for, and per form the
    // document takes: the undeclared parameter alone, beside a parameter the rule does
    // declare, and written the way a client is free to write JSON — with spaces — which is
    // also what the refusal has to quote back.
    for entry in &CATALOGUED {
        let mut documents = vec![
            format!("{{\"{}\":\"a value\"}}", entry.undeclared),
            format!("{{\"{}\": \"a value\"}}", entry.undeclared),
        ];
        if let Some((declared, value)) = entry.declared {
            documents.push(format!(
                "{{\"{declared}\":\"{value}\",\"{}\":\"a value\"}}",
                entry.undeclared
            ));
        }
        for document in documents {
            let case = format!("{} stating {document}", entry.identifier);
            let name = "parameterised-rule";
            let (status, parsed) = emulator
                .call(
                    "PutConfigRule",
                    &managed(name, entry.identifier, Some(&document)),
                )
                .await;
            let code = parsed["__type"]
                .as_str()
                .map(|wire| wire.rsplit('#').next().unwrap_or(wire))
                .unwrap_or("<none>");
            assert_eq!(
                (status, code),
                (400, "InvalidParameterValueException"),
                "case {case:?}: expected PutConfigRule to be refused 400 \
                 InvalidParameterValueException, got {status} {parsed}"
            );
            // The sentence states the parameters the REQUEST carried, which is what tells
            // the caller which document to correct.
            let expected = unknown_parameters(&document);
            assert_eq!(
                parsed["message"].as_str(),
                Some(expected.as_str()),
                "case {case:?}: expected the refusal to be worded {expected:?}, got {parsed}"
            );
            holds_no_rule(&emulator, &case, name).await;
        }
    }
}

#[tokio::test]
async fn the_parameters_a_managed_rule_declares_are_stored_and_read_back() {
    let emulator = Emulator::new();
    with_recorder_and_channel(&emulator).await;

    // The control of every row above: the parameter the same managed rule DOES declare is
    // stored and read back exactly as it was sent, and so is a rule stating none at all.
    for entry in &CATALOGUED {
        let mut documents: Vec<Option<String>> = vec![None];
        if let Some((declared, value)) = entry.declared {
            documents.push(Some(format!("{{\"{declared}\": \"{value}\"}}")));
        }
        for document in documents {
            let case = format!("{} stating {document:?}", entry.identifier);
            let name = format!("declared-{}", entry.identifier.to_lowercase());
            emulator
                .ok(
                    "PutConfigRule",
                    &managed(&name, entry.identifier, document.as_deref()),
                )
                .await;
            let stored = stored_parameters(&emulator, &name).await;
            assert_eq!(
                stored.as_deref(),
                Some(document.clone().unwrap_or_default().as_str()),
                "case {case:?}: expected the rule to be read back stating {document:?}, got \
                 {stored:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_rule_whose_identifier_names_no_catalogued_managed_rule_keeps_its_parameters() {
    let emulator = Emulator::new();
    with_recorder_and_channel(&emulator).await;

    // What a managed rule declares is stated per managed rule, and *List of Config Managed
    // Rules* holds hundreds of entries this emulator does not enumerate — so a rule naming
    // one of them states parameters this emulator cannot hold against anything, and a rule
    // whose OWNER makes its identifier no managed rule's at all (a Custom Lambda rule
    // identified by its function's ARN, a Custom Policy rule carrying its policy) states
    // the parameters its own evaluator reads.
    let lambda_arn = format!(
        "arn:aws:lambda:{}:000000000000:function:evaluate",
        emulator.region
    );
    let parameters = json!({ "maxAccessKeyAge": "90" }).to_string();
    for (case, name, body) in [
        (
            "a managed rule the catalogue states no parameter set for",
            "uncatalogued-rule",
            managed("uncatalogued-rule", "ACCESS_KEYS_ROTATED", Some(&parameters)),
        ),
        (
            "another managed rule this emulator does not evaluate",
            "unevaluated-rule",
            managed(
                "unevaluated-rule",
                "ROOT_ACCOUNT_MFA_ENABLED",
                Some(&parameters),
            ),
        ),
        (
            "a Custom Lambda rule",
            "lambda-rule",
            rule(
                "lambda-rule",
                "CUSTOM_LAMBDA",
                Some(&lambda_arn),
                Some(&parameters),
            ),
        ),
        (
            "a Custom Policy rule",
            "policy-rule",
            rule("policy-rule", "CUSTOM_POLICY", None, Some(&parameters)),
        ),
    ] {
        emulator.ok("PutConfigRule", &body).await;
        let stored = stored_parameters(&emulator, name).await;
        assert_eq!(
            stored.as_deref(),
            Some(parameters.as_str()),
            "case {case:?}: expected the rule to be read back stating {parameters:?}, got \
             {stored:?}"
        );
    }
}

#[tokio::test]
async fn an_update_stating_an_undeclared_parameter_leaves_the_rule_as_it_was() {
    let emulator = Emulator::new();
    with_recorder_and_channel(&emulator).await;

    // An UPDATE is the same write as a create, so a rule the account already holds is not
    // repointed at parameters its managed rule does not declare — and what it holds is
    // left exactly as it was.
    for entry in &CATALOGUED {
        let Some((declared, value)) = entry.declared else {
            continue;
        };
        let name = format!("updated-{}", entry.identifier.to_lowercase());
        let created = format!("{{\"{declared}\": \"{value}\"}}");
        emulator
            .ok(
                "PutConfigRule",
                &managed(&name, entry.identifier, Some(&created)),
            )
            .await;

        let updated = format!("{{\"{}\": \"a value\"}}", entry.undeclared);
        let (status, parsed) = emulator
            .call(
                "PutConfigRule",
                &managed(&name, entry.identifier, Some(&updated)),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {}: expected the update to be refused 400, got {status} {parsed}",
            entry.identifier
        );
        let stored = stored_parameters(&emulator, &name).await;
        assert_eq!(
            stored.as_deref(),
            Some(created.as_str()),
            "case {}: the rule must still state {created:?}, got {stored:?}",
            entry.identifier
        );
    }
}
