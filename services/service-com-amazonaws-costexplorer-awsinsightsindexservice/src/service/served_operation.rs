// SPDX-License-Identifier: CC0-1.0

//! WHICH sentences follow the OPERATION a request named rather than the member the refusal
//! is about.
//!
//! Almost every sentence [`super::refusal_wording`] states is keyed on the member or on the
//! shape whose constraint a value broke, because that is what the rule belongs to. Four are
//! not: the recommendation requests weigh their own page size and their own enum members in
//! their own words, the report of cost and usage as such states its own granularity rule, and
//! the reads that query the index over a billing period word that period themselves, while
//! another request binding a member of the SAME shape under the SAME member path is refused
//! by the front door's generic constraint report. Neither the member path nor the shape tells
//! those apart, so the operation decides — and the tables that say which operations state them
//! live here, away from the rows a member or a shape decides.
//!
//! Only the layer that knows the operation asks them
//! ([`super::refusal_wording::request_refusal`], reached for every modelled operation through
//! `crate::service`'s own wrapper); the refusal seam the framework calls is handed the
//! violations alone, and there a sentence keyed on the operation cannot be decided at all.

/// The operations whose own sentence states the whole page-size range: the recommendation
/// purchase request (`smithy_query(query="shape",
/// shape="GetReservationPurchaseRecommendationRequest")`, whose `PageSize` targets
/// `RecommendationsPageSize`).
///
/// Every other request that pages recommendations — the Savings Plans purchase
/// recommendation, the rightsizing recommendation, and the request that LISTS recommendation
/// generations — declares a `PageSize` targeting the SAME shape at the same member path, and
/// a page size of its own outside the same range is reported in the framework's generic
/// constraint report rather than in this sentence. Which is why this table is by operation.
pub(super) const PAGE_SIZE_STATED_BY: &[&str] = &["GetReservationPurchaseRecommendation"];

/// The operations whose own sentence names an enum member and lists the values that member
/// supports (`super::refusal_wording`'s `SERVICE_LISTED_ENUMS`).
///
/// The recommendation purchase request weighs those members itself; the Savings Plans
/// purchase recommendation binds members of the same enum shapes under the same member paths
/// and is refused for them by the front door, whose report states the value set rather than
/// the member's supported values.
pub(super) const ENUM_MEMBERS_STATED_BY: &[&str] = &["GetReservationPurchaseRecommendation"];

/// The operations whose own sentence states the granularity rule
/// (`super::refusal_wording`'s `GRANULARITY_REFUSAL`): the report of cost and usage as such.
///
/// Every other request that carries a `Granularity` (`smithy_query(query="digest")` — the
/// resource-level report, the approximate usage records, the two forecasts, the reservation
/// and the savings plans reports) binds the SAME enum shape under the same member path, and a
/// granularity of its own outside that set is reported in the front door's generic constraint
/// report rather than in this sentence. Which is why this table is by operation.
pub(super) const GRANULARITY_STATED_BY: &[&str] = &["GetCostAndUsage"];

/// The operations whose own sentences word a request's TIME PERIOD
/// (`super::refusal_wording`'s period sentences: the whole period absent, one of its two ends
/// absent, and an end that is not a date): the reads that query the cost and usage index over
/// a billing period — the report of cost and usage, the resource-level report beside it, and
/// the cost category, dimension value and tag reads.
///
/// Every other request carrying a period — the two forecasts, the savings plans and
/// reservation reports, the comparisons — binds the SAME `DateInterval` shape under the same
/// member path and is refused for it by the front door, whose generic report names the member
/// path and the requirement the value failed. Which is why this table is by operation: the tag
/// read is recorded answering those sentences, while the usage forecast and the savings plans
/// utilization details are recorded answering the generic report for the same member paths and
/// the same values.
///
/// A date the modelled expression ADMITS and no calendar has reaches the HANDLER instead,
/// wherever the period is read, and is answered with the service's sentence there — that
/// refusal is the read's and not the front door's, so no row here decides it.
pub(super) const TIME_PERIOD_STATED_BY: &[&str] = &[
    "GetCostAndUsage",
    "GetCostAndUsageWithResources",
    "GetCostCategories",
    "GetDimensionValues",
    "GetTags",
];
