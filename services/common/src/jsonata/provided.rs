// SPDX-License-Identifier: CC0-1.0

//! The functions a CALLING SERVICE's own API documents on top of the language's library.
//!
//! JSONata defines a library; a service whose API carries a caller-written JSONata
//! expression may document functions of its OWN beside it, and an expression of that
//! service reads them exactly as it reads the language's. The Amazon States Language's
//! JSONata mode documents five such readings — `$hash`, `$parse`, `$partition`, `$range`,
//! and a `$random` that takes a SEED the language's own takes none of — so they are
//! supplied here, for the callers whose API documents them
//! ([`super::Expression::provided`]) and for no others: an expression of a service that
//! documents none calls them as the unbound names they are there.
//!
//! Each computes its value from the arguments it is handed and opens no host surface the
//! engine does not already open: a digest over the bytes of a string, a JSON document read
//! out of a string, an array cut into batches, a sequence of numbers, and a draw. The same
//! two bounds every function of this seam carries are carried here, each ahead of the ONE
//! interpreter step a native function is: the values a reading visits are charged to the
//! walk budget ([`super::library::MAX_WALKED_VALUES`]), and so is every member a sequence
//! or a batching builds, since both are sized by numbers the expression names rather than
//! by any value it was handed.

use ::sha2::Digest;

use ::jsonata_rs::{ArrayFlags, Error, FunctionContext, JsonAta, Result, Value};

use super::library::{argument, walked, MAX_WALKED_VALUES};
use super::signature::{validated, written, Param, ARRAY_ONLY, NUMBER, STRING};

/// Bind every function this module supplies on `parsed`, before it is evaluated.
///
/// Called only where the calling service's own API documents them.
pub(super) fn bind(parsed: &JsonAta<'_>) {
    parsed.register_function(HASH_NAME, 2, hash);
    parsed.register_function(PARSE_NAME, 1, parse);
    parsed.register_function(PARTITION_NAME, 2, partition);
    parsed.register_function(RANGE_NAME, 3, range);
    // The one of them the ENGINE binds under the language's own name, which is therefore
    // reached through a reading in front of that binding rather than registered beside it
    // ([`wrapped`]).
    parsed.register_function(BOUND_RANDOM, 2 + 4, random);
}

/// The function of the language this module's reading goes in FRONT of, with the name that
/// reading is bound under: the engine's own `$random` stays, and the reading is what adds
/// the seed form to it.
pub(super) fn wrapped() -> &'static [(&'static str, &'static str)] {
    &[(RANDOM_NAME, BOUND_RANDOM)]
}

/// The name this crate binds that reading under, which the block leaves bound to nothing
/// once it has been read into the language's own name for the function.
pub(super) const BOUND_RANDOM: &str = "rbRan";

/// The names the service's API calls each of them by, which is what a refusal names.
const HASH_NAME: &str = "hash";
const PARSE_NAME: &str = "parse";
const PARTITION_NAME: &str = "partition";
const RANGE_NAME: &str = "range";
const RANDOM_NAME: &str = "random";

/// `$hash(value, algorithm)`: the hexadecimal digest of the UTF-8 bytes of `value`, under
/// one of the algorithms the service documents.
///
/// Both parameters are strings the call must write: a value of any other type is a call the
/// signature does not admit, which is what the refusal naming the function says of it.
///
/// The algorithm is one of the documented names AS THE SERVICE SPELLS IT ([`ALGORITHMS`]):
/// the name is matched exactly, so a documented name written in another case names no
/// algorithm any more than a digest outside the set does, and either is refused rather than
/// computed.
fn hash<'a>(context: FunctionContext<'a, '_>, args: &[&'a Value<'a>]) -> Result<&'a Value<'a>> {
    let Some(handed) = validated(HASH_NAME, HASH_SIGNATURE, &context, args)? else {
        return Ok(Value::undefined());
    };
    let value = argument(&handed, 0);
    let algorithm = argument(&handed, 1);
    if value.is_undefined() || algorithm.is_undefined() {
        return Ok(Value::undefined());
    }
    let named = algorithm.as_str();
    let bytes = value.as_str();
    let Some(digest) = digest(named.as_ref(), bytes.as_ref().as_bytes()) else {
        super::worded(format!(
            "{DIAGNOSTIC_CODE} Hash algorithm '{}' must be one of {}",
            named.as_ref(),
            ALGORITHMS
                .iter()
                .map(|(named, _)| *named)
                .collect::<Vec<_>>()
                .join(", ")
        ));
        return Err(Error::T0410ArgumentNotValid(
            context.char_index,
            SECOND_ARGUMENT,
            HASH_NAME.to_string(),
        ));
    };
    Ok(Value::string(context.arena, &digest))
}

