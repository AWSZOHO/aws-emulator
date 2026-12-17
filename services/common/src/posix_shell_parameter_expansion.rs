// SPDX-License-Identifier: CC0-1.0

//! The parameter expansions a bounded shell session COMPUTES from the value a parameter holds —
//! a variable, a positional parameter or a special one: the LENGTH of that value, and the value
//! with a PREFIX or a SUFFIX matching a shell pattern removed.
//!
//! # Why they belong to a session at all
//!
//! A program written for a machine reads a value out of what one of its commands wrote, and the
//! shell's own way of doing that is the expansion: a script that collected a marker beside the
//! text it wanted (`VALUE=${ANSWERED%MARKER*}`) names the value it came for, and a script that
//! reports how long an answer was (`${#TOKEN}`) names that. An expansion a session does not
//! perform is not a value that comes out slightly different — the command carrying it does not
//! run at all ([`crate::posix_shell_session`] fails closed), so the variable it would have
//! assigned stays unset and every later line reads the empty string. That is why these forms
//! are PERFORMED rather than refused: a program's own arithmetic over its text is the whole of
//! what it was written to do.
//!
//! # What is read here
//!
//! One form of the POSIX "Parameter Expansion" set each, computed from the value the session
//! holds and from nothing else:
//!
//! * `${#parameter}` — "the length in characters of the value of parameter shall be
//!   substituted";
//! * `${parameter%word}` and `${parameter%%word}` — "remove smallest/largest suffix pattern":
//!   "the smallest (largest) portion of the suffix matched by the pattern deleted";
//! * `${parameter#word}` and `${parameter##word}` — "remove smallest/largest prefix pattern",
//!   the same reading from the other end.
//!
//! The pattern is compared with this workspace's ONE shell pattern match
//! ([`crate::posix_shell_session::case_pattern_matches`]), so a `case` clause and an expansion
//! cannot disagree about which text a pattern matches, and a pattern that match does not read is
//! an expansion this does not perform.
//!
//! Everything else fails closed, exactly as the session itself does: a pattern that carries an
//! expansion or a quote of its own is one this reading does not resolve (it would otherwise be
//! compared as the literal text it is not), an INDIRECT expansion is not read, and no other
//! expansion form is answered here. The two pattern forms fail closed on SIZE too, because what
//! one of them costs is the product of three things a caller chooses — the value's length, the
//! pattern's length and the comparisons between them — so all three are bounded
//! ([`MOST_MATCHED_VALUE_BYTES`], [`MOST_PATTERN_BYTES`], [`Steps`]). `None` is therefore "this
//! session does not perform that expansion", which is what makes the command carrying it a
//! command that did not run.

use ::brush_parser::word::{Parameter, ParameterExpr};

use crate::posix_shell_session::case_pattern_matches;

/// The characters that make a PATTERN one this reading does not resolve: a pattern naming an
/// expansion of its own (`$NAME`, a command substitution) or carrying a quote, neither of which
/// is resolved here — so comparing it would compare text the program did not write.
const UNREAD_PATTERN_CHARACTERS: &[char] = &['$', '`', '"', '\''];

/// How long a value and how long a pattern the two pattern forms are computed over, and how
/// many CHARACTER STEPS one of them may spend.
///
/// Removing a prefix or a suffix compares the pattern against every prefix or suffix of the
/// value, and ONE such comparison costs up to the product of the two lengths
/// ([`crate::iam_authorization::wildcard_match`], whose cost is bounded by that product) — so
/// what one expansion can cost is the product of THREE caller-chosen factors, and bounding one
/// of them bounds nothing.
///
/// All three are therefore bounded here, and the one that decides the cost is the STEP budget,
/// charged inside the comparison loop ([`Steps`]): a value or a pattern past its length, and a
/// comparison the budget no longer covers, is an expansion this reading does not perform — the
/// same closed failure a pattern it does not read answers with. The step ceiling is a few million
/// character steps, which is the work this process will spend on one expansion of a caller's
/// command line; a long value whose pattern matches at once (`${DOCUMENT%\}}` over a document,
/// `${LINE##*,}` over a line) costs a handful of steps and is performed, while a walk over
/// thousands of suffixes that matches none of them is not. The two LENGTHS are the outer ceiling
/// on the positions such a walk can visit at all: wide enough for any document a guest script
/// strips something off, and for any pattern it strips one with.
const MOST_MATCHED_VALUE_BYTES: usize = 64 * 1024;
const MOST_PATTERN_BYTES: usize = 256;
const MOST_MATCH_STEPS: usize = 4_000_000;

