// SPDX-License-Identifier: CC0-1.0

//! The language's PATTERN functions, over a matcher with a STEP BUDGET.
//!
//! A JSONata expression obtains a regular expression by writing one as a literal
//! (`/pattern/`), and hands it to one of the four functions the language defines a pattern
//! parameter on: `$contains`, `$match`, `$split` and `$replace`. The engine
//! ([`::jsonata_rs`]) compiles such a literal itself and matches it with a BACKTRACKING
//! matcher that carries no step budget, so one match of a caller-written pattern — the
//! classic nested repetition over a subject that nearly matches — runs for an unbounded
//! time inside a SINGLE interpreter step, which the engine's own wall clock (checked
//! between steps) and its arena clamp (on memory) both sit outside of.
//!
//! So the MATCH is made here instead, by a matcher that takes an explicit budget
//! ([`MATCH_BACKTRACK_LIMIT`]): every one of the four is reached through the reading
//! below, and a call whose pattern is a regular-expression value is computed here while a
//! call whose pattern is a plain string is handed on to the engine's own binding
//! unchanged. Nothing else in this engine consumes such a value — its own reading of a
//! call refuses one for every other parameter the library declares, and the language's
//! application operators refuse it as a function — so with these four replaced, no
//! caller-written pattern reaches the engine's matcher at all.
//!
//! What a match may spend is bounded in four directions, each ahead of the work:
//!
//! * the STEPS one match attempt takes ([`MATCH_BACKTRACK_LIMIT`]), after which the
//!   matcher reports the attempt rather than continuing;
//! * the WALL CLOCK the calling service gave the whole evaluation, checked between the
//!   attempts one call makes ([`DEADLINE`]), which is what bounds their product rather
//!   than each factor alone;
//! * HOW MANY matches one call reads, charged to the walk budget every function of this
//!   seam charges its reading of a caller's value to
//!   ([`super::library::MAX_WALKED_VALUES`]);
//! * the BYTES a replacement builds ([`MAX_BUILT_BYTES`]), since the result of `$replace`
//!   is the product of the subject's matches and the text each is replaced with, built on
//!   the global heap where the arena's clamp does not reach.
//!
//! The matcher is [`::fancy_regex`], which this workspace already evaluates expressions
//! with under a budget of exactly this kind, and the pattern it is given is the one the
//! caller wrote: read off the engine's own regular-expression value ([`written_pattern`],
//! [`flags`]), never built from anything else.
use std::time::Instant;

use ::jsonata_rs::{ArrayFlags, Error, FunctionContext, Result, Value};

use super::library::{answered, argument, walked, MAX_WALKED_VALUES};
use super::signature::{validated, written, Param, NUMBER, PATTERN, STRING, STRING_OR_PATTERN};

/// The steps ONE match attempt of a caller-written pattern may take.
///
/// EMULATOR bound, and the reason the match is made here: a backtracking matcher has no
/// linear-time guarantee, so the work one expression can buy is bounded rather than left
/// to the shape of a pattern the caller chose. It is the budget this crate already
/// evaluates a caller-reachable pattern under, stated once in
/// [`crate::unapplied_patterns::PATTERN_BACKTRACK_LIMIT`] and read from there, and a match
/// that exhausts it is reported as a match this emulator did not make rather than left to
/// spin.
const MATCH_BACKTRACK_LIMIT: usize = crate::unapplied_patterns::PATTERN_BACKTRACK_LIMIT;

// How many ATTEMPTS one call may make at that budget, as the instant the evaluation may
// run until.
//
// One attempt is bounded by the steps above; a call over a long subject makes one per
// position it advances through, so what bounds their PRODUCT is the wall clock the
// calling service gave the whole evaluation (`super::Expression::allowed_ms`). The
// engine checks that clock only BETWEEN interpreter steps and a native function is one
// step, so it is checked HERE as well, between attempts — the one place inside a step
// where a caller's own pattern decides how much work is left to do.
thread_local! {
    /// The instant the evaluation running on this thread may match until, set before it
    /// starts ([`until`]). A thread no evaluation is running on holds none.
    static DEADLINE: ::std::cell::Cell<Option<Instant>> = const { ::std::cell::Cell::new(None) };
}

/// Hold every match of the evaluation about to run on this thread to `deadline`.
///
/// Called by [`super::contained`] before the engine is handed the expression, on the
/// thread that evaluation runs on — one thread per expression, so the deadline belongs to
/// the expression being evaluated and to no other.
pub(super) fn until(deadline: Instant) {
    DEADLINE.with(|held| held.set(Some(deadline)));
}

/// Whether this evaluation has reached the instant it may match until.
fn past_deadline() -> bool {
    DEADLINE.with(|held| held.get()).is_some_and(|deadline| Instant::now() >= deadline)
}

