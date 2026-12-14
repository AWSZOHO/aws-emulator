// SPDX-License-Identifier: CC0-1.0

//! What this service answers a listing's PAGINATION ARGUMENTS with when it cannot serve
//! them, end to end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing, the query
//! binding, the handler (or the request boundary, for a value no handler ever sees) and the
//! restXml error envelope — the same path a client takes. Three rules, one per argument and
//! per layer that reads it:
//!
//! * a `Marker` that is no resume point is refused with the sentence THAT LISTING states for
//!   the condition, under its modelled `InvalidArgument` (400). The listings that answer with
//!   the distribution IDs a referenced resource selects state that the marker they were
//!   handed is not one of theirs and report the value back; the distribution listings of the
//!   connection surface state the constraint on the parameter, spelling the resource as that
//!   surface spells it; and the listings recorded before them keep their own spelling of the
//!   same constraint. Which sentence a listing states is a property of the LISTING, so every
//!   value submitted to one listing is refused in the same words;
//! * a `MaxItems` the parameter's integer type cannot take never reaches the operation: it
//!   fails where the request is read into the input, and the listings of the connection
//!   surface report that READ failure (`MalformedInput`, 400, naming the text nothing could
//!   read as an integer) while every other listing reports the page-size rule
//!   (`InvalidArgument`, 400);
//! * a `MaxItems` the type takes and a bound the API publishes for the parameter excludes is a
//!   value outside a published constraint, which this API answers as it answers every one of
//!   them (`MalformedXML`, 400) in the frame every constraint violation is stated in — naming
//!   the member, the value and the bound. The key value store listing is the one that
//!   publishes such a floor, as it is the one that publishes a pattern for its token; a value
//!   that is no COUNT of items at all is the argument error every listing states instead.
//!
//! The rows differ along what the rules generalise over: the LISTING (each member of both
//! marker families, plus a control from the listings recorded before them), the FORM of the
//! refused marker (another word, a hyphenated name, a bare number, a UUID, an identifier of
//! the right shape in the wrong case), the FORM of the unreadable page size (a word, a number
//! written out, a fractional number, a number past the member's own type, the empty value, a
//! percent escape) and each side of the published floor.
//!
//! The harness (the router, the request helper and the element scanner) is the distribution
//! lifecycle suite's — reused rather than copied.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::{
    MAX_ITEMS_INVALID_MESSAGE, MIN_PAGE_SIZE, PAGE_SIZE_MEMBER,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{call, emulator, Answer, API_VERSION};

/// The code every refusal of an argument this API models an argument error for carries.
const INVALID_ARGUMENT: &str = "InvalidArgument";

/// The code a value the request could not be READ with carries: a protocol-level parse
/// failure, raised before any operation sees the value.
const MALFORMED_INPUT: &str = "MalformedInput";

/// The code a value outside a constraint this API publishes carries, whichever layer read the
/// constraint.
const MALFORMED_XML: &str = "MalformedXML";

/// An identifier of the resource a scoped listing is about: any value, since every row below
/// is refused for its pagination argument BEFORE the listing resolves the resource it is
/// scoped to (each listing's own suite covers that resolution).
const SCOPE_ID: &str = "216adef6-5c7f-47e4-b989-5492eafa07d3";

/// The same, for the one scoped listing whose resource is addressed by a namespace-prefixed
/// identifier rather than a UUID: a value of the form that listing reads its path label as,
/// since a label outside that form is refused for the LABEL before any pagination argument is
/// read (that listing's own suite covers it).
const VPC_ORIGIN_SCOPE_ID: &str = "vo_ABCDEFGHIJKLM";

