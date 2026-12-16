// SPDX-License-Identifier: CC0-1.0

//! How this control plane draws the identifiers it ASSIGNS.
//!
//! Every id this service hands back for a record it created — a `RestApi`, an `ApiKey`, a
//! `UsagePlan`, a `Deployment`, a `DocumentationPart`, each of the keys a bulk import
//! creates — is an OPAQUE handle: the caller cannot derive it, holding one tells it nothing
//! about any other, and two records never share one. Each id is therefore DRAWN
//! independently here, one character at a time, rather than computed from how many ids the
//! process has minted before it: an id derived from a creation count is guessable from that
//! count, repeats itself in a second process, and makes the id a record carries a function
//! of the unrelated creations that happened to precede it.
//!
//! The record keeps the id it was drawn: the handler that mints one stores it with the
//! record, so every later read, listing and cross-reference reports the same characters.
//! A call that mints for SEVERAL records at once hands each of them a different id
//! ([`drawn_distinct_ids`]), because two records sharing an id would be one record.

use rand::Rng;

/// The characters an API Gateway id is written with: the lowercase letters and the digits.
const ID_ALPHABET: &[u8; 36] = b"abcdefghijklmnopqrstuvwxyz0123456789";

/// The width of an API Gateway id that names a record the ACCOUNT itself holds under a name
/// of the whole service's — a `RestApi`, an `ApiKey`, a `RequestValidator` — or the ROOT
/// RESOURCE a REST API is created with, which is minted with the API: ten characters.
pub const ACCOUNT_RECORD_ID_LEN: usize = 10;

/// The width of an API Gateway id that names a record the service addresses by its own SHORT
/// handle — a `Resource`, a `Model`, a `Deployment`, an `Authorizer` or a `DocumentationPart`
/// of one REST API, a `ClientCertificate` and a `UsagePlan` of the account: six characters,
/// which is the width those records' ids are recorded at and the width a client that
/// length-bounds one expects.
///
/// The width is a property of the record KIND and of nothing else, so every operation that
/// mints an id for a kind mints it at that kind's width: one created by importing a definition
/// is as wide as one created by the kind's own `Create*`.
pub const SUB_RESOURCE_ID_LEN: usize = 6;

/// `width` base-36 characters, each drawn independently and uniformly.
///
/// Drawing per CHARACTER rather than rendering one number is what keeps every position
/// uniform: a fixed-width id formatted from a counter, however the counter is scrambled
/// first, carries whichever characters the values that counter can reach happen to render
/// as — and the leading or trailing ones then never vary at all.
pub fn drawn_id(width: usize) -> String {
    let mut generator = rand::rng();
    (0..width)
        .map(|_| char::from(ID_ALPHABET[generator.random_range(0..ID_ALPHABET.len())]))
        .collect()
}

/// How many draws beyond `count` a batch of distinct ids may spend on repeats, over and
/// above one spare per id asked for: the budget that caps the work whatever the draws land
/// on, so the loop filling a batch is bounded by the batch and not by the draws.
const BATCH_DRAW_SLACK: usize = 64;

/// `count` ids of `width`, each drawn as [`drawn_id`] draws one, and no two of them the
/// same word.
///
/// What ADDRESSES a record addresses exactly one record, so a single call that assigns
/// identifiers to several records assigns a different identifier to each. Independent draws
/// are not a permutation — two of them may land on the same word, and at the narrower width
/// a batch as large as a record kind's own quota does so about once in a thousand batches
/// (the birthday bound, count^2 / 2 / 36^width) — so a draw repeating a word already in the
/// batch is DISCARDED and another drawn in its place, rather than handed to a second record
/// that would then displace the first.
///
/// Bounded: at most one spare draw per id asked for plus [`BATCH_DRAW_SLACK`], which a
/// batch spends only on repeats and is far more than the handful the bound above predicts.
/// A batch that cannot be filled inside that budget is handed back SHORT, so the caller
/// answers a state it cannot serve rather than storing two records under one id.
pub fn drawn_distinct_ids(width: usize, count: usize) -> Vec<String> {
    let budget = count.saturating_mul(2).saturating_add(BATCH_DRAW_SLACK);
    let mut drawn: ::std::collections::BTreeSet<String> = ::std::collections::BTreeSet::new();
    let mut ids: Vec<String> = Vec::new();
    for _ in 0..budget {
        if ids.len() == count {
            break;
        }
        let id = drawn_id(width);
        if drawn.insert(id.clone()) {
            ids.push(id);
        }
    }
    ids
}

