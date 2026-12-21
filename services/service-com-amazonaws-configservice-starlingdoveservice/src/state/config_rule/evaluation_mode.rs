// SPDX-License-Identifier: CC0-1.0

//! The evaluation modes each AWS MANAGED Config rule can be evaluated in, and which of
//! the modes a rule is written with the managed rule it is an instance of cannot be
//! evaluated in.
//!
//! "The modes the Config rule can be evaluated in. The valid values are distinct objects.
//! By default, the value is Detective evaluation mode only" (`ConfigRule$EvaluationModes`
//! over `EvaluationMode`: `DETECTIVE`, `PROACTIVE`). A rule owned by Amazon Web Services
//! is an instance of one of Config's own managed rules
//! ([`super::managed_rule_identifier`]), and that managed rule's own check decides which
//! of those modes it can run in: a check that reads the configuration item the recorder
//! captured judges a resource that EXISTS, while a proactive evaluation is handed the
//! definition of one that need not exist yet. A rule enabled in a mode its managed rule
//! cannot be evaluated in is a rule nothing would ever evaluate in that mode, so the write
//! is refused rather than creating one.
//!
//! The catalogue below is stated as the managed rules evaluated DETECTIVELY ALONE, and an
//! identifier it does not hold is not judged beyond the detective mode every managed rule
//! is evaluated in: *List of Config Managed Rules* — the list `Source$SourceIdentifier`
//! points at — holds hundreds of entries this emulator does not enumerate, so refusing the
//! proactive mode for every identifier outside the catalogue would refuse rules Config
//! evaluates proactively. That is the same stance
//! [`super::WITHDRAWN_MANAGED_RULE_IDENTIFIERS`] takes of an identifier this emulator does
//! not enumerate: what Config no longer offers, and what it does not evaluate proactively,
//! are stated as the exceptions this emulator knows rather than as the far larger set it
//! does not.

use crate::ops::types::{EvaluationModeConfiguration, Source};
use crate::state::{
    managed_rule_identifier, EVALUATION_MODE_DETECTIVE, EVALUATION_MODE_PROACTIVE,
};

/// The `Source$SourceIdentifier`s of the AWS managed rules this emulator states are
/// evaluated DETECTIVELY ALONE.
///
/// Source: the evaluation modes each rule's own entry states in *List of Config Managed
/// Rules*. A proactive evaluation is handed the DEFINITION a caller submits for a resource
/// — one that need not exist — so a rule whose check reads what Config RECORDED (the
/// account's own settings, the resources attached to the one being judged, the state a
/// recorded item carries) has nothing to read before the resource exists; the comment on
/// each entry says what its check reads.
pub const DETECTIVE_ONLY_MANAGED_RULE_IDENTIFIERS: [&str; 6] = [
    // "Checks if RSA certificates managed by AWS Certificate Manager (ACM) have a key
    // length of at least '2048' bits": a periodic check over the certificates the account
    // already holds.
    "ACM_CERTIFICATE_RSA_CHECK",
    // "Checks if an CloudTrail trail is enabled": a periodic check of the account's own
    // trails rather than of a resource definition.
    "CLOUD_TRAIL_ENABLED",
    // "Checks if Amazon EC2 instances use multiple ENIs": the check reads the network
    // interfaces ATTACHED to a running instance.
    "EC2_INSTANCE_MULTIPLE_ENI_CHECK",
    // "Checks whether all Elastic IP addresses that are allocated to an Amazon Web
    // Services account are attached to EC2 instances or in-use elastic network
    // interfaces": the check reads what is attached to the address, which is not part of
    // the address's own definition.
    "EIP_ATTACHED",
    // "Checks if the account password policy for users meets the specified requirements":
    // a periodic check of an ACCOUNT-level setting, which is no resource definition at
    // all.
    "IAM_PASSWORD_POLICY",
    // "Checks if versioning is enabled for your S3 buckets": RECORDED behaviour — Config
    // refuses this rule the proactive mode, both on a create and on an update that adds it
    // to the detective mode the rule already carries.
    "S3_BUCKET_VERSIONING_ENABLED",
];

/// Whether the AWS managed rule `identifier` can be evaluated in `mode`.
///
/// Every managed rule is evaluated detectively — that is the mode a rule carries when the
/// request names none — and the proactive mode is the one the catalogue decides. A mode
/// outside the modelled `EvaluationMode` values names no mode Config evaluates in at all,
/// so no managed rule supports it.
pub fn managed_rule_evaluates_in(identifier: &str, mode: &str) -> bool {
    match mode {
        EVALUATION_MODE_DETECTIVE => true,
        EVALUATION_MODE_PROACTIVE => {
            !DETECTIVE_ONLY_MANAGED_RULE_IDENTIFIERS.contains(&identifier)
        }
        _ => false,
    }
}

/// The modes `evaluation_modes` enables that the managed rule `source` names cannot be
/// evaluated in, in the order the rule writes them, or none at all where every one of them
/// can be.
///
/// A `source` naming no managed rule names none: a Config Custom Lambda rule is evaluated
/// by the function the account points it at and a Config Custom Policy rule by the policy
/// it carries, so which modes those rules run in is the account's own to decide rather
/// than a managed rule's ([`managed_rule_identifier`] is what decides whether a source
/// names a managed rule at all). An entry naming no mode enables none.
pub fn unsupported_evaluation_modes(
    source: &Source,
    evaluation_modes: &[EvaluationModeConfiguration],
) -> Vec<String> {
    let Some(identifier) = managed_rule_identifier(source) else {
        return Vec::new();
    };
    evaluation_modes
        .iter()
        .filter_map(|configured| configured.mode.as_deref())
        .filter(|mode| !managed_rule_evaluates_in(identifier, mode))
        .map(str::to_string)
        .collect()
}

