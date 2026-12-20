// SPDX-License-Identifier: CC0-1.0

//! What an `UpdateEnvironment` request changes about a stored environment.
//!
//! `UpdateEnvironment` is a PATCH of the environment
//! (`smithy_query query="operation" operation="UpdateEnvironment"` -> `PATCH
//! /apps/{AppName}/environments/{EnvironmentName}`): every member the request names
//! replaces the value in force, and every member it leaves out keeps it ("If you omit a
//! member, that setting is unchanged.", `smithy_query shape=EnvironmentUpdateBackendRequest`).
//! The merge is written HERE rather than in the handler so the record a write leaves
//! behind and the record a read projects cannot disagree about one request value.
//!
//! The CloudWatch Logs groups a delivery this update turns on writes to are vended by
//! [`super::access_log_delivery`]; a merge here is handed the ARN of the group that now
//! exists, so a reported `LogGroupArn` always names a group CloudWatch Logs itself holds.

use super::access_log_delivery::CLOUD_WATCH_LOGS_DELIVERY_ENABLED;
use crate::ops::types::{
    AccessLogConfig, AccessLogConfigRequest, CloudWatchLogsDeliveryConfig,
    CloudWatchLogsDeliveryConfigRequest, DatabaseConfig, DatabaseLogConfig,
    DatabaseLogConfigRequest, EnvironmentBackend, EnvironmentGitSource,
    EnvironmentNetworkConfig, EnvironmentSourceConfig, EnvironmentUpdateBackendRequest,
    EnvironmentUpdateNetworkConfigRequest, EnvironmentUpdateSourceConfigRequest,
    EnvironmentUpdateWebConfigRequest, EnvironmentWebConfig, S3DeliveryConfig,
    S3DeliveryConfigRequest, WafCloudWatchLogsDeliveryConfig, WafLogConfig, WafLogConfigRequest,
    WafS3DeliveryConfig,
};

/// The status value a delivery that is ON carries, which every delivery status enum of
/// this service shares
/// (`smithy_query shape=CloudWatchLogsDeliveryStatus,S3DeliveryStatus,WafCloudWatchLogsDeliveryStatus,WafS3DeliveryStatus`,
/// whose value sets are the same two).
const DELIVERY_ENABLED: &str = CLOUD_WATCH_LOGS_DELIVERY_ENABLED;

/// The `Auth` document that resets an environment's backend authentication settings to
/// the defaults: "Specify an empty JSON object ({}) to reset the settings to the
/// defaults." (`smithy_query shape=EnvironmentUpdateBackendRequest`, member `Auth`).
/// The defaults are what an environment created without `Auth` holds, which is no stored
/// document at all, so a reset clears the member.
const AUTH_RESET_DOCUMENT: &str = "{}";

/// The environment source an update applies: the branches the request names, or NO
/// source for the union's `NoSource` member ("Removes the configured source
/// repository.", `smithy_query shape=EnvironmentUpdateSourceConfigRequest`, member
/// `NoSource`).
pub fn updated_environment_source(
    request: &EnvironmentUpdateSourceConfigRequest,
) -> Option<EnvironmentSourceConfig> {
    match request {
        EnvironmentUpdateSourceConfigRequest::GitSource(source) => {
            Some(EnvironmentSourceConfig::GitSource(EnvironmentGitSource {
                branch_match_patterns: source.branch_match_patterns.clone(),
                deployment_trigger_events: source.deployment_trigger_events.clone(),
            }))
        }
        EnvironmentUpdateSourceConfigRequest::NoSource(_) => None,
    }
}

/// Whether `request` turns the environment's CloudWatch Logs ACCESS-log delivery on, and
/// so needs the group this service vends for it to exist.
pub fn enables_access_log_delivery(request: Option<&EnvironmentUpdateWebConfigRequest>) -> bool {
    request
        .and_then(|web| web.access_log_config.as_ref())
        .and_then(|logs| logs.cloud_watch_logs_config.as_ref())
        .is_some_and(|delivery| delivery.status == DELIVERY_ENABLED)
}