/// The hexadecimal digest of `bytes` under the algorithm `named`, or `None` for a name that
/// is not one of the documented algorithms.
///
/// Each digest comes from the maintained implementation of it this crate already computes
/// one with, over the UTF-8 bytes of the text the call handed in.
fn digest(named: &str, bytes: &[u8]) -> Option<String> {
    let algorithm = ALGORITHMS
        .iter()
        .find(|(known, _)| *known == named)
        .map(|(_, algorithm)| *algorithm)?;
    Some(match algorithm {
        Algorithm::Md5 => ::hex::encode(::md5::Md5::digest(bytes)),
        Algorithm::Sha1 => ::hex::encode(::sha1::Sha1::digest(bytes)),
        Algorithm::Sha256 => ::hex::encode(::sha2::Sha256::digest(bytes)),
        Algorithm::Sha384 => ::hex::encode(::sha2::Sha384::digest(bytes)),
        Algorithm::Sha512 => ::hex::encode(::sha2::Sha512::digest(bytes)),
    })
}

/// One algorithm `$hash` computes a digest under.
#[derive(Debug, Clone, Copy)]
enum Algorithm {
    Md5,
    Sha1,
    Sha256,
    Sha384,
    Sha512,
}

/// The algorithms the service documents, as it spells each — in the order the refusal of a
/// name that is none of them states them.
const ALGORITHMS: &[(&str, Algorithm)] = &[
    ("SHA-1", Algorithm::Sha1),
    ("SHA-384", Algorithm::Sha384),
    ("SHA-256", Algorithm::Sha256),
    ("SHA-512", Algorithm::Sha512),
    ("MD5", Algorithm::Md5),
];

/// The code the language's own diagnostics of a call these readings refuse carry, which the
/// account of the failure opens with.
const DIAGNOSTIC_CODE: &str = "D3137:";

/// `$parse(text)`: the JSON document `text` spells.
///
/// A text that is not a JSON document at all is the one call this function refuses rather
/// than answering for: a document was asked for and the text names none.
fn parse<'a>(context: FunctionContext<'a, '_>, args: &[&'a Value<'a>]) -> Result<&'a Value<'a>> {
    let Some(handed) = validated(PARSE_NAME, PARSE_SIGNATURE, &context, args)? else {
        return Ok(Value::undefined());
    };
    let value = argument(&handed, 0);
    if value.is_undefined() {
        return Ok(Value::undefined());
    }
    let text = value.as_str();
    let read = ::serde_json::from_str::<::serde_json::Value>(text.as_ref());
    let Ok(read) = read else {
        super::worded(format!(
            "The string {} given to $parse is not valid JSON",
            ::serde_json::Value::String(text.as_ref().to_string())
        ));
        return Err(Error::T0410ArgumentNotValid(
            context.char_index,
            FIRST_ARGUMENT,
            PARSE_NAME.to_string(),
        ));
    };
    let mut left = MAX_WALKED_VALUES;
    document(context.arena, &read, &mut left, super::MAX_EVALUATION_DEPTH)
}

/// A JSON document as the engine's own value, built in `arena`.
///
/// `depth` bounds the recursion, as every walk over a value in this seam that recurses is
/// bounded: the document is a caller's, and one nested past the ceiling is refused rather
/// than followed. Every value built is charged to `left`.
fn document<'a>(
    arena: &'a ::bumpalo::Bump,
    read: &::serde_json::Value,
    left: &mut usize,
    depth: usize,
) -> Result<&'a Value<'a>> {
    walked(left)?;
    let Some(depth) = depth.checked_sub(1) else {
        return Err(Error::U1001StackOverflow);
    };
    Ok(match read {
        ::serde_json::Value::Null => Value::null(arena),
        ::serde_json::Value::Bool(yes) => Value::bool(*yes),
        ::serde_json::Value::Number(number) => {
            Value::number(arena, number.as_f64().unwrap_or(f64::NAN))
        }
        ::serde_json::Value::String(text) => Value::string(arena, text),
        ::serde_json::Value::Array(members) => {
            let array = Value::array(arena, ArrayFlags::empty());
            for member in members {
                array.push(document(arena, member, left, depth)?);
            }
            array
        }
        ::serde_json::Value::Object(members) => {
            let object = Value::object(arena);
            for (name, member) in members {
                object.insert(name, document(arena, member, left, depth)?);
            }
            object
        }
    })
}