/// The most bytes one `$replace` builds.
///
/// Its result is the product of how many matches the subject carries and how long the
/// text each is replaced with is, and the expression chooses both; it is built on the
/// GLOBAL heap, which the arena's allocation limit does not govern, so the product is held
/// here to the bytes of the largest document this seam evaluates over.
const MAX_BUILT_BYTES: usize = super::MAX_INPUT_BYTES;

/// Each function of the language that declares a PATTERN parameter: the name the language
/// calls it by, and the signature a call is read against.
///
/// Every one of them is reached through [`call`], so the reading of the call is the
/// language's own ([`validated`]) whatever kind the pattern is.
pub(super) const PATTERN_FUNCTIONS: &[(&str, &[Param])] = &[
    (CONTAINS_NAME, CONTAINS_SIGNATURE),
    (MATCH_NAME, MATCH_SIGNATURE),
    (SPLIT_NAME, SPLIT_SIGNATURE),
    (REPLACE_NAME, REPLACE_SIGNATURE),
];

/// The names the LANGUAGE calls each of them by, which is what a refusal names.
const CONTAINS_NAME: &str = "contains";
const MATCH_NAME: &str = "match";
const SPLIT_NAME: &str = "split";
const REPLACE_NAME: &str = "replace";

/// `$contains(str, pattern)`: the string the pattern is looked for in, which the call may
/// leave to the expression's context item, and the pattern — a string or a regular
/// expression.
const CONTAINS_SIGNATURE: &[Param] = &[
    Param::from_context(STRING),
    Param::required(STRING_OR_PATTERN),
];

/// `$match(str, pattern [, limit])`: the string, the pattern — which this function takes
/// only as a regular expression, as the language declares it — and how many matches at
/// most.
const MATCH_SIGNATURE: &[Param] = &[
    Param::from_context(STRING),
    Param::required(PATTERN),
    Param::optional(NUMBER),
];

/// `$split(str, separator [, limit])`: the string, the separator — a string or a regular
/// expression — and how many substrings at most.
const SPLIT_SIGNATURE: &[Param] = &[
    Param::from_context(STRING),
    Param::required(STRING_OR_PATTERN),
    Param::optional(NUMBER),
];

/// `$replace(str, pattern, replacement [, limit])`: the string the replacement is made in,
/// which the call may leave to the expression's context item; the pattern, a string or a
/// regular expression; the replacement, a string or a function the language applies; and
/// how many replacements at most.
const REPLACE_SIGNATURE: &[Param] = &[
    Param::from_context(STRING),
    Param::required(STRING_OR_PATTERN),
    Param::required(STRING_OR_PATTERN),
    Param::optional(NUMBER),
];

/// Which parameter of each of them holds what: the subject, the pattern, the replacement
/// `$replace` makes, and the limit the three that take one carry.
const SUBJECT: usize = 0;
const PATTERN_ARGUMENT: usize = 1;
const REPLACEMENT: usize = 2;
const MATCH_LIMIT: usize = 2;
const SPLIT_LIMIT: usize = 2;
const REPLACE_LIMIT: usize = 3;

/// The READING of a call to one of [`PATTERN_FUNCTIONS`], and then the match it asks for:
/// the function's own name, the engine's binding of it, and the arguments the wrapper
/// hands it.
///
/// A call whose pattern is a STRING is the engine's own to compute — nothing about it is
/// unbounded — so it is handed on with the arguments the reading aligned to the
/// parameters, exactly as every other reading in this seam hands on a call it does not
/// replace. A call whose pattern is a regular expression is computed here, over the
/// matcher this module bounds.
pub(super) fn call<'a>(
    context: FunctionContext<'a, '_>,
    args: &[&'a Value<'a>],
) -> Result<&'a Value<'a>> {
    let named = argument(args, 0);
    let native = argument(args, 1);
    if !named.is_string() || !native.is_function() {
        return Ok(Value::undefined());
    }
    let named = named.as_str();
    let name: &str = named.as_ref();
    let Some((_, params)) = PATTERN_FUNCTIONS.iter().find(|(known, _)| *known == name) else {
        return Ok(Value::undefined());
    };
    let handed = written(args.get(2..).unwrap_or_default());
    let Some(read) = validated(name, params, &context, handed)? else {
        return Ok(Value::undefined());
    };
    let pattern = argument(&read, PATTERN_ARGUMENT);
    if !is_pattern(pattern) {
        return context.evaluate_function(native, written(&read));
    }
    let subject = argument(&read, SUBJECT);
    if subject.is_undefined() {
        return Ok(Value::undefined());
    }
    let subject = subject.as_str();
    let text: &str = subject.as_ref();
    let matcher = compiled(&context, name, pattern)?;
    match name {
        CONTAINS_NAME => {
            let found = matcher
                .is_match(text)
                .map_err(|_| spent(&context, name, pattern))?;
            Ok(Value::bool(found))
        }
        MATCH_NAME => matched(&context, name, &matcher, text, limit(&context, name, &read, MATCH_LIMIT)?),
        SPLIT_NAME => split(&context, name, &matcher, text, limit(&context, name, &read, SPLIT_LIMIT)?),
        _ => replaced(
            &context,
            name,
            &matcher,
            text,
            argument(&read, REPLACEMENT),
            limit(&context, name, &read, REPLACE_LIMIT)?,
        ),
    }
}

