// SPDX-License-Identifier: CC0-1.0

//! Answering a SEARCH over the resources a farm holds: which records match a request's
//! filter expressions, in which order they come back, and which slice of them one page is.
//!
//! The service's searches (`SearchSteps` and its siblings) all take the same three things —
//! a `SearchGroupedFilterExpressions`, a list of `SearchSortExpression`, and an
//! `itemOffset`/`pageSize` window — so the rules for them live here once rather than in each
//! operation.
//!
//! A searched record is reduced to the FIELDS it reports ([`SearchFields`]): a filter and a
//! sort name "the field name to search" (`smithy_query(query="shape",
//! shape="StringFilterExpression", member="name")`), and the fields a caller can name are
//! the members of the summary the search answers with, so the fields are read off that
//! summary. A field the record does not carry — a member absent from it — has no value to
//! compare, so an equality or ordering filter on it matches nothing and a not-equals filter
//! matches, which is what a record that does not carry the value a caller is excluding is.

use ::std::cmp::Ordering;

use crate::ops::types::{
    SearchFilterExpression, SearchGroupedFilterExpressions, SearchSortExpression,
};

/// The values of `ComparisonOperator`, from
/// `smithy_query(query="shape", shape="ComparisonOperator")`: `EQUAL`, `NOT_EQUAL`,
/// `GREATER_THAN_EQUAL_TO`, `GREATER_THAN`, `LESS_THAN_EQUAL_TO`, `LESS_THAN`,
/// `ANY_EQUALS`, `ALL_NOT_EQUALS`.
pub const COMPARISON_EQUAL: &str = "EQUAL";
pub const COMPARISON_NOT_EQUAL: &str = "NOT_EQUAL";
pub const COMPARISON_GREATER_THAN_EQUAL_TO: &str = "GREATER_THAN_EQUAL_TO";
pub const COMPARISON_GREATER_THAN: &str = "GREATER_THAN";
pub const COMPARISON_LESS_THAN_EQUAL_TO: &str = "LESS_THAN_EQUAL_TO";
pub const COMPARISON_LESS_THAN: &str = "LESS_THAN";
pub const COMPARISON_ANY_EQUALS: &str = "ANY_EQUALS";
pub const COMPARISON_ALL_NOT_EQUALS: &str = "ALL_NOT_EQUALS";

/// The `LogicalOperator` joining the filters of one group, from
/// `smithy_query(query="shape", shape="LogicalOperator")`: `AND`, `OR`.
pub const LOGICAL_OR: &str = "OR";

/// The `SearchTermMatchingType` that matches only the whole term, from
/// `smithy_query(query="shape", shape="SearchTermMatchingType")`: "`CONTAINS` - Matches if
/// the exact search term is contained in the result", beside the `FUZZY_MATCH` default,
/// which "matches if a portion of the search term is found in the result".
pub const SEARCH_TERM_CONTAINS: &str = "CONTAINS";

/// The `SortOrder` that puts the smallest value first, from
/// `smithy_query(query="shape", shape="SortOrder")`: `ASCENDING`, `DESCENDING`.
pub const SORT_ASCENDING: &str = "ASCENDING";

/// The most results one search reports, and the highest offset one can ask for.
///
/// `TotalResults` and `NextItemOffset` are both `range 0..10000` and `itemOffset` is
/// `range 0..10000` (`smithy_query(query="operation", operation="SearchSteps")`), so a count
/// this service reports is held to the ceiling the model states for the member carrying it.
pub const MAX_SEARCH_RESULTS: usize = 10_000;

/// What one searchable field of a record carries.
///
/// The three kinds a search compares: the text of a string member, the number of a numeric
/// one, and the instant of a timestamp member — which is what decides how a filter's literal
/// is read and how two records order against each other.
#[derive(Debug, Clone)]
pub enum SearchValue {
    /// A string member's text.
    Text(String),
    /// A numeric member's value.
    Number(i64),
    /// A timestamp member's instant.
    Instant(::aws_smithy_types::DateTime),
}

