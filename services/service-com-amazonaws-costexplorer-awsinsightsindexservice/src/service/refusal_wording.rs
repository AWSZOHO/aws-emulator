// SPDX-License-Identifier: CC0-1.0

//! How Cost Explorer words a request the framework refused before any handler ran.
//!
//! The boundary validator reports WHAT a request failed — a member the shape requires and
//! the request did not carry, or a value outside a declared constraint — and leaves the
//! sentence to the service. Cost Explorer answers one of two sentences, so both are chosen
//! here:
//!
//! * the GENERIC constraint report the framework renders ("1 validation error detected:
//!   Value '<value>' at '<member path>' failed to satisfy constraint: <requirement>"),
//!   which is what the service answers for nearly every member — with the value set of an
//!   enum stated in the order the service itself reports that enum in, which need not be
//!   the model's declaration order;
//! * the service's OWN sentence, for the few members whose rule it explains in its own
//!   words. Such a sentence carries no member path and no constraint vocabulary; it names
//!   the member, the accepted format or the admissible values when the service's text does.
//!
//! Which of the two a member takes is wire behaviour that no model records, so each member
//! answered in the service's own words is one row of [`service_sentence`] and every other
//! member keeps the framework's report. Both halves live in this one module so a row cannot
//! be added for a member without seeing what the rest of the surface answers.
//!
//! The GENERIC report differs from the framework's rendering of it in two ways, both about a
//! member whose type is a COLLECTION, and both needing the REQUEST rather than the
//! violations alone: a constraint broken by one of a list's ELEMENTS is stated once at the
//! list member over the whole set that list's element shape declares, and the value such a
//! clause quotes — like the value a clause about the list's own `@length` quotes — is the
//! list itself rather than the boundary walk's count of its elements. [`request_refusal`] is
//! that path, reached for every modelled operation through `crate::service`'s own wrapper,
//! and the grouping and the aggregate wrapper are the TREE's
//! (`service_common::validation_message`) rather than this crate's. [`service_refusal`] is
//! the same wording for a refusal that reaches the centralized walk with the violations
//! alone, which can state neither of those two.

use aws_smithy_schema::Schema;
use aws_smithy_schema_server::{envelope, Violation, ViolationKind};
use service_common::validation::SubmittedEcho;
use service_common::validation_message::{
    aws_validation_refusal_over_elements_quoting, quoting_the_submitted_collection,
};
use smithy_server_runtime::{Refusal, Refused};
use std::collections::HashMap;

use crate::ops::get_dimension_values::{ADMISSIBLE_CONTEXTS, CONTEXT_REJECTION_MESSAGE};
use crate::ops::types::{
    ACCOUNT_SCOPE_VALUES, GROUP_DEFINITION_TYPE_VALUES, LOOKBACK_PERIOD_IN_DAYS_VALUES,
    OFFERING_CLASS_VALUES, PAYMENT_OPTION_VALUES, TERM_IN_YEARS_VALUES,
};
use crate::state::invalid_time_period_date;

/// The error code every refusal worded here carries. The framework picks the same code for
/// a constraint refusal, so a row that only rewords the message keeps the code a client
/// branches on unchanged.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// What Cost Explorer answers a request that selects no cost and usage metrics.
///
/// Wholly FIXED text: it names neither the member nor the request, so every operation whose
/// metric list is required answers the same sentence for an absent one.
pub const MISSING_METRICS_REFUSAL: &str = "Selected metrics cannot be null";

/// The validation path of the metric-list member whose absence takes
/// [`MISSING_METRICS_REFUSAL`] (`Metrics`, lowerCamel as every path segment is).
const METRICS_PATH: &str = "metrics";

/// What Cost Explorer answers a request that names no time period.
///
/// Wholly FIXED text: it names the period in the service's own words rather than as a
/// member path, so every report whose period is required answers the same sentence for an
/// absent one.
pub const MISSING_TIME_PERIOD_REFUSAL: &str = "Time period is required";

/// The validation path of the time-period member whose absence takes
/// [`MISSING_TIME_PERIOD_REFUSAL`] (`TimePeriod`, lowerCamel as every path segment is).
const TIME_PERIOD_PATH: &str = "timePeriod";

