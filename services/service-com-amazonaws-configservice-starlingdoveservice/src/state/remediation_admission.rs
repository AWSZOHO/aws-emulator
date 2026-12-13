// SPDX-License-Identifier: CC0-1.0

//! Whether `PutRemediationConfigurations` can TAKE the remediation configurations it was
//! sent, and how it words the refusal of a batch it cannot.
//!
//! Two requirements are judged over the WHOLE request rather than per item, because that
//! is how the API answers them: a batch naming a Config rule this account does not hold,
//! or carrying a configuration that leaves a required parameter of its automation document
//! unset, is refused with `InvalidParameterValueException` (HTTP 400) and NOTHING of the
//! batch is written — the configuration could never run as asked for, so it is the request
//! that is wrong rather than one item of it that failed against the account's state.
//!
//! The two findings are stated in ONE message, each as its own fixed sentence carrying the
//! rule names it was found for ([`unusable_remediation_configurations_message`]), so a
//! caller that got both wrong learns about both from a single call.
//!
//! What a document REQUIRES is Systems Manager's to say, not this crate's: the parameters
//! of the document, and which of them carry a default, come from that service's own read
//! over the in-process callback ([`misses_required_document_parameters`]), the way
//! [`super::remediation_target`] asks it whether the document exists at all.

/// The most remediation configurations one `PutRemediationConfigurations` request may
/// carry (`RemediationConfigurations`, `@length(min: 0, max: 25)`).
///
/// It is also the most times one such request can put a question to another service: the
/// admission of a batch asks Systems Manager about each configuration's document, so the
/// work the request drives is bounded by this count, which the handler holds the request to
/// before it asks anything ([`misses_required_document_parameters`] is that question).
pub const REMEDIATION_CONFIGURATIONS_MAX: usize = 25;

/// Whether the configuration `requested` leaves a parameter its automation document
/// REQUIRES without a value.
///
/// A document's parameter is required exactly when the document declares no default for it
/// — the default is what Systems Manager uses for a parameter an execution does not carry
/// — so the required set is read off the document rather than named here. A configuration
/// provides values in its own `Parameters` map, whose keys are the document parameter names
/// ("An object of the RemediationParameterValue").
///
/// `false` whenever nothing was established: a target that is no automation document, a
/// document Systems Manager did not answer about, and a document it answers nothing about
/// the parameters of. That is the fail-safe direction and the only one true to the
/// question — Config cannot conclude that a parameter is missing from a declaration it did
/// not get.
pub async fn misses_required_document_parameters(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    requested: &crate::ops::types::RemediationConfiguration,
) -> bool {
    if !super::targets_an_ssm_document(&requested.target_type) {
        return false;
    }
    let answered = super::remediation_target::ssm_client(callback, region)
        .describe_document()
        .name(requested.target_id.trim())
        .send()
        .await;
    let Ok(answer) = answered else {
        return false;
    };
    let Some(document) = answer.document() else {
        return false;
    };
    let provided = requested.parameters.clone().unwrap_or_default();
    document.parameters().iter().any(|parameter| {
        parameter.default_value().is_none()
            && parameter
                .name()
                .is_some_and(|name| !provided.contains_key(name))
    })
}

/// How Config words `InvalidParameterValueException` for a batch of remediation
/// configurations it cannot take, or `None` for a batch with nothing wrong with it.
///
/// The message is BUILT FROM THE REQUEST: each sentence is fixed and carries the
/// `ConfigRuleName`s of the configurations it was found for, in the order the batch named
/// them. Both sentences are stated when both findings are present, the document-parameter
/// one first, so the message accounts for everything that refused the batch.
pub fn unusable_remediation_configurations_message(
    missing_parameters: &[String],
    unknown_rules: &[String],
) -> Option<String> {
    let mut sentences: Vec<String> = Vec::new();
    if !missing_parameters.is_empty() {
        sentences.push(format!(
            "RemediationConfiguration(s) for AWS Config Rule(s) {} are missing required \
             document parameters. Specify all required document parameters and try again.",
            missing_parameters.join(", ")
        ));
    }
    if !unknown_rules.is_empty() {
        sentences.push(format!(
            "No AWS Config rule found with name {}. Specify an appropriate AWS Config rule \
             for RemediationConfiguration and try again.",
            unknown_rules.join(", ")
        ));
    }
    (!sentences.is_empty()).then(|| sentences.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the refusal states one fixed sentence per finding, each carrying the rule
    /// names it was found for, and a batch with nothing wrong with it states none.
    ///
    /// The rows differ along which findings the batch carries and how many rule names each
    /// of them covers.
    #[test]
    fn the_refusal_states_a_sentence_for_every_finding() {
        let missing_parameters = "RemediationConfiguration(s) for AWS Config Rule(s) alpha are \
                                  missing required document parameters. Specify all required \
                                  document parameters and try again.";
        let unknown_rule = "No AWS Config rule found with name alpha. Specify an appropriate \
                            AWS Config rule for RemediationConfiguration and try again.";
        /// One row: what the batch was found to carry, and the message it states.
        struct Row {
            /// What the row is called in the assertion.
            case: &'static str,
            /// The rules whose configuration misses a required document parameter.
            missing: &'static [&'static str],
            /// The rules this account does not hold.
            unknown: &'static [&'static str],
            /// The message the refusal states, or `None` for a batch with nothing wrong.
            expected: Option<String>,
        }
        let rows = [
            Row {
                case: "nothing wrong with the batch",
                missing: &[],
                unknown: &[],
                expected: None,
            },
            Row {
                case: "one configuration missing document parameters",
                missing: &["alpha"],
                unknown: &[],
                expected: Some(missing_parameters.to_string()),
            },
            Row {
                case: "one configuration naming no rule of this account",
                missing: &[],
                unknown: &["alpha"],
                expected: Some(unknown_rule.to_string()),
            },
            Row {
                case: "one configuration with both findings",
                missing: &["alpha"],
                unknown: &["alpha"],
                expected: Some(format!("{missing_parameters} {unknown_rule}")),
            },
            Row {
                case: "several configurations with each finding",
                missing: &["alpha", "beta"],
                unknown: &["beta", "gamma"],
                expected: Some(
                    "RemediationConfiguration(s) for AWS Config Rule(s) alpha, beta are \
                     missing required document parameters. Specify all required document \
                     parameters and try again. No AWS Config rule found with name beta, \
                     gamma. Specify an appropriate AWS Config rule for \
                     RemediationConfiguration and try again."
                        .to_string(),
                ),
            },
        ];
        for row in rows {
            let owned = |names: &[&str]| -> Vec<String> {
                names.iter().map(|name| (*name).to_string()).collect()
            };
            let stated = unusable_remediation_configurations_message(
                &owned(row.missing),
                &owned(row.unknown),
            );
            assert_eq!(
                stated, row.expected,
                "case {:?}: expected {:?}, got {stated:?}",
                row.case, row.expected
            );
        }
    }
}
