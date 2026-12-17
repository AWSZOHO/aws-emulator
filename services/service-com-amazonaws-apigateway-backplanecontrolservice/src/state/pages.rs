// SPDX-License-Identifier: CC0-1.0

//! One `position`/`limit` page of a collection of this control plane, and the CURSOR a
//! page hands back for the walk to carry on after.
//!
//! ONE reading for every collection of this control plane, whatever names its elements — an
//! identifier this service minted for a record (an api key, a rest api, a usage plan, a vpc
//! link, a client certificate, an api's resources, deployments, authorizers and request
//! validators, a plan's metered keys) or an address the caller composed (a model's name, a base
//! path, a domain name, a documentation version, the location a documentation part documents):
//!
//! > The `position` a page reports is "the current pagination position in the paged result
//! > set" — the position of the page's LAST element, which is the identifier every other
//! > operation of that collection addresses that element by — and a request carrying it
//! > resumes AFTER that element. A page the collection holds nothing after reports no
//! > position at all, which is what ends a walk.
//!
//! That is what lets a caller resume a walk from an element it already holds, and what a
//! client reading a cursor reads: the element the page ended at. A value naming no element of
//! the sequence being walked names no position, so it is refused ([`INVALID_POSITION`]) rather
//! than read as some insertion point in it.
//!
//! The ONE collection whose cursor reads otherwise is the documentation parts of an api, whose
//! elements are addressed by a LOCATION the caller composes rather than by an identifier this
//! service minted: its `position` names the point the NEXT page begins at and a request
//! carrying one resumes AT it ([`Page::resuming_at`], and
//! `crate::ops::get_documentation_parts`, whose header states that reading).

use super::*;

/// One page of an ordered cursor sequence, as a `position`/`limit` paginated collection
/// reports it.
#[derive(Debug, Clone)]
pub struct Page {
    /// The cursors on this page, in the sequence's own order.
    pub ids: Vec<String>,
    /// The `position` this answer reports: the cursor of the page's LAST element, which is
    /// where the next page resumes AFTER. Absent once nothing follows the page, and that
    /// absence is what ends a walk of the collection.
    pub next_position: Option<String>,
    /// The page size the service APPLIED to cut this page, for a request that asked for
    /// one: the size it asked for, held inside the range the member publishes. Absent
    /// when the request asked for no size at all. See [`Page::echoed_limit`].
    applied_limit: Option<i32>,
}

impl Page {
    /// Cut the `limit`-sized page that begins at index `start` out of `ordered`.
    ///
    /// `limit` defaults to [`DEFAULT_PAGE_LIMIT`] and is clamped into the documented
    /// `1..=`[`MAX_PAGE_LIMIT`] range. `start` beyond the last element is the empty final
    /// page, not a failure: a caller that walks a collection to its end is served the
    /// page that holds nothing rather than a client error.
    pub fn cut(ordered: &[String], start: usize, limit: Option<i32>) -> Self {
        let size = limit.unwrap_or(DEFAULT_PAGE_LIMIT).clamp(1, MAX_PAGE_LIMIT);
        let window = usize::try_from(size).unwrap_or(1);
        let start = start.min(ordered.len());
        let end = start.saturating_add(window).min(ordered.len());
        let ids = ordered[start..end].to_vec();
        Self {
            // The cursor a client sends back names the position this page REACHED, so it is
            // the page's own last element and the page that follows carries on after it. A
            // page the sequence holds nothing after reports no cursor at all, which is what
            // tells a caller the collection has ended.
            next_position: ids.last().filter(|_| end < ordered.len()).cloned(),
            ids,
            // The page was cut to `size`, so that — and not the number the request
            // carried — is the size this page HAS, whichever end of the published range
            // the requested one lay outside of.
            applied_limit: limit.map(|_| size),
        }
    }

