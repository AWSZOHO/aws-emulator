// SPDX-License-Identifier: CC0-1.0

//! Whether the ROLE an environment's monitor names may READ the alarm it names.
//!
//! `Monitor$AlarmRoleArn` is the "ARN of an Identity and Access Management (IAM) role for
//! AppConfig to monitor `AlarmArn`"
//! (`smithy_query(query="doc",shape="Monitor",member="AlarmRoleArn")`): AppConfig takes that
//! role on and READS the alarm through it, which is a `cloudwatch:DescribeAlarms` call
//! ([`DESCRIBE_ALARMS_ACTION`]) made under the role's own permissions. So a role that may be
//! assumed ([`super::unassumable_at`]) is only half of what the monitoring needs — the
//! permissions in force on it have to carry the read as well, and a monitor whose role does not
//! carry it is one AppConfig cannot watch at all, exactly like a monitor naming an alarm the
//! account holds none of.
//!
//! # Which read the grant has to cover
//!
//! An alarm that reports a state of its OWN is read at its own ARN
//! ([`AlarmRead::AtItsOwnArn`]), so a grant scoped to that ARN carries it. A COMPOSITE alarm
//! reports a state derived from the alarms its rule names, which the monitor does not name and
//! AppConfig therefore cannot address the read by: that read is made across the account's
//! alarms rather than at one ARN ([`AlarmRead::AcrossEveryAlarm`]), and only a grant written
//! over every resource covers it. That is the same resource a client is told to grant
//! `cloudwatch:DescribeAlarms` on for work over composite alarms, whose state cannot be
//! established from one alarm's record.
//!
//! # What grounds withholding the read
//!
//! Only what the account's IAM STATED about the role. A role this store holds nothing under,
//! an attachment whose document this account does not hold and documents this emulator cannot
//! read establish nothing, so they withhold nothing — the deliberate non-refusal
//! [`::service_common::iam_role::role_withholds_action`] takes of an unanswerable question,
//! and the one [`super`] already takes of a role the IAM store does not hold. Documents that
//! say nothing about [`DESCRIBE_ALARMS_ACTION`] at all are the same kind of silence: the
//! permissions of a monitor role are routinely provisioned out of band, so a role carrying no
//! statement about the read is not a role the account said may not make it. What IS such a
//! statement is a grant of that action scoped to OTHER resources — there the account stated
//! which alarms the role may read, and this alarm is not among them — and an explicit `Deny`,
//! which refuses the read outright.
//!
//! The rule itself is IAM's, not this service's, so the documents are decided by the ONE
//! shared evaluator ([`::service_common::iam_authorization`]) rather than by a second reading
//! of the policy grammar here.

use super::*;

/// The IAM action the read AppConfig makes of a monitored alarm performs.
///
/// `DescribeAlarms` is CloudWatch's own read of an alarm's state, and the action an AppConfig
/// monitor role's permissions policy carries for the alarms it is to monitor.
pub const DESCRIBE_ALARMS_ACTION: &str = "cloudwatch:DescribeAlarms";

/// The resource an UNSCOPED read names: every resource there is, which only a grant written
/// over every resource covers.
const EVERY_ALARM: &str = "*";

/// The most documents in force on one monitor role this reads.
///
/// A role carrying more than this is one nothing is established about, the same way an
/// attachment whose document the account does not hold is: an unread document might carry the
/// grant. Well above the ten managed policies IAM allows a role and the inline policies one
/// realistically carries beside them.
const MAX_ROLE_DOCUMENTS: usize = 64;

/// Which read of a monitored alarm AppConfig makes, which is what the monitor role's
/// permissions have to cover.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlarmRead {
    /// An alarm reporting a state of its own, read at its own ARN.
    AtItsOwnArn,
    /// A composite alarm, whose state is derived from the alarms its rule names: read across
    /// the account's alarms rather than at one ARN. See the module docs.
    AcrossEveryAlarm,
}

/// Whether the permissions `documents` state do NOT carry the read `read` makes of the alarm
/// `alarm_arn`.
///
/// `false` — withhold nothing — for everything that is not a statement about the read: see the
/// module docs.
pub fn withholds_alarm_read(
    documents: &[::service_common::iam_authorization::PreparedDocument],
    alarm_arn: &str,
    read: AlarmRead,
) -> bool {
    use ::service_common::iam_authorization::{
        identity_decision_prepared, identity_may_allow_action, Decision, Request,
    };

    let resource = match read {
        AlarmRead::AtItsOwnArn => alarm_arn,
        AlarmRead::AcrossEveryAlarm => EVERY_ALARM,
    };
    let request = Request::new(DESCRIBE_ALARMS_ACTION, resource, &[]);
    match identity_decision_prepared(documents, &request) {
        Decision::Allowed => false,
        Decision::Denied => true,
        Decision::NotStated => identity_may_allow_action(documents, DESCRIBE_ALARMS_ACTION),
    }
}

