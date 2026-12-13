// SPDX-License-Identifier: CC0-1.0

//! The order DMS states an enum's value set in when it refuses a value outside it.
//!
//! A constraint clause about an enum member states WHICH values the enum admits
//! (`Member must satisfy enum value set: [<values>]`). The values are the model's, but the
//! ORDER they are listed in is the service's own: it is neither the order the model
//! declares them in nor a sort of them, so it cannot be derived from the model and is
//! carried here, one row per enum DMS publishes an order for.
//!
//! The rows are DATA and nothing else: matching a refused member's value set against them,
//! and re-stating the clause, is the workspace's shared reading of such a table
//! (`::service_common::validation_message::in_stated_enum_order` over
//! [`::service_common::validation_message::StatedEnumValueSets`]), which this service's
//! refusal wording reaches ([`super::refusals`]). A row holds the values as the MODEL
//! declares them beside the values as DMS STATES them, matched as sets, so every member
//! targeting one enum — of any operation, at any depth — states that enum's set in the one
//! order. An enum this service publishes no order for is stated in the order it was
//! presented in, which is the only order the emulator has a source for.
//!
//! One order is a fact about a MEMBER rather than about an enum: a member whose own
//! documentation publishes the values it admits ("Valid values include …") is refused with
//! the set listed in THAT order, whichever order the enum behind it declares.
//! [`PUBLISHED_AT_MEMBER`] carries those rows, keyed by the operation and the member path,
//! because two enums of this model declare the same values and only one of them is published
//! that way — so a set-keyed row could not tell them apart.

use ::service_common::validation_message::StatedEnumValueSets;

/// `OriginTypeValue` as the model declares it
/// (`smithy_query(query="shape",shape="OriginTypeValue")` -> `["SOURCE", "TARGET"]`), which
/// is the set `crate::ops::types::ORIGIN_TYPE_VALUE_VALUES` holds.
const ORIGIN_TYPE_VALUE_DECLARED: [&str; 2] = ["SOURCE", "TARGET"];

/// The order DMS states `OriginTypeValue`'s value set in: neither the declaration order
/// above nor a sort of the values, but the order DMS's own refusal of an `Origin` outside
/// the set lists them in.
const ORIGIN_TYPE_VALUE_STATED: [&str; 2] = ["TARGET", "SOURCE"];

/// `AssessmentReportType` as the model declares it
/// (`smithy_query(query="shape",shape="AssessmentReportType")` -> `["pdf", "csv"]`), the
/// enum `AssessmentReportTypesList`'s elements target.
const ASSESSMENT_REPORT_TYPE_DECLARED: [&str; 2] = ["pdf", "csv"];

/// The order DMS states `AssessmentReportType`'s value set in, which is the order its own
/// refusal of an `AssessmentReportTypes` element outside the set lists them in rather than
/// the declaration order above.
const ASSESSMENT_REPORT_TYPE_STATED: [&str; 2] = ["csv", "pdf"];

/// Every enum value set this service publishes an order for.
///
/// One row per enum whose stated order is known to differ from the order it reaches a
/// clause in; a value set absent from this table is stated as presented, because this
/// service has shown no other order for it.
pub(crate) const STATED_ENUM_VALUE_SETS: &StatedEnumValueSets<'static> = &[
    (&ORIGIN_TYPE_VALUE_DECLARED, &ORIGIN_TYPE_VALUE_STATED),
    (
        &ASSESSMENT_REPORT_TYPE_DECLARED,
        &ASSESSMENT_REPORT_TYPE_STATED,
    ),
];

/// The valid values `StartDataMigration`'s `StartType` publishes, in the order its own
/// member documentation lists them: "Specifies the start type for the data migration. Valid
/// values include `start-replication`, `reload-target`, and `resume-processing`"
/// (`smithy_query(query="doc",shape="StartDataMigrationMessage",member="StartType")`).
///
/// Neither the declaration order of the enum the member targets
/// (`smithy_query(query="shape",shape="StartReplicationMigrationTypeValue")` ->
/// `["reload-target", "resume-processing", "start-replication"]`) nor a sort of it.
const START_DATA_MIGRATION_START_TYPE: [&str; 3] =
    ["start-replication", "reload-target", "resume-processing"];

/// Every member whose own documentation PUBLISHES the list of values it admits, in the order
/// it publishes them: the operation the request addressed, the member path the boundary read
/// the value under, and the published order.
///
/// Such a list is the order DMS states the member's value set in when it refuses a value
/// outside it. The order belongs to the MEMBER and not to the enum it targets, which is why
/// it cannot be carried in [`STATED_ENUM_VALUE_SETS`]: that table is keyed by the value SET,
/// and two enums of this model declare the SAME three values while only one of them is
/// published in an order of its own (`StartReplicationMigrationTypeValue`, published above,
/// beside `StartReplicationTaskTypeValue`, whose members' docs publish no list and whose set
/// is therefore stated as presented).
pub(crate) const PUBLISHED_AT_MEMBER: &[(&str, &str, &[&str])] = &[(
    "StartDataMigration",
    "startType",
    &START_DATA_MIGRATION_START_TYPE,
)];

/// The order `member` of `operation` publishes its valid values in, or `None` for a member
/// whose documentation publishes no such list — which is every member this table holds no
/// row for, and every refusal raised outside a served operation.
pub(crate) fn published_at_member(
    operation: Option<&str>,
    member: &str,
) -> Option<&'static [&'static str]> {
    let operation = operation?;
    PUBLISHED_AT_MEMBER
        .iter()
        .find(|(served, path, _)| *served == operation && *path == member)
        .map(|(_, _, published)| *published)
}