/// How Config words `InvalidParameterValueException` for a rule enabled in a mode the
/// managed rule it is an instance of cannot be evaluated in.
///
/// RECORDED behaviour: the sentence is FIXED and carries no part of the request — neither
/// the modes the rule was written with nor the ones the managed rule supports — so a
/// caller is told to confirm the modes against the rule it named.
pub const UNSUPPORTED_EVALUATION_MODES_MESSAGE: &str =
    "The AWS Config rule you are enabling does not support the specified evaluation \
     modes. Confirm the evaluation modes for the rule are valid and try again.";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::Source;
    use crate::state::{OWNER_AWS, OWNER_CUSTOM_LAMBDA, OWNER_CUSTOM_POLICY};

    /// A `Source` owned by `owner` and identified by `identifier`.
    fn source(owner: &str, identifier: &str) -> Source {
        Source {
            owner: owner.to_string(),
            source_identifier: Some(identifier.to_string()),
            source_details: None,
            custom_policy_details: None,
        }
    }

    /// The modes `enabled` names, as a rule's `EvaluationModes` carries them.
    fn modes(enabled: &[&str]) -> Vec<EvaluationModeConfiguration> {
        enabled
            .iter()
            .map(|mode| EvaluationModeConfiguration {
                mode: Some((*mode).to_string()),
            })
            .collect()
    }

    #[test]
    fn a_detective_only_managed_rule_is_evaluated_in_the_detective_mode_alone() {
        // Rows spanning the catalogue — a periodic rule, a rule about what is attached to
        // the resource it judges, a rule this emulator evaluates itself — and an
        // identifier the catalogue does not hold, in both modes.
        let cases = [
            ("a periodic rule, proactively", "IAM_PASSWORD_POLICY", EVALUATION_MODE_PROACTIVE, false),
            ("a periodic rule, detectively", "IAM_PASSWORD_POLICY", EVALUATION_MODE_DETECTIVE, true),
            ("an attachment check, proactively", "EIP_ATTACHED", EVALUATION_MODE_PROACTIVE, false),
            ("an attachment check, detectively", "EIP_ATTACHED", EVALUATION_MODE_DETECTIVE, true),
            ("a rule this emulator evaluates, proactively", "S3_BUCKET_VERSIONING_ENABLED", EVALUATION_MODE_PROACTIVE, false),
            ("a rule outside the catalogue, proactively", "REQUIRED_TAGS", EVALUATION_MODE_PROACTIVE, true),
            ("a rule outside the catalogue, detectively", "REQUIRED_TAGS", EVALUATION_MODE_DETECTIVE, true),
            ("a mode no rule is evaluated in", "REQUIRED_TAGS", "SPECULATIVE", false),
        ];
        for (case, identifier, mode, expected) in cases {
            let actual = managed_rule_evaluates_in(identifier, mode);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {identifier} in {mode} to be {expected}, got {actual}"
            );
        }
    }

    #[test]
    fn only_a_managed_rule_is_held_to_the_catalogue() {
        // One row per `Owner` the model declares, each enabling the proactive mode on a
        // source identifier the catalogue states is evaluated detectively alone.
        let cases = [
            ("owned by AWS", OWNER_AWS, vec![EVALUATION_MODE_PROACTIVE.to_string()]),
            ("owned by a custom Lambda", OWNER_CUSTOM_LAMBDA, Vec::new()),
            ("owned by a custom policy", OWNER_CUSTOM_POLICY, Vec::new()),
        ];
        for (case, owner, expected) in cases {
            let actual = unsupported_evaluation_modes(
                &source(owner, "S3_BUCKET_VERSIONING_ENABLED"),
                &modes(&[EVALUATION_MODE_PROACTIVE]),
            );
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the unsupported modes {expected:?}, got {actual:?}"
            );
        }
    }

    #[test]
    fn every_mode_the_rule_enables_is_judged() {
        // Rows differing in how many modes the rule enables and in their order.
        let cases: [(&str, &[&str], Vec<String>); 5] = [
            ("no mode at all", &[], Vec::new()),
            ("the detective mode alone", &[EVALUATION_MODE_DETECTIVE], Vec::new()),
            (
                "the proactive mode alone",
                &[EVALUATION_MODE_PROACTIVE],
                vec![EVALUATION_MODE_PROACTIVE.to_string()],
            ),
            (
                "both modes, proactive first",
                &[EVALUATION_MODE_PROACTIVE, EVALUATION_MODE_DETECTIVE],
                vec![EVALUATION_MODE_PROACTIVE.to_string()],
            ),
            (
                "both modes, detective first",
                &[EVALUATION_MODE_DETECTIVE, EVALUATION_MODE_PROACTIVE],
                vec![EVALUATION_MODE_PROACTIVE.to_string()],
            ),
        ];
        for (case, enabled, expected) in cases {
            let actual =
                unsupported_evaluation_modes(&source(OWNER_AWS, "EIP_ATTACHED"), &modes(enabled));
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the unsupported modes {expected:?}, got {actual:?}"
            );
        }
    }
}
