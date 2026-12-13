// SPDX-License-Identifier: CC0-1.0

//! The SYSTEM VARIABLES an Automation execution resolves its steps' references against: the
//! `automation:` and `global:` namespaces Systems Manager binds for every execution, whatever
//! the runbook declares.
//!
//! A runbook reaches the context its run is happening in through these rather than through a
//! parameter a caller has to supply: "you can use system variables in your SSM documents" and
//! each one is written as an ordinary `{{ … }}` reference, so they are bound beside the
//! execution's own parameters ([`super::AutomationExecutionRecord::variables`]) and resolve
//! wherever a step's inputs carry a reference. Every one of them is a fact of THIS execution —
//! the id it was minted with, the account the call was made for, the Region of the endpoint it
//! arrived at, the partition that Region belongs to, and the instant the step is being resolved
//! at — so nothing here is a value a request supplied or a constant stood in for one.
//!
//! The two date variables carry the forms Systems Manager documents for them, which a runbook
//! writing a timestamp into a name or a key depends on: `global:DATE` is the day
//! ([`DATE_FORMAT`]) and `global:DATE_TIME` is the day and the time of day with its fields
//! separated the way that variable spells them ([`DATE_TIME_FORMAT`]) — not the ISO 8601
//! spelling an API member carries.

use std::time::SystemTime;

/// The reference namespace of the variables about the EXECUTION itself.
pub const AUTOMATION_NAMESPACE: &str = "automation";

/// The reference namespace of the variables about the account, the Region and the clock.
pub const GLOBAL_NAMESPACE: &str = "global";

/// "The ID of the automation execution" — the execution's own id.
pub const EXECUTION_ID: &str = "automation:EXECUTION_ID";

/// The account the automation runs in.
pub const ACCOUNT_ID: &str = "global:ACCOUNT_ID";

/// The Region the automation runs in.
pub const REGION: &str = "global:REGION";

/// The partition that Region belongs to (`aws`, and the partitions of their own).
pub const AWS_PARTITION: &str = "global:AWS_PARTITION";

/// The current date.
pub const DATE: &str = "global:DATE";

/// The current date and time.
pub const DATE_TIME: &str = "global:DATE_TIME";

/// The form [`DATE`] carries: the calendar day, `yyyy-MM-dd`.
pub const DATE_FORMAT: &str = "%Y-%m-%d";

/// The form [`DATE_TIME`] carries: that same day, then the time of day with its fields
/// separated by dots, `yyyy-MM-dd_HH.mm.ss` — the spelling that variable is documented with,
/// which makes it usable inside a resource name or an object key.
pub const DATE_TIME_FORMAT: &str = "%Y-%m-%d_%H.%M.%S";

/// The system variables the execution `execution_id`, running in `region`, binds at `now`.
///
/// The clock is passed in rather than read here, so every reference one step resolves reads the
/// one instant the walk is resolving that step at. An instant no calendar date can be worked
/// out for binds neither date variable, rather than binding a date nothing computed.
#[must_use]
pub fn system_variables(
    execution_id: &str,
    region: &str,
    now: SystemTime,
) -> Vec<(String, String)> {
    let mut bound: Vec<(String, String)> = vec![
        (EXECUTION_ID.to_string(), execution_id.to_string()),
        (
            ACCOUNT_ID.to_string(),
            ::engine::emulator_account_id().to_string(),
        ),
        (REGION.to_string(), region.to_string()),
        // The partition FOLLOWS from the Region, read through this service's one reading of
        // that pair (`crate::state::global_infrastructure`), so the partition a runbook builds
        // an ARN with is the one the account's own reference data publishes for its Region.
        (
            AWS_PARTITION.to_string(),
            crate::state::global_infrastructure::partition_of(region).to_string(),
        ),
    ];
    if let Some(at) = crate::state::maintenance_windows::calendar_instant(now) {
        bound.push((DATE.to_string(), at.format(DATE_FORMAT).to_string()));
        bound.push((
            DATE_TIME.to_string(),
            at.format(DATE_TIME_FORMAT).to_string(),
        ));
    }
    bound
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every system variable resolves to a fact of the execution asking for it, and the two
    /// date variables carry their documented forms. The rows differ along what the rule
    /// generalises over: the Region (and so the partition), the execution id, and the instant.
    #[test]
    fn the_system_variables_are_facts_of_the_execution_that_binds_them() {
        // (case, execution id, region, seconds since the epoch, the partition, the date, the
        // date and time)
        let rows: [(&str, &str, &str, u64, &str, &str, &str); 4] = [
            (
                "a commercial Region at the epoch",
                "f1e2d3c4-b5a6-9788-8796-a5b4c3d2e1f0",
                "us-west-2",
                0,
                "aws",
                "1970-01-01",
                "1970-01-01_00.00.00",
            ),
            (
                "another commercial Region, mid-day",
                "0f1e2d3c4b5a69788796a5b4c3d2e1f0",
                "eu-central-1",
                1_700_000_000,
                "aws",
                "2023-11-14",
                "2023-11-14_22.13.20",
            ),
            (
                "the China partition",
                "child-0f1e2d3c",
                "cn-north-1",
                1_000_000_000,
                "aws-cn",
                "2001-09-09",
                "2001-09-09_01.46.40",
            ),
            (
                "the GovCloud partition",
                "a",
                "us-gov-west-1",
                946_684_800,
                "aws-us-gov",
                "2000-01-01",
                "2000-01-01_00.00.00",
            ),
        ];
        for (case, execution_id, region, seconds, partition, date, date_time) in rows {
            let now = SystemTime::UNIX_EPOCH + ::std::time::Duration::from_secs(seconds);
            let bound: ::std::collections::BTreeMap<String, String> =
                system_variables(execution_id, region, now)
                    .into_iter()
                    .collect();
            let held = |name: &str| bound.get(name).cloned().unwrap_or_default();
            assert_eq!(
                held(EXECUTION_ID),
                execution_id,
                "case {case:?}: expected the execution's own id, got {:?}",
                held(EXECUTION_ID)
            );
            assert_eq!(
                held(ACCOUNT_ID),
                ::engine::emulator_account_id(),
                "case {case:?}: expected the account this emulator serves, got {:?}",
                held(ACCOUNT_ID)
            );
            assert_eq!(
                held(REGION),
                region,
                "case {case:?}: expected the Region the automation runs in, got {:?}",
                held(REGION)
            );
            assert_eq!(
                held(AWS_PARTITION),
                partition,
                "case {case:?}: expected the partition {partition:?}, got {:?}",
                held(AWS_PARTITION)
            );
            assert_eq!(
                held(DATE),
                date,
                "case {case:?}: expected the date {date:?}, got {:?}",
                held(DATE)
            );
            assert_eq!(
                held(DATE_TIME),
                date_time,
                "case {case:?}: expected the date and time {date_time:?}, got {:?}",
                held(DATE_TIME)
            );
        }
    }
}