impl SearchValue {
    /// This value as the text a string filter compares against.
    fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            Self::Number(_) | Self::Instant(_) => None,
        }
    }

    /// How this value orders against the literal `value` a filter carries, or `None` when
    /// the literal is not of this value's kind — a number or an instant a caller wrote in a
    /// form the member cannot hold is a value no record of that member equals.
    fn compare_literal(&self, value: &str) -> Option<Ordering> {
        match self {
            Self::Text(text) => Some(text.as_str().cmp(value)),
            Self::Number(number) => value.parse::<i64>().ok().map(|other| number.cmp(&other)),
            Self::Instant(instant) => {
                parse_instant(value).map(|other| compare_instants(instant, &other))
            }
        }
    }

    /// How this value orders against `other`, or `None` for two values of different kinds,
    /// which no field carries.
    fn compare(&self, other: &Self) -> Option<Ordering> {
        match (self, other) {
            (Self::Text(left), Self::Text(right)) => Some(left.cmp(right)),
            (Self::Number(left), Self::Number(right)) => Some(left.cmp(right)),
            (Self::Instant(left), Self::Instant(right)) => Some(compare_instants(left, right)),
            _ => None,
        }
    }
}

/// `value` read as the instant a date-time member holds: the `@timestampFormat("date-time")`
/// form every timestamp of this service is expressed in.
fn parse_instant(value: &str) -> Option<::aws_smithy_types::DateTime> {
    ::aws_smithy_types::DateTime::from_str(value, ::aws_smithy_types::date_time::Format::DateTime)
        .ok()
}

/// How two instants order, by whole seconds and then by the fraction of a second.
fn compare_instants(
    left: &::aws_smithy_types::DateTime,
    right: &::aws_smithy_types::DateTime,
) -> Ordering {
    (left.secs(), left.subsec_nanos()).cmp(&(right.secs(), right.subsec_nanos()))
}

/// The searchable fields of ONE record, in the order the summary reporting it declares them.
///
/// Built from that summary, so what a caller can filter and sort on is exactly what the
/// search answers with: a member the summary does not report for a record is a field that
/// record does not carry.
#[derive(Debug, Clone, Default)]
pub struct SearchFields {
    fields: Vec<(&'static str, SearchValue)>,
}

impl SearchFields {
    /// A record with no fields read out of it yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Record the string member `name`, if the summary reports one.
    #[must_use]
    pub fn text(mut self, name: &'static str, value: Option<&str>) -> Self {
        if let Some(value) = value {
            self.fields
                .push((name, SearchValue::Text(value.to_string())));
        }
        self
    }

    /// Record the numeric member `name`, if the summary reports one.
    #[must_use]
    pub fn number(mut self, name: &'static str, value: Option<i32>) -> Self {
        if let Some(value) = value {
            self.fields
                .push((name, SearchValue::Number(i64::from(value))));
        }
        self
    }

    /// Record the timestamp member `name`, if the summary reports one.
    #[must_use]
    pub fn instant(
        mut self,
        name: &'static str,
        value: Option<&::aws_smithy_types::DateTime>,
    ) -> Self {
        if let Some(value) = value {
            self.fields.push((name, SearchValue::Instant(*value)));
        }
        self
    }

    /// The value of the field `name`, or `None` for a field this record does not carry.
    fn get(&self, name: &str) -> Option<&SearchValue> {
        self.fields
            .iter()
            .find(|(field, _)| *field == name)
            .map(|(_, value)| value)
    }

    /// Every text this record holds, which is what a search TERM is looked for in.
    fn texts(&self) -> impl Iterator<Item = &str> + '_ {
        self.fields.iter().filter_map(|(_, value)| value.text())
    }
}

