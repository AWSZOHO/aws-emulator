// SPDX-License-Identifier: CC0-1.0

//! The PromQL each rule of a rules file declares, PARSED before the file is stored.
//!
//! `RuleGroupsNamespaceData` is a blob, but what that blob IS is a Prometheus rule groups
//! file ([`crate::state::rules_file`]), and every rule of such a file carries an `expr`
//! that has to be a PromQL expression: a rule whose expression does not parse can never be
//! evaluated, so the write that would store it is refused rather than accepted. The reading
//! is the ONE reading of the file this crate already performs, and the parser is the ONE
//! parser it already evaluates a query with ([`crate::state::promql`], `promql-parser`), so
//! no second grammar of Prometheus's language lives here.
//!
//! What a refusal reports is the rule the author has to fix: where the file states its
//! expression, the group it belongs to, its position within that group, its own name, and
//! the reason the parser gave — see [`unparsable_rules_message`].
//!
//! What bounds the work: the file is read once, under the bounds that reading already
//! applies to a caller-supplied document (the parse events it follows and the groups and
//! rules it keeps, [`crate::state::rules_file`]), and each expression is parsed under the
//! size bound every reading of a caller's PromQL in this crate applies
//! ([`crate::state::promql::MAX_QUERY_BYTES`]) — so one request costs one pass over the
//! document it carries and nothing recurses over either.

use crate::state::rules_file::{self, Rule, RuleGroup};

/// The fixed text a refusal of a rules file opens with, and the bracket it closes with: the
/// faults are reported as the LIST they are, since one file may state more than one rule
/// that does not parse.
const INVALID_DATA_PREFIX: &str = "Invalid RuleGroupsNamespace data: [";
/// See [`INVALID_DATA_PREFIX`].
const INVALID_DATA_SUFFIX: &str = "]";

/// The `message` of the modelled `ValidationException` for a rules file one of whose rules
/// does not parse — `None` when every expression the file states is PromQL.
///
/// One entry per rule at fault, each naming where the file states the rule's expression
/// (line and column, both 1-based), the group's name, the rule's 1-based position within
/// that group, the rule's own `record`/`alert` name and the reason the parser reported for
/// the expression itself.
pub fn unparsable_rules_message(data: &[u8]) -> Option<String> {
    let faults: Vec<String> = rules_file::rule_groups(data)
        .iter()
        .flat_map(|group| {
            group
                .rules
                .iter()
                .enumerate()
                .filter_map(|(index, rule)| rule_fault(group, index, rule))
        })
        .collect();
    if faults.is_empty() {
        return None;
    }
    Some(format!(
        "{INVALID_DATA_PREFIX}{}{INVALID_DATA_SUFFIX}",
        faults.join(" ")
    ))
}

/// Both readings a caller-supplied rules file is judged by, taken in ONE pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RulesFileVerdict {
    /// Whether the file declares a rule group whose name, combined with the namespace's,
    /// exceeds the documented bound ([`crate::state::rule_group_name_bound_exceeded`]).
    pub name_bound_exceeded: bool,
    /// The refusal message for a rule whose PromQL does not parse, if the file states one
    /// ([`unparsable_rules_message`]).
    pub unparsable: Option<String>,
}

/// Read `data` as a rules file OFF the async worker, and answer the blob back beside what
/// the reading found.
///
/// Reading the document and parsing each rule's expression are proportional to what the
/// caller sent, so both run on the blocking pool — the worker keeps serving, and the
/// caller's `.await` is where a timeout or a cancellation of the request lands, exactly as
/// the data plane runs the same parser ([`crate::state::promql`]). The blob is handed back
/// rather than borrowed, so a handler stores the very bytes it was given without copying
/// them. `None` when the blocking task itself failed (it was cancelled, or the pool is
/// gone): nothing was read, so the caller stores nothing and answers its modelled server
/// error.
pub async fn read_off_thread(name: &str, data: Vec<u8>) -> Option<(Vec<u8>, RulesFileVerdict)> {
    let name = name.to_string();
    ::tokio::task::spawn_blocking(move || {
        let verdict = RulesFileVerdict {
            name_bound_exceeded: crate::state::rule_group_name_bound_exceeded(&name, &data),
            unparsable: unparsable_rules_message(&data),
        };
        (data, verdict)
    })
    .await
    .ok()
}

