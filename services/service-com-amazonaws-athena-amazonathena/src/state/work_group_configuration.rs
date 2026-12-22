// SPDX-License-Identifier: CC0-1.0

//! What a workgroup's configuration holds when nobody said, and what a read reports for it.
//!
//! Two different questions, answered in two different places, and the difference is what
//! makes an update that names one switch leave the others where they were:
//!
//! * [`created_work_group_configuration`] is the configuration a workgroup is CREATED with:
//!   what the request carried, with Athena's own value filled in where the write left the
//!   client-settings override undecided, and Athena's own configuration outright for a create
//!   that carried none at all ([`default_work_group_configuration`]). It is written once, by
//!   the create, and from then on it is the workgroup's own configuration like any other.
//! * [`effective_work_group_configuration`] is how a read REPORTS the configuration a
//!   workgroup holds: every switch the shape carries with the value it has in effect, and
//!   the per-system-table statuses and the query scheduling type AWS serves beside them. It
//!   derives, and writes nothing.
//!
//! So an update that names one switch leaves the others where the create put them, and a read
//! reports what the workgroup holds rather than a default of its own.

use crate::ops::types::{UpgradeAgentConfiguration, WorkGroupConfiguration};

/// What one of the boolean switches of a `WorkGroupConfiguration` means when no create or
/// update ever set it: off. `WorkGroupConfiguration$RequesterPaysEnabled` states it for its
/// own member — "The default is `false`" — and it is the reading every one of them documents,
/// each describing a workgroup that does less when the switch is not set. See
/// [`effective_work_group_configuration`].
pub const WORK_GROUP_SWITCH_UNSET: bool = false;

/// The system tables Athena publishes a status for, reported under
/// `WorkGroupConfiguration.SystemTableStatuses` and by `ListSystemTableStatuses`.
///
/// The value list of the model's `SystemTableType` enum, as the generated types render it
/// (`SYSTEM_TABLE_TYPE_VALUES` in [`crate::ops::types`]) — that enum is what
/// `SystemTableStatus$TableName` targets, so the catalog is read from the model rather than
/// written out here. One entry per table Athena has, so a client reading a workgroup or
/// listing the statuses discovers the whole set rather than having to tell a table that is
/// off from one that does not exist.
pub const SYSTEM_TABLES: &[&str] = crate::ops::types::SYSTEM_TABLE_TYPE_VALUES;

/// The system table that reports this account's query executions, the one table AWS serves a
/// status for: the one value of the model's `SystemTableType` enum, named here for the
/// readers that speak about that one table rather than about the whole catalog
/// ([`SYSTEM_TABLES`]).
pub const QUERY_EXECUTIONS_SYSTEM_TABLE: &str = "QUERY_EXECUTIONS";

/// How a workgroup schedules the queries submitted to it when nothing selected another way:
/// Athena's own scheduling.
///
/// RECORDED BEHAVIOUR, like [`SYSTEM_TABLES`]: the model declares no `QuerySchedulingType`
/// member, so there is nothing a request can set and every workgroup reports this one.
pub const QUERY_SCHEDULING_TYPE_DEFAULT: &str = "DEFAULT";

/// The upgrade-agent status of a workgroup that no upgrade-agent setting was ever stored for:
/// the agent is off.
///
/// RECORDED BEHAVIOUR, like [`QUERY_SCHEDULING_TYPE_DEFAULT`]: the model declares no
/// upgrade-agent shape at all, so no request can ask for an agent and every workgroup reports
/// this status. See [`reported_upgrade_agent_configuration`].
pub const UPGRADE_AGENT_STATUS_OFF: &str = "OFF";

/// The upgrade-agent configuration a listing reports for a workgroup: the status it has in
/// effect, reported EXPLICITLY.
///
/// Athena reports a workgroup's upgrade-agent state as a structure rather than by leaving it
/// out, so a client inventorying the agent per workgroup reads an explicit status instead of
/// having to tell "the agent is not enabled" from "the service said nothing". The model
/// declares no upgrade-agent member anywhere, so no create or update can store a setting for
/// one: every workgroup this account holds — the ones a create registered and the default one
/// no create registered — is a workgroup with no upgrade-agent setting, and reports
/// [`UPGRADE_AGENT_STATUS_OFF`].
///
/// DERIVED at read time and never written, exactly like
/// [`effective_work_group_configuration`]: a switch nothing set is reported with the value it
/// has rather than left out.
#[must_use]
pub fn reported_upgrade_agent_configuration() -> UpgradeAgentConfiguration {
    UpgradeAgentConfiguration {
        status: Some(UPGRADE_AGENT_STATUS_OFF.to_string()),
    }
}