/// Why a search is refused before any record is matched.
///
/// Both answers are decided from the REQUEST alone, once, so a search is never answered with
/// a page that silently ignored part of what it asked for.
#[derive(Debug, Clone)]
pub enum SearchRefusal {
    /// The request asks to filter or order by something this emulator holds nothing behind.
    ///
    /// Two things do: a filter or a sort over a step's PARAMETERS — the parameter space an
    /// Open Job Description step declares is not among the work this emulator reads out of a
    /// job template (`crate::state::job_template_work`), so no step holds a parameter to
    /// filter or order by — and a sort putting one user's own jobs first, which names an
    /// Identity Center user this service holds no job membership for. Either is reported as
    /// unwritten rather than silently dropped.
    NotPersisted(&'static str),
    /// The filter expression is larger than the tree this service evaluates, stating the
    /// bound it passed ([`MAX_FILTER_DEPTH`], [`MAX_FILTER_NODES`]).
    TooLarge(String),
}

/// How deep a nesting of `groupFilter` expressions one search evaluates.
///
/// The expression tree arrives from the request, so the walk over it is bounded rather than
/// trusted: `SearchFilterExpression` nests through `groupFilter` with no limit of its own, and
/// a tree nested as deep as a caller cares to write is work no record should be matched
/// against. Far deeper than the `AND`/`OR` combinations a console's search builds.
pub const MAX_FILTER_DEPTH: usize = 10;

/// How many filter expressions one search evaluates in all, counting every level of the
/// tree.
///
/// Bounds the BREADTH of the walk the way [`MAX_FILTER_DEPTH`] bounds its depth, so the work
/// one record is matched against is capped whatever shape the tree has. One group carries
/// `filters, len 1..3` (`smithy_query(query="shape",
/// shape="SearchGroupedFilterExpressions")`), so this is well above any tree within the depth
/// above that a client builds.
pub const MAX_FILTER_NODES: usize = 100;

/// What a request asks a search for that it cannot be answered with, or `None` when every
/// expression it carries can be evaluated.
///
/// Asked ONCE, before any record is matched or ordered, and the tree is walked ITERATIVELY
/// here — the one walk that sees a tree whose size nothing has checked yet — so no recursion
/// runs over a request-chosen nesting before that nesting has been bounded.
pub fn search_refusal(
    filters: Option<&SearchGroupedFilterExpressions>,
    sorts: &[SearchSortExpression],
) -> Option<SearchRefusal> {
    if let Some(filters) = filters {
        if let Some(refusal) = filter_tree_refusal(filters) {
            return Some(refusal);
        }
    }
    sorts.iter().find_map(|sort| match sort {
        SearchSortExpression::fieldSort(_) => None,
        SearchSortExpression::parameterSort(_) => Some(SearchRefusal::NotPersisted(
            "a search sorted by a step parameter (a step's parameter space is not read out of \
             its job's template yet)",
        )),
        SearchSortExpression::userJobsFirst(_) => Some(SearchRefusal::NotPersisted(
            "a search sorted by one user's jobs first (the Identity Center user a job belongs \
             to is not persisted yet)",
        )),
    })
}

/// [`search_refusal`] over the filter expression tree: how deep it nests, how many
/// expressions it holds in all, and whether any of them asks for what is not persisted.
///
/// The walk keeps the groups it still has to look at on a stack of its own rather than
/// recursing, and that stack cannot outgrow [`MAX_FILTER_NODES`], because a group is pushed
/// onto it only as one of the expressions that count towards the bound.
fn filter_tree_refusal(group: &SearchGroupedFilterExpressions) -> Option<SearchRefusal> {
    let mut nodes = 0_usize;
    let mut pending: Vec<(&SearchGroupedFilterExpressions, usize)> = vec![(group, 1)];
    while let Some((group, depth)) = pending.pop() {
        if depth > MAX_FILTER_DEPTH {
            return Some(SearchRefusal::TooLarge(format!(
                "The filter expression nests deeper than the {MAX_FILTER_DEPTH} levels this \
                 service evaluates."
            )));
        }
        for filter in &group.filters {
            nodes = nodes.saturating_add(1);
            if nodes > MAX_FILTER_NODES {
                return Some(SearchRefusal::TooLarge(format!(
                    "The filter expression carries more than the {MAX_FILTER_NODES} filters \
                     this service evaluates."
                )));
            }
            match filter {
                SearchFilterExpression::parameterFilter(_) => {
                    return Some(SearchRefusal::NotPersisted(
                        "a search filtered by a step parameter (a step's parameter space is \
                         not read out of its job's template yet)",
                    ))
                }
                SearchFilterExpression::groupFilter(nested) => {
                    pending.push((nested, depth.saturating_add(1)));
                }
                SearchFilterExpression::stringFilter(_)
                | SearchFilterExpression::stringListFilter(_)
                | SearchFilterExpression::dateTimeFilter(_)
                | SearchFilterExpression::searchTermFilter(_) => {}
            }
        }
    }
    None
}

/// Whether `fields` satisfies the group of filter expressions `group`.
///
/// The group's `operator` joins its filters: every one of them has to hold under `AND`, and
/// one of them under `OR`. A `groupFilter` nests another group, which is evaluated the same
/// way — down to [`MAX_FILTER_DEPTH`] levels, the depth a request carrying a deeper tree was
/// already refused at ([`search_refusal`]), so the walk here cannot run deeper than that
/// bound however many records it is run over.
pub fn record_matches(fields: &SearchFields, group: &SearchGroupedFilterExpressions) -> bool {
    matches_group(fields, group, 1)
}

/// [`record_matches`] at `depth` levels of nesting.
fn matches_group(fields: &SearchFields, group: &SearchGroupedFilterExpressions, depth: usize) -> bool {
    // Not reachable for a request this service answers — one nesting deeper than the bound is
    // refused before any record is matched — and a tree that got here anyway is matched by
    // nothing rather than walked further.
    if depth > MAX_FILTER_DEPTH {
        return false;
    }
    let any = group.operator == LOGICAL_OR;
    for filter in &group.filters {
        if matches_filter(fields, filter, depth) == any {
            return any;
        }
    }
    !any
}

/// Whether `fields` satisfies ONE filter expression nested `depth` levels deep.
fn matches_filter(fields: &SearchFields, filter: &SearchFilterExpression, depth: usize) -> bool {
    match filter {
        SearchFilterExpression::stringFilter(filter) => matches_values(
            fields.get(&filter.name),
            &filter.operator,
            ::std::slice::from_ref(&filter.value),
        ),
        SearchFilterExpression::stringListFilter(filter) => matches_values(
            fields.get(&filter.name),
            &filter.operator,
            &filter.values,
        ),
        SearchFilterExpression::dateTimeFilter(filter) => {
            let rendered = filter
                .date_time
                .fmt(::aws_smithy_types::date_time::Format::DateTime)
                .unwrap_or_default();
            matches_values(
                fields.get(&filter.name),
                &filter.operator,
                ::std::slice::from_ref(&rendered),
            )
        }
        SearchFilterExpression::searchTermFilter(filter) => {
            matches_search_term(fields, &filter.search_term, &filter.match_type)
        }
        // A request carrying one of these is refused before any record is matched
        // ([`search_refusal`]), so nothing is reported as matching what cannot be evaluated.
        SearchFilterExpression::parameterFilter(_) => false,
        SearchFilterExpression::groupFilter(group) => {
            matches_group(fields, group, depth.saturating_add(1))
        }
    }
}

/// Whether the field value `value` stands in the relation `operator` names to `values`.
///
/// A list of one is what a scalar filter carries, so one rule covers `stringFilter`,
/// `dateTimeFilter` and `stringListFilter`: the equality operators ask whether the field
/// equals one of the values (`EQUAL`, `ANY_EQUALS`) or none of them (`NOT_EQUAL`,
/// `ALL_NOT_EQUALS`), and the ordering operators ask whether it stands that way to one of
/// them. A field the record does not carry equals nothing, so it fails the first group and
/// satisfies the second.
fn matches_values(value: Option<&SearchValue>, operator: &str, values: &[String]) -> bool {
    let orderings: Vec<Option<Ordering>> = match value {
        Some(value) => values
            .iter()
            .map(|literal| value.compare_literal(literal))
            .collect(),
        None => values.iter().map(|_| None).collect(),
    };
    let any = |wanted: &[Ordering]| {
        orderings
            .iter()
            .any(|ordering| ordering.is_some_and(|ordering| wanted.contains(&ordering)))
    };
    match operator {
        COMPARISON_EQUAL | COMPARISON_ANY_EQUALS => any(&[Ordering::Equal]),
        COMPARISON_NOT_EQUAL | COMPARISON_ALL_NOT_EQUALS => !any(&[Ordering::Equal]),
        COMPARISON_GREATER_THAN => any(&[Ordering::Greater]),
        COMPARISON_GREATER_THAN_EQUAL_TO => any(&[Ordering::Greater, Ordering::Equal]),
        COMPARISON_LESS_THAN => any(&[Ordering::Less]),
        COMPARISON_LESS_THAN_EQUAL_TO => any(&[Ordering::Less, Ordering::Equal]),
        // `ComparisonOperator` holds no other value, so the boundary validator refuses one
        // before the handler runs; a record matches nothing under an operator no relation is
        // defined for.
        _ => false,
    }
}

/// Whether any text of `fields` carries the search term `term` under `match_type`.
///
/// `CONTAINS` "matches if the exact search term is contained in the result" and the
/// `FUZZY_MATCH` default "matches if a portion of the search term is found in the result", so
/// the fuzzy form looks for each word of the term on its own. Case is not part of either
/// rule, so both are compared case-insensitively.
fn matches_search_term(fields: &SearchFields, term: &str, match_type: &str) -> bool {
    let texts: Vec<String> = fields.texts().map(str::to_lowercase).collect();
    let term = term.to_lowercase();
    let contains = |needle: &str| {
        !needle.is_empty() && texts.iter().any(|text| text.contains(needle))
    };
    if match_type == SEARCH_TERM_CONTAINS {
        contains(&term)
    } else {
        term.split_whitespace().any(contains)
    }
}

/// How two records order under the sort expressions `sorts`, with the request's order of
/// expressions deciding which one breaks a tie.
///
/// A `fieldSort` orders by the named field, ascending or descending; a record that does not
/// carry that field has no value to order by, so it sorts before every record that does. The
/// expressions are applied in order, and records that tie on all of them are left in the
/// order the store reports them (stable), so paging over a search is stable too.
pub fn compare_records(
    left: &SearchFields,
    right: &SearchFields,
    sorts: &[SearchSortExpression],
) -> Ordering {
    for sort in sorts {
        // A request carrying a sort this emulator holds nothing to order by is refused
        // before anything is ordered ([`unanswerable`]), so the others leave the order
        // the store reports as it is.
        let SearchSortExpression::fieldSort(sort) = sort else {
            continue;
        };
        let (name, order) = (&sort.name, &sort.sort_order);
        let ordering = match (left.get(name), right.get(name)) {
            (Some(left), Some(right)) => left.compare(right).unwrap_or(Ordering::Equal),
            (None, Some(_)) => Ordering::Less,
            (Some(_), None) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        };
        let ordering = if order == SORT_ASCENDING {
            ordering
        } else {
            ordering.reverse()
        };
        if ordering != Ordering::Equal {
            return ordering;
        }
    }
    Ordering::Equal
}

/// The window of a search's matching records one page reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchPage {
    /// The index of the first record of the page.
    pub from: usize,
    /// How many records the page holds.
    pub count: usize,
    /// The offset the NEXT page starts at, or `None` when this page ends the search.
    pub next_item_offset: Option<i32>,
    /// How many records matched in all, which is `totalResults`.
    pub total_results: i32,
}