/// `$partition(array, size)`: the members of `array` in batches of `size`, the last of them
/// holding what is left over.
///
/// The first parameter is an ARRAY and nothing else — a call handing a single value hands
/// no batching at all. The size is a count of members, so a size written with a fraction is
/// the whole number of members it names, rounded DOWN as every count this library is handed
/// is, and a count is zero or greater: a NEGATIVE size, and a figure that is no number at
/// all, is the one call this reading refuses.
///
/// A size that names no member — zero, and every fraction that truncates to it — is not a
/// refusal: it produces NOTHING, as the language's own empty sequence does, so a predicate
/// over such a batching answers for a value that is not there rather than failing. A
/// batching of NO members produces nothing for the same reason: a call over an array of no
/// members has no batch to answer with.
fn partition<'a>(
    context: FunctionContext<'a, '_>,
    args: &[&'a Value<'a>],
) -> Result<&'a Value<'a>> {
    let Some(handed) = validated(PARTITION_NAME, PARTITION_SIGNATURE, &context, args)? else {
        return Ok(Value::undefined());
    };
    let value = argument(&handed, 0);
    let size = argument(&handed, 1);
    if value.is_undefined() || size.is_undefined() {
        return Ok(Value::undefined());
    }
    let chunk = counted(size.as_f64());
    if !chunk.is_finite() || chunk < 0.0 {
        super::worded(format!(
            "{DIAGNOSTIC_CODE} Second argument must be zero or greater"
        ));
        return Err(Error::T0410ArgumentNotValid(
            context.char_index,
            SECOND_ARGUMENT,
            PARTITION_NAME.to_string(),
        ));
    }
    // A size naming no member at all: there is no batching of a count of none, which is the
    // `undefined` the language answers for a value that is not there.
    if chunk < 1.0 {
        return Ok(Value::undefined());
    }
    let chunk = chunk as usize;
    let mut left = MAX_WALKED_VALUES;
    let batches = Value::array(context.arena, ArrayFlags::empty());
    let mut batch = Value::array(context.arena, ArrayFlags::empty());
    for member in value.members() {
        walked(&mut left)?;
        if batch.len() == chunk {
            batches.push(batch);
            batch = Value::array(context.arena, ArrayFlags::empty());
        }
        batch.push(member);
    }
    if !batch.is_empty() {
        batches.push(batch);
    }
    // A batching of no members at all is no batching: an array of no batches is the empty
    // sequence the language answers nothing for, so a call over no members produces nothing
    // rather than an array carrying nothing.
    if batches.is_empty() {
        return Ok(Value::undefined());
    }
    Ok(batches)
}

/// `$range(start, end [, step])`: the numbers from `start` to `end` inclusive, each one
/// `step` on from the one before.
///
/// Every bound is a count of whole steps, so each is the whole number it names, rounded
/// DOWN as every count this library is handed is. A step the expression does not write is
/// one. A step of zero names no sequence — every member would be the first — and a step
/// whose sign carries the sequence AWAY from the end names none either, which is the empty
/// sequence rather than a refusal: the bound is simply never reached.
///
/// The result is a SEQUENCE, so a range that comes to one number reads as that number
/// rather than as an array holding it.
fn range<'a>(context: FunctionContext<'a, '_>, args: &[&'a Value<'a>]) -> Result<&'a Value<'a>> {
    let Some(handed) = validated(RANGE_NAME, RANGE_SIGNATURE, &context, args)? else {
        return Ok(Value::undefined());
    };
    let from = argument(&handed, 0);
    let to = argument(&handed, 1);
    let by = argument(&handed, 2);
    if from.is_undefined() || to.is_undefined() {
        return Ok(Value::undefined());
    }
    let (from, to) = (counted(from.as_f64()), counted(to.as_f64()));
    let by = match by.is_undefined() {
        true => 1.0,
        false => counted(by.as_f64()),
    };
    // Each bound is refused at ITS OWN position, so a call is told which of the three names
    // no number of whole steps rather than always being told it was the step.
    for (bound, at) in [(from, FIRST_ARGUMENT), (to, SECOND_ARGUMENT)] {
        if !bound.is_finite() {
            super::worded(format!(
                "A bound given to $range must be a number, got {}",
                super::decimal_picture::plain(bound)
            ));
            return Err(Error::T0410ArgumentNotValid(
                context.char_index,
                at,
                RANGE_NAME.to_string(),
            ));
        }
    }
    if by == 0.0 || !by.is_finite() {
        super::worded(format!(
            "The step given to $range must name at least one whole step, got {}",
            super::decimal_picture::plain(by)
        ));
        return Err(Error::T0410ArgumentNotValid(
            context.char_index,
            THIRD_ARGUMENT,
            RANGE_NAME.to_string(),
        ));
    }
    let mut left = MAX_WALKED_VALUES;
    let sequence = Value::array(context.arena, ArrayFlags::SEQUENCE);
    let mut at = from;
    let mut counted = 0_u32;
    // Each member is a STEP on from the start rather than from the member before it, so a
    // fractional step does not accumulate the error of adding it many times.
    while (by > 0.0 && at <= to) || (by < 0.0 && at >= to) {
        walked(&mut left)?;
        sequence.push(Value::number(context.arena, at));
        counted += 1;
        at = from + by * f64::from(counted);
    }
    Ok(sequence)
}

