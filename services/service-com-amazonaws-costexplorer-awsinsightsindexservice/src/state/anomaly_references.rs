// SPDX-License-Identifier: CC0-1.0

//! What a request member that REFERENCES a cost anomaly resource has to look like for a
//! read to filter on it, and the sentences Cost Explorer refuses one that does not with.
//!
//! The paginated anomaly reads take their references as the loose string shapes `Values`
//! and `GenericString` (`smithy_query(query="shape", shape="Values,GenericString")`: length
//! 0..1024, pattern `^[\S\s]*$`), so the boundary validator admits any text at all and
//! reading the ARN form is the read's own job. It has to be read: a read does not RESOLVE
//! these members against a registry — it SELECTS with them — so a value that is not an ARN
//! of the resource kind the member names can only be reported as a malformed argument,
//! never as a resource that happens to be missing.
//!
//! The form itself is the one this service's own tightly typed ARN members state —
//! `Arn`'s `@pattern` (`smithy_query(query="shape", shape="Arn")`),
//! `^arn:aws[-a-z0-9]*:[a-z0-9]+:[-a-z0-9]*:[0-9]{12}:[-a-zA-Z0-9/:_]+$` — narrowed to this
//! service's own namespace and to the resource kind the member names, which is what makes
//! the value a reference to a cost anomaly monitor or subscription rather than to some
//! other resource.
//!
//! It lives beside [`crate::state`] rather than in one handler's file because both anomaly
//! reads, every WRITE that carries such a reference, and any further operation that takes
//! one, have to agree on what a reference IS; duplicating that across handlers is how they
//! would drift apart. A member typed as this service's own `Arn` is read differently — see
//! [`super::arn_shapes`].

use ::service_common::arn;

/// This service's ARN namespace — the vendor field of every ARN it mints and the only one
/// a reference to one of its resources can carry (`smithy_query(query="service_info")`:
/// `awsService$arnNamespace` `ce`).
pub const ARN_NAMESPACE: &str = "ce";

/// The partition prefix `Arn`'s pattern admits (`arn:aws[-a-z0-9]*:`), so a partition of
/// this family (`aws`, `aws-cn`, `aws-us-gov`) is well formed and anything else is not.
const PARTITION_PREFIX: &str = "aws";

/// The resource type a cost anomaly MONITOR's ARN names — the one `CreateAnomalyMonitor`
/// mints a monitor's ARN under, so a monitor reference carries it and no other.
pub const ANOMALY_MONITOR_RESOURCE: &str = "anomalymonitor";

/// The resource type a cost anomaly SUBSCRIPTION's ARN names, for the same reason:
/// `CreateAnomalySubscription` mints a subscription's ARN under it.
pub const ANOMALY_SUBSCRIPTION_RESOURCE: &str = "anomalysubscription";

/// The resource type a cost category definition's ARN names, for the same reason:
/// `CreateCostCategoryDefinition` mints a definition's ARN under it.
pub const COST_CATEGORY_RESOURCE: &str = "costcategory";

/// What Cost Explorer answers a request whose monitor reference is not a monitor ARN.
///
/// Wholly FIXED text: it names the member whose value was not read as an ARN and nothing
/// of the value itself, so every malformed monitor reference reads the same.
pub const INVALID_MONITOR_ARN_REFUSAL: &str = "Invalid MonitorArn specified";

/// What Cost Explorer answers a request whose subscription reference is not a subscription
/// ARN, for an operation that carries THAT member alone.
///
/// Wholly FIXED text, naming the member and nothing of the value — the subscription
/// counterpart of [`INVALID_MONITOR_ARN_REFUSAL`].
pub const INVALID_SUBSCRIPTION_ARN_REFUSAL: &str = "Invalid SubscriptionArn specified";

/// What Cost Explorer answers a request whose subscription reference, or whose monitor
/// reference, is not an ARN of that kind.
///
/// Wholly FIXED text as well, and ONE sentence covering both members: the operation takes a
/// subscription reference and a monitor reference together, so the refusal names both
/// rather than telling the caller which of the two it read.
pub const INVALID_SUBSCRIPTION_OR_MONITOR_ARN_REFUSAL: &str =
    "Invalid SubscriptionArn or MonitorArn specified";