/// `$match(str, pattern [, limit])`: "Applies the str string to the pattern regular
/// expression and returns an array of objects, with each object containing information
/// about each occurrence of a match within str."
///
/// Each object is the three members the language names: the text that matched, the INDEX
/// it was found at and the groups the pattern captured. The index is counted in the UTF-16
/// code units the language counts a string's positions in, so a character outside the
/// basic plane — written as a surrogate pair — advances it by two.
///
/// The result is a SEQUENCE, as the language's own implementation builds one, so a pattern
/// that matched once reads as that one object rather than as an array holding it.
fn matched<'a>(
    context: &FunctionContext<'a, '_>,
    name: &str,
    matcher: &::fancy_regex::Regex,
    text: &str,
    limit: Option<usize>,
) -> Result<&'a Value<'a>> {
    let found = Value::array(context.arena, ArrayFlags::SEQUENCE);
    let mut units = Units::new();
    for captured in occurrences(context, name, matcher, text, limit)? {
        found.push(occurrence(context, text, &captured, &mut units));
    }
    Ok(found)
}

/// ONE occurrence as the language words it: the text that matched, where it was found and
/// the groups captured inside it.
///
/// A group the match did not participate in is left OUT of the groups, which is what the
/// language's own array of captures holds for it — a value that is not there is no member
/// of an array.
fn occurrence<'a>(
    context: &FunctionContext<'a, '_>,
    text: &str,
    captured: &::fancy_regex::Captures<'_>,
    units: &mut Units,
) -> &'a Value<'a> {
    let whole = captured.get(0);
    let found = Value::object(context.arena);
    let (matched, at) = match whole {
        Some(whole) => (whole.as_str(), whole.start()),
        None => ("", 0),
    };
    found.insert(MATCHED_MEMBER, Value::string(context.arena, matched));
    found.insert(
        INDEX_MEMBER,
        Value::number(context.arena, units.at(text, at) as f64),
    );
    let groups = Value::array(context.arena, ArrayFlags::empty());
    for index in 1..captured.len() {
        if let Some(group) = captured.get(index) {
            groups.push(Value::string(context.arena, group.as_str()));
        }
    }
    found.insert(GROUPS_MEMBER, groups);
    found
}

/// The members one occurrence is written with.
const MATCHED_MEMBER: &str = "match";
const INDEX_MEMBER: &str = "index";
const GROUPS_MEMBER: &str = "groups";

/// `$split(str, separator [, limit])`: "Splits the str parameter into an array of
/// substrings. […] If separator is a regex, then it is matched against the string and the
/// substrings between the matches are returned."
///
/// `limit` is "the maximum number of substrings to include in the resultant array", so the
/// array is cut to it rather than the matching being stopped at it: the pieces after the
/// limit are the ones dropped.
fn split<'a>(
    context: &FunctionContext<'a, '_>,
    name: &str,
    matcher: &::fancy_regex::Regex,
    text: &str,
    limit: Option<usize>,
) -> Result<&'a Value<'a>> {
    let pieces = Value::array(context.arena, ArrayFlags::empty());
    let mut from = 0_usize;
    let mut taken = 0_usize;
    let mut keep = |piece: &str, taken: &mut usize| {
        if limit.is_none_or(|limit| *taken < limit) {
            pieces.push(Value::string(context.arena, piece));
            *taken += 1;
        }
    };
    for captured in occurrences(context, name, matcher, text, None)? {
        let Some(whole) = captured.get(0) else {
            continue;
        };
        keep(&text[from..whole.start()], &mut taken);
        from = whole.end();
    }
    keep(&text[from..], &mut taken);
    Ok(pieces)
}