/// What one pattern form has left to spend on comparisons.
///
/// It is charged BEFORE each comparison, so the ceiling holds however many prefixes or suffixes
/// the value has and however the pattern is written: a form whose walk would run past it is one
/// this reading does not perform, rather than one this process keeps working on. The accounting
/// is in BYTES, which is at least the characters a comparison can step through.
struct Steps(usize);

impl Steps {
    /// The budget for one form over `value` and `pattern`, and `None` when either is longer than
    /// this reading computes over at all.
    fn of(value: &str, pattern: &str) -> Option<Self> {
        (value.len() <= MOST_MATCHED_VALUE_BYTES && pattern.len() <= MOST_PATTERN_BYTES)
            .then_some(Self(MOST_MATCH_STEPS))
    }

    /// Charge the comparison of `pattern` against `candidate`, and `None` once the budget no
    /// longer covers one.
    fn spend(&mut self, pattern: &str, candidate: &str) -> Option<()> {
        let cost = pattern.len().max(1).saturating_mul(candidate.len().max(1));
        self.0 = self.0.checked_sub(cost)?;
        Some(())
    }
}

/// What one parameter expansion COMPUTES from the value `value_of` answers for the PARAMETER it
/// names, and `None` for an expansion this reading does not perform.
///
/// `value_of` resolves a parameter in the session asking: "parameter: … a variable, … a
/// positional parameter or … a special parameter" (POSIX, Parameter Expansion) — every form here
/// is defined over a PARAMETER, so a program's `${1#*=}` reads the operand it was given exactly as
/// `${LINE#*=}` reads a variable. A parameter the session holds nothing for has no value, so the
/// length of it is zero and removing anything from it leaves the empty string — which is what a
/// shell substitutes for an unset parameter — and `None` is a parameter that session resolves
/// nothing for at all, which makes the expansion one it does not perform.
///
/// It is the ONE reading of these forms in this workspace: both of its shell sessions — the one
/// every service drives ([`crate::posix_shell_session`]) and the container shell of Amazon ECS —
/// resolve an expansion through it, so one program's `${VALUE%MARKER}` reads the same text
/// whichever session performs it.
pub fn computed<Value>(parameter: &ParameterExpr, value_of: Value) -> Option<String>
where
    Value: Fn(&Parameter) -> Option<String>,
{
    match parameter {
        // "${#parameter}: String Length. The length in characters of the value of parameter
        // shall be substituted." In CHARACTERS, not bytes, which is what a program counting a
        // token's length reads.
        ParameterExpr::ParameterLength {
            parameter,
            indirect: false,
        } => Some(value_of(parameter)?.chars().count().to_string()),
        // "${parameter%word}: Remove Smallest Suffix Pattern" and "${parameter%%word}: Remove
        // Largest Suffix Pattern".
        ParameterExpr::RemoveSmallestSuffixPattern {
            parameter,
            indirect: false,
            pattern,
        } => without_suffix(
            &value_of(parameter)?,
            readable(pattern.as_deref())?,
            false,
        ),
        ParameterExpr::RemoveLargestSuffixPattern {
            parameter,
            indirect: false,
            pattern,
        } => without_suffix(&value_of(parameter)?, readable(pattern.as_deref())?, true),
        // "${parameter#word}: Remove Smallest Prefix Pattern" and "${parameter##word}: Remove
        // Largest Prefix Pattern".
        ParameterExpr::RemoveSmallestPrefixPattern {
            parameter,
            indirect: false,
            pattern,
        } => without_prefix(
            &value_of(parameter)?,
            readable(pattern.as_deref())?,
            false,
        ),
        ParameterExpr::RemoveLargestPrefixPattern {
            parameter,
            indirect: false,
            pattern,
        } => without_prefix(&value_of(parameter)?, readable(pattern.as_deref())?, true),
        _ => None,
    }
}