/// Whether `request` turns an AWS WAF log delivery to CloudWatch Logs on.
pub fn enables_waf_log_delivery(request: Option<&Vec<WafLogConfigRequest>>) -> bool {
    request.is_some_and(|configs| {
        configs.iter().any(|config| {
            config
                .cloud_watch_logs_config
                .as_ref()
                .is_some_and(|delivery| delivery.status == DELIVERY_ENABLED)
        })
    })
}

/// Whether `request` turns the backend's database-log delivery to CloudWatch Logs on.
pub fn enables_database_log_delivery(request: Option<&EnvironmentUpdateBackendRequest>) -> bool {
    request
        .and_then(|backend| backend.database_log_config.as_ref())
        .and_then(|logs| logs.cloud_watch_logs_config.as_ref())
        .is_some_and(|delivery| delivery.status == DELIVERY_ENABLED)
}

/// Apply `request` to the web hosting settings in force, naming `log_group_arn` as the
/// group an access-log delivery this update turns on writes to.
pub fn merge_environment_web(
    web: &mut EnvironmentWebConfig,
    request: &EnvironmentUpdateWebConfigRequest,
    log_group_arn: Option<String>,
) {
    if let Some(access_log_config) = request.access_log_config.as_ref() {
        web.access_log_config = Some(merged_access_log_config(
            web.access_log_config.as_ref(),
            access_log_config,
            log_group_arn,
        ));
    }
    if let Some(alias_config) = request.environment_alias_config.as_ref() {
        web.environment_alias_config = Some(alias_config.clone());
    }
    if let Some(skew_protection_config) = request.skew_protection_config.as_ref() {
        web.skew_protection_config = Some(skew_protection_config.clone());
    }
}

/// The access-log settings `request` leaves in force, given the ones `held` carries.
///
/// A destination the request does not name is left exactly as it stands: the request
/// states the destinations it changes, not the whole set.
fn merged_access_log_config(
    held: Option<&AccessLogConfig>,
    request: &AccessLogConfigRequest,
    log_group_arn: Option<String>,
) -> AccessLogConfig {
    AccessLogConfig {
        cloud_watch_logs_config: match request.cloud_watch_logs_config.as_ref() {
            Some(delivery) => Some(merged_cloud_watch_delivery(
                held.and_then(|held| held.cloud_watch_logs_config.as_ref()),
                delivery,
                log_group_arn,
            )),
            None => held.and_then(|held| held.cloud_watch_logs_config.clone()),
        },
        s3_config: match request.s3_config.as_ref() {
            Some(delivery) => Some(merged_s3_delivery(
                held.and_then(|held| held.s3_config.as_ref()),
                delivery,
            )),
            None => held.and_then(|held| held.s3_config.clone()),
        },
    }
}

/// The CloudWatch Logs delivery `request` leaves in force: the status it states, the
/// sampling rate it states or the one in force, and the group the delivery writes to —
/// the one already in force, or `log_group_arn` for a delivery that has none yet.
fn merged_cloud_watch_delivery(
    held: Option<&CloudWatchLogsDeliveryConfig>,
    request: &CloudWatchLogsDeliveryConfigRequest,
    log_group_arn: Option<String>,
) -> CloudWatchLogsDeliveryConfig {
    CloudWatchLogsDeliveryConfig {
        status: request.status.clone(),
        sampling_rate: request
            .sampling_rate
            .or_else(|| held.and_then(|held| held.sampling_rate)),
        log_group_arn: held
            .and_then(|held| held.log_group_arn.clone())
            .or(log_group_arn),
    }
}

