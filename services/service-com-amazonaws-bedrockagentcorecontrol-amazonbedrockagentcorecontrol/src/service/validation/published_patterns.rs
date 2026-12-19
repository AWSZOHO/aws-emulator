// SPDX-License-Identifier: CC0-1.0

//! The EXPRESSION a `@pattern` clause of this service quotes for a type this endpoint
//! publishes one of its own for, as rule 3 of [`super`] states it.
//!
//! [`super`] owns the sentence — which clauses a refusal states, the member each names and
//! how an expression is rendered into one — and this module owns one input to it: the
//! expression a `@pattern` requirement names. It is the `@pattern` counterpart of
//! [`super::published_value_sets`] and exists for the same reason: a shipped model is a
//! SNAPSHOT of the service, and the character grammar the service PUBLISHES is its own. A
//! caller lifts the expression out of the message to re-validate locally, so the expression
//! has to be the endpoint's.
//!
//! WHAT IS AND IS NOT DECIDED HERE: only the SENTENCE. Which values a member ADMITS is the
//! model's, walked by the framework, so a value the published expression would admit and the
//! model's own spelling refuses is still refused, and the other way round — the published
//! expression is what the refusal NAMES, never what it accepts.
//!
//! KEYED BY THE EXPRESSION the walk reported, not by the member it reported it at: the
//! endpoint publishes ONE grammar per kind of value, so every member spelled the superseded
//! way is restated alike — in whichever operation and at whatever depth it is declared —
//! rather than only in the one a report happened to cite.

use aws_smithy_schema_server::constraints::{Violation, ViolationKind};

/// `violation` with its `@pattern` expression stated as this endpoint publishes it, and
/// every other violation — and every expression this module publishes no replacement for —
/// returned unchanged.
///
/// The CLAUSE stays [`super`]'s: only the expression that goes into it moves, so the member
/// path, the echoed value and the requirement's wording — the anchors dropped from it
/// included (rule 3) — keep coming from the one place that writes them.
pub(super) fn restated(violation: &Violation) -> Violation {
    let mut restated = violation.clone();
    if let ViolationKind::Pattern(declared) = &violation.kind {
        if let Some(published) = published(declared) {
            restated.kind = ViolationKind::Pattern(published.to_string());
        }
    }
    restated
}

/// The expression this endpoint publishes in place of `declared`, or `None` for an
/// expression it publishes as the model spells it — which is every expression but the ones
/// listed below.
fn published(declared: &str) -> Option<&'static str> {
    PUBLISHED
        .iter()
        .find(|(spelled, _)| *spelled == declared)
        .map(|(_, published)| *published)
}

/// Every expression this model spells one way and this endpoint publishes another: the
/// spelling the model attaches to the member, and the spelling a refusal names.
static PUBLISHED: &[(&str, &str)] = &[(DECLARED_KMS_KEY_ARN, PUBLISHED_KMS_KEY_ARN)];

/// The expression this model's `KmsKeyArn` attaches to every member that targets it — a
/// gateway's and an agent insight store's encryption key among them
/// (`smithy_query(query="shape", shape="KmsKeyArn")`).
const DECLARED_KMS_KEY_ARN: &str =
    r"^arn:aws(|-cn|-us-gov):kms:[a-zA-Z0-9-]*:[0-9]{12}:key/[a-zA-Z0-9-]{36}$";

/// The expression this endpoint publishes for a KMS key ARN: the same grammar
/// [`DECLARED_KMS_KEY_ARN`] states, with the PARTITION written as a suffix of `aws` rather
/// than as an alternation of the three named ones — which is how every other ARN member of
/// this model spells a partition (`RoleArn`'s `^arn:aws(-[^:]+)?:iam::…`, `BrowserArn`'s
/// `^arn:aws(-[^:]+)?:bedrock-agentcore:…`, `smithy_query(query="shape",
/// shape="RoleArn,BrowserArn")`), and the spelling this model's own `KmsKeyId` uses for the
/// same value (`smithy_query(query="shape", shape="KmsKeyId")`). Nothing else about the
/// grammar moves.
const PUBLISHED_KMS_KEY_ARN: &str =
    r"^arn:aws(-[^:]+)?:kms:[a-zA-Z0-9-]*:[0-9]{12}:key/[a-zA-Z0-9-]{36}$";

#[cfg(test)]
mod tests {
    //! What a published expression has to be true of, read off the model rather than off a
    //! request. The end-to-end half — which operation publishes which expression — is
    //! `tests/all/validation_message_rendering.rs`.

    use super::*;
    use aws_smithy_schema::Schema;
    use aws_smithy_schema_server::constraints::{self, PatternTrait};