/// `$replace(str, pattern, replacement [, limit])`: "Finds occurrences of pattern within
/// str and replaces them with replacement. […] If replacement is a string, it may contain
/// $<n> to refer to the nth group; if it is a function, it is called with the object the
/// match produced."
///
/// A pattern that matches a ZERO-LENGTH string is the one call the language refuses here
/// rather than answering: a replacement made at every position of the subject is not a
/// replacement of anything the pattern found ([`ZERO_LENGTH_MATCH`]).
fn replaced<'a>(
    context: &FunctionContext<'a, '_>,
    name: &str,
    matcher: &::fancy_regex::Regex,
    text: &str,
    replacement: &'a Value<'a>,
    limit: Option<usize>,
) -> Result<&'a Value<'a>> {
    let mut built = String::new();
    // What the deferrals this reading forces are charged to, which is what bounds a chain
    // of them ([`super::library::answered`]).
    let mut left = MAX_WALKED_VALUES;
    // What this call may still build, charged BEFORE each piece is written: every append is
    // sized by the subject or by the replacement the expression wrote, so the clamp has to
    // precede the allocation rather than report it afterwards.
    let mut allowance = MAX_BUILT_BYTES;
    let mut from = 0_usize;
    let mut units = Units::new();
    for captured in occurrences(context, name, matcher, text, limit)? {
        let Some(whole) = captured.get(0) else {
            continue;
        };
        if whole.as_str().is_empty() {
            super::worded(ZERO_LENGTH_MATCH.to_string());
            return Err(refused(context, name, PATTERN_ARGUMENT));
        }
        let between = text.get(from..whole.start()).unwrap_or_default();
        built_within(&mut built, between, &mut allowance)?;
        if replacement.is_function() {
            let occurrence = occurrence(context, text, &captured, &mut units);
            let computed = answered(context, replacement, &[occurrence], &mut left)?;
            if !computed.is_string() {
                super::worded(NON_STRING_REPLACEMENT.to_string());
                return Err(refused(context, name, REPLACEMENT + 1));
            }
            built_within(&mut built, computed.as_str().as_ref(), &mut allowance)?;
        } else if replacement.is_string() {
            substituted(
                &mut built,
                replacement.as_str().as_ref(),
                &captured,
                &mut allowance,
            )?;
        } else {
            super::worded(NON_STRING_REPLACEMENT.to_string());
            return Err(refused(context, name, REPLACEMENT + 1));
        }
        from = whole.end();
    }
    built_within(
        &mut built,
        text.get(from..).unwrap_or_default(),
        &mut allowance,
    )?;
    Ok(Value::string(context.arena, &built))
}

/// Write `piece` into `built`, charging its bytes to what the call may still build.
///
/// The charge PRECEDES the write, so the bytes a caller's own replacement asks for are
/// never allocated: a piece the allowance does not cover is reported as a result larger
/// than one of these readings builds.
fn built_within(built: &mut String, piece: &str, allowance: &mut usize) -> Result<()> {
    match allowance.checked_sub(piece.len()) {
        Some(left) => {
            *allowance = left;
            built.push_str(piece);
            Ok(())
        }
        None => Err(Error::U1001StackOverflow),
    }
}

/// What the language refuses a replacement over a pattern matching a zero-length string
/// with, and a replacement function answering something other than a string with — each a
/// code the engine's own error type has no variant of ([`super::worded`]).
const ZERO_LENGTH_MATCH: &str = "D1004: Regular expression matches zero length string";
const NON_STRING_REPLACEMENT: &str =
    "D3012: Attempted to replace a matched string with a non-string value";

/// `replacement` written into `built` with every `$<n>` resolved to the group the match
/// captured.
///
/// The language's own substitution: `$0` is the whole match, `$1` to `$99` are the groups
/// in order, `$$` is a literal `$`, and a reference to a group the pattern does not carry
/// — or did not participate in — writes nothing. Two digits are read where the pattern has
/// that many groups, so a `$1` written in front of a digit stays the first group.
///
/// Every piece is charged to `allowance` before it is written ([`built_within`]), because a
/// replacement naming one group many times writes one copy of the matched text per
/// reference and the expression chooses both numbers.
fn substituted(
    built: &mut String,
    replacement: &str,
    captured: &::fancy_regex::Captures<'_>,
    allowance: &mut usize,
) -> Result<()> {
    let groups = captured.len().saturating_sub(1);
    let written: Vec<char> = replacement.chars().collect();
    let mut at = 0_usize;
    while at < written.len() {
        if written[at] != GROUP_REFERENCE {
            built_within(built, &written[at].to_string(), allowance)?;
            at += 1;
            continue;
        }
        if written.get(at + 1) == Some(&GROUP_REFERENCE) {
            built_within(built, &GROUP_REFERENCE.to_string(), allowance)?;
            at += 2;
            continue;
        }
        // The digits of the reference: two where the pattern carries that many groups, one
        // otherwise, which is the reading the language makes of a reference written in
        // front of a digit.
        let digits: String = written[at + 1..]
            .iter()
            .take(2)
            .take_while(|written| written.is_ascii_digit())
            .collect();
        let read = match digits.len() {
            2 if digits.parse::<usize>().is_ok_and(|index| index > groups) => &digits[..1],
            _ => digits.as_str(),
        };
        let Ok(index) = read.parse::<usize>() else {
            built_within(built, &GROUP_REFERENCE.to_string(), allowance)?;
            at += 1;
            continue;
        };
        if let Some(group) = captured.get(index) {
            built_within(built, group.as_str(), allowance)?;
        }
        at += 1 + read.len();
    }
    Ok(())
}

