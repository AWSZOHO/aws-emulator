// SPDX-License-Identifier: CC0-1.0

//! The access-log delivery settings an environment is created with, and the CloudWatch
//! Logs log groups its CloudWatch deliveries write to.
//!
//! Every group named here is vended the same way, for the same reason: the reported
//! delivery settings carry a `LogGroupArn` that no request member names, so the group
//! belongs to this service and is created when a delivery to it is turned on.
//!
//! An environment of a Gen 3 app created delivering its web access logs to CloudWatch
//! Logs ([`delivers_access_logs_to_cloud_watch_logs`]) delivers them to a group that is
//! the SERVICE's rather than the caller's: no modelled member names one —
//! `CloudWatchLogsDeliveryConfigRequest` carries a status and a sampling rate only, while
//! the reported `CloudWatchLogsDeliveryConfig` carries a `LogGroupArn`
//! (`smithy_query shape=CloudWatchLogsDeliveryConfigRequest,CloudWatchLogsDeliveryConfig`)
//! — so the group is CREATED when the environment that delivers to it is created, and the
//! environment reports the ARN of the group that now exists. That is what lets a client
//! which provisioned an environment find the group through CloudWatch Logs' own reads and
//! then set a retention, a metric filter or a subscription filter on it.
//!
//! The group is created in the store CloudWatch Logs' OWN readers answer from, through
//! that service's own record type, so the group an environment names and the group
//! `DescribeLogGroups` reports cannot disagree. It is not created over `CreateLogGroup`:
//! the group is one this service vends, and the write is made as Amplify rather than as
//! the caller.
//!
//! A group the account ALREADY holds under that name is left exactly as it is — its
//! retention, its tags and the events in it belong to the account — and its ARN is what
//! the environment reports.
//!
//! LOCK ORDER: this service's own store first and CloudWatch Logs' second, which is the
//! order every writer here takes them in; nothing in CloudWatch Logs reaches this
//! service's store, so the reverse order is unreachable.

use ::service_com_amazonaws_cloudwatchlogs_logs_20140328::state as logs;

use crate::ops::types::{AccessLogConfig, CloudWatchLogsDeliveryConfig, S3DeliveryConfig};

/// `CloudWatchLogsDeliveryStatus`'s value for delivery that is on
/// (`smithy_query shape=CloudWatchLogsDeliveryStatus`).
pub const CLOUD_WATCH_LOGS_DELIVERY_ENABLED: &str = "ENABLED";

/// `CloudWatchLogsDeliveryStatus`'s and `S3DeliveryStatus`'s value for delivery that is
/// off (`smithy_query shape=CloudWatchLogsDeliveryStatus,S3DeliveryStatus`, whose value
/// sets are the same two).
pub const ACCESS_LOG_DELIVERY_DISABLED: &str = "DISABLED";

/// The percentage of requests the CloudWatch Logs access-log delivery of an environment
/// this service creates logs (`CloudWatchLogsDeliveryConfig$SamplingRate`: "The
/// percentage of requests to log").
///
/// Recorded behavior: no member of a create request states a sampling rate, so an
/// environment is created with the one Amplify gives it, and that is the rate a read of
/// a freshly created environment reports. `UpdateEnvironment` is what states another.
pub const DEFAULT_ACCESS_LOG_SAMPLING_RATE: i32 = 5;

/// The percentage of requests a delivery that is off logs: none of them.
pub const DISABLED_ACCESS_LOG_SAMPLING_RATE: i32 = 0;

/// How long the access-log group of an environment keeps what is delivered to it, which
/// is the `retentionInDays` CloudWatch Logs then reports for that group.
///
/// Recorded behavior: nothing in this service's model configures the retention of the
/// group it vends, so the group is created with the retention Amplify gives it. One of
/// the retentions a log group can be set to
/// (`service_com_amazonaws_cloudwatchlogs_logs_20140328::state::RETENTION_IN_DAYS_VALUES`),
/// so `PutRetentionPolicy` could have set the same value on the group.
pub const ACCESS_LOG_RETENTION_IN_DAYS: i32 = 7;

/// Whether an environment of `environment_type` is CREATED delivering its access logs to
/// CloudWatch Logs — and so with a log group provisioned for it.
///
/// Recorded behavior: an app's production environment is, and no other environment is.
/// Nothing a create request carries states the delivery (neither
/// `DefaultEnvironmentConfiguration` nor `CreateEnvironment`'s `Web` has a member for
/// it, `smithy_query shape=DefaultEnvironmentConfiguration,EnvironmentWebConfigRequest`),
/// so what an environment is created with follows from the environment itself;
/// `UpdateEnvironment`'s `Web.AccessLogConfig` is what states another delivery for any
/// environment afterwards.
pub fn delivers_access_logs_to_cloud_watch_logs(environment_type: &str) -> bool {
    environment_type == super::APP_ENVIRONMENT_TYPE_PRODUCTION
}

/// The name of the log group the environment `environment_name` of the app `app_name`
/// delivers its access logs to.
///
/// Named for the service, the app, the environment and the log stream it carries, which
/// is the layout of the log group names AWS services vend (`/aws/<service>/...`). Every
/// character is one `LogGroupName` admits
/// (`service_common::cloudwatch_logs::is_log_group_name`): the fixed segments are
/// letters and separators, and both names are held to
/// [`crate::state::is_arn_safe_name`] before a resource is created under them. The
/// longest such name is the two `@length(max: 40)` names plus those segments, well
/// inside the 512 characters CloudWatch Logs holds.
pub fn access_log_group_name(app_name: &str, environment_name: &str) -> String {
    vended_log_group_name(app_name, environment_name, "access-logs")
}

