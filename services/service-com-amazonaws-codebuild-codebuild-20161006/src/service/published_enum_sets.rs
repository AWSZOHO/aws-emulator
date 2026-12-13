// SPDX-License-Identifier: CC0-1.0

//! WHICH values an enumerated type of this service admits, where the live service takes more
//! of them than the model snapshot this crate ships declares.
//!
//! # The rule
//!
//! The value set a refusal of an enumerated member LISTS is the set that member ACCEPTS: a
//! caller reading `Member must satisfy enum value set: [...]` to pick a usable value must
//! never be told a value the service does take is illegal, nor refused one the list offered.
//! For most of this service's enumerated types the snapshot's declaration is that set and the
//! framework's own constraint walk applies it. For the types below it is not: CodeBuild's own
//! validator takes a value the snapshot does not declare, so both halves move together —
//! every member targeting such a type states the live set in its refusal AND is judged
//! against it, which for a listing's FILTER means a legitimate filtered page rather than a
//! refusal.
//!
//! # What is this module's and what is not
//!
//! Only the admitted SET, keyed on the values the model declares for the type. The ORDER a
//! set is listed in, the clause and the envelope around it stay where they already are
//! (`super::refusal`, over `aws_smithy_schema_server::envelope`), so one rejected value reads
//! alike whichever layer refused it — the boundary walk for a type whose set has not moved,
//! or the handler of a member whose set has ([`refusing_report_filter_status`],
//! [`refusing_report_group_type`]). A member judged here carries `skip_validation` on its
//! shape in `src/ops/types/`, which takes that one member — and only that member — out of the
//! boundary walk; every sibling member of the same shape is still judged there.

use aws_smithy_schema_server::constraints::path;
use aws_smithy_schema_server::{Violation, ViolationKind};

/// One enumerated type whose live value set is not the snapshot's: the values the MODEL
/// declares for it, and the values the service admits and states.
///
/// The model half is the generated `crate::ops::types::<TYPE>_VALUES` constant rather than a
/// list written out here, so a row holds for every member of every operation that targets the
/// type and nothing in it can drift from the snapshot; it is matched as a SET, so the order
/// the values reach a refusal in does not decide whether the row is found.
type PublishedEnumSet = (&'static [&'static str], &'static [&'static str]);

/// The enumerated types this service admits more values of than the snapshot declares.
///
/// Both rows are the report subsystem's, and both are recorded from the service's OWN refusal
/// of a value outside the type, which lists the values it accepts:
///
/// * the kind of a report group (`smithy_query(query="shape", shape="ReportType")`), reached
///   by `CreateReportGroup$type` — the live service also takes a software bill of materials,
///   which the snapshot does not declare;
/// * the state of a report run (`smithy_query(query="shape", shape="ReportStatusType")`),
///   reached by `ReportFilter$status` on both report listings — the live service also takes
///   the state a run that produced its results ends in, which the snapshot does not declare.
///
/// Only the MEMBERSHIP is a row's data: the order a set is stated in is derived from the
/// values themselves by `super::refusal`, which is where every one of this service's value
/// sets gets its order.
const PUBLISHED_ENUM_SETS: &[PublishedEnumSet] = &[
    (
        crate::ops::types::REPORT_TYPE_VALUES,
        &["TEST", "CODE_COVERAGE", "SBOM"],
    ),
    (
        crate::ops::types::REPORT_STATUS_TYPE_VALUES,
        &[
            "GENERATING",
            "SUCCEEDED",
            "FAILED",
            "INCOMPLETE",
            "DELETING",
            "COMPLETE",
        ],
    ),
];

/// The values this service admits for the enumerated type the model declares `declared`
/// values for: the live set where it holds more than the snapshot ([`PUBLISHED_ENUM_SETS`]),
/// and otherwise exactly what the model declares.
#[must_use]
pub(crate) fn admitted(declared: &'static [&'static str]) -> &'static [&'static str] {
    PUBLISHED_ENUM_SETS
        .iter()
        .find(|(modelled, _)| same_set(modelled, declared))
        .map_or(declared, |(_, published)| *published)
}

