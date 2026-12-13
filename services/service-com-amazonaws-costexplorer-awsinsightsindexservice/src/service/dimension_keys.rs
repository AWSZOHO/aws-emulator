// SPDX-License-Identifier: CC0-1.0

//! The `Dimension` value set this service admits, and the refusal a value outside it earns.
//!
//! The metadata types a cost query filters and groups by are an enumerated type of the
//! SERVICE, and the bundled model snapshot is one revision of it: the live service takes
//! values the snapshot does not declare. Which values a member admits is therefore read
//! from [`ADMITTED_VALUES`] here rather than from the snapshot's enum trait — the members
//! that target it carry `skip_validation`, so the boundary walk judges them by nothing —
//! and the refusal a value outside that set earns lists the SAME set, because the set a
//! clause advertises is the set the request is judged against.
//!
//! [`violations_in`] is that judgement, run for every modelled operation through
//! `super::stated_refusal`: a member targeting this type can sit at any depth of a filter
//! expression, including inside a nested `And`/`Or`/`Not`, so the positions are read off
//! the request's own leaves rather than listed per operation. The ORDER the set is then
//! listed in is not this module's: a violation leaves here carrying the admitted values as
//! this service DECLARES them, and `super::refusal_wording` lists every enumerated type's
//! values the one way the front door lists them.

use aws_smithy_schema_server::{Violation, ViolationKind};
use service_common::validation::SubmittedEcho;

/// The `Dimension` values this service admits, in the order it DECLARES them.
///
/// Thirty-nine of them are the members of `com.amazonaws.costexplorer#Dimension`
/// (`smithy_query(query="shape", shape="Dimension")`), in that shape's declaration order.
/// The eight marked below are values the service accepts and this model revision does not
/// declare, read from a RECORDED refusal: the set that refusal advertises is longer than the
/// snapshot's by exactly these, and they are cost-query keys a caller filters or groups by (a
/// cost category's name, a tag key, a capacity reservation's status and type, a
/// subscription's end instant either side, a modified reservation, a consolidation account).
///
/// The ORDER here decides one thing only: a refusal lists an enumerated type's values by
/// the bucket each value's own text hashes into, two values sharing a bucket in the reverse
/// of their declaration (`super::refusal_wording`'s one listing step), so where a value that
/// shares a bucket with another is declared is read from the recorded listing of the set —
/// which is why one of the eight sits among the snapshot's members rather than after them. A
/// value sharing a bucket with nothing could sit anywhere.
pub const ADMITTED_VALUES: &[&str] = &[
    "AZ",
    "INSTANCE_TYPE",
    "LINKED_ACCOUNT",
    "PAYER_ACCOUNT",
    "LINKED_ACCOUNT_NAME",
    "OPERATION",
    "PURCHASE_TYPE",
    "REGION",
    "SERVICE",
    "SERVICE_CODE",
    "USAGE_TYPE",
    "USAGE_TYPE_GROUP",
    "RECORD_TYPE",
    "OPERATING_SYSTEM",
    "TENANCY",
    "SCOPE",
    "PLATFORM",
    "SUBSCRIPTION_ID",
    "LEGAL_ENTITY_NAME",
    "DEPLOYMENT_OPTION",
    "DATABASE_ENGINE",
    "CACHE_ENGINE",
    "INSTANCE_TYPE_FAMILY",
    "BILLING_ENTITY",
    "RESERVATION_ID",
    "RESOURCE_ID",
    "RIGHTSIZING_TYPE",
    "SAVINGS_PLANS_TYPE",
    "SAVINGS_PLAN_ARN",
    "PAYMENT_OPTION",
    // One of the eight, declared BEFORE the snapshot member it shares a bucket with (the
    // anomaly impact below): the recorded listing states that member first, and a shared
    // bucket is stated in the reverse of the declaration.
    "RESERVATION_MODIFIED",
    "AGREEMENT_END_DATE_TIME_AFTER",
    "AGREEMENT_END_DATE_TIME_BEFORE",
    "INVOICING_ENTITY",
    "ANOMALY_TOTAL_IMPACT_ABSOLUTE",
    "ANOMALY_TOTAL_IMPACT_PERCENTAGE",
    "PRODUCT_ATTRIBUTE",
    "IDENTITY_CENTER_USER",
    "IAM_PRINCIPAL",
    "IDENTITY_CENTER_GROUP",
    // The other seven of the eight, each declared after every value it shares a bucket with,
    // which is the order the recorded listing states them in.
    "USAGE_CONSOLIDATION_ACCOUNT",
    "TAG_KEY",
    "COST_CATEGORY_NAME",
    "CAPACITY_RESERVATION_STATUS",
    "CAPACITY_RESERVATION_TYPE",
    "SUBSCRIPTION_END_DATE_TIME_AFTER",
    "SUBSCRIPTION_END_DATE_TIME_BEFORE",
];