/// `$random([seed])`: a number in the half-open unit interval.
///
/// The reading this adds is the SEED, which the language's own `$random` takes none of: a
/// call that gives one reads the SAME number in every execution, which is what a caller
/// asking for a seed asked for, and a call that gives none is handed on to the engine's own
/// binding — a draw of this host's own randomness.
///
/// The seed is a whole number, so a seed written with a fraction is the whole number it
/// names, rounded DOWN as every count this library is handed is. The number it names is the
/// seed's own: a mixing of its bits into the 53 the interval's fractions are written with,
/// so two executions of one expression read one number and two seeds read two.
fn random<'a>(context: FunctionContext<'a, '_>, args: &[&'a Value<'a>]) -> Result<&'a Value<'a>> {
    let named = argument(args, 0);
    let native = argument(args, 1);
    if !named.is_string() || !native.is_function() {
        return Ok(Value::undefined());
    }
    let handed = written(args.get(2..).unwrap_or_default());
    let Some(read) = validated(RANDOM_NAME, RANDOM_SIGNATURE, &context, handed)? else {
        return Ok(Value::undefined());
    };
    let seed = argument(&read, 0);
    if seed.is_undefined() {
        return context.evaluate_function(native, &[]);
    }
    Ok(Value::number(context.arena, drawn(counted(seed.as_f64()))))
}

/// The whole number `number` names as a COUNT: itself where it is one, and the whole number
/// below it where it is written with a fraction.
///
/// Every number these readings take is a count — of members in a batch, of steps in a
/// sequence, of the one figure a draw is seeded by — and a count is a whole number: the
/// recorded service answers a fraction as the count below it rather than refusing the call
/// or counting the fraction itself.
fn counted(number: f64) -> f64 {
    match number.is_finite() {
        true => number.floor(),
        false => number,
    }
}

/// The number a seed names, in the half-open unit interval.
///
/// The seed is handed to the maintained generator this crate already draws from, which is
/// deterministic in its seed: it reads nothing but the seed, so one seed names one number
/// in every process and every execution, and two seeds name two.
fn drawn(seed: f64) -> f64 {
    use ::rand::{Rng, SeedableRng};

    // The bits of the figure, so a negative seed and a seed past what a whole number holds
    // each name a seed of their own rather than the same one.
    let bits = seed.to_bits() ^ (seed as i64 as u64);
    ::rand::rngs::StdRng::seed_from_u64(bits).random::<f64>()
}

/// The signature of each: the kinds of value each parameter takes, as the service
/// documents them.
const HASH_SIGNATURE: &[Param] = &[Param::required(STRING), Param::required(STRING)];
const PARSE_SIGNATURE: &[Param] = &[Param::required(STRING)];
const PARTITION_SIGNATURE: &[Param] = &[Param::required(ARRAY_ONLY), Param::required(NUMBER)];
const RANGE_SIGNATURE: &[Param] = &[
    Param::required(NUMBER),
    Param::required(NUMBER),
    Param::optional(NUMBER),
];
const RANDOM_SIGNATURE: &[Param] = &[Param::optional(NUMBER)];

/// Which argument a refusal names, counted as the language counts them: from one.
const FIRST_ARGUMENT: usize = 1;
const SECOND_ARGUMENT: usize = 2;
const THIRD_ARGUMENT: usize = 3;

#[cfg(test)]
mod tests {
    use ::serde_json::{json, Value};

