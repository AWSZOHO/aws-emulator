// SPDX-License-Identifier: CC0-1.0

//! The page SIZE each paginated listing of this service accepts, and the words it refuses one
//! outside that bound with.
//!
//! # The rule
//!
//! Every listing of this service pages with `MaxResults`, modelled `@range` 1..500
//! (`smithy_query query="shape" shape="MaxResults"`), and the page size it ACCEPTS, together
//! with the body it refuses another one in, is a fact of the SURFACE serving the listing
//! rather than of that shared member. This module is where both are stated, for the two
//! surfaces whose recordings show one:
//!
//! * The SSE-connect surface reads the page size off the request line itself, before the
//!   model's own bound is reached: it pages by a positive page size no greater than
//!   [`SSE_PAGE_SIZE_MAX`], refuses one ABOVE that cap with the sentence
//!   [`sse_page_size_message`] — naming the parameter as the query string spells it and the
//!   interval it pages by, and nothing of the value sent — and reads one that is not positive
//!   as NO page size at all, answering as it answers a request that asks for none. That last
//!   reading is the one this service gives every member whose value names nothing it can use
//!   (an empty `NextToken` is no token: [`super::page_start_or_reject`]).
//! * The network-scope surface — the one surface of this service whose refusals carry a
//!   prerequisite code of their own ("Only the network scope operations return this value":
//!   `smithy_query query="shape" shape="ValidationException"`, member `ReasonCode`) — pages by
//!   the whole range its `MaxResults` documentation publishes ("The maximum number of results
//!   to return. Valid values are from 1 to 500.": `smithy_query query="doc"
//!   shape="ListNetworkScopesRequest" member="MaxResults"`), and refuses a value outside it in
//!   this service's field-validation envelope — [`REASON_FIELD_VALIDATION_FAILED`] over one
//!   `Fields` entry — with the sentence [`page_size_range_message`], which names the member as
//!   the API spells it and the interval it admits.
//!
//! Every other listing keeps the constraint walk's own clause over the modelled range, which
//! `crate::service`'s refusal renderer already words as AWS words it.
//!
//! # Where the rule is enforced
//!
//! The framework's centralized walk is deserialize -> validate -> handle, and the validate step
//! enforces the modelled `@range` before any handler runs: a handler can therefore neither
//! serve a page size the model's bound has refused nor refuse one it admits. The one seam
//! ahead of that walk is the operation `Service::override_operation` hands back, so the reading
//! above is applied there (`crate::service`'s page-size front), over the names and the
//! sentences stated here.

use super::{field_rejection, REASON_FIELD_VALIDATION_FAILED};
use crate::ops::types::ValidationException;

/// The smallest page size any listing of this service pages by: the minimum the shared
/// `MaxResults` member declares.
pub const PAGE_SIZE_MIN: i32 = 1;

/// The greatest page size a listing of the SSE-connect surface pages by, which is narrower
/// than the modelled maximum: the cap that surface's own refusal names.
pub const SSE_PAGE_SIZE_MAX: i32 = 100;

/// The member a listing carries its page size in, as the QUERY STRING spells it
/// (`@httpQuery("maxResults")` on each listing's request shape) — the spelling the SSE-connect
/// surface's sentence names the parameter with, because that surface reads it off the request
/// line. The field-validation envelope names it as the API spells the MEMBER instead, which is
/// read off the model rather than written here (`crate::service`'s page-size front).
pub const FIELD_MAX_RESULTS: &str = "maxResults";