/// The name of the log group the environment `environment_name` of the app `app_name`
/// delivers its AWS WAF logs to.
///
/// Vended for the same reason an access-log group is: `WafCloudWatchLogsDeliveryConfig`
/// reports a `LogGroupArn` that no request member names
/// (`smithy_query shape=WafCloudWatchLogsDeliveryConfigRequest,WafCloudWatchLogsDeliveryConfig`),
/// so the group is this service's and is created when a delivery to it is turned on.
pub fn waf_log_group_name(app_name: &str, environment_name: &str) -> String {
    vended_log_group_name(app_name, environment_name, "waf-logs")
}

/// The name of the log group the environment `environment_name` of the app `app_name`
/// delivers its backend database logs to — vended as [`waf_log_group_name`] is.
pub fn database_log_group_name(app_name: &str, environment_name: &str) -> String {
    vended_log_group_name(app_name, environment_name, "database-logs")
}

/// The name of the group an environment's `logs` delivery writes to: the layout every
/// group this service vends is named by, as [`access_log_group_name`] describes.
fn vended_log_group_name(app_name: &str, environment_name: &str, logs: &str) -> String {
    format!(
        "/aws/{}/{app_name}/{environment_name}/{logs}",
        super::ARN_SERVICE
    )
}

/// The access-log settings an environment of `app_name` named `environment_name`, of
/// `environment_type`, is created with — having provisioned in `region` the CloudWatch
/// Logs group its CloudWatch delivery writes to, for an environment created delivering
/// to one ([`delivers_access_logs_to_cloud_watch_logs`]).
///
/// The reported `LogGroupArn` names the group that now EXISTS in the CloudWatch Logs
/// store: an engine carrying no such store, or a store with no room for another group,
/// gets no group, and then the environment names none rather than naming an ARN that
/// resolves to nothing. An environment created delivering nothing names none either —
/// there is no group to name until a delivery is enabled for it.
///
/// LOCK ORDER: as the module doc says — this takes CloudWatch Logs' store lock, which a
/// caller holding this service's own guard may do.
pub fn provisioned_access_log_config<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    app_name: &str,
    environment_name: &str,
    environment_type: &str,
) -> AccessLogConfig {
    let delivers = delivers_access_logs_to_cloud_watch_logs(environment_type);
    let log_group_arn = delivers.then(|| {
        provisioned_log_group_arn(
            engine,
            region,
            &access_log_group_name(app_name, environment_name),
        )
    });
    AccessLogConfig {
        cloud_watch_logs_config: Some(CloudWatchLogsDeliveryConfig {
            status: if delivers {
                CLOUD_WATCH_LOGS_DELIVERY_ENABLED
            } else {
                ACCESS_LOG_DELIVERY_DISABLED
            }
            .to_string(),
            sampling_rate: Some(if delivers {
                DEFAULT_ACCESS_LOG_SAMPLING_RATE
            } else {
                DISABLED_ACCESS_LOG_SAMPLING_RATE
            }),
            log_group_arn: log_group_arn.flatten(),
        }),
        // "The Amazon S3 delivery settings": an environment is created delivering to no
        // bucket — no member of a create request names one, and `UpdateEnvironment` is
        // what names one afterwards — so the delivery it is created with is off and logs
        // none of its requests.
        s3_config: Some(S3DeliveryConfig {
            status: ACCESS_LOG_DELIVERY_DISABLED.to_string(),
            sampling_rate: Some(DISABLED_ACCESS_LOG_SAMPLING_RATE),
            bucket_arn: None,
        }),
    }
}

/// The ARN of the log group `name` in `region`, created in the CloudWatch Logs store if
/// the account does not hold it yet.
///
/// The generic body is this one downcast, so the work below is compiled once however
/// many operations provision a group.
pub fn provisioned_log_group_arn<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    name: &str,
) -> Option<String> {
    let state = logs::service_state(engine)?;
    log_group_arn_in(&state, region, name)
}

/// The ARN of the log group `name` holds in `store`, creating that group when the
/// account does not hold it yet.
fn log_group_arn_in(
    state: &::engine::ServiceState<logs::ComAmazonawsCloudwatchlogsLogs20140328State>,
    region: &str,
    name: &str,
) -> Option<String> {
    let mut store = state.lock();
    if let Some(held) = store.log_groups.get(name) {
        // A group the account already holds is the one the environment delivers to,
        // exactly as it stands.
        return Some(held.log_group_arn.clone());
    }
    // The owning store is bounded, and a group it has no room for is not created: the
    // environment then reports no group rather than one no reader can find.
    if store.log_groups.len() >= logs::MAX_LOG_GROUPS {
        ::tracing::warn!(
            log_group = %name,
            "the CloudWatch Logs store is at capacity; no access-log group was created"
        );
        return None;
    }
    let group = logs::LogGroupRecord {
        retention_in_days: Some(ACCESS_LOG_RETENTION_IN_DAYS),
        ..logs::LogGroupRecord::new(region, name, logs::now_ms())
    };
    let log_group_arn = group.log_group_arn.clone();
    store.log_groups.insert(name.to_string(), group);
    Some(log_group_arn)
}
