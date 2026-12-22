// SPDX-License-Identifier: CC0-1.0

//! The expression a `@pattern` requirement of this API is QUOTED with in a constraint
//! refusal.
//!
//! # The rule
//!
//! A constraint clause quotes the expression the service PUBLISHES for the member's shape —
//! the one a caller lifts out of the message and compiles to repair its input — and this API
//! publishes a shape's expression exactly as the model declares it, the whole-value `^`/`$`
//! pair included. So the clause quotes the model's own text, character for character, rather
//! than the body inside that pair.
//!
//! That is what every refusal of this surface is recorded quoting, across the shapes and the
//! operations the recordings reach: the ARN a zero-ETL integration's source is named by, the
//! name an authentication profile is addressed by (on its create, its read, its update and
//! its delete alike) and the ARN an inbound integration is named by. The pair is not
//! decoration in those messages: unanchored, `[a-zA-Z0-9\-]+` is a requirement that any
//! string holding one legal character satisfies, which is the opposite of the constraint the
//! member states, so a caller that compiles the quoted expression to pre-validate locally
//! accepts what this API refuses.
//!
//! Since the rendering is the API's and not the shape's, nothing here is keyed to a member
//! or an operation: the model's text IS the published text, so a shape the recordings never
//! reached is quoted the same way as one they did.
//!
//! # A shape whose published expression the model copy has fallen behind
//!
//! One shape's published expression is not the checked-in model's text: the ARN of an
//! INBOUND integration, whose account field this API publishes — and holds a caller to — as
//! the twelve digits an account id is written with, where the model copy in this crate still
//! writes it as a run of digits of any length ([`RESTATED`]). The published form is the one
//! the refusal must quote, because it is the requirement a caller is actually held to: this
//! service already resolves such an ARN under a twelve-digit account field
//! (`crate::state::integration_arn_syntax_holds`, whose own test below pins that the two
//! agree), so quoting the model's wider text would publish a grammar the service does not
//! apply.
//!
//! The restatement is keyed by the EXPRESSION rather than by a member or an operation, for
//! the same reason the rule above is: what a service publishes belongs to the SHAPE, so it
//! holds for every member targeting it, in whatever operation and whatever binding carried
//! the value.
//!
//! The CHECK is untouched either way — a value is still matched against the model's pattern
//! as written by the framework's own constraint walk — so this module only decides how an
//! expression is quoted back.

/// The `@pattern` the checked-in model declares for the shape an INBOUND integration's ARN
/// is named by.
///
/// Source: `smithy_query(query="shape", shape="InboundIntegrationArn")`. Its account field
/// is written as a run of digits of any length.
const INBOUND_INTEGRATION_ARN_DECLARED: &str = r"^arn:aws[a-z\-]*:.+:[a-z0-9\-]*:[0-9]*:integration:[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$";

/// The expression this API PUBLISHES for that shape: the same grammar with the account field
/// written as the twelve digits an account id has, which is the class this service holds such
/// an ARN to (`crate::state::integration_arn_syntax_holds`).
const INBOUND_INTEGRATION_ARN_PUBLISHED: &str = r"^arn:aws[a-z\-]*:.+:[a-z0-9\-]*:[0-9]{12}:integration:[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$";

/// The shapes whose published expression differs from the text the checked-in model carries,
/// each as `(declared, published)`.
///
/// Reference data about a SHAPE, keyed by the expression the model declares for it, so a
/// clause about any member targeting that shape quotes the same text. Every other shape of
/// this model publishes its declared text verbatim and needs no row.
const RESTATED: &[(&str, &str)] = &[(
    INBOUND_INTEGRATION_ARN_DECLARED,
    INBOUND_INTEGRATION_ARN_PUBLISHED,
)];

