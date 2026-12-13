// SPDX-License-Identifier: CC0-1.0

//! The SCALAR FUNCTIONS a SQL statement calls, each computed over the ONE row it is evaluated
//! against — as opposed to an aggregate, which is computed over a whole group of rows
//! ([`super::read_aggregate`]).
//!
//! [`SCALAR_FUNCTIONS`] is the catalogue, and every name in it is EVALUATED here: a SQL dialect
//! defines a function so that a statement can compute with it, so a call this service accepts
//! computes the value that function is defined to compute rather than nothing. A name the
//! catalogue does not carry, and a call given a number of arguments its function does not take,
//! is REFUSED where the statement is planned ([`super::check_expression`]) — a statement this
//! service did not run is reported as the execution that produced nothing, never answered with
//! rows computed without the call.
//!
//! The PATTERN of a `regexp_…` call is a regular expression, so a call whose pattern is written
//! as a literal is compiled while the statement is planned: a statement carrying a pattern that
//! is no regular expression cannot run, and one whose patterns all compile runs
//! ([`literal_pattern_failure`]). A pattern a statement reads out of a ROW instead is compiled
//! for the match it is needed for, through the run's own pattern cache, and text that is no
//! regular expression matches nothing.
//!
//! WHAT BOUNDS IT: a call is one node of an expression tree that is itself bounded in depth
//! ([`crate::state::insights::MAX_EXPRESSION_DEPTH`]), every argument's evaluation spends a step
//! of the run's budget, and the text a call COMPUTES is held to the ceiling every computed value
//! of a run is held to ([`crate::state::insights::MAX_VALUE_BYTES`], asked of the budget before
//! the value is built).

use super::{Evaluation, Expr, ExecutionFailure, FunctionArg, FunctionArgExpr, FunctionArguments};
use crate::state::insights::expression::Value;

/// The scalar functions a SQL statement may call, lowercased the way a call's name is matched,
/// each with how many arguments it takes (the fewest and the most).
///
/// Source: the function groups the CloudWatch Logs SQL dialect publishes — the conditional and
/// string functions, the pattern-matching (`regexp_…`) functions and the mathematical
/// functions — each computed below by the rule its own entry states.
const SCALAR_FUNCTIONS: [(&str, usize, usize); 31] = [
    // Conditional.
    ("coalesce", 1, MANY),
    ("nullif", 2, 2),
    // Strings.
    ("length", 1, 1),
    ("char_length", 1, 1),
    ("character_length", 1, 1),
    ("lower", 1, 1),
    ("upper", 1, 1),
    ("trim", 1, 2),
    ("ltrim", 1, 2),
    ("rtrim", 1, 2),
    ("substring", 2, 3),
    ("substr", 2, 3),
    ("concat", 1, MANY),
    ("replace", 2, 3),
    ("strpos", 2, 2),
    ("split_part", 3, 3),
    ("reverse", 1, 1),
    ("left", 2, 2),
    ("right", 2, 2),
    // Pattern matching.
    (REGEXP_LIKE, 2, 2),
    (REGEXP_COUNT, 2, 2),
    (REGEXP_INSTR, 2, 2),
    (REGEXP_SUBSTR, 2, 2),
    (REGEXP_REPLACE, 2, 3),
    // Mathematical.
    ("abs", 1, 1),
    ("ceil", 1, 1),
    ("ceiling", 1, 1),
    ("floor", 1, 1),
    ("round", 1, 2),
    ("sqrt", 1, 1),
    ("ln", 1, 1),
];

/// What the arity of a function that takes any number of operands is written as.
const MANY: usize = usize::MAX;

/// "regexp_like — returns true when the string matches the pattern."
const REGEXP_LIKE: &str = "regexp_like";

/// "regexp_count — the number of times the pattern occurs in the string."
const REGEXP_COUNT: &str = "regexp_count";

/// "regexp_instr — the position in the string at which the pattern first occurs."
const REGEXP_INSTR: &str = "regexp_instr";

/// "regexp_substr — the substring of the string that the pattern first matches."
const REGEXP_SUBSTR: &str = "regexp_substr";