/// Which slice of `total` matching records the window `item_offset`/`page_size` asks for.
///
/// `itemOffset` is "the offset for the search results" and `pageSize` "specifies the number
/// of results to return", so a page is the `page_size` records from `item_offset` on;
/// `nextItemOffset` is "the next item offset for the search results", so it is stated only
/// while records remain past the page. Every count is held to the ceiling the model puts on
/// the member carrying it ([`MAX_SEARCH_RESULTS`]).
pub fn search_page(total: usize, item_offset: i32, page_size: i32) -> SearchPage {
    let total = total.min(MAX_SEARCH_RESULTS);
    let from = usize::try_from(item_offset).unwrap_or_default().min(total);
    let size = usize::try_from(page_size).unwrap_or_default();
    let count = size.min(total.saturating_sub(from));
    let next = from.saturating_add(count);
    SearchPage {
        from,
        count,
        next_item_offset: (next < total)
            .then(|| i32::try_from(next).unwrap_or(i32::MAX))
            .map(|offset| offset.min(result_ceiling())),
        total_results: i32::try_from(total).unwrap_or(i32::MAX).min(result_ceiling()),
    }
}

/// [`MAX_SEARCH_RESULTS`] as the integer members carrying it hold it.
fn result_ceiling() -> i32 {
    i32::try_from(MAX_SEARCH_RESULTS).unwrap_or(i32::MAX)
}

