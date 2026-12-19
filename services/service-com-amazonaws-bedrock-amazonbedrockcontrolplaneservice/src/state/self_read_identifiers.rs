// SPDX-License-Identifier: CC0-1.0

//! The identifier members this service reads ITSELF, and the fixed sentence each answers
//! for a value it could not read as the identifier of the resource that member names.
//!
//! Amazon Bedrock reads the identifier a caller submits to such a member ahead of the
//! constraints the model declares for it, and answers one of its own short sentences for a
//! value it cannot read — never the `N validation error(s) detected: Value '…' at '…'
//! failed to satisfy constraint: …` envelope a constraint violation is worded in. The two
//! say different things to a client: the first reports an identifier the service could not
//! use, the second reports which member broke which modelled rule, and a client that
//! branches on the shape of the message takes the wrong branch when one arrives where the
//! other belongs.
//!
//! WHICH member forms are read this way, and what each answers, is RECORDED
//! (`simparity-wire-aws-v1`) rather than modelled — nothing in the model marks the
//! difference, and the corpus records both answers for members the model declares
//! identically — so this is a catalog ([`SELF_READ_IDENTIFIER_SHAPES`]) keyed by the
//! `@pattern` the model declares for the SHAPE reached at the member. The shape is what the
//! entry is keyed by, so it reaches every operation, member path and binding that reaches
//! that shape — the ones a recorded cause names and the ones it does not — rather than the
//! one operation a report happened to cite, and a shape whose expression changes in the
//! model stops matching a stale entry.
//!
//! WHICH values one covers follows from the member's own form, which
//! `crate::service`'s seam reads off the same expression:
//!
//! * a member whose form admits NOTHING BUT that resource's ARN has no second spelling to
//!   fall back on, so every value it refuses is one this service could not read as the ARN,
//!   and the sentence covers all of them;
//! * a member whose form admits a bare identifier BESIDE the ARN is handed one of two
//!   spellings: a value spelled as that resource's own ARN is one this service DOES read,
//!   so what the member's form refused is the shape of the resource id inside it — which
//!   only the modelled constraint states — while a value that is no such ARN leaves this
//!   service nothing to read, and draws the sentence
//!   ([`SelfReadIdentifier::reads_as_the_arn`]).
//!
//! Both halves are recorded: the corpus records the modelled constraint envelope for a
//! `model-invocation-job` ARN whose resource id is outside the member's form, and this
//! service's own sentence for a value submitted to that same member that is no ARN at all.

use super::*;

/// The ARN resource type an Automated Reasoning policy is named by, as
/// `AutomatedReasoningPolicyArn` spells it before the policy's own id (see
/// [`super::automated_reasoning_policy_arn`]).
pub const AUTOMATED_REASONING_POLICY_RESOURCE_TYPE: &str = "automated-reasoning-policy";

/// The ARN resource type a TRUSTED ACCESS PROGRAM is named by, as
/// `TrustedAccessProgramIdentifier` spells it before the program's own id
/// (`smithy_query(query="shape",shape="TrustedAccessProgramIdentifier")`). The programs are
/// AWS's own — their ARNs carry no region and the account field `aws` — so no member
/// carrying one names a region to compare.
pub const TRUSTED_ACCESS_PROGRAM_RESOURCE_TYPE: &str = "trusted-access-program";

/// `AutomatedReasoningPolicyArn`'s `@pattern`, as the model declares it
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyArn")`): the `policyArn` of
/// every operation that addresses a policy or one of its children, on a URI label and as the
/// listing's filter alike. Admits NOTHING but the ARN, optionally carrying the version
/// suffix a cut version is addressed by.
pub const AUTOMATED_REASONING_POLICY_ARN_PATTERN: &str = "^arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:automated-reasoning-policy/[a-z0-9]{12}(:([1-9][0-9]{0,11}))?$";

/// `ModelInvocationJobIdentifier`'s `@pattern`, as the model declares it
/// (`smithy_query(query="shape",shape="ModelInvocationJobIdentifier")`): the `jobIdentifier`
/// of a batch inference job's read and stop. Admits the job's ARN and the bare twelve
/// character id beside it.
pub const MODEL_INVOCATION_JOB_IDENTIFIER_PATTERN: &str =
    "^((arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:model-invocation-job/)?[a-z0-9]{12})$";