    /// This page with its reported `position` naming the FIRST element of the NEXT page rather
    /// than the last of this one, for a collection whose cursor is a point a caller resumes AT.
    ///
    /// `next` is `ordered[end]` — absent exactly where [`Self::cut`] reports no cursor at all,
    /// so which pages carry a cursor is unchanged and only the VALUE differs: the page that
    /// ends the collection still reports none, and still echoes no page size
    /// ([`Self::echoed_limit`]).
    ///
    /// The ONE collection of this service whose cursor reads that way is
    /// `crate::ops::get_documentation_parts`, whose elements are addressed by a location the
    /// CALLER composes rather than by an identifier this service minted; every collection
    /// addressed by such an identifier reports the element the page REACHED, which is what the
    /// module header above states.
    #[must_use]
    pub fn resuming_at(mut self, next: Option<String>) -> Self {
        self.next_position = next;
        self
    }

    /// The page size this answer echoes: the size the page was CUT to, for a page the
    /// collection carries on after — the member states the window the caller is being
    /// paged through, which is the requested size held inside the range the member
    /// publishes, so a request that asked for a size outside that range is told the size
    /// it was served and a request that asked for no size is told none. The page that
    /// ends the collection paged nothing further, and reports neither a size nor a
    /// cursor.
    pub fn echoed_limit(&self) -> Option<i32> {
        self.applied_limit.filter(|_| self.next_position.is_some())
    }

    /// The page of elements as the answer's collection member REPORTS it: PRESENT, and the
    /// empty list where the page holds no element. "The current page of elements from this
    /// collection" is what the member carries, and a page of nothing is a page of nothing
    /// rather than an answer that withholds the member — so a client reads "nothing is
    /// listed" off a list it can count, and a listing of the same collection reports it the
    /// same way whatever it holds. That holds however the page came to be empty: a collection
    /// that holds no element at all, one a caller emptied, one a refused write left untouched,
    /// a filter that selects none, and the window a caller that walked to the end asks for.
    ///
    /// The ONE reading every `position`/`limit` collection of this service reports its page
    /// through, so no two of them report an empty page differently: a collection member is the
    /// collection itself rather than an optional decoration of the answer, so a client reading
    /// it unconditionally — `resp["items"]`, a teardown loop over it, a paginator walking it —
    /// reads the empty collection rather than a missing member.
    ///
    /// WHETHER an answer carries the member at all is the listing's own question, decided by
    /// whether the collection being reported exists: the base path mappings of a custom domain
    /// name are a collection the RECORD holds, so a record nothing was ever mapped to is
    /// answered without the member and every other answer of that listing — the emptied
    /// collection included — goes through this reading
    /// (`crate::ops::get_base_path_mappings`).
    ///
    /// Takes the page by reference, so a call site reads as a property of the page being
    /// answered rather than as a free function over a list.
    pub fn reported_items<Element>(&self, items: Vec<Element>) -> Option<Vec<Element>> {
        Some(items)
    }
}

/// Cut the page a caller asked for out of `ordered`, a stable sequence of the cursors its
/// elements are addressed by, and report the `position` the page reached.
///
/// `position` is the cursor the previous page of this listing handed back — it names that
/// page's LAST element, so this one begins after it; `None` begins at the first element.
///
/// `Err` carries [`INVALID_POSITION`] for an unresolvable cursor: a `position` naming no
/// element of the sequence, which the caller must be told about rather than served an
/// arbitrary page. That covers a value a caller assembled, one whose element the collection no
/// longer holds, and one taken from another collection — none of them names a position in the
/// sequence being walked. The ONE collection of this service that resolves its cursor
/// otherwise is `crate::ops::get_documentation_parts`, whose elements are addressed by a
/// location the CALLER composes rather than by an identifier, and whose header states that
/// reading.
///
/// Resolving a cursor costs one pass over `ordered`, which every collection of this service
/// bounds server-side (a store's growth bound, e.g. [`MAX_API_KEYS`]), so the work a request
/// can ask for here does not grow with anything the request carries.
pub fn page_of(
    ordered: &[String],
    position: Option<&str>,
    limit: Option<i32>,
) -> Result<Page, String> {
    let start = match position {
        None => 0,
        Some(cursor) => ordered
            .iter()
            .position(|id| id == cursor)
            .map(|at| at.saturating_add(1))
            .ok_or_else(|| INVALID_POSITION.to_string())?,
    };
    Ok(Page::cut(ordered, start, limit))
}

/// The `BadRequestException` message for a `position` naming no element of the collection
/// being listed.
///
/// A fixed sentence naming the member that is wrong, which quotes the rejected cursor back
/// nowhere. One copy for every `position`/`limit` collection, so an unusable cursor is
/// refused the same way whichever listing took it.
pub const INVALID_POSITION: &str = "Invalid position parameter";

