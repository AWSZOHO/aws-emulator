// SPDX-License-Identifier: CC0-1.0

//! How the ASSESSMENT FINDINGS listing reads the page size it was asked for.
//!
//! `ListAssessmentFindings` binds `MaxResults` to the `maxResults` query parameter
//! and targets a shape declaring the interval the page size is admitted by
//! (`smithy_query(query="operation",operation="ListAssessmentFindings")` ->
//! `MaxResults`), and Amazon MSK answers a value that is not a page size within that
//! interval a `BadRequestException` naming that member and STATING the interval
//! ([`page_size_range_message`]) rather than the service's generic parameter sentence
//! — so a caller learns the page size this listing admits, which is not the one the
//! other listings of this service page by. The sentence states what the member
//! admits, so a value past either bound and text that is no page size at all read it
//! alike, and it comes back before anything the request names is resolved: it is a
//! fact of the request alone, so a call naming no cluster this endpoint holds reads
//! it just the same.
//!
//! ZERO is the one value outside that interval the listing does not refuse: it names
//! no page at all rather than a page of a size, so the listing serves it as though
//! the request had bound no page size — which is what makes the absence of a resource
//! such a request names the answer it gets ([`SubmittedPageSize::NoPageAtAll`]).
//!
//! The framework's own walk range-checks a modelled member ahead of every handler,
//! and in the service's generic wording, so the reading lives here, in one function
//! both the handler ([`crate::ops::list_assessment_findings`]) and the seam that
//! keeps the walk from answering first ([`crate::service::page_size_order`]) ask, and
//! the two cannot disagree about which page sizes this listing admits.
//!
//! The interval itself is never spelled here: it is read off the operation's own
//! input schema, which is the same trait map the framework's walk checks a value
//! against, so the bound a message states is the bound the model declares.

/// The page-size member of a listing, as the WIRE carries it (`MaxResults`'
/// `httpQuery` name) — which is what a refusal of its value reports as the
/// parameter at fault.
pub const MAX_RESULTS_MEMBER: &str = "maxResults";

/// What Amazon MSK answers a findings page size outside the interval its member
/// declares: fixed text (`maxResults must be between `, ` and ` and `.`) around the
/// two bounds of that interval.
///
/// `min` and `max` come from the MODEL — the `@range` the member's target declares
/// ([`submitted_page_size`]) — never from the request: nothing the caller submitted
/// reaches the text.
pub fn page_size_range_message(min: &str, max: &str) -> String {
    format!("{MAX_RESULTS_MEMBER} must be between {min} and {max}.")
}

/// What the page size a request asked for is to this listing.
///
/// The reading a handler takes, and the one the seam in front of the modelled walk
/// takes, are the same reading: both the refused values and the one that names no
/// page at all have to be kept from that walk, which would answer every value outside
/// the declared interval alike and in the service's generic wording, and a value it
/// cannot read as the member's type in the deserializer's own words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubmittedPageSize {
    /// A page size this listing serves as asked: a value inside the declared
    /// interval, or a request binding no page size at all.
    AsAsked,
    /// ZERO: no page at all rather than a page of a size, so the listing serves the
    /// request as though it had bound no page size.
    NoPageAtAll,
    /// A page size the listing does not serve, with the sentence stating the interval
    /// it admits: answered from the REQUEST alone, before anything the request names
    /// is resolved. Every value bound to the member that is not a page size within
    /// that interval reads it — one past either bound, and text that is no page size
    /// at all, since the sentence states what the member admits rather than what
    /// arrived.
    Refused(String),
}

impl SubmittedPageSize {
    /// The sentence this reading states, or `None` for a page size the listing
    /// serves.
    pub fn refusal(&self) -> Option<&str> {
        match self {
            Self::AsAsked | Self::NoPageAtAll => None,
            Self::Refused(message) => Some(message),
        }
    }

    /// Whether the modelled walk has to be kept from answering this page size: it
    /// range-checks the member against the interval the model declares, so every
    /// value outside that interval is one this reading answers instead — the refused
    /// ones and the one that names no page at all alike.
    pub fn kept_from_the_modelled_walk(&self) -> bool {
        !matches!(self, Self::AsAsked)
    }
}

