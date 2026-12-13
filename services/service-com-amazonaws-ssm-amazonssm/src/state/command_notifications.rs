// SPDX-License-Identifier: CC0-1.0

//! The NOTIFICATION CONFIGURATION Run Command publishes command status changes with:
//! "configurations for sending notifications"
//! (`smithy_query(query="shape",shape="NotificationConfig")`), and what a write that states one
//! has to carry for those notifications to be publishable at all.
//!
//! The structure is stated in two places — on a send ("configurations for sending notifications
//! about command status changes", `SendCommandRequest$NotificationConfig`) and inside a
//! maintenance-window task's `RUN_COMMAND` parameters ("configurations for sending notifications
//! about command status changes on a per-managed node basis",
//! `MaintenanceWindowRunCommandParameters$NotificationConfig`) — so the one reading of it lives
//! here and both writes read it the same way:
//!
//! * A configuration CONFIGURES notifications when it names the topic to publish to, asks for
//!   events to be notified of, or names the type of notification wanted
//!   ([`configures_notifications`]); one that states none of the three asks for nothing, so a
//!   write carrying it is a write that configured no notification.
//! * A configuration that DOES configure notifications needs every member the publishing takes.
//!   A member that is missing is refused in the one sentence this service words such a
//!   configuration in ([`required_to_enable_notification_message`]), which names the member and
//!   nothing else of the request: the topic the notifications go to
//!   ([`NOTIFICATION_ARN_MEMBER`]) and the role the notifications are published with
//!   ([`SERVICE_ROLE_ARN_MEMBER`]) are each stated beside the configuration, and a write whose
//!   configuration asks for notifications without the member the publishing needs is refused
//!   for the member that is missing
//!   ([`super::maintenance_window_task_parameters::notification_role_violation`]).

use crate::ops::types::NotificationConfig;

/// The member a configuration names the topic its notifications are published TO in, as the
/// model spells it: "an Amazon Resource Name (ARN) for an Amazon Simple Notification Service
/// (Amazon SNS) topic. Run Command pushes notifications about command status changes to this
/// topic" (`NotificationConfig$NotificationArn`).
pub const NOTIFICATION_ARN_MEMBER: &str = "NotificationArn";

/// The member a configuration names the role its notifications are published BY in, as the
/// model spells it: "the ARN of the Identity and Access Management (IAM) service role to use to
/// publish Amazon Simple Notification Service (Amazon SNS) notifications for Run Command
/// commands" (`SendCommandRequest$ServiceRoleArn`), which a maintenance-window task states in
/// the `RUN_COMMAND` parameters its dispatch sends the command with
/// (`MaintenanceWindowRunCommandParameters$ServiceRoleArn`).
pub const SERVICE_ROLE_ARN_MEMBER: &str = "ServiceRoleArn";

/// Whether `config` CONFIGURES notifications at all: whether it names the topic to publish to,
/// asks for events to be notified of, or names the type of notification wanted.
///
/// A member a request set to nothing is read the way an omitted one is
/// ([`super::non_empty`]), so a structure stating only empty members asks for nothing — and
/// neither does an empty one, which is what an SDK sends for a block the caller filled in no
/// member of.
#[must_use]
pub fn configures_notifications(config: &NotificationConfig) -> bool {
    super::non_empty(config.notification_arn.as_deref()).is_some()
        || config
            .notification_events
            .as_deref()
            .is_some_and(|events| !events.is_empty())
        || super::non_empty(config.notification_type.as_deref()).is_some()
}

/// How Run Command words a notification configuration that asks for notifications without
/// carrying a member the publishing needs: fixed text naming the member the configuration needs
/// to enable what it asked for, with nothing else of the request in it.
///
/// The one sentence the service answers for this error class, whichever member is missing — the
/// topic a send has to name ([`NOTIFICATION_ARN_MEMBER`]) or the role a maintenance-window
/// task's Run Command parameters have to name ([`SERVICE_ROLE_ARN_MEMBER`]) — so the member is
/// its only variable part.
#[must_use]
pub fn required_to_enable_notification_message(member: &str) -> String {
    format!("{member} is a required parameter to enable notification.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_configuration_asks_for_notifications_through_any_of_its_three_members() {
        // (case, the configuration, whether it configures notifications)
        let rows: Vec<(&str, NotificationConfig, bool)> = vec![
            (
                "a topic alone",
                NotificationConfig {
                    notification_arn: Some(
                        "arn:aws:sns:us-west-2:123456789012:command-status".to_string(),
                    ),
                    ..NotificationConfig::default()
                },
                true,
            ),
            (
                "events alone",
                NotificationConfig {
                    notification_events: Some(vec!["All".to_string()]),
                    ..NotificationConfig::default()
                },
                true,
            ),
            (
                "a notification type alone",
                NotificationConfig {
                    notification_type: Some("Command".to_string()),
                    ..NotificationConfig::default()
                },
                true,
            ),
            (
                "nothing at all",
                NotificationConfig::default(),
                false,
            ),
            (
                "every member set to nothing",
                NotificationConfig {
                    notification_arn: Some(String::new()),
                    notification_events: Some(Vec::new()),
                    notification_type: Some(String::new()),
                },
                false,
            ),
        ];
        for (case, config, configures) in rows {
            assert_eq!(
                configures_notifications(&config),
                configures,
                "case {case:?}: expected configures_notifications to be {configures}, got \
                 {config:?}"
            );
        }
    }

    #[test]
    fn the_missing_member_refusal_names_the_member_and_nothing_else() {
        for member in [NOTIFICATION_ARN_MEMBER, SERVICE_ROLE_ARN_MEMBER] {
            assert_eq!(
                required_to_enable_notification_message(member),
                format!("{member} is a required parameter to enable notification."),
                "case {member:?}: expected the sentence the service words a notification \
                 configuration missing a member in"
            );
        }
    }
}