/// What Cost Explorer answers a request whose time period is missing one of its two ends:
/// the member's role in the period (`Start` or `End`) and fixed text.
pub fn missing_time_period_end_refusal(role: &str) -> String {
    format!("{role} date is required")
}

/// `RecommendationsPageSize`'s modelled `@range` (`smithy_query(query="shape",
/// shape="RecommendationsPageSize")`), as the bounds a violation reports them in.
///
/// The recommendation requests' `PageSize` members target that shape, and the service
/// states the WHOLE range for a value outside either bound, so the sentence needs both
/// while a violation carries only the bound that failed.
const RECOMMENDATIONS_PAGE_SIZE_RANGE: (&str, &str) = ("0", "6000");

/// The validation path of the recommendation requests' `PageSize` member.
const PAGE_SIZE_PATH: &str = "pageSize";

/// The operations whose own sentence states the whole page-size range: the requests that GET
/// a page of recommendations (`smithy_query(query="digest")` — each declares a `PageSize`
/// targeting `RecommendationsPageSize`).
///
/// This is the one row of [`service_sentence`] that is keyed on the OPERATION rather than on
/// the member or the shape, because neither tells the two apart: the request that LISTS
/// recommendation generations declares a `PageSize` targeting the SAME shape at the same
/// member path, and its page size outside the same range is reported in the framework's
/// generic constraint report rather than in this sentence. So an operation reaching this
/// table is asked by name, and one whose page size is not stated here keeps that report.
const PAGE_SIZE_STATED_BY: &[&str] = &[
    "GetReservationPurchaseRecommendation",
    "GetSavingsPlansPurchaseRecommendation",
    "GetRightsizingRecommendation",
];

/// What Cost Explorer answers a group definition whose `Type` is outside the modelled
/// `GroupDefinitionType` enum.
///
/// Wholly FIXED text: it names neither the rejected value, nor the group's position in the
/// request, nor the admissible types, so every rejected group type reads the same.
pub const GROUP_DEFINITION_TYPE_REFUSAL: &str = "Group Definition type is invalid.";

/// What Cost Explorer answers a resource tag key or value holding a character the tagging
/// surface does not admit.
///
/// Wholly FIXED text — no part of the request appears in it — and it spells out the same
/// character set the tag shapes' `@pattern` admits, which is why the pattern rather than a
/// member path is what selects it.
pub const TAG_CHARACTER_SET_REFUSAL: &str = "Tags can only contain letters, numbers, \
     spaces, and the following special characters: _ . : / = + - @";

/// The `@pattern` of `ResourceTagKey` and `ResourceTagValue` (`smithy_query(query="shape",
/// shape="ResourceTag")`).
///
/// Matched on instead of a member path so the sentence covers every member that targets a
/// tag shape — a tag key, a tag value, and an element of the key list `UntagResource`
/// takes — rather than one list's positions.
const RESOURCE_TAG_PATTERN: &str = r"^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$";

/// The `@pattern` of `YearMonthDay`, the shape both members of every `DateInterval` target
/// (`smithy_query(query="shape", shape="YearMonthDay")`).
const YEAR_MONTH_DAY_PATTERN: &str = r"^(\d{4}-\d{2}-\d{2})(T\d{2}:\d{2}:\d{2}Z)?$";

/// What Cost Explorer answers a `BillingViewArn` that is not an ARN of the billing view
/// kind.
///
/// Wholly FIXED text: it states what kind of ARN the member takes and carries neither the
/// rejected ARN nor the pattern it failed.
pub const BILLING_VIEW_ARN_REFUSAL: &str = "Billing View Arn type not supported or invalid.";

/// The `@pattern` of `BillingViewArn` (`smithy_query(query="shape",
/// shape="BillingViewArn")`), which is what makes an ARN one of the billing view kind.
///
/// Matched on instead of a member path so every report that scopes itself to a billing view
/// answers alike. The shape's `@length` is a separate constraint and keeps the framework's
/// report: this sentence is about the KIND of ARN.
const BILLING_VIEW_ARN_PATTERN: &str =
    r"^arn:aws[a-z-]*:(billing)::[0-9]{12}:billingview/[-a-zA-Z0-9/:_+=.-@]{1,43}$";