/// Whether `value` is the ARN of a resource of type `resource_type` in this service's
/// namespace.
///
/// Every field is read through the one caller-supplied-ARN module every service shares
/// (`service_common::arn`): the six fields and the vendor from `parse_of`, the account id
/// from `is_account_id`, the resource type and its id from `resource_id_of_type`. What is
/// left here is only what this service's own references add to that — a partition of the
/// `aws` family and an id that is not empty. The Region field is left free: Cost Explorer
/// writes its own resources without one, and a Region is not what makes a value a
/// reference.
fn names_resource_of_type(value: &str, resource_type: &str) -> bool {
    let Some(parsed) = arn::parse_of(value, ARN_NAMESPACE) else {
        return false;
    };
    parsed.partition.starts_with(PARTITION_PREFIX)
        && arn::is_account_id(parsed.account)
        && arn::resource_id_of_type(value, resource_type).is_some_and(|id| !id.is_empty())
}

/// Whether `value` is a cost anomaly monitor ARN.
pub fn is_anomaly_monitor_arn(value: &str) -> bool {
    names_resource_of_type(value, ANOMALY_MONITOR_RESOURCE)
}

/// Whether `value` is a cost anomaly subscription ARN.
pub fn is_anomaly_subscription_arn(value: &str) -> bool {
    names_resource_of_type(value, ANOMALY_SUBSCRIPTION_RESOURCE)
}

/// Check the monitor references an operation carries, returning the refusal text when one
/// of them is not a monitor ARN.
///
/// Taken as the list so every member that carries monitor references is read in one place:
/// `GetAnomalyMonitors`' `MonitorArnList` filter — "a list of cost anomaly monitor ARNs" —
/// and the same list on the subscription WRITE paths, which name the monitors a
/// subscription alerts on. A list that names nothing has no reference to read, so an empty
/// one is admitted.
pub fn validate_monitor_arn_references(monitor_arns: &[String]) -> Result<(), String> {
    if monitor_arns.iter().all(|arn| is_anomaly_monitor_arn(arn)) {
        return Ok(());
    }
    Err(INVALID_MONITOR_ARN_REFUSAL.to_string())
}

/// Check the ONE monitor reference an operation whose own subject is the monitor carries
/// (`DeleteAnomalyMonitor`, `UpdateAnomalyMonitor`): the same reading as
/// [`validate_monitor_arn_references`], over a single value.
pub fn validate_monitor_arn(monitor_arn: &str) -> Result<(), String> {
    if is_anomaly_monitor_arn(monitor_arn) {
        return Ok(());
    }
    Err(INVALID_MONITOR_ARN_REFUSAL.to_string())
}

/// Check the ONE subscription reference an operation whose own subject is the subscription
/// carries (`DeleteAnomalySubscription`), which names that member alone.
pub fn validate_subscription_arn(subscription_arn: &str) -> Result<(), String> {
    if is_anomaly_subscription_arn(subscription_arn) {
        return Ok(());
    }
    Err(INVALID_SUBSCRIPTION_ARN_REFUSAL.to_string())
}

/// Check both references a WRITE to a subscription carries: the subscription the call is
/// made against, and the monitors it would leave the subscription alerting on.
///
/// Either one the members do not take is the one sentence naming both
/// ([`INVALID_SUBSCRIPTION_OR_MONITOR_ARN_REFUSAL`]), exactly as the subscription read's
/// two members take it ([`validate_subscription_filter`]); a request naming no monitor list
/// leaves the stored one alone, so there is nothing to read.
pub fn validate_subscription_references(
    subscription_arn: &str,
    monitor_arn_list: Option<&[String]>,
) -> Result<(), String> {
    let admitted = is_anomaly_subscription_arn(subscription_arn)
        && monitor_arn_list
            .unwrap_or_default()
            .iter()
            .all(|arn| is_anomaly_monitor_arn(arn));
    if admitted {
        return Ok(());
    }
    Err(INVALID_SUBSCRIPTION_OR_MONITOR_ARN_REFUSAL.to_string())
}

