// SPDX-License-Identifier: CC0-1.0

//! The CURSOR a listing paged by `Marker`/`NextMarker` resumes at: which marker a listing
//! issues, and where the page a caller sends one back resumes.
//!
//! Every listing of this API that pages on that pair walks a store keyed by the listed
//! resource's own id, so the order is total and a cursor is one of those ids. Two rules decide
//! what a caller sees, and both live here so no two listings can word them differently:
//!
//! * the marker a truncated page ISSUES is the id of the LAST record that page served, and the
//!   page fetched with it resumes STRICTLY AFTER that record — so a caller keeping a cursor of
//!   its own ("the last id I saw") resumes where the service does, and no record is served
//!   twice;
//! * a marker the listing did NOT issue identifies no page of it, so it is refused
//!   ([`INVALID_MARKER_MESSAGE`], the modelled `InvalidInput`, HTTP 400) before any page is
//!   assembled — never answered with the empty page that tells a caller its walk finished.
//!
//! The listings that page on an opaque `NextToken` rather than on a marker answer a token they
//! never minted from here too ([`invalid_pagination_token`]), so the two cursor families cannot
//! word that refusal differently.
//!
//! A marker is judged against the SAME order the page is taken from, filters included: a
//! cursor positions a listing, and a listing scoped to a delegation set, to a health check
//! source or to anything else is a different order from the account-wide one.

use super::InvalidInput;

/// The sentence this service refuses a marker that names no position in a listing with.
///
/// FIXED TEXT for the class: the whole sentence is a constant with no variable part at all —
/// it names neither the marker that arrived nor the member it arrived in — so a value a caller
/// made up is never reflected back into the error body.
pub const INVALID_MARKER_MESSAGE: &str = "The specified marker is not valid.";

/// The modelled `InvalidInput` (HTTP 400) worded as [`INVALID_MARKER_MESSAGE`]: the ONE place
/// this service words a cursor that identifies no page, so every listing refuses one
/// identically.
#[must_use]
pub fn invalid_marker() -> InvalidInput {
    InvalidInput {
        message: Some(INVALID_MARKER_MESSAGE.to_string()),
    }
}

/// The modelled `InvalidInput` (HTTP 400) a listing paged by an opaque `NextToken` refuses a
/// token it never minted with.
///
/// MESSAGELESS, which is the other half of the cursor rule above: Route 53 reports a pagination
/// token that identifies no page of a listing as the error's identity alone — the `Error`
/// element carries `Type` and `Code` and no `Message` child — so this shape's optional `message`
/// member is left unset and the serializer emits no element for it. The `InvalidInput` SHAPE's
/// own documentation sentence documents the error CLASS, not a sentence the service sends, so it
/// is never promoted into the wire body.
///
/// The ONE place this service words that refusal, so the listings that page on a token cannot
/// word it differently.
#[must_use]
pub fn invalid_pagination_token() -> InvalidInput {
    InvalidInput { message: None }
}

/// ONE page of a listing: the records it serves, and the marker the next page resumes after.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkedPage<T> {
    /// The records this page serves, in the listing's own order.
    pub items: Vec<T>,
    /// The `NextMarker` this page issues — the id of the LAST record it served — for a page
    /// more records follow, and `None` for the final page of the listing, which has nothing
    /// to resume after.
    pub next_marker: Option<String>,
}

impl<T> MarkedPage<T> {
    /// Whether more records follow this page, which is the `IsTruncated` it reports: a page
    /// issues a marker exactly when there is something past it to resume at.
    #[must_use]
    pub fn is_truncated(&self) -> bool {
        self.next_marker.is_some()
    }
}