/// Whether two value sets hold the same values, whatever order each is written in.
fn same_set(one: &[&str], other: &[&str]) -> bool {
    one.len() == other.len() && one.iter().all(|value| other.contains(value))
}

/// `violation` with an enumerated type's value set replaced by the set this service admits
/// for it, and every violation of another kind — and every type whose set has not moved past
/// the snapshot — returned unchanged.
///
/// Read by the one place that renders a constraint clause (`super::refusal`), which then puts
/// the resulting set in the order this service lists a value set in: WHICH values are stated
/// is decided here, and the order is derived from the values that end up being stated, so a
/// live set and a snapshot one are listed by the one derivation.
#[must_use]
pub(super) fn in_admitted_set(violation: &Violation) -> Violation {
    let ViolationKind::EnumValue(declared) = &violation.kind else {
        return violation.clone();
    };
    let carried: Vec<&str> = declared.iter().map(String::as_str).collect();
    let Some((_, published)) = PUBLISHED_ENUM_SETS
        .iter()
        .find(|(modelled, _)| same_set(modelled, &carried))
    else {
        return violation.clone();
    };
    Violation {
        kind: ViolationKind::EnumValue(published.iter().map(|value| (*value).to_string()).collect()),
        ..violation.clone()
    }
}

/// The whole refusal message for the `value` a request carried at `path`, when the set this
/// service admits for the enumerated type `declared` belongs to does not hold it — and `None`
/// for a value it does hold, which is a value the service takes.
///
/// The sentence is built from the same violation the boundary walk would have raised, through
/// the same wording this service gives one (`super::refusal::message`), so a value refused
/// here reads exactly as one refused there: the position, the rejected value as the request
/// wrote it, and the admitted set in this service's own order.
fn refusing_enum_value(
    path: String,
    value: &str,
    declared: &'static [&'static str],
) -> Option<String> {
    if admitted(declared).contains(&value) {
        return None;
    }
    Some(super::refusal::message(&[Violation {
        path,
        kind: ViolationKind::EnumValue(declared.iter().map(|value| (*value).to_string()).collect()),
        value: Some(value.to_string()),
        sensitive: false,
    }]))
}

/// The name the model gives the member a report listing carries its filter on, and the name
/// the filter gives the state it selects by — the two segments of the position a clause about
/// `ReportFilter$status` is stated at.
const REPORT_FILTER_MEMBER: &str = "filter";

/// The member of a report filter that names the state a listing selects by
/// (`smithy_query(query="shape", shape="ReportFilter")`).
const FILTER_STATUS_MEMBER: &str = "status";

/// The member of a report-group create that names the kind of group
/// (`smithy_query(query="operation", operation="CreateReportGroup")`).
const REPORT_GROUP_TYPE_MEMBER: &str = "type";

/// The refusal a report listing states for the `status` its filter asked for, and `None` for
/// a state this service admits — including a listing that filters on nothing at all, which
/// narrows nothing and so can break nothing.
///
/// Asked by both operations that take a `ReportFilter` (`crate::ops::list_reports`,
/// `crate::ops::list_reports_for_report_group`), because that member carries
/// `skip_validation` on the filter's shape: the live set is wider than the snapshot's, so the
/// boundary walk — which can only judge a member against the model — would refuse a state the
/// service takes.
#[must_use]
pub(crate) fn refusing_report_filter_status(status: Option<&str>) -> Option<String> {
    refusing_enum_value(
        path::join(&[
            path::member(REPORT_FILTER_MEMBER),
            path::member(FILTER_STATUS_MEMBER),
        ]),
        status?,
        crate::ops::types::REPORT_STATUS_TYPE_VALUES,
    )
}