/// Check the subscription and monitor references `GetAnomalySubscriptions` filters on.
///
/// Both members are read together because one sentence covers them: `SubscriptionArnList`
/// is "a list of cost anomaly subscription ARNs" and `MonitorArn` is a cost anomaly
/// monitor ARN, so each is checked against its own resource kind and either failure is the
/// same refusal.
pub fn validate_subscription_filter(
    subscription_arns: &[String],
    monitor_arn: Option<&str>,
) -> Result<(), String> {
    let admitted = subscription_arns
        .iter()
        .all(|arn| is_anomaly_subscription_arn(arn))
        && monitor_arn.is_none_or(is_anomaly_monitor_arn);
    if admitted {
        return Ok(());
    }
    Err(INVALID_SUBSCRIPTION_OR_MONITOR_ARN_REFUSAL.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ARN form the create paths mint, so the reference reader admits exactly what
    /// this service hands out.
    fn minted(resource_type: &str) -> String {
        ::engine::emulator_arn(
            "ce",
            "",
            &format!("{resource_type}/00000000-0000-8000-8000-000000000000"),
        )
    }

    #[test]
    fn a_reference_is_an_arn_of_this_services_own_resource_kind() {
        let account = ::engine::emulator_account_id();
        // (case, value, is a monitor ARN, is a subscription ARN)
        let rows: Vec<(&str, String, bool, bool)> = vec![
            ("the monitor ARN form a create mints", minted(ANOMALY_MONITOR_RESOURCE), true, false),
            (
                "the subscription ARN form a create mints",
                minted(ANOMALY_SUBSCRIPTION_RESOURCE),
                false,
                true,
            ),
            (
                "a monitor ARN of another account",
                format!("arn:aws:ce::999999999999:{ANOMALY_MONITOR_RESOURCE}/other-account"),
                true,
                false,
            ),
            (
                "a monitor ARN in another partition",
                format!("arn:aws-us-gov:ce::{account}:{ANOMALY_MONITOR_RESOURCE}/gov"),
                true,
                false,
            ),
            (
                "a monitor ARN carrying a Region",
                format!("arn:aws:ce:eu-west-1:{account}:{ANOMALY_MONITOR_RESOURCE}/regional"),
                true,
                false,
            ),
            (
                "another of this service's resource kinds",
                format!("arn:aws:ce::{account}:costcategory/not-a-monitor"),
                false,
                false,
            ),
            (
                "another service's resource",
                format!("arn:aws:sns:us-east-1:{account}:not-a-monitor"),
                false,
                false,
            ),
            (
                "a monitor ARN with no id after its resource type",
                format!("arn:aws:ce::{account}:{ANOMALY_MONITOR_RESOURCE}"),
                false,
                false,
            ),
            (
                "a monitor ARN whose account id is not twelve digits",
                format!("arn:aws:ce::1234:{ANOMALY_MONITOR_RESOURCE}/short-account"),
                false,
                false,
            ),
            (
                "a monitor ARN in no ARN partition",
                format!("arn:azure:ce::{account}:{ANOMALY_MONITOR_RESOURCE}/other-cloud"),
                false,
                false,
            ),
            (
                "a bare resource id with no ARN around it",
                "00000000-0000-8000-8000-000000000000".to_string(),
                false,
                false,
            ),
            ("a value that is no ARN at all", "monitor-1".to_string(), false, false),
            ("the empty string", String::new(), false, false),
        ];

        for (case, value, monitor, subscription) in rows {
            assert_eq!(
                (
                    is_anomaly_monitor_arn(&value),
                    is_anomaly_subscription_arn(&value)
                ),
                (monitor, subscription),
                "case {case:?} ({value:?}): expected (monitor {monitor}, subscription \
                 {subscription}), got ({}, {})",
                is_anomaly_monitor_arn(&value),
                is_anomaly_subscription_arn(&value)
            );
        }
    }

    #[test]
    fn a_filter_is_admitted_only_when_every_reference_it_names_is_one() {
        let monitor = minted(ANOMALY_MONITOR_RESOURCE);
        let subscription = minted(ANOMALY_SUBSCRIPTION_RESOURCE);
        let malformed = "not-an-arn".to_string();

        // (case, the list, whether the list is admitted)
        let monitor_lists: Vec<(&str, Vec<String>, bool)> = vec![
            ("no reference at all", Vec::new(), true),
            ("one monitor ARN", vec![monitor.clone()], true),
            (
                "two monitor ARNs",
                vec![monitor.clone(), monitor.clone()],
                true,
            ),
            ("one malformed reference", vec![malformed.clone()], false),
            (
                "a malformed reference beside a monitor ARN",
                vec![monitor.clone(), malformed.clone()],
                false,
            ),
            (
                "a subscription ARN where a monitor ARN belongs",
                vec![subscription.clone()],
                false,
            ),
        ];
        for (case, list, admitted) in monitor_lists {
            let answered = validate_monitor_arn_references(&list);
            assert_eq!(
                answered.is_ok(),
                admitted,
                "case {case:?} ({list:?}): expected admitted={admitted}, got {answered:?}"
            );
            if !admitted {
                assert_eq!(
                    answered.err().unwrap_or_default(),
                    INVALID_MONITOR_ARN_REFUSAL,
                    "case {case:?}: the refusal carries Cost Explorer's own sentence"
                );
            }
        }

        // (case, the subscription list, the monitor reference, whether it is admitted)
        let subscription_filters: Vec<(&str, Vec<String>, Option<&str>, bool)> = vec![
            ("neither member", Vec::new(), None, true),
            (
                "a subscription ARN alone",
                vec![subscription.clone()],
                None,
                true,
            ),
            (
                "a subscription ARN and a monitor ARN",
                vec![subscription.clone()],
                Some(monitor.as_str()),
                true,
            ),
            (
                "a malformed subscription reference",
                vec![malformed.clone()],
                None,
                false,
            ),
            (
                "a malformed monitor reference",
                Vec::new(),
                Some(malformed.as_str()),
                false,
            ),
            (
                "a monitor ARN where a subscription ARN belongs",
                vec![monitor.clone()],
                None,
                false,
            ),
            ("an empty monitor reference", Vec::new(), Some(""), false),
        ];
        for (case, list, monitor_arn, admitted) in subscription_filters {
            let answered = validate_subscription_filter(&list, monitor_arn);
            assert_eq!(
                answered.is_ok(),
                admitted,
                "case {case:?} ({list:?}, {monitor_arn:?}): expected admitted={admitted}, got \
                 {answered:?}"
            );
            if !admitted {
                assert_eq!(
                    answered.err().unwrap_or_default(),
                    INVALID_SUBSCRIPTION_OR_MONITOR_ARN_REFUSAL,
                    "case {case:?}: the refusal carries Cost Explorer's own sentence"
                );
            }
        }
    }

    /// RULE: an operation whose own SUBJECT is one of these resources reads that one
    /// reference and names that member in the refusal, and a WRITE to a subscription reads
    /// both of its references under the one sentence naming both.
    ///
    /// The rows span each single-value member, a write naming both references, a write
    /// naming only the subscription, and the kinds of value that are no reference of the
    /// member's own resource kind.
    #[test]
    fn an_operations_own_reference_is_read_and_named_in_its_refusal() {
        let monitor = minted(ANOMALY_MONITOR_RESOURCE);
        let subscription = minted(ANOMALY_SUBSCRIPTION_RESOURCE);
        let malformed = "monitor-1".to_string();

        // (case, the value, the sentence refusing it as a monitor reference, the sentence
        // refusing it as a subscription reference) — `None` where the value IS a reference
        // of that kind.
        let singles: Vec<(&str, String, Option<&str>, Option<&str>)> = vec![
            ("the monitor ARN form a create mints", monitor.clone(), None,
             Some(INVALID_SUBSCRIPTION_ARN_REFUSAL)),
            ("the subscription ARN form a create mints", subscription.clone(),
             Some(INVALID_MONITOR_ARN_REFUSAL), None),
            ("a value that is no ARN at all", malformed.clone(),
             Some(INVALID_MONITOR_ARN_REFUSAL), Some(INVALID_SUBSCRIPTION_ARN_REFUSAL)),
            ("the empty string", String::new(),
             Some(INVALID_MONITOR_ARN_REFUSAL), Some(INVALID_SUBSCRIPTION_ARN_REFUSAL)),
        ];
        for (case, value, as_monitor, as_subscription) in singles {
            assert_eq!(
                validate_monitor_arn(&value).err().as_deref(),
                as_monitor,
                "case {case:?}: expected {as_monitor:?} as a monitor reference"
            );
            assert_eq!(
                validate_subscription_arn(&value).err().as_deref(),
                as_subscription,
                "case {case:?}: expected {as_subscription:?} as a subscription reference"
            );
        }

        // (case, the subscription reference, the monitors the write would store, admitted)
        type WriteRow<'a> = (&'a str, &'a str, Option<Vec<String>>, bool);
        let writes: Vec<WriteRow> = vec![
            ("both references well formed", &subscription, Some(vec![monitor.clone()]), true),
            ("no monitor list at all", &subscription, None, true),
            ("an empty monitor list", &subscription, Some(Vec::new()), true),
            ("the subscription reference malformed", &malformed, None, false),
            (
                "one monitor reference malformed",
                &subscription,
                Some(vec![monitor.clone(), malformed.clone()]),
                false,
            ),
            (
                "a subscription ARN where a monitor ARN belongs",
                &subscription,
                Some(vec![subscription.clone()]),
                false,
            ),
        ];
        for (case, subscription_arn, monitors, admitted) in writes {
            let answered = validate_subscription_references(subscription_arn, monitors.as_deref());
            assert_eq!(
                answered.is_ok(),
                admitted,
                "case {case:?}: expected admitted={admitted}, got {answered:?}"
            );
            if !admitted {
                assert_eq!(
                    answered.err().unwrap_or_default(),
                    INVALID_SUBSCRIPTION_OR_MONITOR_ARN_REFUSAL,
                    "case {case:?}: one sentence names both members"
                );
            }
        }
    }
}
