// SPDX-License-Identifier: CC0-1.0

//! The part of a SEARCH that is the same whichever records it walks: what makes a search
//! request answerable at all, and the query the answerable ones resolve to.
//!
//! This service answers more than one search — the domain's inventory (`Search`) and its
//! types (`SearchTypes`) — over different records but with the same members: a scope, a
//! `sort`, a `filters` clause tree, a `searchIn`, a `maxResults` and a `nextToken`. What
//! those members MEAN is one rule, so it is stated once here rather than once per operation:
//! otherwise two searches drift on which sort order they accept, how deep a clause tree they
//! walk, how a page size is clamped or which token they resume from.
//!
//! The checks are split where the ORDER matters. [`search_request_refusal`] reads only the
//! request, so a handler runs it before it reaches the store at all; the rest
//! ([`resolve_search_query`]) decodes the pagination token, which a handler does only once
//! the caller is known to hold a permission on the domain — a token this service never
//! issued is a refusal about the request, and a caller holding nothing must not learn
//! anything about it.

use crate::ops::types::{
    FilterClause, SearchInItem, SearchSort, FILTER_OPERATOR_VALUES, SORT_ORDER_VALUES,
};

use super::{
    decode_page_token, filter_clause_depth, unknown_filter_operator,
    MALFORMED_PAGINATION_TOKEN_MESSAGE, MAX_FILTER_CLAUSE_DEPTH, SORT_ORDER_DESCENDING,
};

/// The `maxResults` range the model declares for every search of this service (`@range` min
/// 1, max 50 on `MaxResults`). A request naming no `maxResults` gets the top of the range,
/// and a value is clamped into it rather than trusted: a 0 would otherwise answer an empty
/// page while the store has matches.
pub const MIN_MAX_RESULTS: usize = 1;
pub const MAX_MAX_RESULTS: usize = 50;

/// The members of a search request that decide which records it is asked about, as the
/// checks below read them.
pub struct SearchRequest<'a> {
    /// The `searchScope` the request names, and the enum members the model declares for it.
    pub scope: &'a str,
    pub scope_values: &'a [&'a str],
    /// Every attribute a record of that scope carries, which is what a `sort` may name.
    pub attributes: &'a [&'a str],
    pub sort: Option<&'a SearchSort>,
    pub filters: Option<&'a FilterClause>,
}

/// The query an answerable search resolves to: everything the walk over the records needs,
/// read off the request once.
#[derive(Debug, Clone, Default)]
pub struct SearchQuery {
    /// The sort key the previous page ended on, when the request resumed one.
    pub resume_after: Option<String>,
    /// How many matches this page may carry, clamped into the modelled range.
    pub page_size: usize,
    /// The attribute to order on, when the request sorts on one.
    pub sort_attribute: Option<String>,
    /// Whether the order runs backwards (`DESCENDING`).
    pub descending: bool,
    /// The attributes a free text is looked for in (`searchIn`); `None` leaves each record's
    /// own searchable attributes.
    pub search_in: Option<Vec<String>>,
}

/// Why `request` is not answerable, as the sentence a 400 `ValidationException` reports, or
/// `None` when every member of it is.
///
/// `searchScope` and `sort.order` target enum SHAPES, whose member sets the request walk
/// does not check, so they are checked here: a scope this service searches nothing of is bad
/// input, not a store with no matches. A sort names the attribute to order on, so one no
/// record of the scope carries is bad input: there is no such value to order by. And a
/// filter clause tree is walked to evaluate it, so one nested deeper than this service walks
/// is refused before anything walks it; then a filter whose operator names no
/// `FilterOperator` member asks nothing answerable, so the whole request is refused rather
/// than quietly answered as if the clause had been equality.
#[must_use]
pub fn search_request_refusal(request: &SearchRequest<'_>) -> Option<String> {
    if !request.scope_values.contains(&request.scope) {
        return Some(format!(
            "searchScope must be one of {}",
            request.scope_values.join(", ")
        ));
    }
    if let Some(sort) = request.sort {
        if let Some(order) = sort.order.as_deref() {
            if !SORT_ORDER_VALUES.contains(&order) {
                return Some(format!(
                    "sort.order must be one of {}",
                    SORT_ORDER_VALUES.join(", ")
                ));
            }
        }
        if !request.attributes.contains(&sort.attribute.as_str()) {
            return Some(format!(
                "sort.attribute {} is not an attribute of {}; it must be one of {}",
                sort.attribute,
                request.scope,
                request.attributes.join(", ")
            ));
        }
    }
    if let Some(clause) = request.filters {
        if filter_clause_depth(clause, MAX_FILTER_CLAUSE_DEPTH) > MAX_FILTER_CLAUSE_DEPTH {
            return Some(format!(
                "filters nests clauses more than {MAX_FILTER_CLAUSE_DEPTH} deep"
            ));
        }
        if let Some(unknown) = unknown_filter_operator(clause) {
            return Some(format!(
                "filters names the operator {unknown}, which must be one of {}",
                FILTER_OPERATOR_VALUES.join(", ")
            ));
        }
    }
    None
}

/// The query this search runs, or the sentence a 400 `ValidationException` refuses it with.
///
/// The only refusal left at this point is a `nextToken` this service never issued: such a
/// token satisfies `PaginationToken`'s modelled length, so the validation stage admits it and
/// the handler refuses it here.
pub fn resolve_search_query(
    sort: Option<&SearchSort>,
    next_token: Option<&str>,
    max_results: Option<i32>,
    search_in: Option<&[SearchInItem]>,
) -> Result<SearchQuery, String> {
    let resume_after = match next_token {
        Some(token) => Some(
            decode_page_token(token)
                .ok_or_else(|| MALFORMED_PAGINATION_TOKEN_MESSAGE.to_string())?,
        ),
        None => None,
    };
    Ok(SearchQuery {
        resume_after,
        page_size: max_results
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(MAX_MAX_RESULTS)
            .clamp(MIN_MAX_RESULTS, MAX_MAX_RESULTS),
        sort_attribute: sort.map(|sort| sort.attribute.clone()),
        descending: sort
            .and_then(|sort| sort.order.as_deref())
            .is_some_and(|order| order == SORT_ORDER_DESCENDING),
        search_in: search_in
            .map(|named| named.iter().map(|item| item.attribute.clone()).collect()),
    })
}

impl SearchQuery {
    /// Where this page starts in `keys`, the sort keys of every match in the order the search
    /// answers them.
    ///
    /// The page resumes AFTER the key the previous one ended on, in whichever direction this
    /// page runs — located by comparison, so a record created or deleted between two pages
    /// cannot make the next page skip or repeat a different one.
    #[must_use]
    pub fn page_start(&self, keys: &[&str]) -> usize {
        match self.resume_after.as_deref() {
            Some(after) => keys.partition_point(|key| {
                if self.descending {
                    *key >= after
                } else {
                    *key <= after
                }
            }),
            None => 0,
        }
    }

    /// The attributes a free text is looked for in, as the evaluation takes them.
    #[must_use]
    pub fn search_in(&self) -> Option<&[String]> {
        self.search_in.as_deref()
    }

    /// The attribute the matches are ordered on, as the sort key takes it.
    #[must_use]
    pub fn sort_attribute(&self) -> Option<&str> {
        self.sort_attribute.as_deref()
    }
}