/// "regexp_replace — the string with every occurrence of the pattern replaced."
const REGEXP_REPLACE: &str = "regexp_replace";

/// Which operand of a `regexp_…` call carries the pattern: the second, every one of them taking
/// the subject first.
const PATTERN_OPERAND: usize = 1;

/// The catalogue entries whose CALL SYNTAX the parse reads as a node of its own, named here so
/// the evaluation of such a node computes the very function the dialect defines.
pub(super) const SUBSTRING: &str = "substring";
/// See [`SUBSTRING`].
pub(super) const TRIM: &str = "trim";
/// See [`SUBSTRING`].
pub(super) const LEFT_TRIM: &str = "ltrim";
/// See [`SUBSTRING`].
pub(super) const RIGHT_TRIM: &str = "rtrim";
/// See [`SUBSTRING`].
pub(super) const STRING_POSITION: &str = "strpos";
/// See [`SUBSTRING`].
pub(super) const CEILING: &str = "ceil";
/// See [`SUBSTRING`].
pub(super) const FLOOR: &str = "floor";

/// One call to a scalar function: its name, lowercased, and the expressions its arguments are.
#[derive(Debug, Clone)]
pub(super) struct Call {
    /// The function's name, lowercased the way the catalogue spells it.
    pub name: String,
    /// The arguments, in the order the call writes them.
    pub args: Vec<Expr>,
}

/// The scalar function `expression` calls, if it calls one this dialect defines.
///
/// A call carrying a clause this evaluation does not compute — a window (`OVER`), a `FILTER`, a
/// `WITHIN GROUP`, a null treatment, a parameter list, a named or wildcard argument — is
/// refused rather than ignored, because ignoring it would answer a plausible wrong value. A
/// name the catalogue does not carry is no call of this dialect, which the caller refuses.
pub(super) fn read_call(expression: &Expr) -> Result<Option<Call>, ExecutionFailure> {
    let Expr::Function(function) = expression else {
        return Ok(None);
    };
    let name = function
        .name
        .0
        .iter()
        .map(|part| part.to_string())
        .collect::<Vec<String>>()
        .join(".")
        .to_lowercase();
    let Some((_, fewest, most)) = SCALAR_FUNCTIONS
        .iter()
        .find(|(known, _, _)| *known == name.as_str())
    else {
        return Ok(None);
    };
    if function.over.is_some()
        || function.filter.is_some()
        || !function.within_group.is_empty()
        || function.null_treatment.is_some()
        || !matches!(function.parameters, FunctionArguments::None)
    {
        return Err(ExecutionFailure::new(format!(
            "the function {name} carries a clause that has no execution in this service"
        )));
    }
    let mut args: Vec<Expr> = Vec::new();
    if let FunctionArguments::List(arguments) = &function.args {
        if !arguments.clauses.is_empty() || arguments.duplicate_treatment.is_some() {
            return Err(ExecutionFailure::new(format!(
                "the function {name} carries a clause that has no execution in this service"
            )));
        }
        for argument in &arguments.args {
            match argument {
                FunctionArg::Unnamed(FunctionArgExpr::Expr(inner)) => args.push(inner.clone()),
                _ => {
                    return Err(ExecutionFailure::new(format!(
                        "the function {name} takes the arguments it is defined for"
                    )))
                }
            }
        }
    }
    // A call given a number of arguments its function does not take computes nothing, so the
    // statement cannot run — the rule the pipeline languages hold a call to as well.
    if args.len() < *fewest || args.len() > *most {
        return Err(ExecutionFailure::new(match (*fewest, *most) {
            (fewest, MANY) => format!("the function {name} takes at least {fewest} arguments"),
            (fewest, most) if fewest == most => {
                format!("the function {name} takes {fewest} arguments")
            }
            (fewest, most) => format!("the function {name} takes {fewest} to {most} arguments"),
        }));
    }
    Ok(Some(Call { name, args }))
}

