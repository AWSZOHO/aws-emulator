// SPDX-License-Identifier: CC0-1.0

//! A `ListConfigurationSets` `NextToken` that arrives with whitespace around it is a
//! spelling this service never handed out, so it is refused rather than normalised into
//! the issued one.
//!
//! A continuation token is a value the service MINTS and the caller hands back unchanged,
//! so the values that name a position in a listing are exactly the strings the minter
//! writes. Whitespace around a value the CALLER composed is not part of that value, and
//! this service reads such a value with it removed — but a minted value is not composed by
//! the caller at all, so removing anything from it first would widen its acceptance set
//! past the minter's output set and resume the listing on a string the service never
//! issued. The padded spelling therefore names no position and earns the one refusal an
//! unusable cursor earns, while the page bound sent in the same request — a value the
//! caller does compose — is still read with its padding removed.
//!
//! The suites below are TABLES over what the rule generalises over: WHICH side the padding
//! sits on, WHICH whitespace it is written in (space, tab, carriage return, newline,
//! whitespace outside ASCII), HOW MUCH of it there is, and WHICH issued token is padded —
//! a token minted at every page boundary of the collection, under more than one page
//! bound, so no row depends on the bytes one cursor happened to carry. The token as issued
//! is the positive control in the same loop.
//!
//! The emulator, the stored collection and the refusal sentence are the sibling
//! `next_token_authentication` suite's, and the walk that collects the issued tokens is
//! `next_token_spelling`'s: every half of this rule drives the service through ONE front
//! door and holds it to ONE sentence.

use crate::next_token_authentication::{Harness, INVALID_NEXT_TOKEN, STORED_SETS};
use crate::next_token_spelling::{after, issued_tokens};

/// Every padding a caller can write around a token, as the percent-encoded bytes that
/// travel in the query string: `(case, what precedes the token, what follows it)`.
///
/// The rows are written encoded because that is what the request carries; `%20` is a
/// space, `%09` a tab, `%0D` a carriage return, `%0A` a newline and `%E2%80%83` is
/// U+2003 EM SPACE — whitespace that is not an ASCII byte, which a reader that normalises
/// also removes.
const PADDINGS: &[(&str, &str, &str)] = &[
    ("one leading space", "%20", ""),
    ("one trailing space", "", "%20"),
    ("one space on each side", "%20", "%20"),
    ("one leading tab", "%09", ""),
    ("one trailing newline", "", "%0A"),
    ("a carriage return and a newline before it", "%0D%0A", ""),
    ("several spaces on both sides", "%20%20%20", "%20%20"),
    ("mixed whitespace on both sides", "%20%09", "%0A%20"),
    ("whitespace outside ASCII on both sides", "%E2%80%83", "%E2%80%83"),
];

/// The page bounds each suite walks the collection at: enough of them that a padded token
/// is checked at more than one page boundary.
const PAGE_BOUNDS: &[usize] = &[1, 2, 3];

/// RULE: a `NextToken` names a position in this listing only in the spelling the service
/// minted, so one that arrives padded with whitespace is refused (HTTP 400
/// `BadRequestException`, naming the cursor) exactly like any other token this store never
/// issued — while the token as issued still resumes the page that follows.
#[tokio::test]
async fn a_padded_next_token_is_refused_and_the_issued_spelling_resumes() {
    let harness = Harness::with_stored_sets().await;
    for page_size in PAGE_BOUNDS.iter().copied() {
        for (page, issued) in issued_tokens(&harness, page_size).await {
            for (case, before, trailing) in PADDINGS {
                let sent = format!("{before}{issued}{trailing}");
                assert_ne!(
                    sent, issued,
                    "case page_size={page_size} after {page:?} {case}: the padded spelling \
                     must differ from the issued token"
                );
                let answer = harness
                    .list_sets(&format!("?PageSize={page_size}&NextToken={sent}"))
                    .await;
                assert_eq!(
                    answer.status, 400,
                    "case page_size={page_size} after {page:?} {case}: expected HTTP 400, \
                     got {} {}",
                    answer.status, answer.body
                );
                assert_eq!(
                    answer.error_code(),
                    "BadRequestException",
                    "case page_size={page_size} after {page:?} {case}: expected \
                     BadRequestException, got {}",
                    answer.body
                );
                assert_eq!(
                    answer.message(),
                    INVALID_NEXT_TOKEN,
                    "case page_size={page_size} after {page:?} {case}: expected the \
                     unusable-parameter sentence, got {:?}",
                    answer.message()
                );
                assert!(
                    answer.listed().is_empty(),
                    "case page_size={page_size} after {page:?} {case}: a refusal must carry \
                     no page, got {:?}",
                    answer.listed()
                );
            }

            // The positive control: the token as the service spelt it resumes exactly after
            // the page it was handed out with, so what the rows above are refused for is the
            // padding and nothing else.
            let resumed = harness
                .list_sets(&format!("?PageSize={page_size}&NextToken={issued}"))
                .await;
            let expected = after(&page, page_size);
            assert_eq!(
                resumed.status, 200,
                "case page_size={page_size} after {page:?} \"the issued spelling\": expected \
                 HTTP 200, got {} {}",
                resumed.status, resumed.body
            );
            assert_eq!(
                resumed.listed(),
                expected,
                "case page_size={page_size} after {page:?} \"the issued spelling\": expected \
                 {expected:?}, got {:?}",
                resumed.listed()
            );
        }
    }

    // None of those refusals moved anything: the listing still answers the whole collection
    // from the beginning.
    let all: Vec<String> = STORED_SETS.iter().map(|name| (*name).to_string()).collect();
    let answer = harness.list_sets("").await;
    assert_eq!(
        answer.listed(),
        all,
        "case \"the listing after every refusal\": expected {all:?}, got {:?}",
        answer.listed()
    );
}

/// RULE (the other side of the same line): padding around a value the CALLER composes is
/// not part of that value, so the page bound is still read when it arrives padded — in the
/// very same request that carries the cursor in the spelling the service minted.
///
/// The rows differ in which whitespace pads the bound and on which side, and in the count
/// the bound names, so the split is asserted over the class rather than at one value.
#[tokio::test]
async fn a_padded_page_size_is_still_read_beside_a_minted_cursor() {
    let harness = Harness::with_stored_sets().await;
    // The cursor after the first name, which every row below resumes from.
    let issued = issued_tokens(&harness, 1)
        .await
        .first()
        .map(|(_, token)| token.clone())
        .unwrap_or_else(|| panic!("case \"the first page\": expected a NextToken for the rest"));

    for (case, sent_bound, count) in [
        ("a bound of one, padded with spaces", "%201%20", 1_usize),
        ("a bound of two, padded with a tab", "%092", 2),
        ("a bound of two, padded with a newline", "2%0A", 2),
        (
            "a bound of three, padded with mixed whitespace",
            "%20%093%0A%20",
            3,
        ),
    ] {
        let answer = harness
            .list_sets(&format!("?PageSize={sent_bound}&NextToken={issued}"))
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected HTTP 200, got {} {}",
            answer.status, answer.body
        );
        let expected: Vec<String> = STORED_SETS
            .iter()
            .skip(1)
            .take(count)
            .map(|name| (*name).to_string())
            .collect();
        assert_eq!(
            answer.listed(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.listed()
        );
    }
}