/// `pattern` as this reading compares it, and `None` for one it does not resolve.
///
/// An expansion whose word names an expansion of its own, or carries a quote, is left to the
/// session's closed failure: the word arrives here as the program WROTE it, so resolving it
/// would mean reading those forms, and comparing it unresolved would compare text the program
/// did not write. An expansion naming no word at all (`${NAME%}`) carries the empty pattern,
/// which matches the empty prefix or suffix and therefore removes nothing.
fn readable(pattern: Option<&str>) -> Option<&str> {
    let pattern = pattern.unwrap_or_default();
    (!pattern.contains(UNREAD_PATTERN_CHARACTERS)).then_some(pattern)
}

/// `value` with the smallest — or, for `largest`, the largest — suffix matching `pattern`
/// removed, and `value` itself when no suffix of it matches: "if the pattern does not match a
/// suffix, the value shall be substituted".
///
/// Every suffix of the value is a comparison, taken shortest first for the smallest portion and
/// longest first for the largest, which is what makes the two forms differ for a pattern that
/// matches more than one. `None` when the pattern is one the comparison does not read, and when
/// the lengths or the comparisons run past what this reading computes over ([`Steps`]).
fn without_suffix(value: &str, pattern: &str, largest: bool) -> Option<String> {
    let mut steps = Steps::of(value, pattern)?;
    for at in splits(value, largest) {
        // Both halves are taken through the fallible form: the positions are the value's own
        // character boundaries, so neither can fall inside a character, and nothing here can
        // end the program for a value a caller chose.
        let (Some(before), Some(suffix)) = (value.get(..at), value.get(at..)) else {
            continue;
        };
        steps.spend(pattern, suffix)?;
        if case_pattern_matches(pattern, suffix)? {
            return Some(before.to_string());
        }
    }
    Some(value.to_string())
}

/// `value` with the smallest — or, for `largest`, the largest — prefix matching `pattern`
/// removed, on the same terms as [`without_suffix`].
fn without_prefix(value: &str, pattern: &str, largest: bool) -> Option<String> {
    let mut steps = Steps::of(value, pattern)?;
    for at in splits(value, !largest) {
        let (Some(prefix), Some(after)) = (value.get(..at), value.get(at..)) else {
            continue;
        };
        steps.spend(pattern, prefix)?;
        if case_pattern_matches(pattern, prefix)? {
            return Some(after.to_string());
        }
    }
    Some(value.to_string())
}