/// The searchable fields of ONE step, read off the summary a step search reports it as.
///
/// A filter and a sort name "the field name to search", and the names a caller can use are
/// the members of `StepSearchSummary` (`smithy_query(query="shape",
/// shape="StepSearchSummary")`) — so each member the summary states is recorded here under
/// its own wire name, with the kind that decides how it compares: the ids, the name, the
/// statuses and the principals as text, the retry count as a number, and the four instants as
/// instants. A member the summary leaves out for a step is a field that step does not carry.
///
/// `taskRunStatusCounts` and `parameterSpace` are a map and a structure rather than one
/// value, so there is nothing for a filter naming them to compare against and they are not
/// recorded.
pub fn step_search_fields(summary: &crate::ops::types::StepSearchSummary) -> SearchFields {
    SearchFields::new()
        .text("stepId", summary.step_id.as_deref())
        .text("jobId", summary.job_id.as_deref())
        .text("queueId", summary.queue_id.as_deref())
        .text("name", summary.name.as_deref())
        .text("lifecycleStatus", summary.lifecycle_status.as_deref())
        .text(
            "lifecycleStatusMessage",
            summary.lifecycle_status_message.as_deref(),
        )
        .text("taskRunStatus", summary.task_run_status.as_deref())
        .text(
            "targetTaskRunStatus",
            summary.target_task_run_status.as_deref(),
        )
        .number("taskFailureRetryCount", summary.task_failure_retry_count)
        .text("createdBy", summary.created_by.as_deref())
        .text("updatedBy", summary.updated_by.as_deref())
        .instant("createdAt", summary.created_at.as_ref())
        .instant("startedAt", summary.started_at.as_ref())
        .instant("endedAt", summary.ended_at.as_ref())
        .instant("updatedAt", summary.updated_at.as_ref())
}
