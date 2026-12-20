// SPDX-License-Identifier: CC0-1.0

//! How this service cuts a page, for every listing it serves.
//!
//! One place holds the whole pagination concern: the page size a listing admits
//! ([`page_size_within`]), the cursor codec a `NextToken` is minted and read with
//! ([`encode_page_token`], [`decode_page_token`]) and the page-cut rule every listing of
//! ONE private CA's items follows ([`page_after_cursor`]) — so a listing expresses that
//! rule by calling it rather than by writing it out again.

/// Most items one page of `ListCertificateAuthorities` carries, whatever `MaxResults`
/// asks for: "Although the maximum value is 1000, the action only returns a maximum of 100
/// items." (`ListCertificateAuthoritiesRequest$MaxResults` docs). It is also what a request
/// of THAT listing which names no `MaxResults` gets; a listing publishing no ceiling of its
/// own uses [`MAX_RESULTS_CEILING`].
pub const MAX_LIST_PAGE_SIZE: i32 = 100;

/// Most items one page of a listing that publishes no smaller ceiling of its own carries:
/// the maximum the model allows for every listing's `MaxResults` member (`MaxResults`,
/// `range 1..1000`). It is also what a request that names no `MaxResults` gets from such a
/// listing.
pub const MAX_RESULTS_CEILING: i32 = 1_000;

/// How many items the page of a listing asked for by `max_results` holds, given the
/// `ceiling` that listing publishes: what the caller asked for, never more than the
/// ceiling, and the ceiling when the caller asked for nothing.
///
/// The modelled `@range(1..1000)` is refused before any handler runs, so a value that
/// reaches here is at least 1; the clamp keeps the page size inside the listing's own
/// bound without depending on a validation that happens outside this module. A `ceiling`
/// is a listing's published maximum, so it is at least one item.
pub fn page_size_within(max_results: Option<i32>, ceiling: i32) -> usize {
    let requested = max_results.unwrap_or(ceiling);
    requested.clamp(1, ceiling) as usize
}

/// How many items the page of a listing asked for by `max_results` holds for a listing
/// whose own published ceiling is [`MAX_LIST_PAGE_SIZE`].
pub fn page_size(max_results: Option<i32>) -> usize {
    page_size_within(max_results, MAX_LIST_PAGE_SIZE)
}

/// The listing `ListCertificateAuthorities` pages over, as its cursors name it.
pub const LISTING_CERTIFICATE_AUTHORITIES: &str = "certificate-authorities";

/// The listing `ListCertificateAuthorityReplicas` pages over, as its cursors name it.
pub const LISTING_CERTIFICATE_AUTHORITY_REPLICAS: &str = "certificate-authority-replicas";

/// The listing `ListCertificateAuthorityAssociations` pages over, as its cursors name it.
pub const LISTING_CERTIFICATE_AUTHORITY_ASSOCIATIONS: &str = "certificate-authority-associations";

/// The listing `ListPermissions` pages over, as its cursors name it.
pub const LISTING_PERMISSIONS: &str = "permissions";

/// The listing a paginated operation that reports the items of ONE private CA pages over:
/// `listing` narrowed to the CA whose items the page carries.
///
/// Such a listing is the pair (operation, CA), not the operation alone, so a cursor it
/// mints names both. That is what lets [`decode_page_token`] refuse a cursor the same
/// operation minted over another CA's items, instead of cutting this CA's page at a key
/// that came from somewhere else.
pub fn listing_of_certificate_authority(listing: &str, certificate_authority_arn: &str) -> String {
    format!("{listing}@{certificate_authority_arn}")
}

/// What Amazon Web Services Private CA answers for a `NextToken` it did not issue for
/// the listing being paged: its own two-sentence refusal, whose only variable part is
/// `listing_operation` — the operation that mints the tokens of the listing the caller
/// asked to resume. The rejected token is never echoed, because a token is opaque and a
/// caller cannot act on its text.
pub fn invalid_next_token_message(listing_operation: &str) -> String {
    format!(
        "The NextToken you provided is invalid. Use a token returned by \
         {listing_operation}."
    )
}

/// The separator between a cursor's listing and the key it resumes at: an ASCII unit
/// separator, which no ARN and no listing name contains.
const PAGE_TOKEN_SEPARATOR: char = '\u{1f}';

/// Encode a pagination cursor: the `listing` it belongs to and the key of the first item
/// of the NEXT page.
///
/// Hex-encoded so the token is opaque to the caller and carries an ARN's `:` and `/`
/// safely, and stamped with the listing so a token one listing issued cannot resume
/// another.
pub fn encode_page_token(listing: &str, key: &str) -> String {
    ::hex::encode(format!("{listing}{PAGE_TOKEN_SEPARATOR}{key}"))
}

/// The key a cursor of `listing` resumes at, or `None` when `token` is not one this
/// service issued for that listing — which the caller answers with
/// `InvalidNextTokenException` rather than by restarting the listing.
pub fn decode_page_token(listing: &str, token: &str) -> Option<String> {
    let decoded = String::from_utf8(::hex::decode(token).ok()?).ok()?;
    let (stamped, key) = decoded.split_once(PAGE_TOKEN_SEPARATOR)?;
    (stamped == listing && !key.is_empty()).then(|| key.to_string())
}

/// One page of a listing of ONE private CA's items: the items the page reports, and the
/// item a `NextToken` is minted over when the page stopped short.
#[derive(Debug)]
pub struct ListingPage<'items, Item> {
    /// The items this page reports, in the order the listing holds them.
    pub items: &'items [Item],
    /// The last item the page reported, present ONLY when the listing held items beyond
    /// it — "when the list is truncated, this value is present", as each of these listings
    /// documents its `NextToken`. The token itself is minted by the caller with
    /// [`encode_page_token`], since only the caller knows what identifies its items.
    pub resume_after: Option<&'items Item>,
}