/// Every position `value` can be split at, from the END of it when `ascending` is false.
///
/// The positions are CHARACTER boundaries, the whole of the value and nothing at all included,
/// so the two ends are both candidates and no split can fall inside a character. Walked as an
/// ITERATOR rather than collected: a form that matches at once visits one position, so nothing
/// here holds a position per character of the value.
fn splits(value: &str, ascending: bool) -> Box<dyn Iterator<Item = usize> + '_> {
    if ascending {
        Box::new(
            value
                .char_indices()
                .map(|(at, _)| at)
                .chain(::std::iter::once(value.len())),
        )
    } else {
        Box::new(
            ::std::iter::once(value.len())
                .chain(value.char_indices().rev().map(|(at, _)| at)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A session holding three variables and two operands, which is the table every case below
    /// reads: a parameter it holds nothing for has no value (the empty string), and a parameter it
    /// resolves nothing for at all — a special one — has none.
    fn value_of(parameter: &Parameter) -> Option<String> {
        match parameter {
            Parameter::Named(name) => Some(
                match name.as_str() {
                    "ANSWERED" => "i-0123456789abcdef0__http200",
                    "PATH_LIKE" => "/tmp/one/two.tar.gz",
                    "WIDE" => "zürich",
                    _ => "",
                }
                .to_string(),
            ),
            // The operands such a session was invoked with, which every form here is defined
            // over as much as it is over a variable.
            Parameter::Positional(position) => Some(
                match position {
                    1 => "eth0=10.0.4.17",
                    2 => "/tmp/one/two.tar.gz",
                    _ => "",
                }
                .to_string(),
            ),
            Parameter::Special(_) => None,
            // An array element, which this reading's sessions hold no arrays for.
            _ => None,
        }
    }

    /// The expansion `written` spells, read by the grammar this workspace reads a word with.
    fn expansion(written: &str) -> ParameterExpr {
        let options = ::brush_parser::ParserOptions::default();
        let pieces = ::brush_parser::word::parse(written, &options)
            .unwrap_or_else(|error| panic!("case {written:?}: the word must parse: {error}"));
        pieces
            .into_iter()
            .find_map(|piece| match piece.piece {
                ::brush_parser::word::WordPiece::ParameterExpansion(parameter) => Some(parameter),
                _ => None,
            })
            .unwrap_or_else(|| panic!("case {written:?}: the word must carry one expansion"))
    }

    /// RULE: each form computes what POSIX defines it to compute, over the value the session
    /// holds for the PARAMETER it names — a variable, a positional parameter, or one it resolves
    /// nothing for. The rows differ along the form, which end it works from, how much of the
    /// value the pattern can match, whether it matches at all, and which kind of parameter the
    /// form names.
    #[test]
    fn each_form_computes_what_posix_defines_it_to() {
        // (case, the expansion as a program writes it, what it computes)
        let rows: [(&str, &str, &str); 16] = [
            (
                "the length of a value in characters",
                "${#ANSWERED}",
                "28",
            ),
            (
                "the length counts characters, not bytes",
                "${#WIDE}",
                "6",
            ),
            (
                "the length of a variable the session holds none of",
                "${#MISSING}",
                "0",
            ),
            (
                "the smallest suffix the pattern matches, removed",
                "${ANSWERED%__http*}",
                "i-0123456789abcdef0",
            ),
            (
                "a suffix pattern that matches nothing leaves the value",
                "${ANSWERED%nothing}",
                "i-0123456789abcdef0__http200",
            ),
            (
                "the smallest suffix of a dotted name",
                "${PATH_LIKE%.*}",
                "/tmp/one/two.tar",
            ),
            (
                "the largest suffix of the same name",
                "${PATH_LIKE%%.*}",
                "/tmp/one/two",
            ),
            (
                "the smallest prefix the pattern matches",
                "${PATH_LIKE#*/}",
                "tmp/one/two.tar.gz",
            ),
            (
                "the largest prefix the same pattern matches",
                "${PATH_LIKE##*/}",
                "two.tar.gz",
            ),
            (
                "a prefix pattern with no wildcard at all",
                "${PATH_LIKE#/tmp/}",
                "one/two.tar.gz",
            ),
            (
                "a prefix pattern that matches nothing leaves the value",
                "${PATH_LIKE#nothing}",
                "/tmp/one/two.tar.gz",
            ),
            (
                "an empty pattern removes nothing",
                "${PATH_LIKE%}",
                "/tmp/one/two.tar.gz",
            ),
            // The same forms over a POSITIONAL parameter, which is a parameter as much as a
            // variable is: a program reads a field out of the operand it was given exactly as it
            // reads one out of a variable.
            ("the length of an operand", "${#1}", "14"),
            (
                "the smallest prefix of an operand the pattern matches",
                "${1#*=}",
                "10.0.4.17",
            ),
            (
                "the largest suffix of an operand the pattern matches",
                "${2%%.*}",
                "/tmp/one/two",
            ),
            (
                "the length of an operand the program was not given",
                "${#9}",
                "0",
            ),
        ];
        for (case, written, expected) in rows {
            let computed = computed(&expansion(written), value_of);
            assert_eq!(
                computed.as_deref(),
                Some(expected),
                "case {case:?}: expected {written} to compute {expected:?}, got {computed:?}"
            );
        }
    }

    /// RULE, the other way round: a form this reading does not perform is answered by nothing,
    /// so the session's own closed failure stands.
    #[test]
    fn a_form_this_reading_does_not_perform_is_answered_by_nothing() {
        // (case, the expansion as a program writes it)
        let rows: [(&str, &str); 4] = [
            (
                "a pattern naming an expansion of its own",
                "${ANSWERED%$MARKER}",
            ),
            (
                "a pattern carrying a bracket expression",
                "${ANSWERED%[0-9]}",
            ),
            ("a substring, which is no form of this reading", "${ANSWERED:2:4}"),
            (
                // A parameter the session resolves nothing for leaves the form unperformed,
                // rather than computing over the empty string.
                "a special parameter the session resolves nothing for",
                "${#?}",
            ),
        ];
        for (case, written) in rows {
            let computed = computed(&expansion(written), value_of);
            assert!(
                computed.is_none(),
                "case {case:?}: expected {written} to be performed by nothing, got {computed:?}"
            );
        }
    }

    /// RULE: the ceiling on the two pattern forms binds every factor a caller chooses — the
    /// value's length, the pattern's length, and the comparisons between them — so a form whose
    /// walk would run past it is performed by nothing, while the forms a program really writes
    /// are performed however long the value is. The length form has no such ceiling, because it
    /// compares nothing.
    ///
    /// The rows differ along which factor is past its bound: none of them (a short value, and a
    /// value at the length bound whose pattern matches at once — the shape a script stripping a
    /// marker off a document writes), the value's length, the pattern's length, and the
    /// comparisons alone, which is the adversarial shape: both lengths admitted and the walk
    /// between them not, with a pattern that matches no suffix at all and one of many wildcards.
    #[test]
    fn a_pattern_form_past_the_ceiling_is_performed_by_nothing() {
        // (case, the value's length, the pattern as a program writes it, whether it is performed)
        let rows: [(&str, usize, String, bool); 6] = [
            (
                "a value and a pattern of the size a program writes",
                64,
                "x".to_string(),
                true,
            ),
            (
                "a value at the length bound whose pattern matches at once",
                MOST_MATCHED_VALUE_BYTES,
                "x".to_string(),
                true,
            ),
            (
                "a value one character past that bound",
                MOST_MATCHED_VALUE_BYTES + 1,
                "x".to_string(),
                false,
            ),
            (
                "a pattern one character past its own bound",
                64,
                "y".repeat(MOST_PATTERN_BYTES + 1),
                false,
            ),
            (
                "a walk over every suffix of the longest value, matching none",
                MOST_MATCHED_VALUE_BYTES,
                "y".to_string(),
                false,
            ),
            (
                "a pattern of many wildcards matching no suffix of the longest value",
                MOST_MATCHED_VALUE_BYTES,
                format!("{}y", "*".repeat(100)),
                false,
            ),
        ];
        for (case, length, pattern, performed) in rows {
            let held = "x".repeat(length);
            let value_of = |parameter: &Parameter| match parameter {
                Parameter::Named(name) if name == "LONG" => Some(held.clone()),
                _ => Some(String::new()),
            };
            let written = format!("${{LONG%{pattern}}}");
            let stripped = computed(&expansion(&written), value_of);
            assert_eq!(
                stripped.is_some(),
                performed,
                "case {case:?}: expected a suffix removal over {length} characters with a \
                 pattern of {} to be performed={performed}, got {stripped:?}",
                pattern.len()
            );
            let counted = computed(&expansion("${#LONG}"), value_of);
            assert_eq!(
                counted.as_deref(),
                Some(length.to_string().as_str()),
                "case {case:?}: expected the length form to count {length} characters, got \
                 {counted:?}"
            );
        }
    }
}