/// Whether `listing` is one whose page size the SSE-connect surface reads off the request
/// line: the listings over SSE connects, over their transit gateway attachments and over the
/// Regions an SSE provider offers — every paginated operation of that surface that binds its
/// page size to the QUERY STRING (`smithy_query query="operation"`).
///
/// `GetSseConnectRoutes` is deliberately absent: its `MaxResults` is carried in the request
/// BODY, where this surface's request-line reader never sees it, so it pages by the modelled
/// range like every listing of any other surface.
///
/// Stated as the operation NAMES the framework resolves a request to, because the bound
/// belongs to the operation and not to a member: the shared `MaxResults` carries one `@range`
/// for all of them.
pub fn caps_page_size(listing: &str) -> bool {
    matches!(
        listing,
        "ListSseConnects" | "ListSseConnectTransitGatewayAttachments" | "ListSSERegions"
    )
}

/// Whether `listing` is served by the network-scope surface, whose page-size refusal carries
/// this service's field-validation envelope over [`page_size_range_message`]. See the module
/// docs.
pub fn states_page_size_range(listing: &str) -> bool {
    matches!(listing, "ListNetworkScopes" | "ListNetworkScopePrincipals")
}

/// What a listing of the SSE-connect surface makes of the page size it was asked for. See the
/// module docs: the cap is a bound on the REQUEST, while a value naming no page at all is read
/// as an absent member rather than refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CappedPageSize {
    /// The listing pages by the size it was asked for.
    AsAsked,
    /// The value names no page at all, so the listing answers as it answers a request that
    /// asks for no page size.
    NoPageSize,
    /// Above the cap this surface pages by: refused with [`sse_page_size_refusal`].
    AboveTheCap,
}

/// How a listing of the SSE-connect surface reads the page size `requested`.
pub fn read_capped_page_size(requested: i32) -> CappedPageSize {
    if requested < PAGE_SIZE_MIN {
        CappedPageSize::NoPageSize
    } else if requested > SSE_PAGE_SIZE_MAX {
        CappedPageSize::AboveTheCap
    } else {
        CappedPageSize::AsAsked
    }
}

/// The sentence a listing of the SSE-connect surface refuses a page size above its cap with:
/// the parameter as the query string spells it and the interval that surface pages by, and
/// nothing of the value the caller sent.
pub fn sse_page_size_message() -> String {
    format!("Invalid {FIELD_MAX_RESULTS}; must be between {PAGE_SIZE_MIN} and {SSE_PAGE_SIZE_MAX}.")
}

/// The modelled `ValidationException` (HTTP 400) a listing of the SSE-connect surface answers
/// for a page size above its cap: the sentence alone, with no `Reason` and no `Fields` — it is
/// that surface's own request-line reader refusing the request, not the field validator whose
/// envelope [`page_size_range_refusal`] carries.
pub fn sse_page_size_refusal() -> ValidationException {
    ValidationException {
        message: sse_page_size_message(),
        reason: None,
        reason_code: None,
        fields: None,
    }
}

/// The sentence the network-scope surface refuses a page size with: the member as the API
/// spells it and the interval it admits, both read off the model by the caller, and nothing of
/// the value the caller sent.
pub fn page_size_range_message(member: &str, min: &str, max: &str) -> String {
    format!("The value for {member} isn't valid. Specify a value from {min} to {max}.")
}