/// The failure a call whose PATTERN is a literal that is no regular expression cannot run
/// with, and `None` for every other call — one that writes no pattern, and one whose pattern it
/// reads out of a row.
///
/// This is what makes a statement carrying an invalid pattern end as the execution that
/// produced nothing while its well-formed twin runs: the pattern is compiled once, where the
/// statement is planned, rather than per row.
pub(super) fn literal_pattern_failure(call: &Call) -> Option<ExecutionFailure> {
    if !call.name.starts_with("regexp_") {
        return None;
    }
    pattern_expression_failure(call.args.get(PATTERN_OPERAND)?)
}

/// The failure a pattern operand that is a LITERAL and is no regular expression cannot run
/// with, and `None` for an operand a statement reads out of a row — whose text is the caller's
/// data rather than the statement, so it is compiled where it is matched.
pub(super) fn pattern_expression_failure(pattern: &Expr) -> Option<ExecutionFailure> {
    let pattern = match super::literal(pattern)? {
        Value::Text(text) => text,
        _ => return None,
    };
    compile_pattern(&pattern).is_none().then(|| {
        ExecutionFailure::new(format!(
            "{pattern} is not a regular expression this service can match with"
        ))
    })
}

/// Compile one caller-written regular expression, under the ceiling every pattern of this
/// service is compiled under. `None` for text that is no regular expression, which matches
/// nothing.
///
/// A match asked without regard to case is the same question of a pattern the expression itself
/// opens with the flag for, which is why this takes no flag of its own.
pub(super) fn compile_pattern(pattern: &str) -> Option<::regex::Regex> {
    ::regex::RegexBuilder::new(pattern)
        .size_limit(super::MAX_COMPILED_PATTERN_BYTES)
        .build()
        .ok()
}

