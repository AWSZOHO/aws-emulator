// SPDX-License-Identifier: CC0-1.0

//! The characters a Config RULE NAME is written with, and how Config refuses a value at a
//! member carrying one that is written with anything else.
//!
//! The model gives the rule-name shape a PLACEHOLDER pattern
//! (`smithy_query(query="shape", shape="ConfigRuleName")` gives `@length(1, 128)` and
//! `@pattern("\\S")`), which says only that the value holds a non-whitespace character and
//! so states no character rule at all. The rule the service really applies is narrower —
//! a rule name is one unbroken run of the characters below — and it is applied to the
//! value a request names a rule BY, BEFORE that rule is looked up: a value no rule name
//! can be written with names no rule the caller could create either, so it is a malformed
//! request rather than a rule this account does not hold.
//!
//! The refusal is the same request-validation refusal the protocol boundary answers a
//! broken `@pattern` with — AWS's envelope over one clause naming the member, quoting the
//! value and advertising the expression — so a caller cannot tell from the answer WHICH
//! layer judged the name. The expression it advertises is
//! [`CONFIG_RULE_NAME_EXPRESSION`], the one the refusal seam in `crate::service` states
//! for the same shape at the boundary, held here so the two layers cannot drift.

use ::aws_smithy_schema_server::constraints::path;
use ::smithy_server_runtime::{Violation, ViolationKind};

/// The model's own name for the member a request names ONE Config rule by
/// (`smithy_query(query="operation",
/// operation="DeleteConfigRule,GetCustomRulePolicy,PutExternalEvaluation")`: every one of
/// them declares it as `ConfigRuleName`).
const CONFIG_RULE_NAME_MEMBER: &str = "ConfigRuleName";

/// The expression Config ADVERTISES a Config rule name has to satisfy: the characters a
/// rule name may be written with.
///
/// A refusal's job is to tell the caller what to send instead, so the expression a clause
/// quotes has to be the rule the service really applies — the model's placeholder would
/// tell a caller that any non-whitespace name is acceptable, and the retry it built from
/// that would be refused again. RECORDED behaviour quotes this expression for a member
/// carrying a rule name.
pub const CONFIG_RULE_NAME_EXPRESSION: &str = "[A-Za-z0-9_-]+";

/// Whether `name` is written the way a Config rule name is written: one unbroken,
/// non-empty run of the characters [`CONFIG_RULE_NAME_EXPRESSION`] admits — the ASCII
/// letters and digits, the underscore and the hyphen.
///
/// The expression is matched by this reading of it rather than by a compiled regular
/// expression: it is a character class over a whole value, so "every character is one of
/// these, and there is at least one" IS the expression, and no pattern has to be compiled
/// per request to say so.
pub fn is_config_rule_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_' || character == '-')
}

/// The refusal a member carrying a Config rule name answers `name` with, or `None` when
/// `name` is one a rule may be written with ([`is_config_rule_name`]).
///
/// AWS's envelope over ONE clause: the value the request carried, the member it carried it
/// at — the lowerCamel path the protocol boundary reports that member by
/// ([`path::member`]) — and the expression the value had to satisfy. Both the clause and
/// the envelope are rendered by the framework and `services/common`, the two places that
/// own that wording, so this refusal reads exactly like the boundary's refusal of the same
/// member.
///
/// The quoted value is the one the caller sent, VERBATIM, padding and all: that quoted
/// text is the only place the refusal reports the rejected input back. It is bounded by
/// the model rather than by the request — the member's own `@length` maximum is checked at
/// the boundary, so a value this long reaches no handler.
pub fn config_rule_name_refusal(name: &str) -> Option<String> {
    if is_config_rule_name(name) {
        return None;
    }
    let clause = Violation {
        path: path::member(CONFIG_RULE_NAME_MEMBER),
        kind: ViolationKind::Pattern(CONFIG_RULE_NAME_EXPRESSION.to_string()),
        value: Some(name.to_string()),
        sensitive: false,
    }
    .message();
    ::service_common::validation_message::envelope_over(&[clause])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A rule name is one unbroken run of letters, digits, underscores and hyphens;
    /// every other value is refused, however it misses.
    #[test]
    fn a_rule_name_is_written_with_the_characters_config_admits() {
        // Admitted rows differ along WHICH of the admitted characters they are written
        // with: letters alone, both cases, digits, the underscore, the hyphen, a run of
        // all of them, and the longest name the member's own `@length` admits (128).
        let longest = "x".repeat(128);
        for value in [
            "rule",
            "Rule",
            "RULE1",
            "s3-bucket-versioning-enabled",
            "rule_with_underscores",
            "0",
            "a-b_c-1",
            longest.as_str(),
        ] {
            assert!(
                is_config_rule_name(value),
                "case {value:?}: expected a well-formed rule name"
            );
            let refusal = config_rule_name_refusal(value);
            assert!(
                refusal.is_none(),
                "case {value:?}: a well-formed rule name is not refused, got {refusal:?}"
            );
        }

        // Refused rows differ along HOW the value is no rule name: an embedded space,
        // leading and trailing padding, a dot, other punctuation, a slash, a non-ASCII
        // letter, and the empty value.
        for value in [
            "my rule",
            " rule",
            "rule ",
            "  rule  ",
            "norule.dotted",
            "rule:one",
            "rule/one",
            "règle",
            "",
        ] {
            assert!(
                !is_config_rule_name(value),
                "case {value:?}: expected no rule name"
            );
            let refusal = config_rule_name_refusal(value)
                .unwrap_or_else(|| panic!("case {value:?}: expected a refusal"));
            assert_eq!(
                refusal,
                format!(
                    "1 validation error detected: Value '{value}' at 'configRuleName' failed \
                     to satisfy constraint: Member must satisfy regular expression pattern: \
                     {CONFIG_RULE_NAME_EXPRESSION}"
                ),
                "case {value:?}: expected AWS's envelope over the one clause, got {refusal:?}"
            );
        }
    }

    /// The clause names the member by the lowerCamel path the boundary reports, read off
    /// the model's own member name rather than spelled a second time.
    #[test]
    fn the_clause_names_the_member_the_boundary_reports() {
        assert_eq!(
            path::member(CONFIG_RULE_NAME_MEMBER),
            "configRuleName",
            "expected the lowerCamel path spelling of {CONFIG_RULE_NAME_MEMBER:?}"
        );
    }
}