/// The modelled `ValidationException` (HTTP 400) the network-scope surface answers for a page
/// size outside the range its `MaxResults` declares: this service's field-validation envelope
/// ([`field_rejection`]) over [`page_size_range_message`], so a client finds WHICH member it
/// must change in `Fields` without reading the prose.
pub fn page_size_range_refusal(member: &str, min: &str, max: &str) -> ValidationException {
    field_rejection(
        member,
        REASON_FIELD_VALIDATION_FAILED,
        page_size_range_message(member, min, max),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a listing of the SSE-connect surface pages by a positive page size no greater
    /// than its cap, refuses one above the cap and reads one that is not positive as no page
    /// size at all. The rows differ along where the value sits against each bound, including
    /// both bounds themselves and the modelled maximum.
    #[test]
    fn the_capped_surface_pages_by_a_positive_size_no_greater_than_its_cap() {
        // (case, requested page size, how it is read)
        let rows: &[(&str, i32, CappedPageSize)] = &[
            ("at the cap", SSE_PAGE_SIZE_MAX, CappedPageSize::AsAsked),
            ("one below the cap", SSE_PAGE_SIZE_MAX - 1, CappedPageSize::AsAsked),
            ("one above the cap", SSE_PAGE_SIZE_MAX + 1, CappedPageSize::AboveTheCap),
            ("at the modelled maximum", 500, CappedPageSize::AboveTheCap),
            ("above the modelled maximum", 100_000, CappedPageSize::AboveTheCap),
            ("at the smallest page", PAGE_SIZE_MIN, CappedPageSize::AsAsked),
            ("no page at all", 0, CappedPageSize::NoPageSize),
            ("below no page at all", -7, CappedPageSize::NoPageSize),
        ];

        for (case, requested, expected) in rows {
            let read = read_capped_page_size(*requested);
            assert_eq!(
                read, *expected,
                "case {case:?}: expected the page size {requested} read as {expected:?}, got {read:?}"
            );
        }
    }

    /// RULE: the sentence that surface refuses a page size above its cap with names the
    /// parameter and the interval it pages by, and carries neither a reason nor a field list.
    #[test]
    fn the_capped_refusal_states_the_sentence_alone() {
        let refusal = sse_page_size_refusal();
        assert_eq!(
            refusal.message, "Invalid maxResults; must be between 1 and 100.",
            "the sentence names the parameter and the bounds, got {refusal:?}"
        );
        assert!(
            refusal.reason.is_none() && refusal.fields.is_none(),
            "this surface states the sentence alone, got {refusal:?}"
        );
    }

    /// RULE: the field-validation refusal names the member and the interval it was handed, in
    /// both the message and its one `Fields` entry. The rows differ along the member and the
    /// bounds, which the caller reads off the model.
    #[test]
    fn the_range_refusal_names_the_member_and_the_interval() {
        // (case, member, min, max, the sentence expected)
        let rows: &[(&str, &str, &str, &str, &str)] = &[
            (
                "the page size member at the modelled range",
                "MaxResults",
                "1",
                "500",
                "The value for MaxResults isn't valid. Specify a value from 1 to 500.",
            ),
            (
                "another member and another interval",
                "Principals",
                "1",
                "100",
                "The value for Principals isn't valid. Specify a value from 1 to 100.",
            ),
        ];

        for (case, member, min, max, expected) in rows {
            let refusal = page_size_range_refusal(member, min, max);
            assert_eq!(
                refusal.message, *expected,
                "case {case:?}: expected the sentence {expected:?}, got {refusal:?}"
            );
            assert_eq!(
                refusal.reason.as_deref(),
                Some(REASON_FIELD_VALIDATION_FAILED),
                "case {case:?}: a member at fault classifies as a field validation, got {refusal:?}"
            );
            let fields = refusal.fields.clone().unwrap_or_default();
            assert_eq!(
                fields.len(),
                1,
                "case {case:?}: one member is at fault, so one Fields entry is due, got {refusal:?}"
            );
            assert_eq!(
                (fields[0].name.as_str(), fields[0].message.as_str()),
                (*member, *expected),
                "case {case:?}: the entry names the member and carries the sentence, got {refusal:?}"
            );
        }
    }

    /// RULE: the two surfaces are disjoint, so a listing reads its page size one way.
    #[test]
    fn a_listing_is_served_by_at_most_one_of_the_two_surfaces() {
        for listing in [
            "ListSseConnects",
            "ListSseConnectTransitGatewayAttachments",
            "ListSSERegions",
            "GetSseConnectRoutes",
            "ListNetworkScopes",
            "ListNetworkScopePrincipals",
            "ListAttachments",
            "DescribeGlobalNetworks",
        ] {
            assert!(
                !(caps_page_size(listing) && states_page_size_range(listing)),
                "case {listing:?}: a listing cannot be served by both surfaces"
            );
        }
    }
}