/// What a group reference opens with.
const GROUP_REFERENCE: char = '$';

/// Every occurrence of `matcher` in `text`, at most `limit` of them.
///
/// The walk is bounded in both directions a caller chooses: each attempt costs the matcher
/// at most [`MATCH_BACKTRACK_LIMIT`] steps, and how many of them one call makes is charged
/// to the same walk budget every reading of a caller's value in this seam is charged to.
/// A ZERO-LENGTH match advances by one character, so a pattern that matches the empty
/// string is read once per position rather than for ever.
fn occurrences<'t>(
    context: &FunctionContext<'_, '_>,
    name: &str,
    matcher: &::fancy_regex::Regex,
    text: &'t str,
    limit: Option<usize>,
) -> Result<Vec<::fancy_regex::Captures<'t>>> {
    let mut found = Vec::new();
    let mut left = MAX_WALKED_VALUES;
    let mut at = 0_usize;
    while at <= text.len() && limit.is_none_or(|limit| found.len() < limit) {
        walked(&mut left)?;
        // The clock the calling service gave this evaluation, checked between the attempts
        // one call makes: one attempt is bounded by its own step budget, and this is what
        // bounds how many of them a caller's pattern and subject together ask for.
        if past_deadline() {
            return Err(spent_at(context, name));
        }
        let captured = matcher
            .captures_from_pos(text, at)
            .map_err(|_| spent_at(context, name))?;
        let Some(captured) = captured else {
            break;
        };
        let (from, to) = match captured.get(0) {
            Some(whole) => (whole.start(), whole.end()),
            None => break,
        };
        found.push(captured);
        at = match to > from {
            true => to,
            // A match of nothing: the next attempt starts one character further on, and
            // a match of nothing at the END of the subject is the last one there is.
            false => match text[to..].chars().next() {
                Some(character) => to + character.len_utf8(),
                None => break,
            },
        };
    }
    Ok(found)
}

/// How many positions of `text` up to the byte offset `at` are counted in the UTF-16 code
/// units the language counts a string's positions in.
///
/// Carried forward between the occurrences of one call rather than counted from the start
/// of the subject for each, since they are found in order: one call then reads the subject
/// once however many matches it carries.
#[derive(Debug)]
struct Units {
    /// The byte offset the count below reaches.
    at: usize,
    /// The code units up to that offset.
    counted: usize,
}

impl Units {
    /// The count at the start of a subject.
    fn new() -> Self {
        Self { at: 0, counted: 0 }
    }

    /// The units up to the byte offset `at`, which is at or after the last one counted.
    fn at(&mut self, text: &str, at: usize) -> usize {
        if at < self.at {
            return text.get(..at).unwrap_or("").encode_utf16().count();
        }
        self.counted += text
            .get(self.at..at)
            .unwrap_or("")
            .encode_utf16()
            .count();
        self.at = at;
        self.counted
    }
}

/// The `limit` parameter of a call, as the count it names, or `None` where the call wrote
/// none.
///
/// A limit the language takes as a count is held to being one: a NEGATIVE limit is no count
/// of matches, and each of the three functions that take one has a refusal of its own for
/// that ([`NEGATIVE_LIMITS`], a class of code the engine's own error type has no variant
/// of).
fn limit<'a>(
    context: &FunctionContext<'_, '_>,
    name: &str,
    read: &[&'a Value<'a>],
    at: usize,
) -> Result<Option<usize>> {
    let value = argument(read, at);
    if value.is_undefined() {
        return Ok(None);
    }
    let limit = value.as_f64();
    // A count is a whole, finite number: a negative one, a fraction of a match and a figure
    // that is no number at all each name no count of matches.
    if limit < 0.0 || !limit.is_finite() || limit.fract() != 0.0 {
        if let Some((_, account)) = NEGATIVE_LIMITS.iter().find(|(known, _)| *known == name) {
            super::worded((*account).to_string());
        }
        return Err(refused(context, name, at + 1));
    }
    Ok(Some(limit as usize))
}

