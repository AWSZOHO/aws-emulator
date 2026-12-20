// SPDX-License-Identifier: CC0-1.0

//! How this service DRAWS the identifiers it assigns.
//!
//! Every id FIS hands back for a resource a caller created is opaque: the caller cannot
//! derive it, and holding one tells it nothing about any other id, about how many records
//! the account holds, or about what the next create will answer. Such an id is written as
//! the fixed prefix of its resource kind ([`TEMPLATE_ID_PREFIX`],
//! [`EXPERIMENT_ID_PREFIX`]) followed by a run of alphanumeric characters in either case,
//! each DRAWN independently and uniformly ([`drawn_id`]) rather than formatted from a
//! count, so two ids minted back to back are unrelated.
//!
//! [`is_minted_id`] is the other half of that form: which values this service could have
//! ISSUED, which is what a page token and the resource segment of a caller-supplied ARN
//! are held to before anything is looked up.

use super::*;

use ::rand::Rng;

/// The characters the drawn part of an id is written with: the digits and the letters in
/// BOTH cases, which is the alphabet FIS spells the run after `EXT`/`EXP` in.
const ID_ALPHABET: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

/// Where the LETTERS start in [`ID_ALPHABET`]: every character from this index on is a
/// letter, which is the range [`drawn_id`] redraws from when a draw came out all digits.
const FIRST_LETTER: usize = 10;

/// How many draws [`drawn_unique_id`] makes before it hands back whatever it drew last.
///
/// A suffix is drawn from 62 values per position against a store bounded by
/// [`MAX_EXPERIMENT_TEMPLATES`] / [`MAX_EXPERIMENTS`] records, so even a second draw is
/// unreachable in practice; the bound is here only so a predicate that answers "taken" for
/// every value cannot spin forever.
const DRAW_ATTEMPTS: usize = 16;

/// A fresh id for a resource of the kind `prefix` names: the prefix followed by
/// [`ID_SUFFIX_LEN`] characters of [`ID_ALPHABET`], at least one of them a letter.
///
/// Drawing per character rather than formatting one number is what keeps every position
/// uniform and every id unrelated to the one before it: a fixed-width id formatted from a
/// counter always starts with the padding the count cannot reach, successive ids then
/// share a long leading run, and the step between them is the step the counter took —
/// which is exactly what makes such an id derivable from the previous one.
pub fn drawn_id(prefix: &str) -> String {
    let mut generator = ::rand::rng();
    let mut suffix = [b'0'; ID_SUFFIX_LEN];
    for slot in &mut suffix {
        *slot = ID_ALPHABET[generator.random_range(0..ID_ALPHABET.len())];
    }
    // An all-digit run is a value this alphabet admits but FIS does not issue: the run
    // after the prefix of an id it hands back carries a letter, so a draw that came out
    // without one has a position of it redrawn from the letters alone.
    if !suffix.iter().any(u8::is_ascii_alphabetic) {
        let slot = generator.random_range(0..suffix.len());
        suffix[slot] = ID_ALPHABET[generator.random_range(FIRST_LETTER..ID_ALPHABET.len())];
    }
    // Every byte came from ID_ALPHABET, so the suffix is ASCII.
    format!("{prefix}{}", String::from_utf8_lossy(&suffix))
}

/// A fresh id for a resource of the kind `prefix` names that no record `taken` reports
/// already carries — [`drawn_id`], drawn again while the collection already holds the
/// value.
///
/// A drawn id is not a counted one, so nothing about the draw itself keeps two of them
/// apart: the store it is about to key is what decides whether the value is free, which is
/// what makes an id a stable key for one record.
///
/// The value answered after [`DRAW_ATTEMPTS`] draws is the last one drawn, handed back
/// WITHOUT a further check: only a predicate that reports every value as taken reaches
/// that — no collection this bounded store can hold comes near it — and such a predicate
/// leaves no free value to answer with.
pub fn drawn_unique_id(prefix: &str, taken: impl Fn(&str) -> bool) -> String {
    let mut drawn = drawn_id(prefix);
    for _ in 1..DRAW_ATTEMPTS {
        if !taken(&drawn) {
            return drawn;
        }
        drawn = drawn_id(prefix);
    }
    drawn
}

