// SPDX-License-Identifier: CC0-1.0

//! What a workgroup that ENFORCES its configuration refuses a submission for.
//!
//! `WorkGroupConfiguration$EnforceWorkGroupConfiguration`: "If set to `true`, the settings for
//! the workgroup override client-side settings. If set to `false`, client-side settings are
//! used." Overriding a setting the request CARRIES is one thing — the resolved configuration a
//! query runs under is the workgroup's and the request's value is not used
//! ([`super::resolved_result_configuration`]) — and it is all a request whose own setting has
//! a workgroup counterpart needs.
//!
//! A setting the workgroup has no counterpart for cannot be overridden that way: a statement
//! that writes its output AT A LOCATION OF ITS OWN would write outside the workgroup's results
//! location whatever the resolution did, and a session that configures its own log destination
//! would deliver logs outside the one the workgroup configures. There is nothing to replace
//! such a value WITH, so the submission carrying it is REFUSED rather than silently run
//! somewhere else — which is the whole point of a workgroup that enforces a centralized
//! output location.
//!
//! Each refusal below is the service's own sentence for its condition; what varies is stated
//! on the function that words it.

use super::WorkGroupRecord;

/// Whether the workgroup `record` overrides the client's own settings with its own, which is
/// what `EnforceWorkGroupConfiguration` asks for.
///
/// A workgroup the registry holds no record for enforces nothing: the one such workgroup is
/// the account's default, which nothing configured.
#[must_use]
pub fn enforces_configuration(record: Option<&WorkGroupRecord>) -> bool {
    record
        .and_then(|record| record.configuration.enforce_work_group_configuration)
        .unwrap_or(false)
}

/// How Athena words the refusal of a `CREATE TABLE … AS` that names a destination of its own
/// against a workgroup that enforces a centralized output location.
///
/// WHOLLY FIXED text: the condition, the property that caused it and what to do about it are
/// all the service's own words, and nothing is interpolated from the statement — not the
/// location it named, not the table it would have defined. RECORDED behaviour.
pub const CTAS_EXTERNAL_LOCATION_ENFORCED: &str =
    "The Create Table As Select query failed because it was submitted with an \
     'external_location' property to an Athena Workgroup that enforces a centralized output \
     location for all queries. Please remove the 'external_location' property and resubmit \
     the query.";

/// How Athena words the refusal of a session start that carries the configuration `member`
/// against a workgroup that enforces its own.
///
/// Fixed text around its one variable part, the MEMBER the request carried — the setting the
/// workgroup owns and the start may not state. RECORDED behaviour for the member a session
/// start can configure a log destination with (`MonitoringConfiguration`).
pub fn session_member_not_allowed(member: &str) -> String {
    format!("{member} cannot be specified when workgroup enforces its configuration")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::WorkGroupConfiguration;
    use ::std::time::SystemTime;

    /// A workgroup record whose configuration carries `enforce`.
    fn record(enforce: Option<bool>) -> WorkGroupRecord {
        WorkGroupRecord {
            name: "wg".to_string(),
            state: crate::state::WORK_GROUP_STATE_ENABLED.to_string(),
            description: None,
            configuration: WorkGroupConfiguration {
                enforce_work_group_configuration: enforce,
                ..WorkGroupConfiguration::default()
            },
            created_at: SystemTime::UNIX_EPOCH,
            tags: Vec::new(),
        }
    }

    /// RULE: a workgroup overrides the client's settings exactly when its configuration says
    /// so, and one with no record of its own overrides nothing.
    #[test]
    fn enforcement_follows_the_stored_switch() {
        // (case, the switch the configuration carries, whether it enforces)
        let cases: Vec<(&str, Option<Option<bool>>, bool)> = vec![
            ("no workgroup record at all", None, false),
            ("the switch unset", Some(None), false),
            ("the switch off", Some(Some(false)), false),
            ("the switch on", Some(Some(true)), true),
        ];

        for (case, configured, expected) in cases {
            let held = configured.map(record);
            let actual = enforces_configuration(held.as_ref());
            assert_eq!(
                actual, expected,
                "case {case:?}: expected enforces_configuration == {expected}, got {actual}"
            );
        }
    }

    /// RULE: the session refusal names the member the request carried, around fixed text.
    #[test]
    fn the_session_refusal_names_the_member_the_request_carried() {
        for member in ["MonitoringConfiguration", "ExecutionRole", "WorkGroup"] {
            let stated = session_member_not_allowed(member);
            let expected =
                format!("{member} cannot be specified when workgroup enforces its configuration");
            assert_eq!(
                stated, expected,
                "case {member:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