/// The Amazon S3 delivery `request` leaves in force: the status it states, and the
/// sampling rate and bucket it states or the ones in force ("If you specify a different
/// bucket while S3 delivery is enabled, delivery moves to that bucket.",
/// `smithy_query shape=S3DeliveryConfigRequest`, member `BucketArn`).
fn merged_s3_delivery(
    held: Option<&S3DeliveryConfig>,
    request: &S3DeliveryConfigRequest,
) -> S3DeliveryConfig {
    S3DeliveryConfig {
        status: request.status.clone(),
        sampling_rate: request
            .sampling_rate
            .or_else(|| held.and_then(|held| held.sampling_rate)),
        bucket_arn: request
            .bucket_arn
            .clone()
            .or_else(|| held.and_then(|held| held.bucket_arn.clone())),
    }
}

/// The AWS WAF log settings `request` leaves in force, given the ones `held` carries.
///
/// `WafLogConfigs` is `@length(min: 1, max: 1)` on both sides
/// (`smithy_query query="operation" operation="UpdateEnvironment"`), so the request
/// carries the environment's one configuration and each destination it names is merged
/// into the one in force.
pub fn updated_waf_log_configs(
    request: &[WafLogConfigRequest],
    held: &[WafLogConfig],
    log_group_arn: Option<String>,
) -> Vec<WafLogConfig> {
    request
        .iter()
        .enumerate()
        .map(|(index, config)| {
            let held = held.get(index);
            WafLogConfig {
                cloud_watch_logs_config: match config.cloud_watch_logs_config.as_ref() {
                    Some(delivery) => {
                        let held = held.and_then(|held| held.cloud_watch_logs_config.as_ref());
                        Some(WafCloudWatchLogsDeliveryConfig {
                            status: delivery.status.clone(),
                            sampling_rate: delivery
                                .sampling_rate
                                .or_else(|| held.and_then(|held| held.sampling_rate)),
                            scope: delivery
                                .scope
                                .clone()
                                .or_else(|| held.and_then(|held| held.scope.clone())),
                            log_group_arn: held
                                .and_then(|held| held.log_group_arn.clone())
                                .or_else(|| log_group_arn.clone()),
                        })
                    }
                    None => held.and_then(|held| held.cloud_watch_logs_config.clone()),
                },
                s3_config: match config.s3_config.as_ref() {
                    Some(delivery) => {
                        let held = held.and_then(|held| held.s3_config.as_ref());
                        Some(WafS3DeliveryConfig {
                            status: delivery.status.clone(),
                            sampling_rate: delivery
                                .sampling_rate
                                .or_else(|| held.and_then(|held| held.sampling_rate)),
                            scope: delivery
                                .scope
                                .clone()
                                .or_else(|| held.and_then(|held| held.scope.clone())),
                            bucket_arn: delivery
                                .bucket_arn
                                .clone()
                                .or_else(|| held.and_then(|held| held.bucket_arn.clone())),
                        })
                    }
                    None => held.and_then(|held| held.s3_config.clone()),
                },
            }
        })
        .collect()
}

/// Apply `request` to the backend settings in force, naming `log_group_arn` as the group
/// a database-log delivery this update turns on writes to.
pub fn merge_environment_backend(
    backend: &mut EnvironmentBackend,
    request: &EnvironmentUpdateBackendRequest,
    log_group_arn: Option<String>,
) {
    if let Some(auth) = request.auth.as_ref() {
        // An empty JSON object resets the settings to the defaults, which is the state an
        // environment created without `Auth` is in: no stored document.
        backend.auth = (auth.trim() != AUTH_RESET_DOCUMENT).then(|| auth.clone());
    }
    // "If you specify this, it replaces the stored settings, so a member that you omit
    // uses the plan's default." (`smithy_query shape=EnvironmentUpdateBackendRequest`,
    // member `Database`) — a member this request omits is reported as absent, which is
    // what "the plan's default" is here.
    if let Some(database) = request.database.as_ref() {
        backend.database = Some(DatabaseConfig {
            max_backend_capacity_units: database.max_backend_capacity_units,
            backup_retention_days: database.backup_retention_days,
        });
    }
    if let Some(database_log_config) = request.database_log_config.as_ref() {
        backend.database_log_config = Some(merged_database_log_config(
            backend.database_log_config.as_ref(),
            database_log_config,
            log_group_arn,
        ));
    }
}

