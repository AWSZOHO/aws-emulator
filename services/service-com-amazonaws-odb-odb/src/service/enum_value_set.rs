// SPDX-License-Identifier: CC0-1.0

//! Which of the orders a refusal is seen listing an enumerated type's value set in this
//! service states, pinned over the enumerated types its own model declares.
//!
//! A clause about a value outside an enumerated type names the values that type admits, and
//! the ORDER they are listed in is a fact about the layer in front of the service rather
//! than about the model: the tree carries the orders that have been recorded — the values
//! sorted, a set the service publishes, and the two hash tables a front door is seen
//! enumerating (`service_common::validation_message`). This service's recordings show the
//! table read FORWARD at sixteen buckets folded by the hash's own high half
//! (`service_common::validation_message::in_tabled_enum_order`), which is the one
//! [`super::constraint_refusal`] hands every enum violation through — so the choice is
//! stated in one place and the walk itself is the tree's, not this crate's.
//!
//! Nothing is implemented here. What this module holds is the CASES that pin the choice: the
//! set a refusal of this service is recorded listing, and the invariant that listing a set
//! only re-orders it, over every enumerated type this model declares rather than over the
//! one the report cited.

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use ::aws_smithy_schema_server::{Violation, ViolationKind};
    use ::service_common::validation_message::{in_tabled_enum_order, tabled_enum_order};

    use crate::ops::types::{
        ACCESS_VALUES, AUTONOMOUS_DATABASE_RESOURCE_STATUS_VALUES, DAY_OF_WEEK_NAME_VALUES,
        IAM_ROLE_STATUS_VALUES, MONTH_NAME_VALUES, OCI_ONBOARDING_STATUS_VALUES,
        SOURCE_TYPE_VALUES, SUPPORTED_AWS_INTEGRATION_VALUES,
    };

    /// `com.amazonaws.odb#AutonomousDatabaseBackupStatus` as the MODEL declares it
    /// (`smithy_query(query="shape", shape="AutonomousDatabaseBackupStatus",
    /// model_path="services/service-com-amazonaws-odb-odb/smithy-model/com-amazonaws-odb-odb.json")`:
    /// values `[ACTIVE, CREATING, UPDATING, DELETING, FAILED]`), which is the order a
    /// violation of a member targeting it carries.
    const BACKUP_STATUS_DECLARED: &[&str] =
        &["ACTIVE", "CREATING", "UPDATING", "DELETING", "FAILED"];

    /// The same five values in the order a refusal of this service LISTS them, which is
    /// recorded behaviour: `ACTIVE` and `FAILED` share a bucket of the table and are read in
    /// the order they were declared, and the three others follow from theirs. Written out
    /// rather than derived, so a case fails if the order this service states ever changes.
    const BACKUP_STATUS_LISTED: &[&str] =
        &["ACTIVE", "FAILED", "DELETING", "UPDATING", "CREATING"];

    /// Every enumerated type this model declares that the invariant below is checked over:
    /// the generated value sets, spanning one value up to twenty-two — past the point the
    /// table holding them has to grow — over values that are single words, underscored names
    /// and lower-case names.
    ///
    /// Source: `crate::ops::types`, which carries one constant per enumerated type of the
    /// model.
    const EVERY_SET: &[(&str, &[&str])] = &[
        ("Access", ACCESS_VALUES),
        ("AutonomousDatabaseBackupStatus", BACKUP_STATUS_DECLARED),
        ("SupportedAwsIntegration", SUPPORTED_AWS_INTEGRATION_VALUES),
        ("DayOfWeekName", DAY_OF_WEEK_NAME_VALUES),
        ("IamRoleStatus", IAM_ROLE_STATUS_VALUES),
        ("MonthName", MONTH_NAME_VALUES),
        ("OciOnboardingStatus", OCI_ONBOARDING_STATUS_VALUES),
        ("SourceType", SOURCE_TYPE_VALUES),
        (
            "AutonomousDatabaseResourceStatus",
            AUTONOMOUS_DATABASE_RESOURCE_STATUS_VALUES,
        ),
    ];

    /// RULE: this service lists a value set in the order the table its front door holds
    /// those values in is walked — so the recorded five-value status set comes out neither
    /// as the model declares it nor sorted.
    #[test]
    fn this_service_lists_a_value_set_in_the_order_its_table_is_walked() {
        let listed = tabled_enum_order(BACKUP_STATUS_DECLARED);
        assert_eq!(
            listed,
            BACKUP_STATUS_LISTED.to_vec(),
            "case \"the recorded status set\": expected {BACKUP_STATUS_LISTED:?}, got {listed:?}"
        );
        assert_ne!(
            listed,
            BACKUP_STATUS_DECLARED.to_vec(),
            "case \"the recorded status set\": the listing is not the model's declaration order"
        );
        let mut sorted = BACKUP_STATUS_DECLARED.to_vec();
        sorted.sort_unstable();
        assert_ne!(
            listed, sorted,
            "case \"the recorded status set\": the listing is not a sort of the values either"
        );
    }

    /// RULE, as an invariant over every enumerated type this model declares: listing a set
    /// re-orders it and changes nothing else — the values listed are the values declared,
    /// each once — and the violation keeps its member path and its echoed value, so the
    /// order cannot disturb any other half of a clause.
    #[test]
    fn listing_a_set_reorders_it_and_changes_nothing_else() {
        for (case, declared) in EVERY_SET {
            let listed = tabled_enum_order(declared);

            let mut counted: BTreeMap<&str, usize> = BTreeMap::new();
            for value in &listed {
                *counted.entry(value).or_default() += 1;
            }
            let mut expected: BTreeMap<&str, usize> = BTreeMap::new();
            for value in *declared {
                *expected.entry(value).or_default() += 1;
            }
            assert_eq!(
                counted, expected,
                "case {case:?}: expected the declared values each listed once, got {listed:?}"
            );

            let reported = Violation {
                path: "status".to_string(),
                kind: ViolationKind::EnumValue(
                    declared.iter().map(|value| (*value).to_string()).collect(),
                ),
                value: Some("AVAILABLE".to_string()),
                sensitive: false,
            };
            let restated = in_tabled_enum_order(&reported);
            assert_eq!(
                restated.kind,
                ViolationKind::EnumValue(
                    listed.iter().map(|value| (*value).to_string()).collect()
                ),
                "case {case:?}: expected the listed set on the violation, got {:?}",
                restated.kind
            );
            assert_eq!(
                (restated.path.as_str(), restated.value.as_deref()),
                ("status", Some("AVAILABLE")),
                "case {case:?}: nothing but the value set may move"
            );
        }
    }
}