/// The configuration a CREATE stores, given the one its request carried.
///
/// RECORDED BEHAVIOUR, in two parts:
///
/// * A create that carried NO configuration at all does not create a workgroup with nothing
///   configured: it is given Athena's own ([`default_work_group_configuration`]), which is from
///   then on this workgroup's configuration like any other.
/// * Whether the workgroup's settings OVERRIDE the client's is Athena's decision whenever the
///   write did not make it: a create that named a configuration of its own but left
///   `EnforceWorkGroupConfiguration` out stores it ON
///   ([`DEFAULT_WORK_GROUP_SETTINGS_OVERRIDE`]) — the member is filled per MEMBER, not only for
///   a request that said nothing about the configuration as a whole. It is the switch that
///   decides whose result configuration a submission runs under, so a created workgroup never
///   holds it undecided.
///
/// Every other member is stored exactly as the request sent it, and a switch Athena decides
/// nothing for keeps the reading its own documentation gives it ([`WORK_GROUP_SWITCH_UNSET`]).
///
/// This is the create path's decision, taken ONCE and stored, which is what makes an update
/// that names one switch leave the others where they were: from here on the filled value is
/// this workgroup's own configuration, and an update decides only what it names.
#[must_use]
pub fn created_work_group_configuration(
    requested: Option<WorkGroupConfiguration>,
) -> WorkGroupConfiguration {
    let mut configuration = requested.unwrap_or_else(default_work_group_configuration);
    configuration.enforce_work_group_configuration = Some(
        configuration
            .enforce_work_group_configuration
            .unwrap_or(DEFAULT_WORK_GROUP_SETTINGS_OVERRIDE),
    );
    configuration
}

/// The configuration a workgroup is created with when the create carried NONE at all.
///
/// RECORDED BEHAVIOUR: a workgroup created from the name alone comes up with Athena's own
/// settings, in which the workgroup's settings override the client's
/// ([`DEFAULT_WORK_GROUP_SETTINGS_OVERRIDE`]) and query metrics are published to CloudWatch
/// ([`DEFAULT_WORK_GROUP_METRICS_PUBLISHED`]). The switches those settings do not name keep the
/// reading their own documentation gives them ([`WORK_GROUP_SWITCH_UNSET`]).
///
/// A create that DID carry a configuration said what the workgroup's settings are, so it is not
/// given these: it is given the one switch Athena decides for it either way (see
/// [`created_work_group_configuration`]).
#[must_use]
pub fn default_work_group_configuration() -> WorkGroupConfiguration {
    WorkGroupConfiguration {
        enforce_work_group_configuration: Some(DEFAULT_WORK_GROUP_SETTINGS_OVERRIDE),
        publish_cloud_watch_metrics_enabled: Some(DEFAULT_WORK_GROUP_METRICS_PUBLISHED),
        ..WorkGroupConfiguration::default()
    }
}

/// Whether a workgroup whose create did not decide it overrides client-side settings. See
/// [`created_work_group_configuration`].
pub const DEFAULT_WORK_GROUP_SETTINGS_OVERRIDE: bool = true;

/// Whether a workgroup Athena configured itself publishes its query metrics to CloudWatch.
/// See [`default_work_group_configuration`].
pub const DEFAULT_WORK_GROUP_METRICS_PUBLISHED: bool = true;

