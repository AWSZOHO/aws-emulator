// SPDX-License-Identifier: CC0-1.0

//! How EVERY paginated listing of this service cuts a page out of an ordered view, stated
//! once.
//!
//! A listing builds the ordered view its own rules define — which records belong to it,
//! under which filters, in which order — and from there the paging is one rule, the same
//! for a channel, a ban, a moderator, a membership, a message, a channel flow and a
//! sub-channel alike:
//!
//! * a `NextToken` names the LAST row of the previous page, so the page resumes at the row
//!   AFTER the cursor's position in THIS view;
//! * a token no cursor can be read out of is refused as the pagination-token failure it is
//!   ([`PageRefusal::Unresolvable`]), and a cursor this view no longer holds is refused on
//!   the view ([`PageRefusal::NotInView`]) — a token that named a record since deleted, or
//!   one issued for a view the request no longer asks for;
//! * a page carries at most the requested number of rows, taken from the resume position;
//! * a `NextToken` comes back exactly while rows remain beyond the page, and it names the
//!   page's own LAST row, so the next call resumes where this one stopped and no row is
//!   repeated or skipped.
//!
//! What each listing passes in is only what differs: the view, the page size, which field
//! of a row is the cursor, and the noun its refusal names the row with.

use super::{decode_next_token, encode_next_token, NextTokenRefusal};

/// One page of an ordered view: the rows to report, and the token the caller resumes with.
#[derive(Debug, PartialEq, Eq)]
pub struct Page<Item> {
    /// The rows this page reports, in the view's own order.
    pub items: Vec<Item>,
    /// The `NextToken` the response carries: `Some` exactly while the view holds rows
    /// beyond this page, naming the page's last row.
    pub next_token: Option<String>,
}

/// Why a presented `NextToken` names no position in the view it was presented to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageRefusal {
    /// No cursor could be read out of the token at all: one of the three steps of
    /// unwrapping it failed ([`NextTokenRefusal`]), which is the pagination-token refusal
    /// ([`super::pagination_token_exception`]) rather than anything about the view.
    Unresolvable(NextTokenRefusal),
    /// A cursor WAS read, and this view no longer holds the row it names — this service's
    /// own client-input refusal, worded with the noun the listing reports its rows as.
    NotInView(String),
}

/// The page of `view` that `next_token` resumes, at most `page_size` rows long.
///
/// `cursor_of` is the field of a row the listing's tokens name — unique within the view, so
/// a cursor names at most one position in it — and `record` is the noun the refusal calls a
/// row ([`not_in_view_message`]). `key` is the issuing store's own key, so a token this
/// store did not seal yields no cursor at all.
pub fn page_of<'cursor, Item: Copy>(
    view: &[Item],
    page_size: usize,
    key: ::service_common::page_tokens::PageTokenKey,
    next_token: Option<&str>,
    record: &str,
    cursor_of: impl Fn(Item) -> &'cursor str,
) -> Result<Page<Item>, PageRefusal> {
    let start = match next_token {
        None => 0,
        Some(token) => {
            let cursor = decode_next_token(key, token).map_err(PageRefusal::Unresolvable)?;
            // A token this store DID seal whose cursor is no longer in this view is a
            // different failure from the three steps of unwrapping one: it is refused on
            // the view rather than reported as a payload that failed to open.
            view.iter()
                .position(|item| cursor_of(*item) == cursor)
                .ok_or_else(|| PageRefusal::NotInView(not_in_view_message(record)))?
                + 1
        }
    };

    let items: Vec<Item> = view.iter().skip(start).take(page_size).copied().collect();
    let next_token = (start + items.len() < view.len())
        .then(|| {
            items
                .last()
                .map(|item| encode_next_token(key, cursor_of(*item)))
        })
        .flatten();
    Ok(Page { items, next_token })
}

/// The `Message` a `NextToken` whose cursor this view no longer holds is refused with,
/// beside this service's own client-input error.
///
/// One sentence for every listing, naming the row with the noun that listing reports —
/// a channel, a ban, a moderator, a membership, a message, a channel flow, a sub-channel.
pub fn not_in_view_message(record: &str) -> String {
    format!("NextToken does not resume this view: the {record} it names is no longer in it")
}