/// The expression a clause quotes for a member whose `@pattern` the submitted value broke:
/// the one this API publishes for that member's shape.
///
/// The model's own text, anchors and all, for every shape but the ones [`RESTATED`] names,
/// which are quoted as this API publishes them.
#[must_use]
pub fn published(declared: &str) -> String {
    RESTATED
        .iter()
        .find(|(model_text, _)| *model_text == declared)
        .map_or(declared, |(_, published)| *published)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every expression of this model is published as the model declares it — the pair
    /// included — whichever shape it belongs to and however it is spelled.
    #[test]
    fn a_declared_expression_is_published_as_declared() {
        // One expression per shape class this model declares: a bare character class (an
        // authentication profile's name), an ARN grammar with an alternation in it (a zero-ETL
        // source and a target), a class with a repetition on each side of a required letter (a
        // catalog name) and an expression admitting anything (an integration's description).
        // Each as `smithy_query(query="shape", shape=…)` reports it.
        for declared in [
            r"^[a-zA-Z0-9\-]+$",
            r"^arn:aws[a-z\-]*:(s3|dynamodb):.*:.*:[a-zA-Z0-9._\-\/]+$",
            r"^arn:aws[a-z\-]*:redshift(-serverless)?:[a-z0-9\-]+:[0-9]{12}:(namespace\/|namespace:)[a-z0-9\-]+$",
            r"^[a-zA-Z][a-zA-Z0-9]*(-[a-zA-Z0-9]+)*$",
            r"^[a-z0-9_-]*[a-z]+[a-z0-9_-]*$",
            r"^[\w+=,.@-]+$",
            r"^.*$",
        ] {
            assert_eq!(
                published(declared),
                declared,
                "case {declared:?}: expected the model's text quoted verbatim, got {:?}",
                published(declared)
            );
        }
    }

    /// The one shape whose published expression the model copy has fallen behind: the account
    /// field is published as twelve digits, and nothing else about the grammar moves.
    #[test]
    fn the_inbound_integration_arn_is_published_with_a_twelve_digit_account() {
        let quoted = published(INBOUND_INTEGRATION_ARN_DECLARED);
        assert_eq!(
            quoted, INBOUND_INTEGRATION_ARN_PUBLISHED,
            "expected the published expression {INBOUND_INTEGRATION_ARN_PUBLISHED:?}, got \
             {quoted:?}"
        );
        assert_eq!(
            quoted,
            INBOUND_INTEGRATION_ARN_DECLARED.replace("[0-9]*", "[0-9]{12}"),
            "expected the account field alone to differ from the declared text, got {quoted:?}"
        );
        // Still a whole-value expression: this API publishes the pair.
        assert!(
            quoted.starts_with('^') && quoted.ends_with('$'),
            "expected the published expression to keep the whole-value pair, got {quoted:?}"
        );
    }

    /// The published account field states the class this service actually holds an
    /// integration ARN to, so the quoted expression is a grammar the service applies rather
    /// than one it only prints.
    #[test]
    fn the_published_account_field_is_the_one_the_service_applies() {
        // (case, ARN, whether this service resolves it)
        for (case, arn, resolves) in [
            (
                "a twelve-digit account field",
                "arn:aws:redshift:us-west-2:123456789012:integration:3f6c2a1e-9b4d-4e7a-8c15-0d2b7e9a6f41",
                true,
            ),
            (
                "an eleven-digit account field",
                "arn:aws:redshift:us-west-2:12345678901:integration:3f6c2a1e-9b4d-4e7a-8c15-0d2b7e9a6f41",
                false,
            ),
            (
                "a thirteen-digit account field",
                "arn:aws:redshift:us-west-2:1234567890123:integration:3f6c2a1e-9b4d-4e7a-8c15-0d2b7e9a6f41",
                false,
            ),
        ] {
            assert_eq!(
                crate::state::integration_arn_syntax_holds(arn),
                resolves,
                "case {case:?}: expected the service to {} {arn:?}",
                if resolves { "resolve" } else { "refuse" }
            );
        }
    }
}