/// The `Granularity` value set in the order the SERVICE states it, which is not the order
/// the model declares (`smithy_query(query="shape", shape="Granularity")` reports DAILY,
/// MONTHLY, HOURLY).
///
/// The service reports this enum's values in its own order inside the generic constraint
/// report, so the report is re-rendered with this order rather than the model's. The set is
/// identical to the modelled one — only the order differs — which is what
/// [`same_values`] checks before restating a violation.
const GRANULARITY_SERVICE_VALUE_SET: &[&str] = &["MONTHLY", "HOURLY", "DAILY"];

/// The enum shapes whose refusal Cost Explorer words as "Invalid <Member>. Supported
/// value(s): …" — the recommendation requests' own enum members (`smithy_query(
/// query="shape", shape="GetReservationPurchaseRecommendationRequest")`: `AccountScope`,
/// `LookbackPeriodInDays`, `TermInYears`, `PaymentOption`, and the `OfferingClass` of its
/// `ServiceSpecification`).
///
/// Each row is the modelled value set of one such shape, matched as a SET so the row is
/// tied to the shape and not to a member name; the sentence itself is built from the
/// member's own name and the value set the member was checked against. Enums NOT listed
/// here — `Granularity`, `Dimension`, `Metric`, the anomaly and cost category enums — keep
/// the framework's generic constraint report, which is what the service answers for them.
const SERVICE_LISTED_ENUMS: &[&[&str]] = &[
    ACCOUNT_SCOPE_VALUES,
    LOOKBACK_PERIOD_IN_DAYS_VALUES,
    TERM_IN_YEARS_VALUES,
    PAYMENT_OPTION_VALUES,
    OFFERING_CLASS_VALUES,
];

/// How this service words the refusal the framework described as `violations`, or `None` to
/// keep the framework's own wording.
///
/// A member the service explains in its own words answers that sentence alone; otherwise
/// the generic report serves, re-rendered when one of its value sets is stated in an order
/// of the service's own.
pub fn service_refusal(violations: &[Violation]) -> Option<Refused> {
    if let Some(message) = violations.iter().find_map(service_sentence) {
        return Some(refused(message));
    }
    let restated: Vec<Violation> = violations.iter().map(service_value_set).collect();
    if restated.as_slice() == violations {
        // Nothing to restate: the framework's own report is what the service answers.
        return None;
    }
    envelope(&restated).map(refused)
}

/// The caller-visible answer for a message this service chose.
fn refused(message: String) -> Refused {
    Refused {
        code: VALIDATION_EXCEPTION.to_string(),
        message,
    }
}