/// `TrustedAccessProgramIdentifier`'s `@pattern`, as the model declares it
/// (`smithy_query(query="shape",shape="TrustedAccessProgramIdentifier")`): the
/// `programIdentifier` of every trusted access program operation. Admits the program's own
/// id and the ARN that names it beside it.
pub const TRUSTED_ACCESS_PROGRAM_IDENTIFIER_PATTERN: &str =
    "^([a-z0-9]+-[a-z0-9-]+|arn:aws(-[^:]+)?:bedrock::aws:trusted-access-program/[a-z0-9]+-[a-z0-9-]+)$";

/// What this service answers for a value submitted to a trusted access program's
/// `programIdentifier` that it could not read as the identifier of a program.
///
/// RECORDED behaviour, not a modelled rule: the corpus records Amazon Bedrock answering 400
/// `ValidationException` with exactly this sentence — the full stop included — for such a
/// value on the account application and the account enrollment alike. A CONSTANT,
/// interpolating no part of the request: it names neither the value, nor the member that
/// carried it, nor the expression that member declares.
pub const TRUSTED_ACCESS_PROGRAM_IDENTIFIER_INVALID: &str =
    "Invalid trusted access program identifier.";

/// One member FORM this service reads the identifier of itself: the shape reached there,
/// the resource its ARN names, and the sentence a value this service could not read as that
/// identifier is refused with.
#[derive(Debug)]
pub struct SelfReadIdentifier {
    /// The `@pattern` the model declares for the shape — this entry's key, and the shape's
    /// identity in the model.
    pub pattern: &'static str,
    /// The ARN resource type that shape names: what a value has to be the ARN of for this
    /// service to have read it ([`SelfReadIdentifier::reads_as_the_arn`]).
    pub resource_type: &'static str,
    /// The fixed sentence the refusal states.
    pub sentence: &'static str,
}

impl SelfReadIdentifier {
    /// Whether `value` is an ARN of this service's own namespace naming a resource of this
    /// entry's type — one this service READ, whatever the member's modelled form then made
    /// of the resource id inside it.
    ///
    /// The parse is `service_common::arn`'s one parse, so no two services disagree about
    /// what an ARN is or which one is theirs.
    #[must_use]
    pub fn reads_as_the_arn(&self, value: &str) -> bool {
        ::service_common::arn::parse_of(value, ARN_NAMESPACE)
            .is_some_and(|arn| arn.resource_type() == self.resource_type)
    }
}

/// The member forms this service reads an identifier of itself, each with the sentence the
/// corpus records it answering.
///
/// A CATALOG, for the reason this module's header states: the model declares these shapes
/// exactly as it declares the identifier shapes whose refusals keep the modelled constraint
/// envelope, so only what the service's refusals are recorded stating tells them apart.
pub const SELF_READ_IDENTIFIER_SHAPES: &[SelfReadIdentifier] = &[
    // `AutomatedReasoningPolicyArn`. The corpus records the export of a policy version
    // answering the region sentence for a `policyArn` outside this form — the same sentence
    // an ARN of one of `super::SELF_VALIDATED_RESOURCE_TYPES` naming another region draws,
    // because reading an ARN this service cannot place and reading one placed elsewhere are
    // one answer to a caller: the ARN is not one this endpoint serves.
    SelfReadIdentifier {
        pattern: AUTOMATED_REASONING_POLICY_ARN_PATTERN,
        resource_type: AUTOMATED_REASONING_POLICY_RESOURCE_TYPE,
        sentence: ARN_INVALID_FOR_SERVICE_REGION,
    },
    // `ModelInvocationJobIdentifier`. The corpus records the stop of a batch inference job
    // answering the sentence its own handler answers for an identifier it could not use
    // ([`super::JOB_ARN_INVALID`]) for a `jobIdentifier` that is no ARN of the job — so the
    // layer that refuses such a value, the modelled walk ahead of the handler or the handler
    // itself, does not change the words.
    SelfReadIdentifier {
        pattern: MODEL_INVOCATION_JOB_IDENTIFIER_PATTERN,
        resource_type: MODEL_INVOCATION_JOB_RESOURCE_TYPE,
        sentence: JOB_ARN_INVALID,
    },
    // `TrustedAccessProgramIdentifier`.
    SelfReadIdentifier {
        pattern: TRUSTED_ACCESS_PROGRAM_IDENTIFIER_PATTERN,
        resource_type: TRUSTED_ACCESS_PROGRAM_RESOURCE_TYPE,
        sentence: TRUSTED_ACCESS_PROGRAM_IDENTIFIER_INVALID,
    },
];