/// The error a listing answers a [`PageRefusal`] with, in that listing's own error channel.
///
/// The two refusals are two different errors, and which one each is does not depend on the
/// operation: a token no cursor can be read out of is the framework-level pagination-token
/// refusal ([`super::pagination_token_exception`]), naming the operation AS INVOKED and the
/// step that failed, while a cursor this view no longer holds is the modelled client-input
/// error the operation declares. Only the second is operation-specific — each operation's
/// modelled `BadRequestException` lives in its own error enum — so the call site hands in
/// the one function that builds it and the mapping itself is stated here once.
pub fn page_refusal_error<E>(
    operation: &str,
    refusal: PageRefusal,
    bad_request: impl FnOnce(String) -> crate::scaffolded::Scaffolded<E>,
) -> crate::scaffolded::Scaffolded<E> {
    match refusal {
        PageRefusal::Unresolvable(refusal) => crate::scaffolded::Scaffolded::validation(
            super::pagination_token_exception(operation, &refusal),
        ),
        PageRefusal::NotInView(message) => bad_request(message),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The key every case below pages under: one store's own.
    fn key() -> ::service_common::page_tokens::PageTokenKey {
        ::service_common::page_tokens::PageTokenKey::new()
    }

    /// RULE: walking a view page by page under the tokens it hands out reports the whole
    /// view exactly once, in the view's own order, whatever the page size — and the last
    /// page, and only the last page, carries no `NextToken`.
    ///
    /// The cases span the sizes that divide a view differently (one row at a time, a size
    /// that divides it exactly, one that leaves a partial page, the whole view, and one
    /// past its length) against views of every length from empty up to more rows than the
    /// largest page holds.
    #[test]
    fn walking_the_pages_of_a_view_reports_it_once_in_order() {
        let key = key();
        for rows in 0..=7_usize {
            let view: Vec<&str> = ["a", "b", "c", "d", "e", "f", "g"][..rows].to_vec();
            for page_size in [1_usize, 2, 3, 7, 50] {
                let case = format!("{rows} rows at page size {page_size}");
                let mut walked: Vec<&str> = Vec::new();
                let mut token: Option<String> = None;
                loop {
                    let page = page_of(&view, page_size, key, token.as_deref(), "row", |row| row)
                        .unwrap_or_else(|refusal| {
                            panic!("case {case}: expected a page, got {refusal:?}")
                        });
                    assert!(
                        page.items.len() <= page_size,
                        "case {case}: a page holds at most {page_size} rows, got {:?}",
                        page.items
                    );
                    walked.extend(page.items.iter().copied());
                    match page.next_token {
                        Some(next) => {
                            assert!(
                                walked.len() < view.len(),
                                "case {case}: a NextToken comes back only while rows remain, \
                                 got {walked:?}"
                            );
                            token = Some(next);
                        }
                        None => break,
                    }
                }
                assert_eq!(
                    walked, view,
                    "case {case}: walking the pages must report the whole view, in its own order"
                );
            }
        }
    }

    /// RULE: a token names the position AFTER the row it carries, so a cursor the view no
    /// longer holds resumes nothing and is refused on the view, while a value this store
    /// never sealed yields no cursor at all.
    #[test]
    fn a_token_that_names_no_position_in_the_view_is_refused() {
        let key = key();
        let view: Vec<&str> = vec!["a", "b", "c"];
        let first = page_of(&view, 1, key, None, "row", |row| row)
            .unwrap_or_else(|refusal| panic!("expected a first page, got {refusal:?}"));
        let issued = first
            .next_token
            .clone()
            .unwrap_or_else(|| panic!("a partial view hands out a NextToken, got {first:?}"));

        // The same token against a view the row it names has left: refused on the view,
        // with the noun this listing calls its rows.
        let shrunk: Vec<&str> = vec!["b", "c"];
        assert_eq!(
            page_of(&shrunk, 1, key, Some(&issued), "row", |row| row),
            Err(PageRefusal::NotInView(not_in_view_message("row"))),
            "case a cursor the view no longer holds: expected the view refusal"
        );

        // A value no store sealed: no cursor at all, reported as the step that failed.
        for (case, token, refusal) in [
            ("not the token encoding", "!!!!", NextTokenRefusal::Decoding),
            (
                "an envelope schema this service never issues",
                "enp6",
                NextTokenRefusal::WrappingSchema(31354),
            ),
        ] {
            assert_eq!(
                page_of(&view, 1, key, Some(token), "row", |row| row),
                Err(PageRefusal::Unresolvable(refusal)),
                "case {case}: expected the pagination-token refusal"
            );
        }
    }
}
