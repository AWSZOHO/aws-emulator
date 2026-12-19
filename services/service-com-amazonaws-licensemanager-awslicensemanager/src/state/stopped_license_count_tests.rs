// SPDX-License-Identifier: CC0-1.0

//! The count a license-configuration read reports for the licenses its STOPPED
//! resources hold: the total over every resource type the stored record holds one
//! through.
//!
//! Counted here rather than over the wire because it is a property of the stored
//! configuration, and no operation of this service associates a resource with a
//! configuration yet, let alone stops one: a configuration reachable over the wire
//! holds nothing through a stopped resource, so only this table can state the rule
//! over a holding that is not zero.

use std::collections::BTreeMap;

use super::StoredLicenseConfiguration;

/// One stored configuration holding `held` licenses through stopped resources of
/// each named resource type, and nothing else worth reporting.
fn configuration(held: &[(&str, i64)]) -> StoredLicenseConfiguration {
    StoredLicenseConfiguration {
        licenses_held_by_stopped_resources: held
            .iter()
            .map(|(resource_type, held)| ((*resource_type).to_string(), *held))
            .collect::<BTreeMap<String, i64>>(),
        ..Default::default()
    }
}

/// One row: the case, the licenses each resource type holds through a stopped
/// resource, and the total a read reports for them.
type Row = (&'static str, &'static [(&'static str, i64)], i64);

#[test]
fn the_reported_count_is_the_total_the_record_holds_through_stopped_resources() {
    // The rows span what the rule generalises over: how many resource types hold
    // licenses through a stopped resource, how many each holds, and a holding big
    // enough that a second one cannot be added to it.
    let rows: Vec<Row> = vec![
        ("nothing associated at all", &[], 0),
        ("one resource type holding nothing", &[("EC2_INSTANCE", 0)], 0),
        ("one resource type holding three", &[("EC2_INSTANCE", 3)], 3),
        (
            "three resource types, two of them holding",
            &[("EC2_AMI", 0), ("EC2_HOST", 5), ("EC2_INSTANCE", 2)],
            7,
        ),
        (
            "a holding nothing can be added to",
            &[("EC2_HOST", i64::MAX), ("EC2_INSTANCE", 1)],
            i64::MAX,
        ),
    ];

    for (case, held, expected) in rows {
        let configuration = configuration(held);
        let counted = configuration.consumed_licenses_by_stopped_instances();
        assert_eq!(
            counted, expected,
            "case {case:?}: expected the total {expected} over {held:?}, got {counted}"
        );
        // Both read paths report that one count: the listed element carries exactly
        // what the record counts.
        assert_eq!(
            configuration.wire().consumed_licenses_by_stopped_instances,
            Some(counted),
            "case {case:?}: the listed element reports another count"
        );
    }
}