/// The page of `records` a request carrying `marker` is served, or the refusal a marker the
/// listing never issued earns.
///
/// `records` is the listing in its own order, each record paired with the id this listing's
/// markers are spelled in; `marker` is the cursor as the request carried it, resolved to that
/// id form by the caller (an empty marker asks for the first page), and `page_size` the number
/// of records the response may carry.
///
/// The walk is bounded by the position of the marker plus one page: it stops at the first
/// record past the page, which is what tells a truncated page from the final one.
pub fn marked_page<T>(
    records: impl IntoIterator<Item = (String, T)>,
    marker: &str,
    page_size: usize,
) -> Result<MarkedPage<T>, InvalidInput> {
    // A listing resumed at nothing starts at its first record; one resumed at a marker starts
    // after the record that marker names, which it has to FIND first — a marker naming no
    // record of this order is one this listing never issued.
    let mut resumed = marker.is_empty();
    let mut items = Vec::new();
    let mut last_served = None;
    let mut more_follow = false;
    for (id, record) in records {
        if !resumed {
            resumed = id == marker;
            continue;
        }
        if items.len() >= page_size {
            more_follow = true;
            break;
        }
        last_served = Some(id);
        items.push(record);
    }
    if !resumed {
        return Err(invalid_marker());
    }
    Ok(MarkedPage {
        // The marker a truncated page issues names the last record IT served, so a caller
        // reconciling the cursor against the page it was handed finds it there.
        next_marker: more_follow.then_some(last_served).flatten(),
        items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A listing of `count` records whose ids are the letters `a`, `b`, `c`, … — one id per
    /// record, in order, which is the shape every listing hands this module.
    fn listing(count: usize) -> Vec<(String, usize)> {
        (0..count)
            .map(|index| {
                (
                    char::from(b'a' + u8::try_from(index).expect("a small listing")).to_string(),
                    index,
                )
            })
            .collect()
    }

    #[test]
    fn the_pages_of_a_listing_partition_it_exactly_once() {
        // The rule as an invariant: walking a listing by the marker each page issues serves
        // every record exactly once, in order, whatever the page size. The rows differ along
        // what the rule generalises over: the page size and the size of the listing.
        for records in 0..6usize {
            for page_size in 1..=records + 1 {
                let case = format!("{records} record(s) at {page_size} per page");
                let mut walked: Vec<usize> = Vec::new();
                let mut marker = String::new();
                let mut pages = 0;
                loop {
                    let page = marked_page(listing(records), &marker, page_size)
                        .unwrap_or_else(|_| panic!("case {case:?}: an issued marker is valid"));
                    assert!(
                        page.items.len() <= page_size,
                        "case {case:?}: a page served {} record(s)",
                        page.items.len()
                    );
                    walked.extend(page.items.iter().copied());
                    pages += 1;
                    assert!(pages <= records + 2, "case {case:?}: paging did not terminate");
                    match page.next_marker {
                        Some(next) => marker = next,
                        None => break,
                    }
                }
                assert_eq!(
                    walked,
                    (0..records).collect::<Vec<usize>>(),
                    "case {case:?}: paging must cover the listing exactly once"
                );
            }
        }
    }

    #[test]
    fn a_truncated_page_issues_the_id_of_the_record_it_last_served() {
        // The marker names a record the caller HAS been shown — the last one on the page —
        // and the page resumes strictly after it. The rows span the page size and the
        // position in the listing.
        for page_size in 1..4usize {
            let case = format!("{page_size} record(s) per page");
            let page = marked_page(listing(5), "", page_size).expect("a first page");
            let expected = char::from(b'a' + u8::try_from(page_size - 1).expect("a small page"));
            assert_eq!(
                page.next_marker.as_deref(),
                Some(expected.to_string().as_str()),
                "case {case:?}: expected the last id served, got {:?}",
                page.next_marker
            );
            let resumed = marked_page(listing(5), &expected.to_string(), page_size)
                .expect("the marker the page issued");
            assert_eq!(
                resumed.items.first().copied(),
                Some(page_size),
                "case {case:?}: the next page must resume after the marker, got {:?}",
                resumed.items
            );
        }
    }

    #[test]
    fn a_marker_this_listing_never_issued_is_refused() {
        // The rows differ along HOW the marker departs from the ids of the order: a value no
        // id resembles, the id of a record of another order, an id past every one and the id
        // of a record left out of this order — plus, as the other half of the rule, the ids
        // the listing DID issue, which are served.
        let served = listing(3);
        let refused = [
            ("a marker no id resembles", "not-a-marker"),
            ("a marker past every id", "z"),
            ("a marker below every id", "A"),
            ("an empty-looking marker of blanks", " "),
        ];
        for (case, marker) in refused {
            let answered = marked_page(served.clone(), marker, 1);
            let message = match &answered {
                Ok(page) => panic!(
                    "case {case:?}: expected a refusal, got a page of {:?}",
                    page.items
                ),
                Err(refusal) => refusal.message.clone(),
            };
            assert_eq!(
                message.as_deref(),
                Some(INVALID_MARKER_MESSAGE),
                "case {case:?}: expected the fixed sentence, got {message:?}"
            );
        }
        for (id, index) in &served {
            let page = marked_page(served.clone(), id, 3)
                .unwrap_or_else(|_| panic!("case {id:?}: an id of the order is a valid marker"));
            assert_eq!(
                page.items,
                (index + 1..served.len()).collect::<Vec<usize>>(),
                "case {id:?}: the listing must resume after the marker"
            );
        }
    }

    #[test]
    fn the_final_page_of_a_listing_issues_no_marker() {
        // Nothing follows it, so there is nothing to resume after — including the page a
        // marker naming the last record of the listing serves, which is empty.
        let page = marked_page(listing(2), "", 2).expect("the whole listing");
        assert!(
            page.next_marker.is_none() && !page.is_truncated(),
            "case \"a page holding the whole listing\": expected no marker, got {:?}",
            page.next_marker
        );
        let tail = marked_page(listing(2), "b", 2).expect("the last record's own id");
        assert!(
            tail.items.is_empty() && tail.next_marker.is_none(),
            "case \"resumed after the last record\": expected an empty final page, got {:?}",
            tail.items
        );
    }
}