/// Whether this service admits `value` as a dimension key.
#[must_use]
pub fn admits(value: &str) -> bool {
    ADMITTED_VALUES.contains(&value)
}

/// The last segment of the validation path of a member that targets the `Dimension` type:
/// the key of a filter expression's `Dimensions`, and the dimension a request names in its
/// own right.
///
/// Matched on the path rather than listed per operation because one filter expression
/// nests: `Expression$Dimensions` is reachable through any number of `And`, `Or` and `Not`
/// steps, so no finite list of member paths covers the positions a key can arrive at.
/// `Dimensions` is the only member of `Expression` that carries a `DimensionValues`
/// (`smithy_query(query="shape", shape="Expression")`), and `Dimension` is the only member
/// of an operation's input that targets the type directly
/// (`smithy_query(query="shape", shape="GetDimensionValuesRequest")`).
fn targets_the_dimension_type(path: &str) -> bool {
    let mut segments = path.rsplit('.');
    match segments.next() {
        Some("key") => segments.next() == Some("dimensions"),
        Some("dimension") => true,
        _ => false,
    }
}

/// Every dimension key `leaves` carried that this service does not admit, as the violation
/// that refuses it: an out-of-set enumerated value at the position the key arrived at, over
/// the whole set the service admits, in the order this service declares it — the one listing
/// step in `super::refusal_wording` states it the way the front door lists an enumerated
/// type, as it does for a set the boundary walk reported.
///
/// `leaves` is the request's own string leaves paired with the member path the validating
/// walk reports a violation at
/// (`service_common::validation::submitted_request_leaves`), so a key is judged wherever it
/// sits and the clause names that position. The echo is the key itself, which is what a
/// clause quotes.
///
/// `at_most` is the room the refusal being stated has LEFT — the greatest number of
/// violations one refusal states anywhere
/// (`service_common::validation::MAX_VIOLATIONS`, the framework's own collecting bound
/// restated once) less what the boundary walk already found. A filter nests, so the positions
/// a key can arrive at are as many as the request carries, and a refusal renders every clause
/// it holds: judging them here must not take one refusal past the bound the walk itself stops
/// at.
#[must_use]
pub fn violations_in(
    leaves: &[(String, String)],
    at_most: usize,
) -> Vec<(Violation, SubmittedEcho)> {
    let admitted: Vec<String> = ADMITTED_VALUES.iter().map(|value| (*value).to_string()).collect();
    leaves
        .iter()
        .filter(|(path, value)| targets_the_dimension_type(path) && !admits(value))
        .take(at_most)
        .map(|(path, value)| {
            (
                Violation {
                    path: path.clone(),
                    kind: ViolationKind::EnumValue(admitted.clone()),
                    value: Some(value.clone()),
                    sensitive: false,
                },
                SubmittedEcho::Rendered(value.clone()),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use service_common::validation_message::hashed_enum_order;

    /// The admitted values as a refusal LISTS them: the one shared derivation
    /// `super::super::refusal_wording` hands every enumerated value set through.
    fn listed() -> Vec<&'static str> {
        hashed_enum_order(ADMITTED_VALUES)
    }

    /// RULE: the set this service admits holds every member the model snapshot declares, so
    /// widening it can only ADD values — a key the snapshot admits is never refused.
    #[test]
    fn every_modelled_dimension_is_admitted() {
        for declared in crate::ops::types::DIMENSION_VALUES {
            assert!(
                admits(declared),
                "case {declared}: a value the model declares must stay admissible"
            );
        }
        assert_eq!(
            ADMITTED_VALUES.len(),
            crate::ops::types::DIMENSION_VALUES.len() + 8,
            "case the admitted set's size: expected the snapshot's members plus the eight it \
             lags, got {}",
            ADMITTED_VALUES.len()
        );
    }

    /// RULE: the listing holds every admitted value once — nothing is dropped, duplicated or
    /// invented by the order.
    #[test]
    fn the_listing_holds_every_admitted_value_once() {
        let stated = listed();
        assert_eq!(
            stated.len(),
            ADMITTED_VALUES.len(),
            "case the stated set's size: got {stated:?}"
        );
        for admitted in ADMITTED_VALUES {
            assert_eq!(
                stated.iter().filter(|value| *value == admitted).count(),
                1,
                "case {admitted}: stated exactly once, got {stated:?}"
            );
        }
    }

    /// RULE: the listing opens with the values whose own text hashes into the lowest
    /// buckets, so the set a clause advertises reads the way the validator in front of this
    /// service enumerates it — not the way the model declares it.
    ///
    /// Pinned on the ends, which is where a wrong derivation shows first: the three values
    /// the validator lists before any other, and the one it lists last.
    #[test]
    fn the_listing_is_the_validators_own() {
        let stated = listed();
        assert_eq!(
            &stated[..3],
            &["TENANCY", "LEGAL_ENTITY_NAME", "AGREEMENT_END_DATE_TIME_AFTER"],
            "case the head of the stated set: got {stated:?}"
        );
        assert_eq!(
            stated.last().copied(),
            Some("CACHE_ENGINE"),
            "case the tail of the stated set: got {stated:?}"
        );
    }

    /// RULE (the same listing, where this crate's own data decides it): the values this
    /// service admits beyond the snapshot are listed in the places the service lists them,
    /// which is what the declaration order of a value sharing a bucket with another is read
    /// from.
    #[test]
    fn the_values_the_snapshot_lags_are_listed_where_the_service_lists_them() {
        let stated = listed();
        let lagged: Vec<&str> = stated
            .iter()
            .copied()
            .filter(|value| !crate::ops::types::DIMENSION_VALUES.contains(value))
            .collect();
        assert_eq!(
            lagged,
            [
                "SUBSCRIPTION_END_DATE_TIME_BEFORE",
                "CAPACITY_RESERVATION_STATUS",
                "CAPACITY_RESERVATION_TYPE",
                "SUBSCRIPTION_END_DATE_TIME_AFTER",
                "COST_CATEGORY_NAME",
                "TAG_KEY",
                "USAGE_CONSOLIDATION_ACCOUNT",
                "RESERVATION_MODIFIED",
            ],
            "case the values the snapshot lags, as the service lists them: got {stated:?}"
        );
    }

    /// RULE: a key the service does not admit earns one out-of-set violation at the position
    /// it arrived at, and a key it admits earns none — wherever in a filter the key sat.
    #[test]
    fn a_key_outside_the_admitted_set_is_refused_at_its_own_position() {
        let cases = [
            ("a filter's own dimensions", "filter.dimensions.key"),
            (
                "a filter nested under an And",
                "filter.and.1.member.dimensions.key",
            ),
            ("the dimension a request names", "dimension"),
            (
                "a monitor specification's dimensions",
                "anomalyMonitor.monitorSpecification.dimensions.key",
            ),
        ];
        for (label, path) in cases {
            let refused = violations_in(
                &[(path.to_string(), "NOT_A_DIMENSION".to_string())],
                service_common::validation::MAX_VIOLATIONS,
            );
            assert_eq!(
                refused.len(),
                1,
                "case {label:?}: expected one violation at {path}, got {refused:?}"
            );
            assert_eq!(
                refused[0].0.path, path,
                "case {label:?}: expected the clause at {path}, got {:?}",
                refused[0].0
            );
            let admitted = violations_in(
                &[(path.to_string(), "COST_CATEGORY_NAME".to_string())],
                service_common::validation::MAX_VIOLATIONS,
            );
            assert!(
                admitted.is_empty(),
                "case {label:?}: an admitted key must not be refused, got {admitted:?}"
            );
        }
    }

    /// RULE: a refusal states no more clauses than the one bound every refusal of this tree
    /// is held to, however many positions a nested filter carried a key at.
    #[test]
    fn the_room_the_refusal_has_left_bounds_what_is_judged_here() {
        let leaves: Vec<(String, String)> = (1..=8)
            .map(|position| {
                (
                    format!("filter.and.{position}.member.dimensions.key"),
                    "NOT_A_DIMENSION".to_string(),
                )
            })
            .collect();
        for room in [0, 1, 5, 8, 100] {
            let refused = violations_in(&leaves, room);
            assert!(
                refused.len() <= room.min(leaves.len()),
                "case room {room}: expected at most {} violations, got {}",
                room.min(leaves.len()),
                refused.len()
            );
        }
    }

    /// RULE: a member that does NOT target the dimension type is left to the boundary walk,
    /// whatever its name looks like.
    #[test]
    fn another_members_value_is_not_judged_here() {
        let untouched = [
            ("a tag filter's key", "filter.tags.key"),
            ("a cost category filter's key", "filter.costCategories.key"),
            ("a group definition's key", "groupBy.1.member.key"),
            (
                "the dimension an anomaly monitor watches",
                "anomalyMonitor.monitorDimension",
            ),
            (
                "the dimension an approximation is asked over",
                "approximationDimension",
            ),
        ];
        for (label, path) in untouched {
            let refused = violations_in(
                &[(path.to_string(), "NOT_A_DIMENSION".to_string())],
                service_common::validation::MAX_VIOLATIONS,
            );
            assert!(
                refused.is_empty(),
                "case {label:?}: {path} is judged by the boundary walk, got {refused:?}"
            );
        }
    }
}