/// The refusal a report-group create states for the kind of group it was asked for, and
/// `None` for a kind this service admits.
///
/// Asked by `crate::ops::create_report_group` for the reason
/// [`refusing_report_filter_status`] is asked by the listings: the member carries
/// `skip_validation`, so this stands in for the boundary walk's judgement of it.
#[must_use]
pub(crate) fn refusing_report_group_type(stated: &str) -> Option<String> {
    refusing_enum_value(
        path::member(REPORT_GROUP_TYPE_MEMBER),
        stated,
        crate::ops::types::REPORT_TYPE_VALUES,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_smithy_schema::Schema;
    use aws_smithy_schema_server::constraints::EnumTrait;

    /// The member `member_name` of `input`, when that input declares one by that name — the
    /// seam a row is checked against the model through.
    fn member_of(input: &'static Schema, member_name: &str) -> Option<&'static Schema> {
        input
            .members()
            .iter()
            .copied()
            .find(|member| member.member_name() == Some(member_name))
    }

    /// RULE: every row widens the set the MODEL declares — the live set holds every value the
    /// snapshot declares plus the ones the service takes beyond it, each exactly once — so a
    /// row can neither drop a declared value nor state one twice.
    #[test]
    fn every_admitted_set_holds_the_whole_declared_set() {
        for (declared, published) in PUBLISHED_ENUM_SETS {
            for value in *declared {
                assert!(
                    published.contains(value),
                    "case {declared:?}: the model declares {value:?}, so the admitted set must \
                     hold it; it holds {published:?}"
                );
            }
            assert!(
                published.len() > declared.len(),
                "case {declared:?}: a row is only needed where the live set is wider, got \
                 {published:?}"
            );
            let mut unique: Vec<&str> = published.to_vec();
            unique.sort_unstable();
            unique.dedup();
            assert_eq!(
                unique.len(),
                published.len(),
                "case {declared:?}: the admitted set must hold each value once, got {published:?}"
            );
            assert_eq!(
                admitted(declared),
                *published,
                "case {declared:?}: the declared set must resolve to the admitted one"
            );
        }
    }

    /// RULE: a member judged against an admitted set is a member the MODEL declares, and one
    /// the boundary walk no longer judges — so a value can be refused by exactly one layer,
    /// and a rule cannot claim a set for a member that is not there.
    ///
    /// The rows are the two members this module judges: the kind a report group is created
    /// with, and the state a report listing filters on. The first is a top-level member of the
    /// create's input; the second belongs to the filter's own shape, which both listings reach
    /// through their `filter` member (codegen emits a member without its target's own members,
    /// so the filter's shape is where that member is read from).
    #[test]
    fn every_judged_member_is_declared_and_left_to_this_rule() {
        for (shape, carrier, member_name) in [
            (
                "CreateReportGroupInput",
                crate::ops::types::CREATE_REPORT_GROUP_INPUT_SCHEMA,
                REPORT_GROUP_TYPE_MEMBER,
            ),
            (
                "ReportFilter",
                crate::ops::types::REPORT_FILTER_SCHEMA,
                FILTER_STATUS_MEMBER,
            ),
        ] {
            let member = member_of(carrier, member_name).unwrap_or_else(|| {
                panic!("case {shape}${member_name}: the model declares no such member")
            });
            assert!(
                member
                    .traits()
                    .and_then(|traits| traits.get(&EnumTrait::TRAIT_ID))
                    .is_none(),
                "case {shape}${member_name}: the boundary walk must leave this member to the \
                 admitted set, so it must carry skip_validation"
            );
        }
        for input in [
            crate::ops::types::LIST_REPORTS_INPUT_SCHEMA,
            crate::ops::types::LIST_REPORTS_FOR_REPORT_GROUP_INPUT_SCHEMA,
        ] {
            let shape = input.shape_id().shape_name();
            assert!(
                member_of(input, REPORT_FILTER_MEMBER).is_some(),
                "case {shape}: expected a {REPORT_FILTER_MEMBER} member"
            );
        }
    }

    /// RULE: a value the admitted set holds is refused with nothing, and one outside it with
    /// the clause the framework words for an enumerated member — naming the position, quoting
    /// the value as the request wrote it and listing the admitted set.
    ///
    /// The rows span both judged members, crossed with the forms a value takes: one the
    /// snapshot declares, one only the live service takes, a declared value in the wrong case,
    /// a token of the right shape and the empty string.
    #[test]
    fn a_value_outside_the_admitted_set_is_refused_naming_the_position() {
        for admitted_value in ["TEST", "CODE_COVERAGE", "SBOM"] {
            assert!(
                refusing_report_group_type(admitted_value).is_none(),
                "case {admitted_value:?}: an admitted kind of report group must be served"
            );
        }
        for admitted_value in [
            "GENERATING",
            "SUCCEEDED",
            "FAILED",
            "INCOMPLETE",
            "DELETING",
            "COMPLETE",
        ] {
            assert!(
                refusing_report_filter_status(Some(admitted_value)).is_none(),
                "case {admitted_value:?}: an admitted report state must be served"
            );
        }
        assert!(
            refusing_report_filter_status(None).is_none(),
            "a listing that filters on nothing narrows nothing, so nothing is refused"
        );

        for rejected in ["sbom", "BOGUS", "", "SBOM "] {
            let stated = refusing_report_group_type(rejected)
                .unwrap_or_else(|| panic!("case {rejected:?}: expected a refusal"));
            assert_eq!(
                stated,
                format!(
                    "1 validation error detected: Value '{rejected}' at 'type' failed to \
                     satisfy constraint: Member must satisfy enum value set: [SBOM, TEST, \
                     CODE_COVERAGE]"
                ),
                "case {rejected:?}: expected the clause over the admitted set, got {stated:?}"
            );
        }
        for rejected in ["complete", "BOGUS", "", "COMPLETE "] {
            let stated = refusing_report_filter_status(Some(rejected))
                .unwrap_or_else(|| panic!("case {rejected:?}: expected a refusal"));
            assert_eq!(
                stated,
                format!(
                    "1 validation error detected: Value '{rejected}' at 'filter.status' failed \
                     to satisfy constraint: Member must satisfy enum value set: [SUCCEEDED, \
                     DELETING, GENERATING, COMPLETE, FAILED, INCOMPLETE]"
                ),
                "case {rejected:?}: expected the clause over the admitted set, got {stated:?}"
            );
        }
    }

    /// RULE: an enumerated violation the boundary walk raised over a row's declared set is
    /// restated over the admitted one, keeping its position and the value it quoted; a set no
    /// row is keyed on, and a violation of another class, are left exactly as they arrived.
    #[test]
    fn a_declared_set_is_restated_as_the_admitted_one() {
        let declared: Vec<String> = crate::ops::types::REPORT_STATUS_TYPE_VALUES
            .iter()
            .map(|value| (*value).to_string())
            .collect();
        let restated = in_admitted_set(&Violation {
            path: "filter.status".to_string(),
            kind: ViolationKind::EnumValue(declared),
            value: Some("COMPLETE".to_string()),
            sensitive: false,
        });
        match &restated.kind {
            ViolationKind::EnumValue(stated) => assert!(
                stated.iter().any(|value| value == "COMPLETE"),
                "the admitted set must be stated, got {stated:?}"
            ),
            other => panic!("expected an enumerated violation, got {other:?}"),
        }
        assert_eq!(
            (restated.path.as_str(), restated.value.as_deref()),
            ("filter.status", Some("COMPLETE")),
            "the position and the quoted value must be kept"
        );

        let untouched = Violation {
            path: "sortOrder".to_string(),
            kind: ViolationKind::EnumValue(
                crate::ops::types::SORT_ORDER_TYPE_VALUES
                    .iter()
                    .map(|value| (*value).to_string())
                    .collect(),
            ),
            value: Some("ascending".to_string()),
            sensitive: false,
        };
        assert_eq!(
            in_admitted_set(&untouched),
            untouched,
            "a set no row is keyed on must arrive unchanged"
        );
        let other = Violation {
            path: "maxResults".to_string(),
            kind: ViolationKind::MaxValue("100".to_string()),
            value: Some("101".to_string()),
            sensitive: false,
        };
        assert_eq!(
            in_admitted_set(&other),
            other,
            "a violation of another class must arrive unchanged"
        );
    }
}