    use super::super::harness::{over, provided};
    use super::super::Refused;
    use super::ALGORITHMS;

    /// RULE: a function the calling service's own API documents computes that function's
    /// value, beside the library the language defines.
    ///
    /// The rows span the five readings and the shapes each is defined over: every digest
    /// algorithm, the text whose bytes are hashed, the JSON a text spells, the batches an
    /// array is cut into at every edge of the size, and the sequences a range builds —
    /// ascending, descending, of one member, overshooting its bound and fractional. Each
    /// digest is the one the algorithm itself computes over the UTF-8 bytes of the text.
    #[test]
    fn a_provided_function_produces_its_value() {
        // (case, the expression, the value it produces)
        let rows: [(&str, &str, Option<Value>); 26] = [
            // $hash, one row per algorithm the service documents, over a text whose
            // digest each is published for.
            (
                "$hash under MD5",
                "$hash('abc', 'MD5')",
                Some(json!("900150983cd24fb0d6963f7d28e17f72")),
            ),
            (
                "$hash under SHA-1",
                "$hash('abc', 'SHA-1')",
                Some(json!("a9993e364706816aba3e25717850c26c9cd0d89d")),
            ),
            (
                "$hash under SHA-256",
                "$hash('abc', 'SHA-256')",
                Some(json!(
                    "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
                )),
            ),
            (
                "$hash under SHA-384",
                "$hash('abc', 'SHA-384')",
                Some(json!(
                    "cb00753f45a35e8bb5a03d699ac65007272c32ab0eded1631a8b605a43ff5bed8086072ba1e7cc23\
                     58baeca134c825a7"
                )),
            ),
            (
                "$hash under SHA-512",
                "$hash('abc', 'SHA-512')",
                Some(json!(
                    "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a8\
                     36ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
                )),
            ),
            (
                "$hash of an empty text",
                "$hash('', 'SHA-256')",
                Some(json!(
                    "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
                )),
            ),
            ("$hash of nothing", "$hash(x.y, 'MD5')", None),
            // $parse, over each kind of document a text can spell.
            ("$parse of an object", "$parse('{\"a\":1}').a", Some(json!(1))),
            (
                "$parse of an array",
                "$parse('[1, \"a\", null]')",
                Some(json!([1, "a", null])),
            ),
            ("$parse of a number", "$parse('42')", Some(json!(42))),
            ("$parse of a string", "$parse('\"a\"')", Some(json!("a"))),
            ("$parse of a boolean", "$parse('true')", Some(json!(true))),
            ("$parse of null", "$parse('null')", Some(json!(null))),
            (
                "$parse of a nested document",
                "$parse('{\"a\":{\"b\":[1,2]}}').a.b",
                Some(json!([1, 2])),
            ),
            ("$parse of nothing", "$parse(x.y)", None),
            // $partition, over the sizes and the member counts it is defined for.
            (
                "$partition into batches with a remainder",
                "$partition([1,2,3,4,5], 2)",
                Some(json!([[1, 2], [3, 4], [5]])),
            ),
            (
                "$partition into batches that divide the members",
                "$partition([1,2,3,4], 2)",
                Some(json!([[1, 2], [3, 4]])),
            ),
            (
                "$partition into batches of one",
                "$partition([1,2], 1)",
                Some(json!([[1], [2]])),
            ),
            (
                "$partition into a batch larger than the members",
                "$partition([1,2], 5)",
                Some(json!([[1, 2]])),
            ),
            (
                // A batching of no members is the empty sequence the language answers
                // nothing for.
                "$partition of no members",
                "$partition([], 2)",
                None,
            ),
            (
                // And so is a batching into batches of no members: a size naming none
                // names no batching, which is a value that is not there rather than a
                // refusal.
                "$partition into batches of none",
                "$partition([1,2], 0)",
                None,
            ),
            (
                "$partition into a fraction of a member, which names no member at all",
                "$partition([1,2], 0.5)",
                None,
            ),
            (
                "$partition over members written outside ASCII",
                "$partition(['\u{00E1}', '\u{1F600}', 'c'], 2)",
                Some(json!([["\u{00E1}", "\u{1F600}"], ["c"]])),
            ),
            // $range, over each edge of the sequence it builds. A range that comes to one
            // number is a SEQUENCE of one, which reads as that number.
            ("$range ascending", "$range(0, 3, 1)", Some(json!([0, 1, 2, 3]))),
            ("$range of one member", "$range(2, 2, 1)", Some(json!(2))),
            ("$range descending", "$range(3, 1, -1)", Some(json!([3, 2, 1]))),
        ];

        let input = json!({});
        for (case, text, expected) in rows {
            let produced = provided(text, &input);
            assert_eq!(
                produced.as_ref().ok(),
                Some(&expected),
                "case {case:?}: expected {expected:?} from {text:?}, got {produced:?}"
            );
        }
    }