/// The sentence Cost Explorer words `violation` with itself, or `None` when the member
/// keeps the framework's generic constraint report.
///
/// ONE ROW PER MEMBER (or per constraint, where the rule belongs to the shape rather than
/// to a position in one request). Every row is tied to the model — to the constraint the
/// value was checked against, not just to a name — so a same-named member of an unrelated
/// shape added later does not silently inherit a sentence written for this one.
fn service_sentence(violation: &Violation) -> Option<String> {
    let path = violation.path.as_str();
    match &violation.kind {
        // `GetDimensionValuesRequest$Context`: the operation admits only a proper subset of
        // the `Context` enum it targets, so the generic report would advertise a value the
        // operation refuses. A value in the enum but outside the operation's set never
        // reaches here (the shape accepts it); the handler refuses that one with the SAME
        // sentence.
        ViolationKind::EnumValue(checked)
            if path == CONTEXT_PATH && narrows(&ADMISSIBLE_CONTEXTS, checked) =>
        {
            Some(CONTEXT_REJECTION_MESSAGE.to_string())
        }
        // `GetReservationPurchaseRecommendationRequest`'s own enum members: the service
        // names the member and lists the values it supports, in the order the value set
        // arrives in.
        ViolationKind::EnumValue(checked)
            if SERVICE_LISTED_ENUMS
                .iter()
                .any(|modelled| same_values(modelled, checked)) =>
        {
            Some(unsupported_value_refusal(path, checked))
        }
        // A group definition's `Type`, wherever in a request's `GroupBy` list it sits.
        ViolationKind::EnumValue(checked) if same_values(GROUP_DEFINITION_TYPE_VALUES, checked) => {
            Some(GROUP_DEFINITION_TYPE_REFUSAL.to_string())
        }
        // The metric list every cost and usage report selects its figures with.
        ViolationKind::MissingRequiredMember if path == METRICS_PATH => {
            Some(MISSING_METRICS_REFUSAL.to_string())
        }
        // The period every report is asked over, and either of its two ends.
        ViolationKind::MissingRequiredMember if path == TIME_PERIOD_PATH => {
            Some(MISSING_TIME_PERIOD_REFUSAL.to_string())
        }
        ViolationKind::MissingRequiredMember => {
            time_period_role(path).map(missing_time_period_end_refusal)
        }
        // A recommendation request's page size: the service states the whole range it
        // accepts, whichever of the two bounds the value fell outside. WHICH operations
        // state it is [`PAGE_SIZE_STATED_BY`]'s, asked by whoever knows the operation
        // ([`request_refusal`]); a caller that does not know it keeps this sentence, which
        // is what the member alone can say.
        ViolationKind::MinValue(_) | ViolationKind::MaxValue(_)
            if recommendations_page_size(violation) =>
        {
            Some(format!(
                "{} should be between {} and {} inclusive",
                modelled_member_name(path),
                RECOMMENDATIONS_PAGE_SIZE_RANGE.0,
                RECOMMENDATIONS_PAGE_SIZE_RANGE.1
            ))
        }
        // A tag key, a tag value, or an element of a tag-key list: the service explains
        // which characters a tag may hold instead of quoting the pattern.
        ViolationKind::Pattern(pattern) if pattern == RESOURCE_TAG_PATTERN => {
            Some(TAG_CHARACTER_SET_REFUSAL.to_string())
        }
        // Either member of a request's time period: the service names the member's role in
        // the period and the date format it accepts.
        ViolationKind::Pattern(pattern) if pattern == YEAR_MONTH_DAY_PATTERN => {
            time_period_role(path).map(invalid_time_period_date)
        }
        // The billing view a report scopes itself to.
        ViolationKind::Pattern(pattern) if pattern == BILLING_VIEW_ARN_PATTERN => {
            Some(BILLING_VIEW_ARN_REFUSAL.to_string())
        }
        // Every other refusal keeps the framework's generic constraint report.
        _ => None,
    }
}

/// The validation path of `GetDimensionValuesRequest$Context`.
const CONTEXT_PATH: &str = "context";

/// Whether `violation` is a `PageSize` outside the range `RecommendationsPageSize` declares
/// — the one refusal whose sentence follows the OPERATION the request named rather than the
/// member it is about (see [`PAGE_SIZE_STATED_BY`]).
fn recommendations_page_size(violation: &Violation) -> bool {
    if violation.path != PAGE_SIZE_PATH {
        return false;
    }
    match &violation.kind {
        ViolationKind::MinValue(bound) | ViolationKind::MaxValue(bound) => {
            bound == RECOMMENDATIONS_PAGE_SIZE_RANGE.0 || bound == RECOMMENDATIONS_PAGE_SIZE_RANGE.1
        }
        _ => false,
    }
}

/// `violation` with each value set stated in the order the SERVICE reports it, for an enum
/// shape whose order the service does not take from the model; unchanged for every other
/// violation.
///
/// Keyed on the value SET rather than on a member path, because the order belongs to the
/// enum shape: every member targeting it is reported the same way.
fn service_value_set(violation: &Violation) -> Violation {
    match &violation.kind {
        ViolationKind::EnumValue(checked) if same_values(GRANULARITY_SERVICE_VALUE_SET, checked) => {
            Violation {
                kind: ViolationKind::EnumValue(
                    GRANULARITY_SERVICE_VALUE_SET
                        .iter()
                        .map(|value| (*value).to_string())
                        .collect(),
                ),
                ..violation.clone()
            }
        }
        _ => violation.clone(),
    }
}

/// The sentence that names a member and the values it supports, built from the member's
/// modelled name and the value set the member was checked against — so neither the list nor
/// the name is written out here.
fn unsupported_value_refusal(path: &str, checked: &[String]) -> String {
    format!(
        "Invalid {}. Supported value(s): {}",
        modelled_member_name(path),
        checked.join(", ")
    )
}

