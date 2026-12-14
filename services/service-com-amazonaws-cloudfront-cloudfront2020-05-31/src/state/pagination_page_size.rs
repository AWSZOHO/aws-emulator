// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a listing's PAGE SIZE — the companion of
//! [`super::pagination_markers`] for the other pagination argument every listing of this API
//! carries.
//!
//! `MaxItems` is an `integer` bound to a query parameter on every listing, so a request can
//! state a page size in three ways this service cannot serve, and they are different defects:
//!
//! * a value the parameter's TYPE cannot take — anything that is not an integer the member can
//!   hold — never reaches the operation at all: it fails where the request is read into the
//!   input, and the surfaces that report it report that PARSE rather than any rule about page
//!   sizes ([`unreadable_integer_message`]), naming the value it could not read;
//! * a value that is no COUNT of items at all — a negative one, which bounds nothing — is
//!   refused as the argument it is, in the words every listing of this service states that rule
//!   in (`crate::state::MAX_ITEMS_INVALID_MESSAGE`);
//! * a count the published bound on the parameter excludes — a count this API admits as a
//!   number of items, below the smallest page the listing serves — is a value outside a
//!   constraint this API publishes, which is stated in the frame every constraint violation of
//!   this API is stated in ([`page_size_below_minimum_message`]) — the member, the value it
//!   carried and the bound it broke — and answered under the code an unreadable request carries
//!   (`crate::service::envelope`), exactly as a pagination TOKEN outside its published pattern
//!   is ([`super::unreadable_pagination_token_message`]).
//!
//! Which listing reports which is recorded behaviour of that listing rather than something its
//! model predicts: the model declares `MaxItems` as a plain unconstrained `integer` everywhere
//! (`smithy_query(query="operation",operation="ListKeyValueStores")`), so both the bound and
//! the member a refusal names it by come from what the service answers.

/// The member a refusal of the KEY VALUE STORE listing's page size names it by: the name the
/// SERVICE states for that parameter in the refusal, which is not the name of the query
/// parameter it travelled in — the same way that listing's marker refusal names the token
/// ([`super::PAGINATION_TOKEN_MEMBER`]).
pub const PAGE_SIZE_MEMBER: &str = "maxResults";

/// The smallest page the KEY VALUE STORE listing admits.
///
/// Recorded behaviour of that listing: a request asking for a page of fewer items than this is
/// refused against the bound rather than served an empty page, which is what this API publishes
/// about the parameter even though the member it travels in declares no `@range` at all.
pub const MIN_PAGE_SIZE: i32 = 1;

/// The sentence a page size below the minimum published for `member` is refused with.
///
/// The frame is the one every constraint violation of this API is stated in — the member, the
/// value it carried and the constraint it broke — because that is what the defect IS, which is
/// also what decides the code it is answered under (`crate::service::envelope`). The value is
/// the one the request submitted and the bound is the one the API publishes, so the sentence
/// carries nothing else.
pub fn page_size_below_minimum_message(member: &str, value: i32, minimum: i32) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member}' failed to satisfy \
         constraint: Member must have value greater than or equal to {minimum}"
    )
}

/// The sentence a page size the parameter's integer type cannot take is refused with, for the
/// surfaces that report that read failure rather than a rule about page sizes.
///
/// The value is the text the query parameter carried, which is the only thing there is to say
/// about a value nothing could read — echoed as every clause of this service quotes one,
/// through the workspace's one character-boundary-safe elision held to this service's own
/// ceiling, so a caller cannot amplify one request into an arbitrarily long response.
pub fn unreadable_integer_message(value: &str) -> String {
    format!(
        "'{}' can not be converted to Integer",
        service_common::validation::quoted_echo_up_to(value, MAX_ECHOED_PAGE_SIZE)
    )
}

/// The most bytes of a submitted page size a refusal echoes — the ceiling this service holds
/// every echoed pagination argument to ([`super::unreadable_pagination_token_message`]).
const MAX_ECHOED_PAGE_SIZE: usize = 256;

/// The sentence the KEY VALUE STORE listing refuses `max_items` with for its published FLOOR,
/// or `None` when the page size it asks for is not a count below that floor.
///
/// The ONE place that bound is weighed, so the handler and anything else reading the parameter
/// cannot disagree about which sizes it admits. Two requests state no count below the floor: a
/// request that names NO size asks for the listing's default, and a NEGATIVE size is no count
/// of items at all — which this service refuses as the argument it is, in the words every
/// listing states that rule in ([`super::MAX_ITEMS_INVALID_MESSAGE`]), rather than against a
/// bound on the counts it serves.
pub fn key_value_store_page_size_refusal(max_items: Option<i32>) -> Option<String> {
    let requested = max_items?;
    (0..MIN_PAGE_SIZE)
        .contains(&requested)
        .then(|| page_size_below_minimum_message(PAGE_SIZE_MEMBER, requested, MIN_PAGE_SIZE))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bound is weighed at each end: the smallest page the listing admits is served, a
    /// count below it is refused naming that member and that bound, and the two requests that
    /// state no count below the floor — no size at all, and a value that is no count of items
    /// — are no statement about the bound.
    #[test]
    fn a_page_size_is_weighed_against_the_published_minimum() {
        // (case, the size asked for, the sentence it is refused with or None) — the published
        // bound, each side of it, the zero the bound excludes, a negative size and the absent
        // parameter.
        let rows: [(&str, Option<i32>, Option<String>); 6] = [
            ("the published floor", Some(MIN_PAGE_SIZE), None),
            ("one page past the floor", Some(MIN_PAGE_SIZE + 1), None),
            ("a page size far above the floor", Some(1_000), None),
            (
                "the zero the bound excludes",
                Some(0),
                Some(
                    "1 validation error detected: Value '0' at 'maxResults' failed to satisfy \
                     constraint: Member must have value greater than or equal to 1"
                        .to_string(),
                ),
            ),
            ("a value that is no count of items", Some(-7), None),
            ("no page size at all", None, None),
        ];
        for (case, requested, expected) in rows {
            let actual = key_value_store_page_size_refusal(requested);
            assert_eq!(
                actual, expected,
                "case {case:?} ({requested:?}): expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// The parse sentence states the value nothing could read, and nothing else — and elides a
    /// value long enough to amplify one request into a long answer.
    #[test]
    fn an_unreadable_page_size_sentence_states_the_value_it_could_not_read() {
        let long = "9".repeat(MAX_ECHOED_PAGE_SIZE * 2);
        // (case, the text the parameter carried) — a word, a word with digits in it, a
        // fractional number, a number past the member's own type, the empty value and a value
        // far longer than any number.
        let rows: [(&str, &str); 6] = [
            ("a word", "abc"),
            ("a number written out", "five"),
            ("a fractional number", "1.5"),
            ("a number past the member's type", "99999999999"),
            ("the empty value", ""),
            ("a value far longer than any number", long.as_str()),
        ];
        for (case, value) in rows {
            let actual = unreadable_integer_message(value);
            assert!(
                actual.ends_with("' can not be converted to Integer"),
                "case {case:?}: expected the parse sentence, got {actual:?}"
            );
            if value.len() <= MAX_ECHOED_PAGE_SIZE {
                assert_eq!(
                    actual,
                    format!("'{value}' can not be converted to Integer"),
                    "case {case:?}: expected the value echoed in full, got {actual:?}"
                );
            } else {
                assert!(
                    actual.contains(&format!("[{} bytes]", value.len())),
                    "case {case:?}: the elision must state the length that was sent, got \
                     {actual:?}"
                );
            }
        }
    }
}