/// What the file got wrong at ONE rule, or `None` when that rule's expression parses.
///
/// `index` is the rule's position in its group, counted from zero, and is reported from
/// one — the way the file's author counts the rules they wrote.
fn rule_fault(group: &RuleGroup, index: usize, rule: &Rule) -> Option<String> {
    let reason = expression_fault(&rule.expression)?;
    let at = rule.expression_at;
    let position = index + 1;
    // The group's name and the rule's own are the author's text, so they are rendered
    // QUOTED and escaped rather than interpolated bare.
    Some(format!(
        "{}:{}: group {:?}, rule {position}, {:?}: could not parse expression: {reason}",
        at.line, at.column, group.name, rule.name,
    ))
}

/// Why `expression` is not PromQL, worded as Prometheus words a rule's expression fault:
/// the position the reading stopped at, inside the expression, and the reason the parser
/// gave for stopping there. `None` when the expression parses.
///
/// A rule that states NO expression is not judged here: there is nothing to parse, and what
/// a rules file missing a required field is refused for is a rule about the file's
/// structure rather than about its PromQL.
///
/// Neither is an expression past [`crate::state::promql::MAX_QUERY_BYTES`], the bound every
/// reading of a caller's PromQL in this crate applies before handing text to a parser. That
/// bound is THIS EMULATOR's, not a limit AWS publishes, so an expression past it is left
/// unjudged rather than refused for a limit the real service does not state — refusing a
/// document AWS stores would be a divergence of this reading's own making. Such a rule is
/// reported as one the ruler does not evaluate ([`crate::state::ruler`]), which is what a
/// reader of the Prometheus rules API sees for it.
fn expression_fault(expression: &str) -> Option<String> {
    if expression.is_empty() || expression.len() > crate::state::promql::MAX_QUERY_BYTES {
        return None;
    }
    let reason = ::promql_parser::parser::parse(expression).err()?;
    let (line, column) = stopped_at(expression);
    Some(format!("{line}:{column}: parse error: {reason}"))
}