/// What the language refuses a negative limit with, for each function that takes one.
const NEGATIVE_LIMITS: &[(&str, &str)] = &[
    (
        MATCH_NAME,
        "D3040: Third argument of match function must evaluate to a positive number",
    ),
    (
        SPLIT_NAME,
        "D3020: Third argument of split function must evaluate to a positive number",
    ),
    (
        REPLACE_NAME,
        "D3011: Fourth argument of replace function must evaluate to a positive number",
    ),
];

/// Whether `value` is a regular expression this engine built from a literal.
///
/// The engine holds one as a value of its own rather than as the function the language
/// makes of a regular expression, and exposes no reading of it: what identifies one is that
/// it is NONE of the kinds the language names. The question is asked that way round on
/// purpose — a value of a kind this engine holds that the language names none of is routed
/// to the matcher this module bounds rather than to the engine's own, and what it IS is
/// then answered by whether its own text compiles as a pattern at all ([`compiled`]), which
/// is the safe direction.
fn is_pattern<'a>(value: &'a Value<'a>) -> bool {
    !(value.is_undefined()
        || value.is_null()
        || value.is_bool()
        || value.is_number()
        || value.is_string()
        || value.is_array()
        || value.is_object()
        || value.is_function())
}

/// `pattern` compiled by the matcher this module bounds.
///
/// The expression is the one the CALLER wrote, read off the value the engine built from
/// the literal, with the flags that literal carries written in front of it as the matcher
/// takes them. A pattern this matcher does not compile is reported as a pattern this
/// emulator does not evaluate rather than answered for with a match it did not make.
fn compiled<'a>(
    context: &FunctionContext<'_, '_>,
    name: &str,
    pattern: &'a Value<'a>,
) -> Result<::fancy_regex::Regex> {
    let written = written_pattern(pattern);
    let flags = flags(pattern);
    let reading = match flags.is_empty() {
        true => rust_escapes(&written),
        false => format!("(?{flags}){}", rust_escapes(&written)),
    };
    ::fancy_regex::RegexBuilder::new(&reading)
        .backtrack_limit(MATCH_BACKTRACK_LIMIT)
        .build()
        .map_err(|_| {
            super::worded(format!(
                "'{written}' is a regular expression this emulator does not evaluate, so \
                 ${name} was not applied over it"
            ));
            refused(context, name, PATTERN_ARGUMENT)
        })
}

/// The PATTERN TEXT of a regular-expression value, as the caller wrote it.
///
/// The engine serializes such a value as its pattern between two quotes and escapes
/// nothing inside it, so the text is what those quotes enclose — a pattern writing a quote
/// of its own included, since only the outermost pair is the engine's.
fn written_pattern<'a>(value: &'a Value<'a>) -> String {
    let serialized = value.serialize(false);
    let written = serialized
        .strip_prefix(SERIALIZED_QUOTE)
        .and_then(|written| written.strip_suffix(SERIALIZED_QUOTE))
        .unwrap_or(&serialized);
    written.to_string()
}

/// The quotes that serialization writes the pattern between.
const SERIALIZED_QUOTE: char = '"';

/// The FLAGS a regular-expression literal carries, as the matcher writes them in front of
/// a pattern.
///
/// The engine exposes no reading of them either, so they are read off the same rendering
/// the value is identified by — from the COMPILED half of it, which is everything the
/// rendering writes before the pattern, so a pattern whose own text spells one of these
/// terms is not read as carrying the flag.
fn flags<'a>(value: &'a Value<'a>) -> String {
    let rendered = format!("{value:?}");
    let compiled = rendered
        .rsplit_once(PATTERN_FIELD)
        .map_or(rendered.as_str(), |(compiled, _)| compiled);
    let mut flags = String::new();
    for (written, flag) in FLAG_TERMS {
        if compiled.contains(written) {
            flags.push(*flag);
        }
    }
    flags
}

/// Where the rendering of a regular-expression value writes the pattern, which is what
/// ends the compiled half of it.
const PATTERN_FIELD: &str = ", pattern: ";

/// Each flag that rendering states, and the letter the matcher takes it as: the
/// case-insensitive match, the one whose anchors meet a line terminator, and the one whose
/// `.` matches one.
const FLAG_TERMS: &[(&str, char)] = &[
    ("icase: true", 'i'),
    ("multiline: true", 'm'),
    ("dot_all: true", 's'),
];

/// `pattern` with the escapes ECMA-262 admits and this matcher does not written as the
/// characters they stand for.
///
/// The language's literal is an ECMA-262 regular expression, which admits an escape of any
/// punctuation whether or not it means anything there — `\/` above all, since that is how
/// a literal writes the character that delimits it — while this matcher admits only the
/// escapes it defines. The scan keeps every other escape exactly as written, the escaped
/// backslash included, so no escape a pattern relies on is changed into something else.
fn rust_escapes(pattern: &str) -> String {
    let mut read = String::with_capacity(pattern.len());
    let mut written = pattern.chars();
    while let Some(character) = written.next() {
        if character != ESCAPE {
            read.push(character);
            continue;
        }
        match written.next() {
            Some(escaped) if UNNEEDED_ESCAPES.contains(&escaped) => read.push(escaped),
            Some(escaped) => {
                read.push(ESCAPE);
                read.push(escaped);
            }
            None => read.push(ESCAPE),
        }
    }
    read
}