/// The member name as the MODEL spells it, recovered from its validation path: a path
/// segment is the member name in lowerCamel, and the service's own sentences name the
/// member as the API documents it.
fn modelled_member_name(path: &str) -> String {
    let segment = path.split('.').next_back().unwrap_or(path);
    let mut characters = segment.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().chain(characters).collect(),
        None => String::new(),
    }
}

/// The role a time-period member plays in the period it belongs to, as the service names it
/// in a refusal.
///
/// `None` for any other member that targets the same date shape, which keeps the sentence
/// to the two members a period is made of.
fn time_period_role(path: &str) -> Option<&'static str> {
    match path.split('.').next_back()? {
        "start" => Some("Start"),
        "end" => Some("End"),
        _ => None,
    }
}

/// Whether `admissible` is a PROPER subset of the `checked` value set the boundary
/// validator reported — i.e. whether the member really is one whose operation narrows the
/// enum shape it was validated against.
fn narrows(admissible: &[&str], checked: &[String]) -> bool {
    checked.len() > admissible.len()
        && admissible
            .iter()
            .all(|value| checked.iter().any(|checked| checked == value))
}

/// Whether the `checked` value set the boundary validator reported is exactly `expected`,
/// as a SET: the validator reports a shape's values in the model's order, which need be
/// neither the order the generated value list carries them in nor the order the service
/// states them in.
fn same_values(expected: &[&str], checked: &[String]) -> bool {
    checked.len() == expected.len()
        && expected
            .iter()
            .all(|value| checked.iter().any(|checked| checked == value))
}