/// Where the page size `query` binds sits against the interval the member of
/// `input_schema` declares.
///
/// `input_schema` is the operation's own, so the member read and the interval
/// stated are the model's rather than this file's.
pub fn submitted_page_size(
    query: Option<&str>,
    input_schema: &::aws_smithy_schema::Schema,
) -> SubmittedPageSize {
    let Some(asked) = query
        .and_then(|query| ::service_common::bound_query_parameter(query, MAX_RESULTS_MEMBER))
    else {
        return SubmittedPageSize::AsAsked;
    };
    let Some(range) =
        ::service_common::validation_message::declared_range(input_schema, MAX_RESULTS_MEMBER)
    else {
        return SubmittedPageSize::AsAsked;
    };
    let (Some(min), Some(max)) = (range.min.as_deref(), range.max.as_deref()) else {
        return SubmittedPageSize::AsAsked;
    };
    let (Ok(low), Ok(high)) = (min.parse::<i128>(), max.parse::<i128>()) else {
        return SubmittedPageSize::AsAsked;
    };
    // Compared on the DECIMAL INTEGER the request wrote, whatever its magnitude,
    // rather than on the width of the member's own type: a value no integer type of
    // this emulator holds is still past the bound its digits run past. Text that is
    // no decimal integer at all is no page size either, and reads the same sentence,
    // which states what the member admits rather than what arrived.
    let asked = match decimal_integer(&asked) {
        None => return SubmittedPageSize::Refused(page_size_range_message(min, max)),
        Some(asked) => asked,
    };
    if (low..=high).contains(&asked) {
        SubmittedPageSize::AsAsked
    } else if asked == 0 {
        SubmittedPageSize::NoPageAtAll
    } else {
        SubmittedPageSize::Refused(page_size_range_message(min, max))
    }
}

/// `text` read as a decimal integer, or `None` when it is not one — which includes a
/// value whose digits run past the widest integer this emulator holds, since such a
/// value is past the bound on that side and reads the same sentence as any other
/// value that is no page size.
///
/// A Smithy integer is written in decimal on the wire, so an optional sign and at
/// least one ASCII digit is the whole grammar a page size can arrive in.
fn decimal_integer(text: &str) -> Option<i128> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse::<i128>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The findings listing's own input schema: the shape whose `MaxResults`
    /// declares the interval under test.
    const FINDINGS: &::aws_smithy_schema::Schema =
        crate::ops::types::LIST_ASSESSMENT_FINDINGS_INPUT_SCHEMA;

    /// RULE: every value bound to the page-size member that is not a page size
    /// within the interval the member declares reads the sentence stating that
    /// interval — one past either bound and text that is no page size at all alike;
    /// zero names no page at all and is served as though no page size had been bound;
    /// and a page size inside the interval, either published bound, or no page size
    /// bound at all is served as asked.
    ///
    /// The rows differ along where the value sits relative to each bound, the form
    /// the value takes, and the other pairs the request line carries.
    #[test]
    fn a_page_size_outside_the_declared_interval_states_that_interval() {
        let stated = page_size_range_message("1", "500");
        let refused = SubmittedPageSize::Refused(stated.clone());
        let no_page = SubmittedPageSize::NoPageAtAll;
        // (case, the query string, how the page size is read)
        let rows: Vec<(&str, Option<&str>, SubmittedPageSize)> = vec![
            ("one above the declared maximum", Some("maxResults=501"), refused.clone()),
            ("far above it", Some("maxResults=100000"), refused.clone()),
            ("zero, which names no page at all", Some("maxResults=0"), no_page.clone()),
            ("negative", Some("maxResults=-1"), refused.clone()),
            (
                "wider than the member's own type, and still past the maximum",
                Some("maxResults=2147483648"),
                refused.clone(),
            ),
            (
                "wider than any integer this emulator holds, past the maximum",
                Some("maxResults=99999999999999999999999999999999999999999999"),
                refused.clone(),
            ),
            (
                "wider than that type below, and still under the minimum",
                Some("maxResults=-2147483649"),
                refused.clone(),
            ),
            (
                "wider than any integer this emulator holds, under the minimum",
                Some("maxResults=-99999999999999999999999999999999999999999999"),
                refused.clone(),
            ),
            (
                "written with a sign, above the maximum",
                Some("maxResults=%2B501"),
                refused.clone(),
            ),
            (
                "zero, beside the other pairs the listing binds",
                Some("category=CAPACITY&maxResults=0&nextToken=a"),
                no_page.clone(),
            ),
            (
                "above it, beside those pairs",
                Some("category=CAPACITY&maxResults=501&nextToken=a"),
                refused.clone(),
            ),
            ("at the declared maximum", Some("maxResults=500"), SubmittedPageSize::AsAsked),
            ("at the declared minimum", Some("maxResults=1"), SubmittedPageSize::AsAsked),
            ("inside it", Some("maxResults=250"), SubmittedPageSize::AsAsked),
            (
                "text that is no decimal integer",
                Some("maxResults=abc"),
                refused.clone(),
            ),
            (
                "a number that is no decimal integer",
                Some("maxResults=5e2"),
                refused.clone(),
            ),
            (
                "a bound with no value at all",
                Some("maxResults="),
                refused.clone(),
            ),
            ("no page size bound at all", Some("nextToken=a"), SubmittedPageSize::AsAsked),
            ("no query at all", None, SubmittedPageSize::AsAsked),
        ];

        for (case, query, expected) in rows {
            let answered = submitted_page_size(query, FINDINGS);
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
            // Every page size this reading answers instead of the modelled walk — the
            // refused ones and the one that names no page at all — is one that walk
            // has to be kept from.
            assert_eq!(
                answered.kept_from_the_modelled_walk(),
                expected != SubmittedPageSize::AsAsked,
                "case {case:?}: the walk must be kept from exactly the page sizes this \
                 reading answers, got {answered:?}"
            );
        }
    }
}