/// The database-log settings `request` leaves in force, merged per destination exactly as
/// an environment's access-log settings are.
fn merged_database_log_config(
    held: Option<&DatabaseLogConfig>,
    request: &DatabaseLogConfigRequest,
    log_group_arn: Option<String>,
) -> DatabaseLogConfig {
    DatabaseLogConfig {
        cloud_watch_logs_config: match request.cloud_watch_logs_config.as_ref() {
            Some(delivery) => {
                let held = held.and_then(|held| held.cloud_watch_logs_config.as_ref());
                Some(crate::ops::types::DatabaseCloudWatchLogsDeliveryConfig {
                    status: delivery.status.clone(),
                    sampling_rate: delivery
                        .sampling_rate
                        .or_else(|| held.and_then(|held| held.sampling_rate)),
                    log_group_arn: held
                        .and_then(|held| held.log_group_arn.clone())
                        .or(log_group_arn),
                })
            }
            None => held.and_then(|held| held.cloud_watch_logs_config.clone()),
        },
        s3_config: match request.s3_config.as_ref() {
            Some(delivery) => {
                let held = held.and_then(|held| held.s3_config.as_ref());
                Some(crate::ops::types::DatabaseS3DeliveryConfig {
                    status: delivery.status.clone(),
                    sampling_rate: delivery
                        .sampling_rate
                        .or_else(|| held.and_then(|held| held.sampling_rate)),
                    bucket_arn: delivery
                        .bucket_arn
                        .clone()
                        .or_else(|| held.and_then(|held| held.bucket_arn.clone())),
                })
            }
            None => held.and_then(|held| held.s3_config.clone()),
        },
    }
}

/// Apply `request` to the VPC settings in force: the connector each side it names reaches
/// a VPC through, or NO connector for a side it names an empty value for ("Set an empty
/// value to remove it.", `smithy_query shape=EnvironmentUpdateNetworkConfigRequest`).
pub fn merge_environment_network(
    network: &mut EnvironmentNetworkConfig,
    request: &EnvironmentUpdateNetworkConfigRequest,
) {
    if let Some(build) = request.build_network_connector_arn.as_ref() {
        network.build_network_connector_arn = attached_connector(build);
    }
    if let Some(compute) = request.compute_network_connector_arn.as_ref() {
        network.compute_network_connector_arn = attached_connector(compute);
    }
}

/// The connector `arn` attaches, or none for the empty value that removes one.
fn attached_connector(arn: &str) -> Option<String> {
    (!arn.is_empty()).then(|| arn.to_string())
}

/// Whether `request` asks only that backend log delivery be turned OFF, which is the one
/// backend change an app without a backend may make: "An app without a backend can
/// specify this only to turn off backend log delivery."
/// (`smithy_query query="operation" operation="UpdateEnvironment"`, member `Backend`).
pub fn only_turns_off_backend_logs(request: &EnvironmentUpdateBackendRequest) -> bool {
    if request.auth.is_some() || request.database.is_some() {
        return false;
    }
    request
        .database_log_config
        .as_ref()
        .is_none_or(|logs| !turns_on_any_database_log_delivery(logs))
}

/// Whether `request` turns either database-log destination on.
fn turns_on_any_database_log_delivery(request: &DatabaseLogConfigRequest) -> bool {
    request
        .cloud_watch_logs_config
        .as_ref()
        .is_some_and(|delivery| delivery.status == DELIVERY_ENABLED)
        || request
            .s3_config
            .as_ref()
            .is_some_and(|delivery| delivery.status == DELIVERY_ENABLED)
}