/// What an escape opens with, and the characters an ECMA-262 expression may escape that
/// this matcher takes as themselves.
const ESCAPE: char = '\\';
const UNNEEDED_ESCAPES: &[char] = &['/'];

/// The refusal of a call at `position`, counted as the language counts arguments.
fn refused(context: &FunctionContext<'_, '_>, name: &str, position: usize) -> Error {
    Error::T0410ArgumentNotValid(context.char_index, position, name.to_string())
}

/// A match that spent the steps one attempt may take, as this emulator reports one: the
/// pattern was not matched, so nothing is answered for it.
fn spent<'a>(context: &FunctionContext<'_, '_>, name: &str, pattern: &'a Value<'a>) -> Error {
    super::worded(format!(
        "'{}' did not finish matching within the {MATCH_BACKTRACK_LIMIT} steps this emulator \
         matches a regular expression in, so ${name} was not applied over it",
        written_pattern(pattern)
    ));
    refused(context, name, PATTERN_ARGUMENT)
}

/// The same, for a match made while the pattern itself is no longer at hand, and for the
/// call that reached the instant this evaluation may match until.
fn spent_at(context: &FunctionContext<'_, '_>, name: &str) -> Error {
    super::worded(format!(
        "a regular expression of this expression did not finish matching within the \
         {MATCH_BACKTRACK_LIMIT} steps this emulator matches one in, or within the time this \
         evaluation was allowed, so ${name} was not applied over it"
    ));
    refused(context, name, PATTERN_ARGUMENT)
}

#[cfg(test)]
mod tests {
    use ::serde_json::{json, Value};

    use super::super::harness::over;
    use super::super::Refused;

    /// RULE: a function the language declares a pattern parameter on is EVALUATED over a
    /// regular-expression literal, computing what the language defines that function as.
    ///
    /// The rows span the four functions and the shapes a pattern is written in: a literal
    /// matching once, several times and not at all; a character class; a flag; an anchor; a
    /// captured group; the limit each of the three that take one carries; an empty subject
    /// and one written outside the basic plane. Every expected value is the one the
    /// language's own documentation of that function gives.
    #[test]
    fn a_pattern_function_is_evaluated_over_a_regular_expression() {
        // (case, the expression, the value it produces)
        let rows: [(&str, &str, Option<Value>); 21] = [
            ("$contains over a literal pattern", "$contains('abc', /b/)", Some(json!(true))),
            ("$contains over a pattern that is not there", "$contains('abc', /z/)", Some(json!(false))),
            ("$contains over any character at all", "$contains('abc', /./)", Some(json!(true))),
            ("$contains over an empty subject", "$contains('', /./)", Some(json!(false))),
            ("$contains over a character class", "$contains('a1c', /[0-9]/)", Some(json!(true))),
            (
                "$contains over a pattern written without regard to case",
                "$contains('ABC', /b/i)",
                Some(json!(true)),
            ),
            ("$contains over an anchor", "$contains('abc', /^a/)", Some(json!(true))),
            (
                "$contains over an anchor the subject does not meet",
                "$contains('abc', /^b/)",
                Some(json!(false)),
            ),
            (
                "$contains over a character outside the basic plane",
                "$contains('a\u{1F600}c', /\u{1F600}/)",
                Some(json!(true)),
            ),
            ("$contains over a string pattern, as before", "$contains('abc', 'b')", Some(json!(true))),
            ("$contains of nothing", "$contains(x.y, /b/)", None),
            (
                "$match, whose one occurrence reads as the occurrence",
                "$match('abc', /b/)",
                Some(json!({ "match": "b", "index": 1, "groups": [] })),
            ),
            (
                "$match over several occurrences, each at its own index",
                "$match('abcb', /b/).index",
                Some(json!([1, 3])),
            ),
            (
                "$match whose index counts the code units of the subject",
                "$match('a\u{1F600}b', /b/).index",
                Some(json!(3)),
            ),
            (
                "$match over a captured group",
                "$match('abc', /a(b)c/).groups",
                Some(json!(["b"])),
            ),
            (
                "$match held to the occurrences a limit admits",
                "$match('abcb', /b/, 1).index",
                Some(json!(1)),
            ),
            (
                "$split at a pattern",
                "$split('a1b2c', /[0-9]/)",
                Some(json!(["a", "b", "c"])),
            ),
            (
                "$split held to the substrings a limit admits",
                "$split('a1b2c', /[0-9]/, 2)",
                Some(json!(["a", "b"])),
            ),
            ("$replace at a pattern", "$replace('abc', /b/, 'x')", Some(json!("axc"))),
            (
                "$replace writing a captured group",
                "$replace('abc', /a(b)c/, '[$1]')",
                Some(json!("[b]")),
            ),
            (
                "$replace held to the replacements a limit admits",
                "$replace('abab', /a/, 'x', 1)",
                Some(json!("xbab")),
            ),
        ];

        let input = json!({ "word": "abc" });
        for (case, text, expected) in rows {
            let produced = over(text, &input);
            assert_eq!(
                produced.as_ref().ok(),
                Some(&expected),
                "case {case:?}: expected {expected:?} from {text:?}, got {produced:?}"
            );
        }
    }