/// The entry `pattern` is the key of, if this service reads the identifier of that shape
/// itself.
///
/// Compared as the WHOLE expression rather than by a substring of it: a member whose form
/// names several resource families — the taggable resource ARN names a dozen — is not a
/// member whose identifier this service reads as one resource's, so matching the shape
/// exactly is what keeps an entry to the shape it was recorded for.
#[must_use]
pub fn self_read_identifier(pattern: &str) -> Option<&'static SelfReadIdentifier> {
    SELF_READ_IDENTIFIER_SHAPES
        .iter()
        .find(|identifier| identifier.pattern == pattern)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every entry's key is the expression of ONE shape, and the catalog is read by that
    /// whole expression, so no entry reaches a member whose form merely mentions its
    /// resource type.
    #[test]
    fn the_catalog_is_keyed_by_the_whole_declared_expression() {
        for identifier in SELF_READ_IDENTIFIER_SHAPES {
            let found = self_read_identifier(identifier.pattern);
            assert!(
                found.is_some_and(|found| found.sentence == identifier.sentence),
                "case {:?}: the catalog must answer its own entry, got {found:?}",
                identifier.pattern
            );
            assert!(
                identifier
                    .pattern
                    .contains(&format!(":{}/", identifier.resource_type)),
                "case {:?}: the entry's expression must name {:?} as its ARN's resource type",
                identifier.pattern,
                identifier.resource_type
            );
        }
        // The taggable resource ARN names a dozen resource families, this catalog's two ARN
        // families among them, and is no member whose identifier this service reads.
        let taggable = "^(arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:(automated-reasoning-policy|model-invocation-job)/[a-z0-9]{12})$";
        assert!(
            self_read_identifier(taggable).is_none(),
            "case the taggable resource ARN: a form naming several families is not an entry"
        );
    }

    /// The ARN half: an entry reads a value spelled as its resource's ARN, whatever the
    /// resource id inside it is, and reads nothing else.
    #[test]
    fn an_entry_reads_an_arn_of_its_own_resource_only() {
        let job = self_read_identifier(MODEL_INVOCATION_JOB_IDENTIFIER_PATTERN)
            .expect("the batch inference job identifier is in the catalog");
        // (case, value, whether this service reads it as the job's ARN)
        let rows: &[(&str, &str, bool)] = &[
            (
                "the job's own ARN",
                "arn:aws:bedrock:us-east-1:000000000000:model-invocation-job/abcdef123456",
                true,
            ),
            (
                "the job's ARN with a resource id outside the member's form",
                "arn:aws:bedrock:us-east-1:000000000000:model-invocation-job/NOT-AN-ID",
                true,
            ),
            (
                "the job's ARN in another partition",
                "arn:aws-cn:bedrock:cn-north-1:000000000000:model-invocation-job/abcdef123456",
                true,
            ),
            (
                "an ARN of another resource of this service",
                "arn:aws:bedrock:us-east-1:000000000000:evaluation-job/abcdef123456",
                false,
            ),
            (
                "an ARN of another service",
                "arn:aws:iam::000000000000:role/model-invocation-job",
                false,
            ),
            ("a bare identifier", "abcdef123456", false),
            ("a value no identifier admits", &"r".repeat(1200), false),
            ("the empty value", "", false),
        ];
        for (case, value, reads) in rows {
            assert_eq!(
                job.reads_as_the_arn(value),
                *reads,
                "case {case:?}: expected reads_as_the_arn {reads}, got {}",
                job.reads_as_the_arn(value)
            );
        }
    }
}