/// The configuration a read reports for a workgroup that holds `stored`: every switch the
/// shape carries as a boolean, reported with the value it has in effect, beside the
/// system-table statuses and the query scheduling type.
///
/// `WorkGroupConfiguration$SystemTableStatuses` is "The read-only enablement status of each
/// system table for the account. This field is returned by `GetWorkGroup` and is ignored on
/// write", so the statuses are projected from the ACCOUNT's system table configuration
/// (`system_tables_enabled`, see [`crate::state::system_table_statuses`]) and from nothing
/// the workgroup holds — a write that carried them sets nothing.
///
/// `WorkGroupConfiguration` carries four of those switches — `EnforceWorkGroupConfiguration`,
/// `PublishCloudWatchMetricsEnabled`, `RequesterPaysEnabled` and
/// `EnableMinimumEncryptionConfiguration` — and each is documented by what the workgroup does
/// when it is set and when it is not, `RequesterPaysEnabled` stating "The default is `false`"
/// outright. So a workgroup whose configuration names none of them is not one whose settings
/// are unknown but one with that switch off, and that is what a read of its configuration
/// reports: an OFF switch, not an absent member.
///
/// `ResultConfiguration` — "the configuration for the workgroup, which includes the location
/// in Amazon S3 where query and calculation results are stored" — is reported the same way,
/// and for the same reason: every submission into the workgroup runs under that structure,
/// so a workgroup no write set one on holds an EMPTY result configuration rather than an
/// unknown one, and a read reports the empty structure instead of leaving the member out. A
/// client that dereferences it to read or merge an output location then finds the structure
/// it is documented to find.
///
/// DERIVED at read time and never written: the record keeps exactly what the create or
/// update put in it, which is what makes the switch a later update leaves alone the one that
/// write set. Every other member of the stored configuration is reported as it stands.
#[must_use]
pub fn effective_work_group_configuration(
    stored: &WorkGroupConfiguration,
    system_tables_enabled: bool,
) -> WorkGroupConfiguration {
    WorkGroupConfiguration {
        enforce_work_group_configuration: Some(
            stored
                .enforce_work_group_configuration
                .unwrap_or(WORK_GROUP_SWITCH_UNSET),
        ),
        publish_cloud_watch_metrics_enabled: Some(
            stored
                .publish_cloud_watch_metrics_enabled
                .unwrap_or(WORK_GROUP_SWITCH_UNSET),
        ),
        requester_pays_enabled: Some(
            stored
                .requester_pays_enabled
                .unwrap_or(WORK_GROUP_SWITCH_UNSET),
        ),
        enable_minimum_encryption_configuration: Some(
            stored
                .enable_minimum_encryption_configuration
                .unwrap_or(WORK_GROUP_SWITCH_UNSET),
        ),
        result_configuration: Some(stored.result_configuration.clone().unwrap_or_default()),
        system_table_statuses: Some(crate::state::system_table_statuses(system_tables_enabled)),
        query_scheduling_type: Some(
            stored
                .query_scheduling_type
                .clone()
                .unwrap_or_else(|| QUERY_SCHEDULING_TYPE_DEFAULT.to_string()),
        ),
        ..stored.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{
        default_work_group_record, resolved_engine_version, WorkGroupRecord,
        WORK_GROUP_STATE_DISABLED, WORK_GROUP_STATE_ENABLED,
    };
    use std::time::SystemTime;

    /// The status AWS reports for a workgroup whose upgrade agent nothing enabled, written out
    /// here rather than read off the code under test, so a changed token fails here instead of
    /// agreeing with itself.
    const EXPECTED_UPGRADE_AGENT_STATUS: &str = "OFF";

    /// RULE: the summary a listing reports for a workgroup carries the upgrade-agent structure
    /// with the status that workgroup's agent has in effect — for EVERY workgroup the account
    /// holds, whatever its state, description, configuration or age — rather than leaving the
    /// member out.
    ///
    /// Asserted at the projection every workgroup listing goes through
    /// ([`WorkGroupRecord::to_summary`]), over a table whose rows differ along what the rule
    /// generalises over: whether a create registered the workgroup at all, whether it carries a
    /// description, which engine version it runs, which state it is in, and when it was created.
    #[test]
    fn every_work_group_summary_carries_the_upgrade_agent_status_in_effect() {
        let created = |state: &str, description: Option<&str>, selected: Option<&str>| {
            WorkGroupRecord {
                name: "wg".to_string(),
                state: state.to_string(),
                description: description.map(ToString::to_string),
                configuration: WorkGroupConfiguration {
                    engine_version: Some(resolved_engine_version(
                        selected
                            .map(|selected| crate::ops::types::EngineVersion {
                                selected_engine_version: Some(selected.to_string()),
                                ..crate::ops::types::EngineVersion::default()
                            })
                            .as_ref(),
                    )),
                    ..default_work_group_configuration()
                },
                created_at: SystemTime::UNIX_EPOCH,
                tags: Vec::new(),
            }
        };

        // (case, the record a listing projects)
        let cases: Vec<(&str, WorkGroupRecord)> = vec![
            (
                "the account's default workgroup, which no create registered",
                default_work_group_record(SystemTime::UNIX_EPOCH),
            ),
            (
                "a workgroup a create registered from the name alone",
                created(WORK_GROUP_STATE_ENABLED, None, None),
            ),
            (
                "a workgroup with a description, on the Spark engine",
                created(
                    WORK_GROUP_STATE_ENABLED,
                    Some("notebook sessions live here"),
                    Some(crate::state::PYSPARK_ENGINE_VERSION),
                ),
            ),
            (
                "a workgroup a later update disabled",
                created(WORK_GROUP_STATE_DISABLED, Some("retired"), None),
            ),
            (
                "a workgroup registered at an instant later than the epoch",
                WorkGroupRecord {
                    created_at: SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000),
                    ..created(WORK_GROUP_STATE_ENABLED, None, None)
                },
            ),
        ];

        for (case, record) in cases {
            let summary = record.to_summary();
            let reported = summary
                .upgrade_agent_configuration
                .clone()
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected an upgrade-agent structure, got {summary:?}"
                    )
                });
            assert_eq!(
                reported.status.as_deref(),
                Some(EXPECTED_UPGRADE_AGENT_STATUS),
                "case {case:?}: expected the status {EXPECTED_UPGRADE_AGENT_STATUS:?}, got \
                 {reported:?}"
            );
        }
    }


    /// RULE: a create stores each switch the request named with the value it named; the
    /// client-settings override a request did not name is stored ON whether or not the request
    /// carried a configuration of its own, and a switch Athena decides nothing for stays
    /// undecided and reads off.
    #[test]
    fn a_create_decides_the_client_settings_override_the_request_left_out() {
        // (case, the configuration the create carried, the four switches the stored
        // configuration must hold, in the order the shape declares them: enforce, publish,
        // requester pays, minimum encryption)
        let cases: Vec<(&str, Option<WorkGroupConfiguration>, [bool; 4])> = vec![
            ("a create that carried no configuration", None, [true, true, false, false]),
            (
                "a configuration that names no switch",
                Some(WorkGroupConfiguration::default()),
                [true, false, false, false],
            ),
            (
                "a configuration that names another member only",
                Some(WorkGroupConfiguration {
                    additional_configuration: Some("spark".to_string()),
                    ..WorkGroupConfiguration::default()
                }),
                [true, false, false, false],
            ),
            (
                "a configuration that turns the override off",
                Some(WorkGroupConfiguration {
                    enforce_work_group_configuration: Some(false),
                    ..WorkGroupConfiguration::default()
                }),
                [false, false, false, false],
            ),
            (
                "a configuration that names only switches Athena decides nothing for",
                Some(WorkGroupConfiguration {
                    publish_cloud_watch_metrics_enabled: Some(true),
                    requester_pays_enabled: Some(true),
                    ..WorkGroupConfiguration::default()
                }),
                [true, true, true, false],
            ),
            (
                "every switch named at once",
                Some(WorkGroupConfiguration {
                    enforce_work_group_configuration: Some(false),
                    publish_cloud_watch_metrics_enabled: Some(true),
                    requester_pays_enabled: Some(false),
                    enable_minimum_encryption_configuration: Some(true),
                    ..WorkGroupConfiguration::default()
                }),
                [false, true, false, true],
            ),
        ];

        for (case, requested, expected) in cases {
            let stored = created_work_group_configuration(requested);
            // What a read reports for the stored configuration, which is where a switch
            // nothing decided is reported with the value it has in effect.
            let reported = effective_work_group_configuration(&stored, false);
            let actual = [
                reported.enforce_work_group_configuration,
                reported.publish_cloud_watch_metrics_enabled,
                reported.requester_pays_enabled,
                reported.enable_minimum_encryption_configuration,
            ];
            assert_eq!(
                actual,
                expected.map(Some),
                "case {case:?}: expected the switches {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the filling is the CREATE's and reaches one switch, so a member the request
    /// carried about anything else is stored exactly as it was sent.
    #[test]
    fn a_create_stores_every_other_member_as_it_was_sent() {
        let requested = WorkGroupConfiguration {
            additional_configuration: Some("spark-properties".to_string()),
            bytes_scanned_cutoff_per_query: Some(10_000_000),
            execution_role: Some("arn:aws:iam::000000000000:role/AthenaSparkExecution".to_string()),
            ..WorkGroupConfiguration::default()
        };
        let stored = created_work_group_configuration(Some(requested.clone()));
        assert_eq!(
            (
                stored.additional_configuration.as_deref(),
                stored.bytes_scanned_cutoff_per_query,
                stored.execution_role.as_deref(),
            ),
            (
                requested.additional_configuration.as_deref(),
                requested.bytes_scanned_cutoff_per_query,
                requested.execution_role.as_deref(),
            ),
            "case {:?}: expected the sent members unchanged, got {stored:?}",
            "a configuration naming members Athena defaults nothing for"
        );
    }

    /// RULE: a read reports every boolean switch of the configuration with the value it has
    /// in effect — the value the stored configuration carries, and off for one it does not —
    /// over the whole switch set rather than one member.
    #[test]
    fn every_switch_is_reported_with_the_value_it_has_in_effect() {
        // (case, the stored configuration, the four switches it must read back as, in the
        // order the shape declares them: enforce, publish, requester pays, minimum
        // encryption)
        let cases: Vec<(&str, WorkGroupConfiguration, [bool; 4])> = vec![
            (
                "a configuration that names no switch",
                WorkGroupConfiguration::default(),
                [false, false, false, false],
            ),
            (
                "the configuration a create that named none is given",
                default_work_group_configuration(),
                [true, true, false, false],
            ),
            (
                "every switch named, alternating",
                WorkGroupConfiguration {
                    enforce_work_group_configuration: Some(false),
                    publish_cloud_watch_metrics_enabled: Some(true),
                    requester_pays_enabled: Some(false),
                    enable_minimum_encryption_configuration: Some(true),
                    ..WorkGroupConfiguration::default()
                },
                [false, true, false, true],
            ),
            (
                "one switch named off, where the default has it on",
                WorkGroupConfiguration {
                    enforce_work_group_configuration: Some(false),
                    ..default_work_group_configuration()
                },
                [false, true, false, false],
            ),
        ];

        for (case, stored, expected) in cases {
            let reported = effective_work_group_configuration(&stored, false);
            let actual = [
                reported.enforce_work_group_configuration,
                reported.publish_cloud_watch_metrics_enabled,
                reported.requester_pays_enabled,
                reported.enable_minimum_encryption_configuration,
            ];
            assert_eq!(
                actual,
                expected.map(Some),
                "case {case:?}: expected the switches {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a read reports one status per system table Athena publishes, and the query
    /// scheduling type, for every workgroup — whatever else its configuration holds.
    #[test]
    fn the_system_tables_and_the_scheduling_type_are_reported_for_every_work_group() {
        for (case, stored) in [
            ("a configuration that names nothing", WorkGroupConfiguration::default()),
            (
                "the configuration a create that named none is given",
                default_work_group_configuration(),
            ),
        ] {
            let reported = effective_work_group_configuration(&stored, false);
            let statuses = reported
                .system_table_statuses
                .unwrap_or_else(|| panic!("case {case:?}: expected the system-table statuses"));
            assert_eq!(
                statuses.len(),
                SYSTEM_TABLES.len(),
                "case {case:?}: expected one entry per system table, got {statuses:?}"
            );
            for (status, table) in statuses.iter().zip(SYSTEM_TABLES.iter().copied()) {
                assert_eq!(
                    status.table_name, table,
                    "case {case:?}: expected the catalog's order, got {statuses:?}"
                );
                assert!(
                    !status.enabled,
                    "case {case:?}: a table nothing enabled must read as disabled, got \
                     {statuses:?}"
                );
            }
            assert_eq!(
                reported.query_scheduling_type.as_deref(),
                Some(QUERY_SCHEDULING_TYPE_DEFAULT),
                "case {case:?}: expected the default scheduling type, got {:?}",
                reported.query_scheduling_type
            );
        }
    }

    /// RULE: the statuses a read reports follow the ACCOUNT's system-table enablement, and
    /// nothing the workgroup's own stored configuration carries: the member is "returned by
    /// `GetWorkGroup` and is ignored on write".
    #[test]
    fn the_reported_statuses_follow_the_account_and_not_the_stored_configuration() {
        // (case, the configuration stored for the workgroup) — one that says nothing about
        // the system tables, and one carrying the member a write cannot set, each read back
        // under both states the ACCOUNT can be in.
        let stored_cases = [
            (
                "a configuration that carries no statuses",
                WorkGroupConfiguration::default(),
            ),
            (
                "a configuration a write tried to enable a table through",
                WorkGroupConfiguration {
                    system_table_statuses: Some(vec![crate::ops::types::SystemTableStatus {
                        table_name: QUERY_EXECUTIONS_SYSTEM_TABLE.to_string(),
                        enabled: true,
                    }]),
                    ..WorkGroupConfiguration::default()
                },
            ),
        ];

        for (case, stored) in stored_cases {
            for account_enabled in [false, true] {
                let reported = effective_work_group_configuration(&stored, account_enabled)
                    .system_table_statuses
                    .expect("the statuses are reported");
                assert_eq!(
                    reported
                        .iter()
                        .find(|status| status.table_name == QUERY_EXECUTIONS_SYSTEM_TABLE)
                        .map(|status| status.enabled),
                    Some(account_enabled),
                    "case {case:?} with the account enabled {account_enabled}: expected the \
                     account's enablement, got {reported:?}"
                );
            }
        }
    }
}