/// How this service words the refusal of a request whose OWN VALUES are in hand: the
/// sentence [`service_refusal`] states, plus the two parts of the report that no violation
/// carries and only the request can answer.
///
/// `echoed` is each violation paired with how a clause can state the value it is about, and
/// `lists` is every list of scalars the request carried, keyed by the member path the
/// boundary walk reports that list at; both come from the one shared collecting walk
/// (`service_common::validation`), which owns every bound on what a clause may quote.
/// `input_schema` is the operation's own input shape, which the element constraint sets are
/// read off — the refusal carries only the constraints that FAILED, so a set read off the
/// violations would be missing the ones the value satisfied.
///
/// Two differences from the report the framework renders, both about a member whose type is
/// a COLLECTION:
///
/// * a constraint broken by one of a list's ELEMENTS is stated ONCE at the list member —
///   no element position and no `member` step — with the whole set the element shape
///   declares nested inside the aggregate wrapper, so two broken constraints of one
///   element, and two offending elements, are one validation error about one member;
/// * the value such a clause states, and the value a clause about the list's OWN `@length`
///   states, is the list the caller submitted, rendered the way a list renders — the
///   boundary walk has no rendering for a collection and summarises it as its element
///   count, which is not a value any caller sent.
///
/// `operation` is the operation the request named, which this path knows and
/// [`service_refusal`] does not: it decides the one sentence that follows the operation
/// rather than the member ([`PAGE_SIZE_STATED_BY`]).
///
/// Every other clause, the member paths, the requirements and the envelope stay the
/// framework's, and a member this service words itself still answers that sentence alone.
/// `None` when the request breaks no modelled constraint.
pub fn request_refusal(
    echoed: Vec<(Violation, SubmittedEcho)>,
    lists: &HashMap<String, String>,
    input_schema: &'static Schema,
    operation: &str,
) -> Option<Refused> {
    if echoed.is_empty() {
        return None;
    }
    let stated: Vec<Violation> = echoed
        .into_iter()
        .map(|(violation, echo)| {
            quoting_the_submitted_collection(service_value_set(&violation), echo)
        })
        .collect();
    let sentence = stated.iter().find_map(|violation| {
        // The page-size sentence belongs to the operations that state it; for every other
        // operation that member's refusal is the framework's own report.
        if recommendations_page_size(violation) && !PAGE_SIZE_STATED_BY.contains(&operation) {
            return None;
        }
        service_sentence(violation)
    });
    if let Some(message) = sentence {
        return Some(refused(message));
    }
    aws_validation_refusal_over_elements_quoting(
        &Refusal::Invalid(stated),
        &[input_schema],
        // Cost Explorer quotes a `@pattern` requirement as the MODEL writes it, anchors
        // included: the expression its recorded refusals advertise is the whole-value match
        // the model declares.
        |pattern| pattern.to_string(),
        |collection| lists.get(collection).cloned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The value set the boundary validator reports for the `Context` enum shape
    /// (`smithy_query(query="shape", shape="Context")`).
    fn context_enum() -> Vec<String> {
        owned(&["COST_AND_USAGE", "RESERVATIONS", "SAVINGS_PLANS"])
    }

    /// The value set the boundary validator reports for the `Granularity` enum shape, in
    /// the model's own order (`smithy_query(query="shape", shape="Granularity")`) — which
    /// is neither the order the generated value list carries nor the order the service
    /// states.
    fn granularity_enum() -> Vec<String> {
        owned(&["DAILY", "MONTHLY", "HOURLY"])
    }

    /// The value set the boundary validator reports for the `LookbackPeriodInDays` enum
    /// shape, in the model's own order (`smithy_query(query="shape",
    /// shape="LookbackPeriodInDays")`).
    fn lookback_period_enum() -> Vec<String> {
        owned(&["SEVEN_DAYS", "THIRTY_DAYS", "SIXTY_DAYS"])
    }

    /// The value set the boundary validator reports for the `TermInYears` enum shape, in
    /// the model's own order (`smithy_query(query="shape", shape="TermInYears")`).
    fn term_in_years_enum() -> Vec<String> {
        owned(&["ONE_YEAR", "THREE_YEARS"])
    }

    /// The value set the boundary validator reports for the `GroupDefinitionType` enum
    /// shape, in the model's own order (`smithy_query(query="shape",
    /// shape="GroupDefinitionType")`).
    fn group_definition_type_enum() -> Vec<String> {
        owned(&["DIMENSION", "TAG", "COST_CATEGORY", "PRODUCT_ATTRIBUTE"])
    }

    fn owned(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_string()).collect()
    }

    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some("whatever the caller sent".to_string()),
            sensitive: false,
        }
    }

    fn absent(path: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::MissingRequiredMember,
            value: None,
            sensitive: false,
        }
    }

    /// RULE: a member Cost Explorer words itself is answered with that service sentence —
    /// which carries no constraint vocabulary and no member path — and nothing else.
    ///
    /// The table spans every such member: a narrowed enum, an enum the service lists itself,
    /// an absent required list, the tag character set (reached through a key, a value and a
    /// list element, which is what proves the row is tied to the shape rather than to one
    /// position), and each member of a time period (through the period of an operation the
    /// issue did not cite as well).
    #[test]
    fn a_member_the_service_words_itself_takes_its_own_sentence() {
        let cases = [
            (
                "a context narrowed by its operation",
                violation("context", ViolationKind::EnumValue(context_enum())),
                CONTEXT_REJECTION_MESSAGE.to_string(),
            ),
            (
                "a lookback period outside the enum",
                violation(
                    "lookbackPeriodInDays",
                    ViolationKind::EnumValue(lookback_period_enum()),
                ),
                "Invalid LookbackPeriodInDays. Supported value(s): SEVEN_DAYS, THIRTY_DAYS, \
                 SIXTY_DAYS"
                    .to_string(),
            ),
            (
                "a term in years outside the enum, on another recommendation member",
                violation("termInYears", ViolationKind::EnumValue(term_in_years_enum())),
                "Invalid TermInYears. Supported value(s): ONE_YEAR, THREE_YEARS".to_string(),
            ),
            (
                "a group definition type outside the enum",
                violation(
                    "groupBy.1.member.type",
                    ViolationKind::EnumValue(group_definition_type_enum()),
                ),
                GROUP_DEFINITION_TYPE_REFUSAL.to_string(),
            ),
            (
                "an absent metric list",
                absent("metrics"),
                MISSING_METRICS_REFUSAL.to_string(),
            ),
            (
                "an absent time period",
                absent("timePeriod"),
                MISSING_TIME_PERIOD_REFUSAL.to_string(),
            ),
            (
                "a time period missing its start",
                absent("timePeriod.start"),
                missing_time_period_end_refusal("Start"),
            ),
            (
                "a time period missing its end",
                absent("timePeriod.end"),
                missing_time_period_end_refusal("End"),
            ),
            (
                "a billing view ARN that is not one",
                violation(
                    "billingViewArn",
                    ViolationKind::Pattern(BILLING_VIEW_ARN_PATTERN.to_string()),
                ),
                BILLING_VIEW_ARN_REFUSAL.to_string(),
            ),
            (
                "a page size below the modelled range",
                violation("pageSize", ViolationKind::MinValue("0".to_string())),
                "PageSize should be between 0 and 6000 inclusive".to_string(),
            ),
            (
                "a page size above the modelled range",
                violation("pageSize", ViolationKind::MaxValue("6000".to_string())),
                "PageSize should be between 0 and 6000 inclusive".to_string(),
            ),
            (
                "a tag key outside the admissible character set",
                violation(
                    "resourceTagKeys.1.member",
                    ViolationKind::Pattern(RESOURCE_TAG_PATTERN.to_string()),
                ),
                TAG_CHARACTER_SET_REFUSAL.to_string(),
            ),
            (
                "a tag key of a tag pair",
                violation(
                    "resourceTags.3.key",
                    ViolationKind::Pattern(RESOURCE_TAG_PATTERN.to_string()),
                ),
                TAG_CHARACTER_SET_REFUSAL.to_string(),
            ),
            (
                "a tag value of a tag pair",
                violation(
                    "resourceTags.3.value",
                    ViolationKind::Pattern(RESOURCE_TAG_PATTERN.to_string()),
                ),
                TAG_CHARACTER_SET_REFUSAL.to_string(),
            ),
            (
                "a time period's start",
                violation(
                    "timePeriod.start",
                    ViolationKind::Pattern(YEAR_MONTH_DAY_PATTERN.to_string()),
                ),
                invalid_time_period_date("Start"),
            ),
            (
                "a time period's end",
                violation(
                    "timePeriod.end",
                    ViolationKind::Pattern(YEAR_MONTH_DAY_PATTERN.to_string()),
                ),
                invalid_time_period_date("End"),
            ),
            (
                "the start of a baseline period",
                violation(
                    "baselineTimePeriod.start",
                    ViolationKind::Pattern(YEAR_MONTH_DAY_PATTERN.to_string()),
                ),
                invalid_time_period_date("Start"),
            ),
        ];

        for (label, violation, expected) in cases {
            let refused = service_refusal(std::slice::from_ref(&violation))
                .unwrap_or_else(|| panic!("case {label:?}: expected the service's own sentence"));
            assert_eq!(
                (refused.code.as_str(), refused.message.as_str()),
                (VALIDATION_EXCEPTION, expected.as_str()),
                "case {label:?}: got {refused:?}"
            );
            assert!(
                !refused.message.contains("failed to satisfy constraint")
                    && !refused.message.contains("validation error")
                    && violation
                        .value
                        .as_deref()
                        .is_none_or(|sent| !refused.message.contains(sent)),
                "case {label:?}: a service sentence is neither the constraint report nor an \
                 echo of the rejected value, got {:?}",
                refused.message
            );
        }
    }

    /// RULE: an enum the service states in an order of its own keeps the generic constraint
    /// report, with the value set re-stated in that order — the rejected value and the
    /// member path stay as the framework reported them.
    #[test]
    fn an_enum_the_service_orders_itself_keeps_the_generic_report() {
        let reported = violation("granularity", ViolationKind::EnumValue(granularity_enum()));
        let refused = service_refusal(std::slice::from_ref(&reported))
            .expect("case \"granularity\": expected the value set to be restated");
        assert_eq!(
            (refused.code.as_str(), refused.message.as_str()),
            (
                VALIDATION_EXCEPTION,
                "1 validation error detected: Value 'whatever the caller sent' at \
                 'granularity' failed to satisfy constraint: Member must satisfy enum value \
                 set: [MONTHLY, HOURLY, DAILY]"
            ),
            "case \"granularity\": got {refused:?}"
        );
    }

    /// The restated value set holds exactly the modelled values: the service's order is an
    /// order OF the modelled set, never a different set.
    #[test]
    fn the_service_value_set_order_is_a_reordering_of_the_modelled_set() {
        assert!(
            same_values(
                crate::ops::types::GRANULARITY_VALUES,
                &owned(GRANULARITY_SERVICE_VALUE_SET)
            ),
            "the stated granularity value set {GRANULARITY_SERVICE_VALUE_SET:?} must hold \
             exactly the modelled values {:?}",
            crate::ops::types::GRANULARITY_VALUES
        );
    }

    /// Everything else keeps the framework's generic report untouched — including a
    /// same-named member of an UNRELATED shape, which is what stops a row written for one
    /// member from spreading to another added later.
    #[test]
    fn every_other_violation_keeps_the_generic_report() {
        let cases = [
            (
                "a context member of an unrelated enum",
                violation(
                    "context",
                    ViolationKind::EnumValue(owned(&["ALPHA", "BETA", "GAMMA", "DELTA"])),
                ),
            ),
            (
                "a context member checked against exactly the admissible set",
                violation(
                    "context",
                    ViolationKind::EnumValue(owned(&ADMISSIBLE_CONTEXTS)),
                ),
            ),
            (
                "a context member failing a constraint that is not the enum",
                violation("context", ViolationKind::MaxLength(8)),
            ),
            (
                "another enum member this service does not word itself",
                violation("dimension", ViolationKind::EnumValue(context_enum())),
            ),
            (
                "a lookback period member of an unrelated enum",
                violation(
                    "lookbackPeriodInDays",
                    ViolationKind::EnumValue(owned(&["SEVEN_DAYS", "NINETY_DAYS"])),
                ),
            ),
            (
                "a granularity member of an unrelated enum",
                violation(
                    "granularity",
                    ViolationKind::EnumValue(owned(&["HOURLY", "WEEKLY"])),
                ),
            ),
            (
                "a granularity member failing a constraint that is not the enum",
                violation("granularity", ViolationKind::MaxLength(7)),
            ),
            (
                "a group definition type member of an unrelated enum",
                violation(
                    "groupBy.1.member.type",
                    ViolationKind::EnumValue(owned(&["DIMENSION", "RESOURCE"])),
                ),
            ),
            (
                "another absent required member",
                absent("anomalyMonitor"),
            ),
            (
                "a page size outside a range that is not the recommendation one",
                violation("pageSize", ViolationKind::MaxValue("100".to_string())),
            ),
            (
                "another member outside the same numeric bound",
                violation("maxResults", ViolationKind::MaxValue("6000".to_string())),
            ),
            (
                "an absent member of some other metric-shaped name",
                absent("metric"),
            ),
            (
                "a member failing a pattern this service does not word itself",
                violation(
                    "searchString",
                    ViolationKind::Pattern("^[\\S\\s]*$".to_string()),
                ),
            ),
            (
                "a date-shaped pattern on a member that is not a period's start or end",
                violation(
                    "backfillFrom",
                    ViolationKind::Pattern(YEAR_MONTH_DAY_PATTERN.to_string()),
                ),
            ),
        ];
        for (label, violation) in cases {
            assert_eq!(
                service_refusal(std::slice::from_ref(&violation)),
                None,
                "case {label:?}: expected the framework's own wording"
            );
        }
    }

    /// A refusal naming SEVERAL violations: the service's sentence for a member it words
    /// itself answers alone, and a restated value set is restated inside the whole report.
    #[test]
    fn several_violations_are_worded_together() {
        let granularity = violation("granularity", ViolationKind::EnumValue(granularity_enum()));
        let length = violation("searchString", ViolationKind::MaxLength(1024));

        let refused = service_refusal(&[granularity.clone(), length.clone()])
            .expect("case \"a restated value set beside another violation\": expected a rewording");
        assert_eq!(
            refused.message,
            "2 validation errors detected: Value 'whatever the caller sent' at 'granularity' \
             failed to satisfy constraint: Member must satisfy enum value set: [MONTHLY, \
             HOURLY, DAILY]; Value 'whatever the caller sent' at 'searchString' failed to \
             satisfy constraint: Member must have length less than or equal to 1024",
            "case \"a restated value set beside another violation\": got {refused:?}"
        );

        let refused = service_refusal(&[absent("metrics"), length])
            .expect("case \"a service-worded member beside another violation\": expected a \
                     rewording");
        assert_eq!(
            refused.message, MISSING_METRICS_REFUSAL,
            "case \"a service-worded member beside another violation\": got {refused:?}"
        );
    }
}