/// The identity-based policy documents in force on the role `role_arn` names: its inline role
/// policies plus the documents of the customer-managed policies attached to it.
///
/// Called with the IAM guard held, and it CLONES what it reads, so the deciding walk holds no
/// IAM guard.
///
/// `None` when nothing can be SHOWN about the role's permissions — the store holds no such
/// role, one of its attachments is an AWS-managed policy whose document this account does not
/// hold, or it carries more documents than [`MAX_ROLE_DOCUMENTS`].
///
/// The same IAM-STORE LOOKUP lives in Amazon EventBridge's `state::role_documents` and in the
/// other services that read a caller-supplied role's permissions from the records themselves,
/// for the reason those record: lifting it beside the shared evaluator would make
/// `services/common` depend on the IAM SERVICE crate, which is a change to every service
/// rather than to this one. What is NOT duplicated is the rule — the evaluation is
/// [`::service_common::iam_authorization`], called from [`withholds_alarm_read`].
pub fn role_documents(store: &IamState, role_arn: &str) -> Option<Vec<String>> {
    let role = store.roles.values().find(|role| role.arn == role_arn)?;
    let role_key = iam::name_key(&role.role_name);
    let mut documents: Vec<String> = store
        .role_inline_policies
        .get(&role_key)
        .into_iter()
        .flat_map(|policies| policies.values())
        .map(|policy| policy.policy_document.clone())
        .collect();
    for arn in store
        .role_attached_policies
        .get(&role_key)
        .into_iter()
        .flatten()
    {
        match default_policy_document(store, arn) {
            Some(document) => documents.push(document),
            // An AWS-managed policy might be the one that carries the grant, and this account
            // cannot read it: nothing can be shown about this role. Which ARNs those are is
            // IAM's OWN reading, called rather than re-derived.
            None if iam::is_aws_managed_policy_arn(arn) => return None,
            None => {}
        }
    }
    // More documents than this reads: an unread one might carry the grant.
    if documents.len() > MAX_ROLE_DOCUMENTS {
        return None;
    }
    Some(documents)
}

/// The document of the version in force on the managed policy `arn` names, or `None` when the
/// account holds no such policy or no document for that version.
///
/// Which version is in force is IAM's own reading of its record
/// (`ManagedPolicy::default_version_id`), so a policy whose default version a
/// `SetDefaultPolicyVersion` moved is read at the version it moved it to.
fn default_policy_document(store: &IamState, arn: &str) -> Option<String> {
    let managed = store.policy_by_arn(arn)?;
    managed
        .versions
        .get(managed.default_version_id())
        .and_then(|version| version.document.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One alarm ARN of the account every row below is written about.
    fn alarm(name: &str) -> String {
        format!("arn:aws:cloudwatch:us-east-1:111122223333:alarm:{name}")
    }

    /// One identity policy document granting `action` on `resource`.
    fn grant(action: &str, resource: &str) -> String {
        format!(
            r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":"{action}",
               "Resource":{resource}}}]}}"#
        )
    }

    /// RULE: a monitor role carries the read AppConfig makes of its alarm only where the
    /// permissions in force on it cover that read — the alarm's own ARN for an alarm that
    /// reports its own state, and every alarm for a composite one — while documents stating
    /// nothing about the read establish nothing and withhold nothing.
    #[test]
    fn a_grant_has_to_cover_the_read_appconfig_makes_of_the_alarm() {
        let watched = alarm("watched");
        let elsewhere = alarm("elsewhere");
        let unnamed = alarm("unnamed");
        let scoped = grant(
            DESCRIBE_ALARMS_ACTION,
            &format!("[\"{watched}\",\"{elsewhere}\"]"),
        );
        let unscoped = grant(DESCRIBE_ALARMS_ACTION, "\"*\"");
        let other_action = grant("cloudwatch:PutMetricData", "\"*\"");
        let deny = format!(
            r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Deny",
               "Action":"{DESCRIBE_ALARMS_ACTION}","Resource":"*"}}]}}"#
        );
        let rows: [(&str, Vec<String>, &str, AlarmRead, bool); 9] = [
            (
                "no document at all",
                Vec::new(),
                watched.as_str(),
                AlarmRead::AtItsOwnArn,
                false,
            ),
            (
                "a grant of another action only",
                vec![other_action.clone()],
                watched.as_str(),
                AlarmRead::AtItsOwnArn,
                false,
            ),
            (
                "a grant scoped to this very alarm",
                vec![scoped.clone()],
                watched.as_str(),
                AlarmRead::AtItsOwnArn,
                false,
            ),
            (
                "a grant scoped to other alarms",
                vec![scoped.clone()],
                unnamed.as_str(),
                AlarmRead::AtItsOwnArn,
                true,
            ),
            (
                "a grant over every resource",
                vec![unscoped.clone()],
                unnamed.as_str(),
                AlarmRead::AtItsOwnArn,
                false,
            ),
            (
                "a composite alarm under a grant scoped to its own ARN",
                vec![scoped.clone()],
                watched.as_str(),
                AlarmRead::AcrossEveryAlarm,
                true,
            ),
            (
                "a composite alarm under a grant over every resource",
                vec![unscoped.clone()],
                watched.as_str(),
                AlarmRead::AcrossEveryAlarm,
                false,
            ),
            (
                "a composite alarm under no document at all",
                Vec::new(),
                watched.as_str(),
                AlarmRead::AcrossEveryAlarm,
                false,
            ),
            (
                "an explicit deny of the read",
                vec![unscoped.clone(), deny.clone()],
                watched.as_str(),
                AlarmRead::AtItsOwnArn,
                true,
            ),
        ];
        for (case, documents, alarm_arn, read, expected) in rows {
            let prepared = ::service_common::iam_authorization::prepare_documents(&documents);
            let actual = withholds_alarm_read(&prepared, alarm_arn, read);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the read withheld={expected}, got {actual}"
            );
        }
    }
}