/// The `width`-character word `bytes` spells in the alphabet above, one character per byte —
/// so a value this service DERIVED and then puts on the wire is written the way the
/// identifiers it assigns are written rather than in a second spelling of its own.
///
/// For a value computed from bytes the service already holds: the continuation token a
/// paginated listing hands back ([`super::position_token`]). Never for an id a record is
/// addressed by — such an id is DRAWN ([`drawn_id`]), because what names a record must not be
/// a function of anything else.
///
/// `width` is bounded by the slice handed in: fewer bytes spell a shorter word, so a caller
/// that needs the full width hands in at least that many bytes.
pub fn base36_word(bytes: &[u8], width: usize) -> String {
    bytes
        .iter()
        .take(width)
        .map(|byte| char::from(ID_ALPHABET[usize::from(*byte) % ID_ALPHABET.len()]))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drawn_id_is_the_requested_width_of_lowercase_alphanumerics() {
        // Rows differ along the width asked for: none at all, one character, and each of
        // the two widths this service spells an id at.
        for width in [0usize, 1, SUB_RESOURCE_ID_LEN, ACCOUNT_RECORD_ID_LEN] {
            for _ in 0..64 {
                let id = drawn_id(width);
                assert_eq!(
                    id.chars().count(),
                    width,
                    "case {width}: expected {width} characters, got {id:?}"
                );
                assert!(
                    id.chars()
                        .all(|digit| digit.is_ascii_lowercase() || digit.is_ascii_digit()),
                    "case {width}: expected lowercase alphanumerics, got {id:?}"
                );
            }
        }
    }

    #[test]
    fn a_derived_word_is_the_requested_width_of_lowercase_alphanumerics() {
        // Rows differ along the bytes handed in — all-zero, all-ones, a run of distinct
        // values and one shorter than the width asked for — and along the width itself.
        let ascending: Vec<u8> = (0..32_u8).collect();
        let cases: &[(&str, &[u8])] = &[
            ("all zero", &[0_u8; 32]),
            ("all ones", &[0xff_u8; 32]),
            ("ascending", ascending.as_slice()),
            ("fewer bytes than the width", &[1_u8, 2, 3]),
        ];
        for (case, bytes) in cases {
            for width in [0usize, 1, SUB_RESOURCE_ID_LEN, ACCOUNT_RECORD_ID_LEN] {
                let word = base36_word(bytes, width);
                assert_eq!(
                    word.chars().count(),
                    width.min(bytes.len()),
                    "case {case:?} at width {width}: expected {} characters, got {word:?}",
                    width.min(bytes.len())
                );
                assert!(
                    word.chars()
                        .all(|digit| digit.is_ascii_lowercase() || digit.is_ascii_digit()),
                    "case {case:?} at width {width}: expected lowercase alphanumerics, got \
                     {word:?}"
                );
                assert_eq!(
                    word,
                    base36_word(bytes, width),
                    "case {case:?} at width {width}: expected the same word twice"
                );
            }
        }
    }

    #[test]
    fn a_batch_of_assigned_ids_holds_no_word_twice() {
        // Rows differ along how many ids ONE call asks for: none, one, a handful, the
        // largest batch this service mints in a single call (one id per documentation part
        // an API may hold, where independent draws repeat a word in about one batch in a
        // thousand) and a batch far larger than any it mints, where they repeat one in
        // nearly every run — the row that fails unless the repeat is discarded.
        for count in [0usize, 1, 7, 2_000, 150_000] {
            for width in [SUB_RESOURCE_ID_LEN, ACCOUNT_RECORD_ID_LEN] {
                let ids = drawn_distinct_ids(width, count);
                assert_eq!(
                    ids.len(),
                    count,
                    "case {count} ids at width {width}: expected one id per record asked \
                     for, got {}",
                    ids.len()
                );
                let distinct: std::collections::BTreeSet<&String> = ids.iter().collect();
                assert_eq!(
                    distinct.len(),
                    count,
                    "case {count} ids at width {width}: expected a distinct id per record, \
                     got {} distinct of {}",
                    distinct.len(),
                    ids.len()
                );
                assert!(
                    ids.iter().all(|id| id.chars().count() == width
                        && id
                            .chars()
                            .all(|digit| digit.is_ascii_lowercase() || digit.is_ascii_digit())),
                    "case {count} ids at width {width}: every id in a batch is spelled as \
                     one drawn on its own, got {:?}",
                    ids.iter().find(|id| id.chars().count() != width)
                );
            }
        }
    }

    #[test]
    fn an_assigned_id_is_drawn_rather_than_counted() {
        // Enough distinct ids that a generator walking a sequence shows up as a repeat, and
        // that every position of a counter-rendered id would hold its constant characters.
        const DISTINCT: usize = 1_000;
        // Each id is drawn INDEPENDENTLY, so the draws are not a permutation: two of them
        // may land on the same word, and at the narrower width that is expected to happen
        // about once in four thousand runs of this test (the birthday bound,
        // DISTINCT^2 / 2 / 36^6). The requirement is that the independent draw REACHES
        // DISTINCT different ids, which it does within a couple of extra draws — while a
        // generator that repeats a value, walks a short cycle or draws from a small space
        // cannot reach it however many times it is asked.
        const DRAW_BUDGET: usize = 2 * DISTINCT;
        for width in [SUB_RESOURCE_ID_LEN, ACCOUNT_RECORD_ID_LEN] {
            let mut drawn: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
            for _ in 0..DRAW_BUDGET {
                if drawn.len() == DISTINCT {
                    break;
                }
                drawn.insert(drawn_id(width));
            }
            assert_eq!(
                drawn.len(),
                DISTINCT,
                "case width {width}: expected {DISTINCT} distinct ids within {DRAW_BUDGET} \
                 draws, got {}",
                drawn.len()
            );
            for position in 0..width {
                let seen: std::collections::BTreeSet<Option<char>> =
                    drawn.iter().map(|id| id.chars().nth(position)).collect();
                assert!(
                    seen.len() > 1,
                    "case width {width}: character {position} never varies, got {seen:?}"
                );
            }
        }
    }
}