#[cfg(test)]
mod tests {
    use super::*;

    /// A sequence of `count` cursors, spelled the way this control plane spells an identifier.
    fn sequence(count: usize) -> Vec<String> {
        (0..count).map(|at| format!("element{at:02}")).collect()
    }

    /// RULE: the `position` a page reports is its LAST element's own cursor, and only the page
    /// the collection carries on after reports one.
    #[test]
    fn a_page_reports_the_cursor_of_its_last_element() {
        // The rows span what the rule generalises over: the size of the collection, the page
        // size asked for (none, one, several, the whole collection, more than it holds), and
        // where the page falls in the sequence.
        let cases: &[(&str, usize, Option<i32>)] = &[
            ("one element, no size asked for", 1, None),
            ("one element, one at a time", 1, Some(1)),
            ("several elements, one at a time", 5, Some(1)),
            ("several elements, two at a time", 5, Some(2)),
            ("several elements, the whole collection", 5, Some(5)),
            ("several elements, more than it holds", 5, Some(500)),
            ("the empty collection", 0, Some(1)),
        ];
        for (case, count, limit) in cases {
            let ordered = sequence(*count);
            let page = Page::cut(&ordered, 0, *limit);
            let expected = if page.ids.len() < ordered.len() {
                page.ids.last().cloned()
            } else {
                None
            };
            assert_eq!(
                page.next_position, expected,
                "case {case:?}: expected the cursor of the page's last element {expected:?}, \
                 got {:?}",
                page.next_position
            );
        }
    }

    /// RULE: a walk resumes AFTER the element the cursor names, so every element is reported
    /// exactly once and the walk ends where the collection does.
    #[test]
    fn a_walk_resumes_after_the_element_its_cursor_names() {
        // The rows span the collection size crossed with the page size, so a walk is driven
        // one element at a time, in windows that divide the sequence and in windows that do
        // not.
        for count in [0usize, 1, 2, 5, 7] {
            let ordered = sequence(count);
            for size in [1i32, 2, 3, 500] {
                let case = format!("{count} element(s), {size} at a time");
                let mut walked: Vec<String> = Vec::new();
                let mut position: Option<String> = None;
                loop {
                    let page = page_of(&ordered, position.as_deref(), Some(size))
                        .unwrap_or_else(|message| {
                            panic!("case {case}: expected a page, got {message:?}")
                        });
                    walked.extend(page.ids.iter().cloned());
                    match page.next_position.clone() {
                        None => break,
                        Some(cursor) => {
                            assert_eq!(
                                Some(&cursor),
                                page.ids.last(),
                                "case {case}: expected the page's last element as its cursor, \
                                 got {cursor:?}"
                            );
                            position = Some(cursor);
                        }
                    }
                }
                assert_eq!(
                    walked, ordered,
                    "case {case}: expected every element exactly once in order, got {walked:?}"
                );
            }
        }
    }

    /// RULE: a `position` naming no element of the sequence names no position at all.
    #[test]
    fn a_position_naming_no_element_is_refused() {
        let ordered = sequence(3);
        // The forms a value a caller could send takes: one no element of this collection
        // carries, the empty position, a cursor of another collection, and an element's cursor
        // with a character dropped.
        for (case, cursor) in [
            ("a word no element carries", "nosuchelement"),
            ("the empty position", ""),
            ("another collection's cursor", "m54nh4kei0"),
            ("an element's cursor cut short", "element0"),
        ] {
            let refused = page_of(&ordered, Some(cursor), None);
            assert_eq!(
                refused.err(),
                Some(INVALID_POSITION.to_string()),
                "case {case:?}: expected {INVALID_POSITION:?} for {cursor:?}"
            );
        }
        // The last element's own cursor names the position after it: the page that holds
        // nothing, which is how a walk ends rather than a refusal.
        let ended = page_of(&ordered, ordered.last().map(String::as_str), None)
            .expect("the last element names a position");
        assert!(
            ended.ids.is_empty() && ended.next_position.is_none(),
            "case the last element's cursor: expected the empty final page, got {ended:?}"
        );
    }
}