/// Which sentence a listing states for a `Marker` that is no resume point.
#[derive(Clone, Copy)]
enum MarkerSentence {
    /// The listing reports the marker it was handed back.
    Supplied,
    /// The listing states the constraint on the parameter, with the kind spelled as it spells
    /// it.
    Constraint(&'static str),
}

impl MarkerSentence {
    /// The whole sentence this listing refuses `marker` with.
    fn stated(self, marker: &str) -> String {
        match self {
            Self::Supplied => format!("Invalid marker supplied: {marker}"),
            Self::Constraint(kind) => format!("Marker must be a valid {kind}"),
        }
    }
}

/// One listing under test: its request line up to the pagination arguments, and the sentence
/// it states for an unusable `Marker`.
struct Listing {
    case: &'static str,
    /// The request line up to (and including) the separator a pagination argument is appended
    /// after, so a row appends `Marker=…` or `MaxItems=…` to it.
    base: String,
    sentence: MarkerSentence,
    /// The code and sentence this listing answers a page size its integer type cannot take
    /// with.
    unreadable_size: (&'static str, UnreadableSize),
}

/// Which answer a listing gives a page size the parameter's integer type cannot take.
#[derive(Clone, Copy)]
enum UnreadableSize {
    /// The READ failure, naming the text nothing could read as an integer.
    Parse,
    /// The rule a page size has to satisfy, in the words every listing recorded before the
    /// connection surface states it in.
    PageSizeRule,
}

impl UnreadableSize {
    /// The whole sentence this listing refuses the page size `value` with.
    fn stated(self, value: &str) -> String {
        match self {
            Self::Parse => format!("'{value}' can not be converted to Integer"),
            Self::PageSizeRule => MAX_ITEMS_INVALID_MESSAGE.to_string(),
        }
    }
}

/// Every listing the marker and page-size rules are read across: the five that answer with
/// the distribution IDs a referenced resource selects, the two of the connection surface, and
/// one control from the listings recorded before them.
fn listings() -> Vec<Listing> {
    let supplied: [(&'static str, String); 5] = [
        (
            "the distributions of one key group",
            format!("/{API_VERSION}/distributionsByKeyGroupId/{SCOPE_ID}?"),
        ),
        (
            "the distributions of one origin request policy",
            format!("/{API_VERSION}/distributionsByOriginRequestPolicyId/{SCOPE_ID}?"),
        ),
        (
            "the distributions of one cache policy",
            format!("/{API_VERSION}/distributionsByCachePolicyId/{SCOPE_ID}?"),
        ),
        (
            "the distributions of one response headers policy",
            format!("/{API_VERSION}/distributionsByResponseHeadersPolicyId/{SCOPE_ID}?"),
        ),
        (
            "the distributions of one VPC origin",
            format!("/{API_VERSION}/distributionsByVpcOriginId/{VPC_ORIGIN_SCOPE_ID}?"),
        ),
    ];
    let mut rows: Vec<Listing> = supplied
        .into_iter()
        .map(|(case, base)| Listing {
            case,
            base,
            sentence: MarkerSentence::Supplied,
            // These listings were recorded before the connection surface, so they state the
            // page-size rule.
            unreadable_size: (INVALID_ARGUMENT, UnreadableSize::PageSizeRule),
        })
        .collect();
    rows.push(Listing {
        case: "the distributions of one connection mode",
        base: format!("/{API_VERSION}/distributionsByConnectionMode/direct?"),
        sentence: MarkerSentence::Constraint("distribution Id"),
        unreadable_size: (MALFORMED_INPUT, UnreadableSize::Parse),
    });
    rows.push(Listing {
        case: "the distributions of one connection function",
        base: format!(
            "/{API_VERSION}/distributionsByConnectionFunction\
             ?ConnectionFunctionIdentifier={SCOPE_ID}&"
        ),
        sentence: MarkerSentence::Constraint("distribution Id"),
        unreadable_size: (MALFORMED_INPUT, UnreadableSize::Parse),
    });
    rows.push(Listing {
        case: "the distributions of the account, the control",
        base: format!("/{API_VERSION}/distribution?"),
        sentence: MarkerSentence::Constraint("Distribution Id"),
        unreadable_size: (INVALID_ARGUMENT, UnreadableSize::PageSizeRule),
    });
    rows
}

/// The forms of a value that is no resume point of ANY of those listings: each is ill-formed
/// as a distribution id, so what a row asserts is the sentence rather than which resource the
/// value could have named.
const UNUSABLE_MARKERS: [(&str, &str); 5] = [
    ("another word", "not-a-distribution-id"),
    ("a hyphenated name", "tenant-distribution"),
    ("a bare number", "12345"),
    ("a UUID, which no distribution id is", SCOPE_ID),
    ("an id of the right shape in the wrong case", "e1aaaaaaaaaaaa"),
];

/// The forms of a page size the parameter's integer type cannot take: the value as the
/// request writes it, and the value as the service reads it back off the query string.
const UNREADABLE_SIZES: [(&str, &str, &str); 6] = [
    ("a word", "abc", "abc"),
    ("a number written out", "five", "five"),
    ("a fractional number", "1.5", "1.5"),
    (
        "a number past the member's own type",
        "99999999999",
        "99999999999",
    ),
    ("the empty value", "", ""),
    // `%20` is a space, which the request boundary decodes before reading it as an integer.
    ("a percent-escaped space", "%20", " "),
];

/// `GET {base}{argument}`.
async fn page(router: &MultiServiceRouter, base: &str, argument: &str) -> Answer {
    call(router, "GET", &format!("{base}{argument}"), None, None).await
}

/// The `Message` a refusal states.
fn message(answer: &Answer) -> String {
    answer
        .root()
        .find_text("Message")
        .unwrap_or_default()
        .to_string()
}

/// A `Marker` that is no resume point is refused 400 `InvalidArgument` under the sentence its
/// listing states for that condition — the same sentence whatever form the value took.
#[tokio::test]
async fn an_unusable_marker_is_refused_in_the_words_its_listing_states() {
    let router = emulator();

    for listing in listings() {
        for (form, marker) in UNUSABLE_MARKERS {
            let case = format!("{} / {form}", listing.case);
            let answer = page(&router, &listing.base, &format!("Marker={marker}")).await;
            assert_eq!(
                answer.status, 400,
                "case {case:?} ({marker:?}): expected HTTP 400, got {} with {}",
                answer.status, answer.raw
            );
            assert_eq!(
                answer.error_code(),
                INVALID_ARGUMENT,
                "case {case:?} ({marker:?}): expected {INVALID_ARGUMENT}, got {:?} in {}",
                answer.error_code(),
                answer.raw
            );
            let expected = listing.sentence.stated(marker);
            let actual = message(&answer);
            assert_eq!(
                actual, expected,
                "case {case:?} ({marker:?}): expected the sentence {expected:?}, got {actual:?}"
            );
        }
    }
}

/// A `MaxItems` the parameter's integer type cannot take is refused before any operation sees
/// it, under the code and the sentence its listing answers that read failure with — over
/// every form such a value takes.
#[tokio::test]
async fn a_page_size_the_type_cannot_take_is_refused_as_its_listing_reports_it() {
    let router = emulator();

    for listing in listings() {
        let (code, sentence) = listing.unreadable_size;
        for (form, written, read_back) in UNREADABLE_SIZES {
            let case = format!("{} / {form}", listing.case);
            let answer = page(&router, &listing.base, &format!("MaxItems={written}")).await;
            assert_eq!(
                answer.status, 400,
                "case {case:?} ({written:?}): expected HTTP 400, got {} with {}",
                answer.status, answer.raw
            );
            assert_eq!(
                answer.error_code(),
                code,
                "case {case:?} ({written:?}): expected {code}, got {:?} in {}",
                answer.error_code(),
                answer.raw
            );
            let expected = sentence.stated(read_back);
            let actual = message(&answer);
            assert_eq!(
                actual, expected,
                "case {case:?} ({written:?}): expected the sentence {expected:?}, got \
                 {actual:?}"
            );
        }
    }
}

/// The published FLOOR on a page size: the key value store listing refuses a count below it as
/// the constraint violation it is, naming the member, the value and the bound — while a value
/// that is no count of items at all stays the argument error every listing states, and the
/// floor itself and the sizes above it are served.
#[tokio::test]
async fn a_page_size_under_the_published_floor_is_refused_against_that_bound() {
    let router = emulator();
    let base = format!("/{API_VERSION}/key-value-store?");

    // The counts this API admits below the floor: with a floor of one, the zero that asks for
    // a page of no items.
    for size in 0..MIN_PAGE_SIZE {
        let answer = page(&router, &base, &format!("MaxItems={size}")).await;
        assert_eq!(
            answer.status, 400,
            "case a count below the floor ({size}): expected HTTP 400, got {} with {}",
            answer.status, answer.raw
        );
        assert_eq!(
            answer.error_code(),
            MALFORMED_XML,
            "case a count below the floor ({size}): expected {MALFORMED_XML}, got {:?} in {}",
            answer.error_code(),
            answer.raw
        );
        let expected = format!(
            "1 validation error detected: Value '{size}' at '{PAGE_SIZE_MEMBER}' failed to \
             satisfy constraint: Member must have value greater than or equal to {MIN_PAGE_SIZE}"
        );
        let actual = message(&answer);
        assert_eq!(
            actual, expected,
            "case a count below the floor ({size}): expected the bound it broke, got {actual:?}"
        );
    }

    // A value that is no count of items is the argument error instead: the bound is about the
    // counts this listing serves, not about a value that bounds nothing.
    for (case, size) in [("one below zero", -1), ("a negative page size", -100)] {
        let answer = page(&router, &base, &format!("MaxItems={size}")).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?} ({size}): expected HTTP 400, got {} with {}",
            answer.status, answer.raw
        );
        assert_eq!(
            answer.error_code(),
            INVALID_ARGUMENT,
            "case {case:?} ({size}): expected {INVALID_ARGUMENT}, got {:?} in {}",
            answer.error_code(),
            answer.raw
        );
        let actual = message(&answer);
        assert_eq!(
            actual, MAX_ITEMS_INVALID_MESSAGE,
            "case {case:?} ({size}): expected the page-size rule, got {actual:?}"
        );
    }

    for (case, size) in [
        ("the published floor", MIN_PAGE_SIZE),
        ("one page above the floor", MIN_PAGE_SIZE + 1),
        ("a page size far above the floor", 1_000),
    ] {
        let answer = page(&router, &base, &format!("MaxItems={size}")).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?} ({size}): expected the page this listing serves, got {} with {}",
            answer.status, answer.raw
        );
    }
}