/// True when `value` has the shape [`drawn_id`] mints with `prefix`.
///
/// The boundary validator refuses a modelled id member that is empty or carries
/// whitespace, so this is for a value the model does not constrain beyond that — a
/// `nextToken`, which a paginated list carries a resource id in, and the resource segment
/// of a caller-supplied ARN ([`tagged_resource`]), which has to be an id this service
/// could have issued before there is any record to look for.
///
/// It admits the whole alphabet a draw can produce, LETTERS IN EITHER CASE included: an id
/// this service issued has to be one it recognises again. It is deliberately the WIDER set
/// of the two — the width and the alphabet, without the letter a draw guarantees — because
/// what it decides is whether a value could NAME a resource of this service at all, and a
/// narrower test would answer "this ARN is not ours" for a value that only the minter's own
/// choice of alphabet rules out.
pub fn is_minted_id(value: &str, prefix: &str) -> bool {
    let Some(suffix) = value.strip_prefix(prefix) else {
        return false;
    };
    suffix.len() == ID_SUFFIX_LEN && suffix.bytes().all(|b| b.is_ascii_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::collections::BTreeSet;

    /// Whether a collection already holds a value, as a case states it.
    type Taken = Box<dyn Fn(&str) -> bool>;

    /// Enough draws that a generator reusing a value, walking a sequence, or leaving a
    /// position fixed shows up: one repeat in this many is already a defect.
    const DRAWS: usize = 1_000;

    /// The two kinds of resource this service mints an id for. The rows differ along the
    /// prefix, which is the only thing that does differ between them.
    const PREFIXES: [&str; 2] = [TEMPLATE_ID_PREFIX, EXPERIMENT_ID_PREFIX];

    #[test]
    fn a_drawn_id_is_its_prefix_and_a_fixed_run_of_alphanumerics_carrying_a_letter() {
        for prefix in PREFIXES {
            for _ in 0..DRAWS {
                let id = drawn_id(prefix);
                let suffix = id.strip_prefix(prefix).unwrap_or_else(|| {
                    panic!("case {prefix:?}: expected an id behind the prefix, got {id:?}")
                });
                assert_eq!(
                    suffix.chars().count(),
                    ID_SUFFIX_LEN,
                    "case {prefix:?}: expected {ID_SUFFIX_LEN} characters after the prefix, \
                     got {id:?}"
                );
                assert!(
                    suffix.chars().all(|c| c.is_ascii_alphanumeric()),
                    "case {prefix:?}: expected alphanumeric characters, got {id:?}"
                );
                assert!(
                    suffix.chars().any(|c| c.is_ascii_alphabetic()),
                    "case {prefix:?}: expected a letter after the prefix, got {id:?}"
                );
                assert!(
                    is_minted_id(&id, prefix),
                    "case {prefix:?}: an id this service mints is one it recognises, \
                     got {id:?}"
                );
            }
        }
    }

    #[test]
    fn a_drawn_id_is_neither_repeated_nor_derivable_from_the_one_before_it() {
        for prefix in PREFIXES {
            let ids: Vec<String> = (0..DRAWS).map(|_| drawn_id(prefix)).collect();

            let distinct: BTreeSet<&String> = ids.iter().collect();
            assert_eq!(
                distinct.len(),
                DRAWS,
                "case {prefix:?}: expected {DRAWS} distinct ids, got {}",
                distinct.len()
            );

            // A counter-derived id of a fixed width shares all but its last positions
            // across a run of draws; a drawn one varies in EVERY position.
            for position in 0..ID_SUFFIX_LEN {
                let seen: BTreeSet<char> = ids
                    .iter()
                    .filter_map(|id| id[prefix.len()..].chars().nth(position))
                    .collect();
                assert!(
                    seen.len() > 1,
                    "case {prefix:?}: position {position} holds the same character in every \
                     id, got {seen:?}"
                );
            }

            // Successive ids share no long leading run: a shared run as long as the
            // suffix itself is the counter's signature.
            let longest_shared = ids
                .windows(2)
                .map(|pair| {
                    pair[0]
                        .chars()
                        .zip(pair[1].chars())
                        .take_while(|(left, right)| left == right)
                        .count()
                        - prefix.len()
                })
                .max()
                .unwrap_or_default();
            assert!(
                longest_shared < ID_SUFFIX_LEN / 2,
                "case {prefix:?}: two ids minted back to back share {longest_shared} leading \
                 characters after the prefix"
            );
        }
    }

    #[test]
    fn a_drawn_id_avoids_the_values_the_collection_already_holds() {
        // The rows differ along what the collection already holds: nothing, one drawn id, a
        // whole CLASS of values a draw lands in often enough that a minter ignoring `taken`
        // fails here, and a predicate that claims every value is taken (where the draw
        // still has to answer an id of the right form rather than spin).
        let held = drawn_id(TEMPLATE_ID_PREFIX);
        let cases: [(&str, Taken, bool); 4] = [
            ("an empty collection", Box::new(|_: &str| false), true),
            (
                "a collection holding one id",
                Box::new(move |id: &str| id == held),
                true,
            ),
            (
                "a collection holding every id whose suffix opens with a digit",
                Box::new(|id: &str| {
                    id.strip_prefix(TEMPLATE_ID_PREFIX)
                        .and_then(|suffix| suffix.chars().next())
                        .is_some_and(|first| first.is_ascii_digit())
                }),
                true,
            ),
            (
                "a collection claiming every id",
                Box::new(|_: &str| true),
                false,
            ),
        ];
        for (case, taken, expect_free) in cases {
            for _ in 0..64 {
                let id = drawn_unique_id(TEMPLATE_ID_PREFIX, &taken);
                assert!(
                    is_minted_id(&id, TEMPLATE_ID_PREFIX),
                    "case {case:?}: expected an id of the minted form, got {id:?}"
                );
                assert!(
                    !expect_free || !taken(&id),
                    "case {case:?}: expected an id the collection does not hold, got {id:?}"
                );
            }
        }
    }

    #[test]
    fn only_a_value_of_the_minted_form_is_recognised_as_one() {
        let letters: String = "a".repeat(ID_SUFFIX_LEN);
        // The rows differ along every way a value can miss the form: the prefix, the
        // width (one short, one long), and the alphabet.
        let cases: [(&str, String, bool); 9] = [
            ("the drawn form", drawn_id(TEMPLATE_ID_PREFIX), true),
            (
                "an all-digit suffix of the minted width",
                format!("{TEMPLATE_ID_PREFIX}{}", "0".repeat(ID_SUFFIX_LEN)),
                true,
            ),
            (
                "a lower-case suffix",
                format!("{TEMPLATE_ID_PREFIX}{letters}"),
                true,
            ),
            (
                "an upper-case suffix",
                format!("{TEMPLATE_ID_PREFIX}{}", letters.to_uppercase()),
                true,
            ),
            ("the other collection's prefix", drawn_id(EXPERIMENT_ID_PREFIX), false),
            ("no prefix at all", letters.clone(), false),
            (
                "one character short of the minted width",
                format!("{TEMPLATE_ID_PREFIX}{}", "a".repeat(ID_SUFFIX_LEN - 1)),
                false,
            ),
            (
                "one character past the minted width",
                format!("{TEMPLATE_ID_PREFIX}{}", "a".repeat(ID_SUFFIX_LEN + 1)),
                false,
            ),
            (
                "a character outside the alphabet",
                format!("{TEMPLATE_ID_PREFIX}{}-", "a".repeat(ID_SUFFIX_LEN - 1)),
                false,
            ),
        ];
        for (case, value, expected) in cases {
            assert_eq!(
                is_minted_id(&value, TEMPLATE_ID_PREFIX),
                expected,
                "case {case:?}: expected is_minted_id({value:?}) to be {expected}"
            );
        }
    }
}