    /// RULE: a call a function's own signature does not admit is REFUSED, whether its
    /// pattern is a regular expression or a string — the kind of the pattern is no part of
    /// what the signature admits.
    #[test]
    fn a_call_the_signature_does_not_admit_is_refused() {
        // (case, the expression)
        let rows: [(&str, &str); 6] = [
            ("$contains over a subject that is no string", "$contains(42, /b/)"),
            ("$contains over a subject that is an array", "$contains([1], /b/)"),
            ("$match over a pattern written as a string", "$match('abc', 'b')"),
            ("$match over a negative limit", "$match('abc', /b/, -1)"),
            ("$split over a negative limit", "$split('abc', /b/, -1)"),
            ("$replace over a negative limit", "$replace('abc', /b/, 'x', -1)"),
        ];
        let input = json!({});
        for (case, text) in rows {
            let produced = over(text, &input);
            assert!(
                matches!(produced, Err(Refused::Threw(_))),
                "case {case:?}: expected {text:?} to throw, got {produced:?}"
            );
        }
    }

    /// RULE: one match of a caller-written pattern is BOUNDED — by the matcher's own
    /// linear-time reading where the pattern admits one, and by an explicit step budget
    /// where it does not — so every expression using one ANSWERS.
    ///
    /// The first pattern is the classic nested repetition over a subject that nearly
    /// matches it, whose backtracking is exponential in the subject's length: an engine
    /// that backtracks it without a bound does not answer at all, which is the whole of
    /// what is asserted here — not how long anything took. The second needs the
    /// backtracking reading (a backreference is no part of a linear-time one), so it is
    /// what asserts that the budget is a bound on a match that is made rather than a
    /// refusal of the pattern.
    #[test]
    fn a_match_of_a_caller_written_pattern_answers() {
        // (case, the expression, the value it produces)
        let rows: [(&str, &str, Value); 4] = [
            (
                "a nested repetition over a subject that nearly matches",
                "$contains('aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa!', /^(a+)+b$/)",
                json!(false),
            ),
            (
                "the same pattern over a subject it matches",
                "$contains('aaab', /^(a+)+b$/)",
                json!(true),
            ),
            (
                "a backreference the subject carries",
                r"$contains('abab', /(ab)\1/)",
                json!(true),
            ),
            (
                "a backreference the subject does not carry",
                r"$contains('abcd', /(ab)\1/)",
                json!(false),
            ),
        ];
        let input = json!({});
        for (case, text, expected) in rows {
            let produced = over(text, &input);
            assert_eq!(
                produced.as_ref().ok(),
                Some(&Some(expected.clone())),
                "case {case:?}: expected {expected:?} from {text:?}, got {produced:?}"
            );
        }
    }

    /// RULE: the pattern a match is made with is the one the caller WROTE — read off the
    /// value this engine built from the literal, with the escapes an ECMA-262 expression
    /// admits kept as what they stand for.
    #[test]
    fn the_pattern_matched_is_the_one_written() {
        // (case, the expression, the value it produces)
        let rows: [(&str, &str, Value); 4] = [
            ("an escaped delimiter", r"$contains('a/b', /a\/b/)", json!(true)),
            ("a shorthand class", r"$contains('a1', /\d/)", json!(true)),
            (
                "a shorthand class the subject does not carry",
                r"$contains('ab', /\d/)",
                json!(false),
            ),
            ("an escaped backslash", r"$contains('a\\b', /a\\b/)", json!(true)),
        ];
        let input = json!({});
        for (case, text, expected) in rows {
            let produced = over(text, &input);
            assert_eq!(
                produced.as_ref().ok(),
                Some(&Some(expected.clone())),
                "case {case:?}: expected {expected:?} from {text:?}, got {produced:?}"
            );
        }
    }
}