    /// One `@pattern` violation at `path` over `expression`, as the validating walk reports
    /// one.
    fn pattern_violation(path: &str, expression: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::Pattern(expression.to_string()),
            value: Some("not-a-key-arn".to_string()),
            sensitive: false,
        }
    }

    /// The expression one violation names, which is what its clause publishes.
    fn named(violation: &Violation) -> String {
        match &violation.kind {
            ViolationKind::Pattern(expression) => expression.clone(),
            other => panic!("expected a pattern violation, got {other:?}"),
        }
    }

    /// The expression the member `member_name` of `schema` is held to, as the MODEL's own
    /// schema carries it.
    fn declared_pattern(schema: &'static Schema, member_name: &str) -> Option<&'static str> {
        let member = schema
            .members()
            .iter()
            .copied()
            .find(|member| member.member_name() == Some(member_name))?;
        Some(
            super::super::constraint_trait::<PatternTrait>(
                member.traits()?,
                &PatternTrait::TRAIT_ID,
            )?
            .regex,
        )
    }

    /// Every superseded expression listed here is one the MODEL really attaches to a member,
    /// so a shape respelled upstream drops out of the table and the framework's own clause
    /// stands — the fail-safe direction.
    #[test]
    fn every_superseded_expression_is_one_the_model_declares() {
        let declared = declared_pattern(crate::ops::types::UPDATE_GATEWAY_INPUT_SCHEMA, "kmsKeyArn")
            .expect("the model declares UpdateGateway's kmsKeyArn and its pattern");
        assert_eq!(
            declared, DECLARED_KMS_KEY_ARN,
            "case \"UpdateGateway kmsKeyArn\": expected the listed spelling {DECLARED_KMS_KEY_ARN:?}, \
             got {declared:?}"
        );
    }

    /// A listed expression is restated wherever it is reported, and restating is settled:
    /// the published expression is published as itself.
    #[test]
    fn a_listed_expression_is_restated_at_every_member() {
        // (case, the member path the walk reports)
        let rows = [
            ("a top-level member", "kmsKeyArn"),
            ("a member nested in a structure", "encryptionConfiguration.kmsKeyArn"),
            (
                "a member nested through a list element",
                "entries.1.member.kmsKeyArn",
            ),
        ];
        for (case, path) in rows {
            let moved = restated(&pattern_violation(path, DECLARED_KMS_KEY_ARN));
            assert_eq!(
                named(&moved),
                PUBLISHED_KMS_KEY_ARN,
                "case {case:?}: expected the published expression {PUBLISHED_KMS_KEY_ARN:?}, got {:?}",
                named(&moved)
            );
            assert_eq!(
                (moved.path.as_str(), moved.value.as_deref()),
                (path, Some("not-a-key-arn")),
                "case {case:?}: the member and the echoed value must be kept"
            );
            let settled = restated(&pattern_violation(path, PUBLISHED_KMS_KEY_ARN));
            assert_eq!(
                named(&settled),
                PUBLISHED_KMS_KEY_ARN,
                "case {case:?}: the published expression must be published as itself, got {:?}",
                named(&settled)
            );
        }
    }

    /// A violation of any other class, and every expression this endpoint publishes as the
    /// model spells it, is passed through.
    #[test]
    fn every_other_violation_is_passed_through() {
        let rows = [
            (
                "another member's own expression",
                pattern_violation("name", r"^[a-zA-Z][a-zA-Z0-9_]{0,47}$"),
            ),
            (
                "an IAM role ARN, spelled the published way already",
                pattern_violation("roleArn", r"^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$"),
            ),
            (
                "a @length at a member a listed expression also holds",
                Violation {
                    path: "kmsKeyArn".to_string(),
                    kind: ViolationKind::MaxLength(2048),
                    value: Some("not-a-key-arn".to_string()),
                    sensitive: false,
                },
            ),
            (
                "an absent required member",
                Violation {
                    path: "kmsKeyArn".to_string(),
                    kind: ViolationKind::MissingRequiredMember,
                    value: None,
                    sensitive: false,
                },
            ),
        ];
        for (case, violation) in rows {
            let moved = restated(&violation);
            assert_eq!(
                moved, violation,
                "case {case:?}: expected the violation passed through unchanged, got {moved:?}"
            );
        }
    }

    /// `constraints::path::member` spells a top-level member exactly as the table's own test
    /// rows do, so a row naming `kmsKeyArn` names the path the walk reports.
    #[test]
    fn the_member_path_is_the_walks_own_spelling() {
        assert_eq!(
            constraints::path::member("kmsKeyArn"),
            "kmsKeyArn",
            "case \"a top-level member\": expected the walk's own spelling, got {:?}",
            constraints::path::member("kmsKeyArn")
        );
    }
}