    /// RULE: the digest is taken over the UTF-8 BYTES of the text, so a character written
    /// outside ASCII is hashed as the bytes that write it.
    ///
    /// The oracle is those BYTES, spelled out here, rather than the text: what the row
    /// asserts is the encoding the digest is taken over, and the digests themselves are
    /// pinned by the published vectors beside it.
    #[test]
    fn a_digest_is_taken_over_the_utf8_bytes_of_the_text() {
        use ::sha2::Digest as _;

        // (case, the text, the bytes UTF-8 writes it as)
        let rows: [(&str, &str, &[u8]); 3] = [
            ("a letter with a diaeresis", "\u{00FC}", &[0xC3, 0xBC]),
            ("a character outside the basic plane", "\u{1F600}", &[0xF0, 0x9F, 0x98, 0x80]),
            ("a letter of another script", "\u{0416}", &[0xD0, 0x96]),
        ];
        let input = json!({});
        for (case, text, bytes) in rows {
            let expected = ::hex::encode(::sha2::Sha256::digest(bytes));
            let produced = provided(&format!("$hash('{text}', 'SHA-256')"), &input);
            assert_eq!(
                produced.as_ref().ok(),
                Some(&Some(json!(expected))),
                "case {case:?}: expected the digest of {bytes:?} ({expected}), got {produced:?}"
            );
        }
    }

    /// RULE: a range whose step overshoots its bound stops at the last member inside it, a
    /// step that carries the sequence away from its bound builds none, and every bound a
    /// call writes with a fraction is the whole number below it.
    #[test]
    fn a_range_stops_inside_its_bound() {
        // (case, the expression, the value it produces)
        let rows: [(&str, &str, Option<Value>); 6] = [
            ("a step that overshoots the bound", "$range(0, 5, 2)", Some(json!([0, 2, 4]))),
            (
                "bounds written with a fraction, which are the whole numbers below them",
                "$range(0.9, 2.5, 1)",
                Some(json!([0, 1, 2])),
            ),
            (
                "a step written with a fraction, which is the whole number below it",
                "$range(0, 4, 1.9)",
                Some(json!([0, 1, 2, 3, 4])),
            ),
            (
                // The sequence a step away from the bound builds is EMPTY, and an empty
                // sequence is the `undefined` the language answers for one.
                "a step away from the bound",
                "$range(0, 3, -1)",
                None,
            ),
            ("a step the call does not write", "$range(1, 3)", Some(json!([1, 2, 3]))),
            (
                "a negative bound written with a fraction",
                "$range(-2.5, 0, 1)",
                Some(json!([-3, -2, -1, 0])),
            ),
        ];
        let input = json!({});
        for (case, text, expected) in rows {
            let produced = provided(text, &input);
            assert_eq!(
                produced.as_ref().ok(),
                Some(&expected),
                "case {case:?}: expected {expected:?} from {text:?}, got {produced:?}"
            );
        }
    }

    /// RULE: a call a provided function's own signature does not admit is REFUSED, naming
    /// the function — rather than computed over a value of another type.
    #[test]
    fn a_call_a_provided_signature_does_not_admit_is_refused() {
        // (case, the expression)
        let rows: [(&str, &str); 10] = [
            ("$hash over a numeric source", "$hash(42, 'MD5')"),
            ("$hash under an algorithm that is not one", "$hash('a', 'CRC32')"),
            ("$parse over a value that is no string", "$parse(42)"),
            ("$parse of text that is no JSON document", "$parse('{oops')"),
            ("$partition over a string", "$partition('abcde', 2)"),
            (
                "$partition into batches of fewer than none, which is no count of members",
                "$partition([1,2], -1)",
            ),
            (
                // A figure that is no number names no count either, and `$parse` is one
                // way an expression reaches one.
                "$partition into batches of a figure that is no number",
                "$partition([1,2], $parse('1e999'))",
            ),
            ("$range over a bound that is no number", "$range('0', 3, 1)"),
            ("$range by a step of none", "$range(0, 3, 0)"),
            (
                "$range by a step written as a fraction of one, which is no step at all",
                "$range(0, 3, 0.5)",
            ),
        ];
        let input = json!({});
        for (case, text) in rows {
            let produced = provided(text, &input);
            assert!(
                matches!(produced, Err(Refused::Threw(_))),
                "case {case:?}: expected {text:?} to throw, got {produced:?}"
            );
        }
    }