/// Evaluate one scalar function call over the values its arguments produced.
///
/// A function reads its arguments as the values they evaluate to, so an argument the row carries
/// no value for reads as the empty text a string function reads and as no number an arithmetic
/// one does — and a function whose operand is no number, or whose definition answers nothing for
/// what it was given, answers nothing rather than a value of its own making.
pub(super) fn call(name: &str, values: &[Value], evaluation: &Evaluation<'_>) -> Value {
    let value = |index: usize| values.get(index).cloned().unwrap_or(Value::Null);
    let text = |index: usize| value(index).rendered();
    let number = |index: usize| value(index).number();
    match name {
        // ---- Conditional ----
        // "coalesce — the first operand that is not null."
        "coalesce" => values
            .iter()
            .find(|value| !matches!(value, Value::Null))
            .cloned()
            .unwrap_or(Value::Null),
        // "nullif — null when the two operands are equal, and the first operand otherwise."
        "nullif" => {
            if crate::state::insights::expression::compare(&value(0), &value(1))
                == Some(std::cmp::Ordering::Equal)
            {
                Value::Null
            } else {
                value(0)
            }
        }
        // ---- Strings ----
        // "length — the length of the string in characters", which is what a character of the
        // text is.
        "length" | "char_length" | "character_length" => {
            Value::Number(text(0).chars().count() as f64)
        }
        "lower" => Value::Text(text(0).to_lowercase()),
        "upper" => Value::Text(text(0).to_uppercase()),
        // "trim / ltrim / rtrim — the string with white space removed from the ends. If a
        // second string is given, the characters in it are removed instead." Which END the
        // characters come off is the difference between the three spellings.
        "trim" | "ltrim" | "rtrim" => {
            let characters = text(1);
            let characters: Vec<char> = if values.len() > 1 {
                characters.chars().collect()
            } else {
                vec![' ', '\t', '\n', '\r']
            };
            let subject = text(0);
            let trimmed = match name {
                "ltrim" => subject.trim_start_matches(|character| characters.contains(&character)),
                "rtrim" => subject.trim_end_matches(|character| characters.contains(&character)),
                _ => subject.trim_matches(|character| characters.contains(&character)),
            };
            Value::Text(trimmed.to_string())
        }
        // "substring(string, start [, count]) — the part of the string that begins at the
        // start position", which SQL counts from ONE, "and runs to the end of the string or
        // for that many characters".
        "substring" | "substr" => {
            let Some(start) = number(1) else {
                return Value::Null;
            };
            let characters: Vec<char> = text(0).chars().collect();
            // A start at or before the first character begins at the first character, and the
            // characters before it still count against a length the call states.
            let start = start.trunc();
            let from = (start.max(1.0) as usize).saturating_sub(1);
            let dropped = (1.0 - start).max(0.0) as usize;
            let count = match (values.len() > 2, number(2)) {
                (true, Some(count)) => {
                    let count = count.trunc();
                    if count <= 0.0 {
                        return Value::Text(String::new());
                    }
                    Some((count as usize).saturating_sub(dropped))
                }
                (true, None) => return Value::Null,
                (false, _) => None,
            };
            let taken: String = characters
                .into_iter()
                .skip(from)
                .take(count.unwrap_or(usize::MAX))
                .collect();
            Value::Text(taken)
        }
        // "concat — the operands joined in the order they are written." The join is built ONE
        // operand at a time and asked of the budget before it is built, so a call that would
        // join more text than a computed value may carry computes nothing.
        "concat" => {
            let mut joined = String::new();
            for value in values {
                let piece = value.rendered();
                if !evaluation
                    .budget
                    .store(joined.len().saturating_add(piece.len()))
                {
                    return Value::Null;
                }
                joined.push_str(&piece);
            }
            Value::Text(joined)
        }
        // "replace(string, looked_for [, replacement]) — the string with every occurrence of
        // the second operand replaced by the third", and with those occurrences removed when
        // the call writes no replacement. The LITERAL text is matched rather than a pattern,
        // and the empty string occurs nowhere, so it substitutes nothing.
        "replace" => {
            let (subject, looked_for) = (text(0), text(1));
            if looked_for.is_empty() {
                return Value::Text(subject);
            }
            let replacement = if values.len() > 2 {
                text(2)
            } else {
                String::new()
            };
            // How long the result would be is computed from the operands' own lengths BEFORE
            // it is built, because the substitution is as many copies of the replacement as
            // there are occurrences.
            let occurrences = subject.matches(looked_for.as_str()).count();
            let grows_by = replacement.len().saturating_sub(looked_for.len());
            let projected = subject
                .len()
                .saturating_add(occurrences.saturating_mul(grows_by));
            if !evaluation.budget.store(projected) {
                return Value::Null;
            }
            Value::Text(subject.replace(looked_for.as_str(), &replacement))
        }
        // "strpos — the position of the first occurrence of the second string in the first",
        // counted from one, and zero for text that occurs nowhere.
        "strpos" => Value::Number(character_position(&text(0), &text(1)) as f64),
        // "split_part(string, delimiter, position) — the part of the string at that position
        // when it is split on the delimiter", counted from one; a position past the parts
        // answers the empty string, and the empty delimiter splits nothing.
        "split_part" => {
            let (subject, delimiter) = (text(0), text(1));
            let Some(position) = number(2) else {
                return Value::Null;
            };
            let position = position.trunc();
            // A position that is no whole position of the parts — before the first one, or no
            // number at all — names no part, and the empty delimiter splits nothing.
            if position.is_nan() || position < 1.0 || delimiter.is_empty() {
                return Value::Text(String::new());
            }
            let index = (position as usize).saturating_sub(1);
            Value::Text(
                subject
                    .split(delimiter.as_str())
                    .nth(index)
                    .unwrap_or_default()
                    .to_string(),
            )
        }
        "reverse" => Value::Text(text(0).chars().rev().collect()),
        // "left / right — the given number of characters from the start (the end) of the
        // string."
        "left" | "right" => {
            let Some(count) = number(1) else {
                return Value::Null;
            };
            let count = count.trunc();
            if count <= 0.0 {
                return Value::Text(String::new());
            }
            let characters: Vec<char> = text(0).chars().collect();
            let count = (count as usize).min(characters.len());
            let taken: String = match name {
                "left" => characters[..count].iter().collect(),
                _ => characters[characters.len() - count..].iter().collect(),
            };
            Value::Text(taken)
        }
        // ---- Pattern matching ----
        // "regexp_like — whether the pattern matches the string at all." Text that is no
        // regular expression matches nothing, whichever of these functions asked.
        REGEXP_LIKE => Value::Bool(
            evaluation
                .pattern(&text(PATTERN_OPERAND))
                .is_some_and(|pattern| pattern.is_match(&text(0))),
        ),
        REGEXP_COUNT => evaluation
            .pattern(&text(PATTERN_OPERAND))
            .map_or(Value::Null, |pattern| {
                Value::Number(pattern.find_iter(&text(0)).count() as f64)
            }),
        // The position is counted in CHARACTERS from one, the way every other string position
        // of this dialect is, and is zero for a pattern that occurs nowhere.
        REGEXP_INSTR => evaluation
            .pattern(&text(PATTERN_OPERAND))
            .map_or(Value::Null, |pattern| {
                let subject = text(0);
                Value::Number(pattern.find(&subject).map_or(0.0, |found| {
                    subject
                        .get(..found.start())
                        .unwrap_or_default()
                        .chars()
                        .count() as f64
                        + 1.0
                }))
            }),
        REGEXP_SUBSTR => evaluation
            .pattern(&text(PATTERN_OPERAND))
            .and_then(|pattern| {
                pattern
                    .find(&text(0))
                    .map(|found| found.as_str().to_string())
            })
            .map_or(Value::Null, Value::Text),
        // Every occurrence is replaced, and a call writing no replacement removes them. The
        // result is built from the matches themselves, so what it would COST is computed from
        // the operands and the number of occurrences — the substitution is as many copies of
        // the replacement as there are matches — and asked of the budget before anything is
        // built.
        REGEXP_REPLACE => {
            let replacement = if values.len() > 2 {
                text(2)
            } else {
                String::new()
            };
            let subject = text(0);
            let Some(pattern) = evaluation.pattern(&text(PATTERN_OPERAND)) else {
                return Value::Null;
            };
            let found: Vec<(usize, usize)> = pattern
                .find_iter(&subject)
                .map(|found| (found.start(), found.end()))
                .collect();
            let projected = subject
                .len()
                .saturating_add(found.len().saturating_mul(replacement.len()));
            if !evaluation.budget.store(projected) {
                return Value::Null;
            }
            let mut replaced = String::new();
            let mut read = 0usize;
            for (start, end) in found {
                replaced.push_str(subject.get(read..start).unwrap_or_default());
                replaced.push_str(&replacement);
                read = end;
            }
            replaced.push_str(subject.get(read..).unwrap_or_default());
            Value::Text(replaced)
        }
        // ---- Mathematical ----
        "abs" => number(0).map_or(Value::Null, |number| Value::Number(number.abs())),
        "ceil" | "ceiling" => number(0).map_or(Value::Null, |number| Value::Number(number.ceil())),
        "floor" => number(0).map_or(Value::Null, |number| Value::Number(number.floor())),
        // "round(number [, places]) — the number rounded to that many decimal places", and to
        // a whole number when the call states none.
        "round" => {
            let Some(subject) = number(0) else {
                return Value::Null;
            };
            let places = match (values.len() > 1, number(1)) {
                (true, Some(places)) => places.trunc().clamp(0.0, 15.0),
                (true, None) => return Value::Null,
                (false, _) => 0.0,
            };
            let scale = 10f64.powf(places);
            let rounded = (subject * scale).round() / scale;
            if rounded.is_finite() {
                Value::Number(rounded)
            } else {
                Value::Null
            }
        }
        // A square root is defined for no negative number and a logarithm for no number at or
        // below zero, so such an operand computes nothing rather than a value that is none.
        "sqrt" => number(0)
            .filter(|number| *number >= 0.0)
            .map_or(Value::Null, |number| Value::Number(number.sqrt())),
        "ln" => number(0)
            .filter(|number| *number > 0.0)
            .map_or(Value::Null, |number| Value::Number(number.ln())),
        // A name the catalogue does not carry never reaches here: the plan refuses the
        // statement that calls one ([`read_call`]).
        _ => Value::Null,
    }
}

/// The position of `looked_for` in `subject`, counted in CHARACTERS from one, and zero for text
/// that occurs nowhere.
fn character_position(subject: &str, looked_for: &str) -> usize {
    if looked_for.is_empty() {
        return 1;
    }
    subject
        .find(looked_for)
        .map_or(0, |found| {
            subject.get(..found).unwrap_or_default().chars().count() + 1
        })
}