/// Cut one page of a listing of ONE private CA's items: the one rule every such listing
/// follows, held here once instead of written out by each of them.
///
/// `ordered` is every item the CA holds, in the total order the listing reports them in;
/// `resume_after` is the key the previous page's cursor named, `None` for a first page; and
/// `key_of` reads an item's key in that same order. The page begins at the first item whose
/// key sorts STRICTLY after the cursor — whether or not the item the cursor named is still
/// there, so a caller paging while items are removed keeps the tail instead of losing it —
/// carries at most [`page_size_within`] items of the `ceiling` the listing publishes, and
/// names an item to resume after only where the listing held items beyond the page.
pub fn page_after_cursor<'items, Item, Key: Ord>(
    ordered: &'items [Item],
    resume_after: Option<Key>,
    max_results: Option<i32>,
    ceiling: i32,
    key_of: impl Fn(&'items Item) -> Key,
) -> ListingPage<'items, Item> {
    let start = match resume_after {
        None => 0,
        Some(cursor) => ordered
            .iter()
            .position(|item| key_of(item) > cursor)
            .unwrap_or(ordered.len()),
    };
    let remaining = &ordered[start..];
    let emitted = remaining.len().min(page_size_within(max_results, ceiling));
    let (items, beyond) = remaining.split_at(emitted);
    ListingPage {
        items,
        resume_after: if beyond.is_empty() {
            None
        } else {
            items.last()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The keys one listing's items carry, in the order a listing reports them. The rows
    /// below cut pages over these.
    const KEYS: [&str; 5] = ["alpha", "bravo", "charlie", "delta", "echo"];

    /// The page-cut rule, walked end to end over a listing of every size a page can be cut
    /// at: every item is reported exactly once, in order, no page is longer than the size
    /// asked for, and a page names an item to resume after exactly when items were left
    /// beyond it.
    ///
    /// The rows span what the rule generalises over — the page size (the smallest, sizes
    /// that divide and that do not divide the listing, one that exactly covers it, one
    /// larger than it, the ceiling, and no `MaxResults` at all) crossed with how many items
    /// the listing holds, an empty listing among them.
    #[test]
    fn the_page_cut_rule_walks_a_listing_exactly_once() {
        for held in 0..=KEYS.len() {
            let ordered: Vec<&str> = KEYS[..held].to_vec();
            for max_results in [Some(1), Some(2), Some(3), Some(5), Some(7), None] {
                let case = format!("{held} item(s) at MaxResults {max_results:?}");
                let limit = page_size_within(max_results, MAX_RESULTS_CEILING);
                let mut walked: Vec<&str> = Vec::new();
                let mut cursor: Option<String> = None;
                let mut pages = 0_usize;
                loop {
                    let page = page_after_cursor(
                        &ordered,
                        cursor.as_deref(),
                        max_results,
                        MAX_RESULTS_CEILING,
                        |item| *item,
                    );
                    pages += 1;
                    assert!(
                        page.items.len() <= limit,
                        "case {case:?}: expected at most {limit} items on page {pages}, got {:?}",
                        page.items
                    );
                    walked.extend(page.items.iter().copied());
                    match page.resume_after {
                        Some(last) => {
                            assert_eq!(
                                Some(last),
                                page.items.last(),
                                "case {case:?}: a page resumes after the last item it reported, \
                                 got {last:?} for {:?}",
                                page.items
                            );
                            cursor = Some((*last).to_string());
                        }
                        None => break,
                    }
                    assert!(
                        pages <= KEYS.len(),
                        "case {case:?}: paging must terminate, still paging after {pages} pages"
                    );
                }
                assert_eq!(
                    walked, ordered,
                    "case {case:?}: expected the pages to concatenate to {ordered:?}, got \
                     {walked:?}"
                );
                let expected_pages = held.div_ceil(limit).max(1);
                assert_eq!(
                    pages, expected_pages,
                    "case {case:?}: expected {expected_pages} page(s), got {pages}"
                );
            }
        }
    }

    /// A cursor names a POSITION in the order, not an item that must still be there: a page
    /// resumes at the first item sorting strictly after it, so an item removed between two
    /// pages costs the caller nothing that followed it, and a cursor past the whole listing
    /// ends it.
    ///
    /// The rows span where the cursor falls: before every item, on an item that is gone, on
    /// the last item, and beyond every key the listing holds.
    #[test]
    fn a_cursor_names_a_position_not_an_item() {
        let ordered: Vec<&str> = KEYS.to_vec();
        // (the cursor, what the rest of the listing is after it)
        let rows: [(&str, &[&str]); 5] = [
            ("aaa", &["alpha", "bravo", "charlie", "delta", "echo"]),
            ("alpha", &["bravo", "charlie", "delta", "echo"]),
            // "bravozz" is no item of this listing: it sorts between two that are.
            ("bravozz", &["charlie", "delta", "echo"]),
            ("echo", &[]),
            ("zulu", &[]),
        ];
        for (cursor, expected) in rows {
            let case = format!("resumed after {cursor:?}");
            let page = page_after_cursor(
                &ordered,
                Some(cursor),
                Some(MAX_RESULTS_CEILING),
                MAX_RESULTS_CEILING,
                |item| *item,
            );
            assert_eq!(
                page.items, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                page.items
            );
            assert!(
                page.resume_after.is_none(),
                "case {case:?}: a page holding every item left carries no cursor, got {:?}",
                page.resume_after
            );
        }
    }
}