    /// RULE: `$hash` computes a digest only under an algorithm the service documents,
    /// spelled exactly as the service spells it; every other name — a documented name
    /// written in another case among them — is refused, with the diagnostic naming the
    /// name the call wrote and the set it is held to.
    ///
    /// The names come from the set the service documents ([`ALGORITHMS`]), which is also
    /// the set the diagnostic states. The refused rows differ along HOW a name misses it:
    /// each documented name case-shifted, a spelling without the separator, digest names
    /// outside the set (one of the same family, one of another), a name that is no digest
    /// at all, and no name at all.
    #[test]
    fn a_hash_algorithm_is_matched_as_the_service_spells_it() {
        let input = json!({});
        // Every documented name computes a digest — one of its own, so no two names
        // answer the same digest for one text.
        let mut digests: Vec<(&str, String)> = Vec::with_capacity(ALGORITHMS.len());
        for (named, _) in ALGORITHMS {
            let text = format!("$hash('abc', '{named}')");
            let produced = provided(&text, &input);
            let digest = produced
                .as_ref()
                .ok()
                .and_then(|value| value.as_ref())
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!("case {named:?}: expected a digest from {text:?}, got {produced:?}")
                })
                .to_string();
            assert!(
                digests.iter().all(|(_, seen)| seen != &digest),
                "case {named:?}: expected a digest of its own, got {digest:?} again"
            );
            digests.push((named, digest));
        }

        // (case, the name the call writes)
        let outside: [(&str, &str); 9] = [
            ("a documented name in lower case", "sha-256"),
            ("a documented name in mixed case", "Sha-512"),
            ("a documented name in lower case of another family", "md5"),
            ("a documented name written without its separator", "SHA256"),
            ("a digest of the same family outside the set", "SHA-224"),
            ("a digest of another family outside the set", "SHA3-256"),
            ("a name that is no digest at all", "CRC32"),
            ("a name that is the set itself", "SHA-1, SHA-384"),
            ("no name at all", ""),
        ];
        let stated = ALGORITHMS
            .iter()
            .map(|(named, _)| *named)
            .collect::<Vec<_>>()
            .join(", ");
        for (case, named) in outside {
            let text = format!("$hash('abc', '{named}')");
            let produced = provided(&text, &input);
            let Some(Refused::Threw(account)) = produced.as_ref().err() else {
                panic!("case {case:?}: expected {text:?} to throw, got {produced:?}");
            };
            let expected = format!("D3137: Hash algorithm '{named}' must be one of {stated}");
            assert_eq!(
                account, &expected,
                "case {case:?}: expected the account {expected:?}, got {account:?}"
            );
        }
    }

    /// RULE: `$partition`'s size is a count of ZERO OR MORE members: a size naming no
    /// member at all produces NOTHING rather than refusing the call, and only a size that
    /// is no such count — a negative figure, or a figure that is no number — is refused,
    /// with the language's own diagnostic for that argument.
    ///
    /// The rows span the sizes either side of the edge: the counts that name batches, the
    /// figures that truncate to none, and the negative figures and non-numbers that name
    /// no count at all.
    #[test]
    fn a_partition_size_of_none_produces_nothing_and_a_count_of_none_is_refused() {
        // (case, the size as the call writes it, the batching it produces)
        let produced_rows: [(&str, &str, Option<Value>); 7] = [
            ("a size of one member", "1", Some(json!([[1], [2], [3]]))),
            ("a size of two members", "2", Some(json!([[1, 2], [3]]))),
            (
                "a size wider than the members",
                "9",
                Some(json!([[1, 2, 3]])),
            ),
            ("a size of no members at all", "0", None),
            ("a size truncating to none", "0.5", None),
            ("a size just under one member", "0.999", None),
            ("a size written as a negative zero", "-0.0", None),
        ];
        let input = json!({});
        for (case, size, expected) in produced_rows {
            let text = format!("$partition([1,2,3], {size})");
            let produced = provided(&text, &input);
            assert_eq!(
                produced.as_ref().ok(),
                Some(&expected),
                "case {case:?}: expected {expected:?} from {text:?}, got {produced:?}"
            );
        }

        // (case, the size as the call writes it)
        let refused_rows: [(&str, &str); 3] = [
            ("a size of fewer than no members", "-1"),
            ("a size of many fewer", "-4"),
            ("a negative size truncating past none", "-0.5"),
        ];
        for (case, size) in refused_rows {
            let text = format!("$partition([1,2,3], {size})");
            let produced = provided(&text, &input);
            let Some(Refused::Threw(account)) = produced.as_ref().err() else {
                panic!("case {case:?}: expected {text:?} to throw, got {produced:?}");
            };
            assert_eq!(
                account, "D3137: Second argument must be zero or greater",
                "case {case:?}: expected the language's own diagnostic, got {account:?}"
            );
        }
    }

    /// RULE: `$random` given a SEED answers the number that seed names, so two evaluations
    /// of one seeded call read one number; a seed written with a fraction names the same
    /// number as the whole number below it; given no seed it draws, so the numbers it
    /// answers vary; and every number it answers is in the half-open unit interval.
    #[test]
    fn a_seeded_draw_repeats_and_an_unseeded_one_varies() {
        let input = json!({});
        // Each seed is drawn twice, across two evaluations, which is what an expression of
        // two executions does.
        for seed in ["0", "42", "-7", "1e9", "0.5"] {
            let text = format!("$random({seed})");
            let first = provided(&text, &input);
            let again = provided(&text, &input);
            let drawn = first
                .as_ref()
                .ok()
                .and_then(|value| value.as_ref())
                .and_then(Value::as_f64);
            assert_eq!(
                first.as_ref().ok(),
                again.as_ref().ok(),
                "case {text:?}: a seeded draw must repeat, got {first:?} then {again:?}"
            );
            let number = drawn
                .unwrap_or_else(|| panic!("case {text:?}: expected a number, got {first:?}"));
            assert!(
                (0.0..1.0).contains(&number),
                "case {text:?}: expected a number in [0, 1), got {number}"
            );
        }

        // Two seeds name two numbers, so the seed is READ rather than ignored.
        let one = provided("$random(1)", &input);
        let two = provided("$random(2)", &input);
        assert_ne!(
            one.as_ref().ok(),
            two.as_ref().ok(),
            "two seeds must name two numbers, got {one:?} and {two:?}"
        );

        // And a seed written with a fraction names the whole number below it.
        let whole = provided("$random(0)", &input);
        let fraction = provided("$random(0.7)", &input);
        assert_eq!(
            whole.as_ref().ok(),
            fraction.as_ref().ok(),
            "a seed written with a fraction must name the whole number below it, got \
             {whole:?} and {fraction:?}"
        );

        // And an unseeded call draws: over enough draws, not every one of them is the
        // same number.
        let drawn: Vec<Option<Value>> = (0..8)
            .map(|_| provided("$random()", &input).expect("a draw"))
            .collect();
        assert!(
            drawn.iter().any(|value| value != &drawn[0]),
            "an unseeded draw must vary, got {drawn:?}"
        );
        for value in &drawn {
            let number = value.as_ref().and_then(Value::as_f64).unwrap_or(f64::NAN);
            assert!(
                (0.0..1.0).contains(&number),
                "every draw must be a number in [0, 1), got {value:?}"
            );
        }
    }

    /// RULE: the functions a calling service's own API documents are bound for THAT
    /// service's expressions, so a service documenting none reads them as the unbound names
    /// they are there.
    #[test]
    fn a_provided_function_is_bound_only_where_its_service_documents_it() {
        let input = json!({});
        for text in [
            "$hash('a', 'MD5')",
            "$parse('{}')",
            "$partition([1], 1)",
            "$range(0, 1)",
        ] {
            let produced = over(text, &input);
            assert!(
                matches!(produced, Err(Refused::Threw(_))),
                "case {text:?}: expected an unbound name where no API documents it, got \
                 {produced:?}"
            );
        }
        // And `$random`, which the LANGUAGE itself binds: the seed form is the service's,
        // so a service documenting none refuses the seed and still draws without one.
        let seeded = over("$random(42)", &input);
        assert!(
            matches!(seeded, Err(Refused::Threw(_))),
            "expected the seed form to be refused where no API documents it, got {seeded:?}"
        );
        let drawn = over("$random()", &input);
        assert!(
            drawn.is_ok(),
            "expected the language's own draw to be answered, got {drawn:?}"
        );
    }
}