/// The 1-based line and column of `expression` the reading stopped at.
///
/// The parser answers the REASON it stopped without a position of its own, so the position
/// is read off the expression itself: an expression the parser refuses has run out — an
/// unclosed parenthesis, brace or bracket, or a text that states no expression at all — so
/// the reading stopped one column past the last character it had to read, on the last line
/// that text occupies (a rules file may state an `expr` as a block scalar spanning several
/// lines, and the position is counted inside the expression, as Prometheus counts it).
/// Trailing blanks are not part of it.
///
/// What this does NOT establish: where the parser places a fault at an INTERIOR character
/// (an unexpected closing bracket, say) — the position reported is then the end of the
/// expression rather than that character, because the parser states no position to take it
/// from. Everything else about the sentence — its fixed text, the group, the rule, and the
/// parser's own reason — is exact.
fn stopped_at(expression: &str) -> (usize, usize) {
    let text = expression.trim_end();
    let line = text.lines().count().max(1);
    let column = text
        .lines()
        .next_back()
        .map_or(0, |last| last.chars().count())
        + 1;
    (line, column)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A rules file declaring one rule of `kind` whose expression is `expression`, written
    /// in the indentation a Prometheus rules file is written in — so the rule's expression
    /// sits on the file's fifth line, in its fifteenth column.
    fn one_rule(kind: &str, group: &str, name: &str, expression: &str) -> Vec<u8> {
        format!(
            "groups:\n  - name: {group}\n    rules:\n      - {kind}: {name}\n        expr: \
             {expression}\n"
        )
        .into_bytes()
    }

    /// The message [`one_rule`]'s file is refused with: its one rule is the first of its
    /// group, and the file states that rule's expression at line 5, column 15. `stopped_at`
    /// is the position INSIDE the expression, as `<line>:<column>`.
    fn fault(group: &str, name: &str, stopped_at: (usize, usize), reason: &str) -> String {
        let (line, column) = stopped_at;
        format!(
            "Invalid RuleGroupsNamespace data: [5:15: group {group:?}, rule 1, {name:?}: could \
             not parse expression: {line}:{column}: parse error: {reason}]"
        )
    }

    /// RULE: a rules file whose rules all parse is accepted, and one stating a rule whose
    /// PromQL does not parse is refused with the place the file states that expression, the
    /// group, the rule's position in it, its name and the reason the parser gave.
    ///
    /// The rows span what the rule generalises over: the kind of fault (a parenthesis, a
    /// brace and a bracket left open, and text that states no expression), the kind of rule
    /// (recording and alerting), the group and rule names the message carries, an
    /// expression that parses, and two blobs that state no rule at all.
    #[test]
    fn a_rule_whose_expression_does_not_parse_is_reported_where_the_file_states_it() {
        let rows: &[(&str, Vec<u8>, Option<String>)] = &[
            (
                "an unclosed left parenthesis",
                one_rule("record", "svc-recording", "svc:up:count", "count(up"),
                Some(fault(
                    "svc-recording",
                    "svc:up:count",
                    (1, 9),
                    "unclosed left parenthesis",
                )),
            ),
            (
                "an unclosed brace, an alerting rule",
                one_rule("alert", "svc-alerting", "ServiceDown", "up{job=\"api\""),
                Some(fault(
                    "svc-alerting",
                    "ServiceDown",
                    (1, 13),
                    "unexpected end of input inside braces",
                )),
            ),
            (
                "an unclosed bracket",
                one_rule("record", "svc-recording", "svc:rate", "rate(up[5m)"),
                Some(fault(
                    "svc-recording",
                    "svc:rate",
                    (1, 12),
                    "unexpected character inside brackets: ')'",
                )),
            ),
            (
                "text that is no expression",
                one_rule("record", "svc-recording", "svc:up", "'  '"),
                Some(fault(
                    "svc-recording",
                    "svc:up",
                    (1, 1),
                    "no expression found in input",
                )),
            ),
            (
                "an expression that parses",
                one_rule("record", "svc-recording", "svc:up:count", "count(up)"),
                None,
            ),
            (
                "a file stating no rule at all",
                b"groups: []\n".to_vec(),
                None,
            ),
            (
                "a blob that is no rules file",
                b"\x00\x01not a document".to_vec(),
                None,
            ),
        ];
        for (case, data, expected) in rows {
            let message = unparsable_rules_message(data);
            assert_eq!(
                &message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    /// RULE: the position the refusal reports is counted INSIDE the expression, so a rule
    /// that states its `expr` as a YAML block scalar spanning several lines is reported on
    /// the line of that expression the reading ran out on, not on the file's line.
    #[test]
    fn a_multi_line_expression_is_reported_on_its_own_line() {
        // `expr: |-` carries the two lines below it as the expression itself, so the
        // reading runs out on the expression's SECOND line, one column past its last
        // character.
        let data = b"groups:\n  - name: svc\n    rules:\n      - record: svc:ratio\n        \
                     expr: |-\n          sum(requests\n          / sum(requests)\n"
            .to_vec();
        let message = unparsable_rules_message(&data);
        assert_eq!(
            message.as_deref(),
            Some(
                "Invalid RuleGroupsNamespace data: [6:11: group \"svc\", rule 1, \"svc:ratio\": \
                 could not parse expression: 2:16: parse error: unclosed left parenthesis]"
            ),
            "the expression's own second line is where the reading ran out, got {message:?}"
        );
    }

    /// RULE: the rule REPORTED is the one at fault — its position inside its own group,
    /// counted from one, and the group it belongs to — whichever group and whichever rule
    /// of that group the file states it as.
    #[test]
    fn the_reported_group_and_rule_are_the_ones_at_fault() {
        let data = b"groups:\n  - name: first\n    rules:\n      - record: a\n        expr: up\n  \
                     - name: second\n    rules:\n      - record: b\n        expr: up\n      - \
                     alert: C\n        expr: sum(up\n"
            .to_vec();
        let message = unparsable_rules_message(&data);
        assert_eq!(
            message.as_deref(),
            Some(
                "Invalid RuleGroupsNamespace data: [11:15: group \"second\", rule 2, \"C\": could \
                 not parse expression: 1:7: parse error: unclosed left parenthesis]"
            ),
            "the second rule of the second group is the one at fault, got {message:?}"
        );
    }
}
