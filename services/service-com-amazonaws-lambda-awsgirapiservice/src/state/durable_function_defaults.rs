// SPDX-License-Identifier: CC0-1.0

//! The two settings a function the CREATE configures for DURABLE EXECUTION starts at, where
//! its request states neither of them itself.
//!
//! `DurableConfig` "Enables durable execution for the function", and its `ExecutionTimeout` is
//! "the maximum time (in seconds) that a durable execution can run before timing out. This
//! timeout applies to the entire durable execution, not individual function invocations"
//! (`smithy_query(query="shape", shape="DurableConfig")`, `@range(min: 1, max: 31622400)`).
//! The invocations such an execution is made of are its STEPS, so the per-invocation `Timeout`
//! a durable function starts at is the span its whole execution may take — held to the longest
//! `Timeout` the configuration being created may carry ([`max_timeout_seconds`]), which is what
//! an execution timeout above that ceiling, and a durable configuration naming no timeout at
//! all ([`MAX_DURABLE_EXECUTION_TIMEOUT_SECONDS`]), both come to. RECORDED from AWS's own
//! answers to a `CreateFunction` carrying a `DurableConfig` and no `Timeout`: an execution
//! timeout of 600 seconds answers `Timeout` 600, one of 900 answers 900, and one of 3,600 —
//! past the per-invocation cap — answers that cap rather than the execution's own span.
//!
//! The records such a function writes are STRUCTURED, and so are those of a function whose
//! execution environments run on a capacity provider's MANAGED INSTANCES
//! ([`runs_on_managed_instances`]): a function of either kind whose create names no log format
//! starts on the JSON log format, so every read of its configuration reports that format with
//! each of the two level filters at its own documented default (`INFO`, applied by
//! [`super::invocation_logs`]), and its runs deliver JSON records under the same reading.
//! RECORDED from AWS's own answers to both — the `CreateFunction` carrying a `DurableConfig`
//! above, and the managed-instances creates of the fixtures
//! [`DEFAULT_PER_EXECUTION_ENVIRONMENT_MAX_CONCURRENCY`] names. A function that is neither
//! starts on neither default: it keeps the documented 3-second `Timeout` and no logging
//! configuration at all, which reads back as the plain-text format.
//!
//! NEITHER DURABLE default is re-derived by an UPDATE. A default stands in for a member nobody
//! ever stated, and a function that already exists holds a `Timeout` and a logging
//! configuration that are settled — so `UpdateFunctionConfiguration` changes exactly the
//! members its own request names, and a later change to a function's execution timeout leaves
//! the per-invocation timeout it was created with where it stands. The log FORMAT of a function
//! an update PLACES on managed instances is the one exception, and it is not a default standing
//! in for an unstated member: the compute that request moves the function to is what delivers
//! its records, so the format in force follows the placement the request itself states.

use super::*;

/// The largest `DurableConfig$ExecutionTimeout` the model admits, in seconds
/// (`@range(min: 1, max: 31622400)`): the span an execution runs under when its function's
/// durable configuration names no timeout of its own.
pub const MAX_DURABLE_EXECUTION_TIMEOUT_SECONDS: i32 = 31_622_400;

/// The `Timeout` a create STORES for the function it is making, in seconds.
///
/// The one the request `stated`, when it stated one; otherwise the span the durable
/// configuration it carries allows an execution, held to `ceiling` — the longest `Timeout`
/// the configuration being created may carry ([`max_timeout_seconds`]), so the default a
/// function starts at is one the same create would have accepted as a stated value; otherwise
/// the documented [`DEFAULT_TIMEOUT_SECONDS`] of a function that runs no durable execution.
#[must_use]
pub fn created_timeout_seconds(
    stated: Option<i32>,
    durable: Option<&DurableConfig>,
    ceiling: i32,
) -> i32 {
    if let Some(stated) = stated {
        return stated;
    }
    match durable {
        Some(durable) => durable
            .execution_timeout
            .unwrap_or(MAX_DURABLE_EXECUTION_TIMEOUT_SECONDS)
            .min(ceiling),
        None => DEFAULT_TIMEOUT_SECONDS,
    }
}

/// The `LoggingConfig` a write STORES for the configuration it is leaving.
///
/// What the request `stated`, with the structured format filled in where it named no format
/// and the function's records are structured — one configured for durable execution, and one
/// whose execution environments run on a capacity provider's managed instances. A function
/// that is neither and stated nothing holds no logging configuration at all, which every read
/// reports as the documented plain-text default ([`super::configured_log_format`]).
///
/// The format is the one member of a logging configuration that is decided by what the
/// function IS rather than only by what its request said, so this reading is applied to the
/// configuration a write leaves rather than to the create's request alone: a function placed
/// on managed instances by an update delivers and reports the same format as one created
/// there.
#[must_use]
pub fn created_logging_config(
    stated: Option<&LoggingConfig>,
    durable: Option<&DurableConfig>,
    capacity_provider_config: Option<&CapacityProviderConfig>,
) -> Option<LoggingConfig> {
    let structured = durable.is_some() || runs_on_managed_instances(capacity_provider_config);
    match stated {
        Some(stated) if stated.log_format.is_none() && structured => Some(LoggingConfig {
            log_format: Some(LOG_FORMAT_JSON.to_string()),
            ..stated.clone()
        }),
        Some(stated) => Some(stated.clone()),
        None => structured.then(|| LoggingConfig {
            log_format: Some(LOG_FORMAT_JSON.to_string()),
            ..LoggingConfig::default()
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One durable configuration, by the member that matters here.
    fn durable(execution_timeout: Option<i32>) -> DurableConfig {
        DurableConfig {
            execution_timeout,
            ..DurableConfig::default()
        }
    }

    /// One row of the timeout table: the case, the `Timeout` the request states, the durable
    /// configuration it carries, the ceiling its placement allows and the `Timeout` stored.
    type TimeoutRow = (&'static str, Option<i32>, Option<DurableConfig>, i32, i32);

    /// RULE: the `Timeout` a create stores is the stated one, else the durable execution
    /// timeout held to the ceiling the configuration being created may carry, else the
    /// documented default.
    ///
    /// The rows span what the rule generalises over: whether the request states a `Timeout`,
    /// whether it configures durable execution at all, which ceiling the configuration's own
    /// placement carries ([`max_timeout_seconds`], both of its values), and where the
    /// execution timeout sits against that ceiling — at each published bound of the member
    /// (`@range(min: 1, max: 31622400)`), below the ceiling, at it, above it, and absent.
    #[test]
    fn a_created_timeout_is_the_stated_one_or_the_durable_default() {
        let managed = MAX_MANAGED_INSTANCES_TIMEOUT_SECONDS;
        let rows: Vec<TimeoutRow> = vec![
            (
                "a function configured for nothing durable",
                None,
                None,
                MAX_TIMEOUT_SECONDS,
                DEFAULT_TIMEOUT_SECONDS,
            ),
            (
                "a stated timeout on a function configured for nothing durable",
                Some(42),
                None,
                MAX_TIMEOUT_SECONDS,
                42,
            ),
            (
                "a stated timeout stands whatever the durable configuration allows",
                Some(42),
                Some(durable(Some(600))),
                MAX_TIMEOUT_SECONDS,
                42,
            ),
            (
                "a stated timeout at the ceiling",
                Some(MAX_TIMEOUT_SECONDS),
                Some(durable(Some(1))),
                MAX_TIMEOUT_SECONDS,
                MAX_TIMEOUT_SECONDS,
            ),
            (
                "a durable configuration naming no execution timeout",
                None,
                Some(durable(None)),
                MAX_TIMEOUT_SECONDS,
                MAX_TIMEOUT_SECONDS,
            ),
            (
                "a durable configuration naming no execution timeout on managed instances",
                None,
                Some(durable(None)),
                managed,
                managed,
            ),
            (
                "an execution timeout at the member's floor",
                None,
                Some(durable(Some(1))),
                MAX_TIMEOUT_SECONDS,
                1,
            ),
            (
                "an execution timeout below the ceiling",
                None,
                Some(durable(Some(600))),
                MAX_TIMEOUT_SECONDS,
                600,
            ),
            (
                "an execution timeout at the ceiling",
                None,
                Some(durable(Some(MAX_TIMEOUT_SECONDS))),
                MAX_TIMEOUT_SECONDS,
                MAX_TIMEOUT_SECONDS,
            ),
            (
                "an execution timeout one second past the ceiling",
                None,
                Some(durable(Some(MAX_TIMEOUT_SECONDS + 1))),
                MAX_TIMEOUT_SECONDS,
                MAX_TIMEOUT_SECONDS,
            ),
            (
                "an execution timeout past the standard ceiling on managed instances",
                None,
                Some(durable(Some(MAX_TIMEOUT_SECONDS + 1))),
                managed,
                MAX_TIMEOUT_SECONDS + 1,
            ),
            (
                "an execution timeout of an hour, well past the per-invocation cap",
                None,
                Some(durable(Some(3_600))),
                MAX_TIMEOUT_SECONDS,
                MAX_TIMEOUT_SECONDS,
            ),
            (
                "an execution timeout of an hour on managed instances",
                None,
                Some(durable(Some(3_600))),
                managed,
                3_600,
            ),
            (
                "an execution timeout at the member's ceiling",
                None,
                Some(durable(Some(MAX_DURABLE_EXECUTION_TIMEOUT_SECONDS))),
                MAX_TIMEOUT_SECONDS,
                MAX_TIMEOUT_SECONDS,
            ),
            (
                "an execution timeout at the member's ceiling on managed instances",
                None,
                Some(durable(Some(MAX_DURABLE_EXECUTION_TIMEOUT_SECONDS))),
                managed,
                managed,
            ),
        ];
        for (case, stated, configured, ceiling, expected) in rows {
            let actual = created_timeout_seconds(stated, configured.as_ref(), ceiling);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected Timeout {expected}, got {actual}"
            );
        }
    }

    /// One row of the logging table: the case, the configuration the request states, the
    /// durable configuration it carries, the placement it carries, and the `LogFormat` the
    /// stored configuration then holds.
    type LoggingRow = (
        &'static str,
        Option<LoggingConfig>,
        Option<DurableConfig>,
        Option<CapacityProviderConfig>,
        Option<String>,
    );

    /// One placement on a capacity provider's managed instances.
    fn placement() -> CapacityProviderConfig {
        CapacityProviderConfig {
            lambda_managed_instances_capacity_provider_config:
                crate::ops::types::LambdaManagedInstancesCapacityProviderConfig {
                    capacity_provider_arn:
                        "arn:aws:lambda:us-east-1:000000000000:capacity-provider:fleet".to_string(),
                    per_execution_environment_max_concurrency: None,
                    execution_environment_memory_gi_b_per_v_cpu: None,
                },
        }
    }

    /// RULE: the `LogFormat` a write stores is the stated one, else the structured format for a
    /// function whose records are structured — one configured for durable execution and one
    /// placed on a capacity provider's managed instances — and nothing at all for any other.
    ///
    /// The rows span whether the request states a logging configuration, which format it
    /// states, whether it states one with no format at all, and which of the two kinds of
    /// structured function it is (either, both, neither).
    #[test]
    fn a_created_logging_config_is_structured_for_a_durable_or_managed_instances_function() {
        let text = LoggingConfig {
            log_format: Some(DEFAULT_LOG_FORMAT.to_string()),
            ..LoggingConfig::default()
        };
        let grouped = LoggingConfig {
            log_group: Some("/custom/group".to_string()),
            ..LoggingConfig::default()
        };
        let rows: Vec<LoggingRow> = vec![
            (
                "a function configured for nothing durable on no managed instances",
                None,
                None,
                None,
                None,
            ),
            (
                "a durable function whose create states no logging configuration",
                None,
                Some(durable(Some(600))),
                None,
                Some(LOG_FORMAT_JSON.to_string()),
            ),
            (
                "a managed-instances function whose create states no logging configuration",
                None,
                None,
                Some(placement()),
                Some(LOG_FORMAT_JSON.to_string()),
            ),
            (
                "a durable function placed on managed instances as well",
                None,
                Some(durable(Some(600))),
                Some(placement()),
                Some(LOG_FORMAT_JSON.to_string()),
            ),
            (
                "a durable function whose create states the plain-text format",
                Some(text.clone()),
                Some(durable(Some(600))),
                None,
                Some(DEFAULT_LOG_FORMAT.to_string()),
            ),
            (
                "a managed-instances function whose create states the plain-text format",
                Some(text.clone()),
                None,
                Some(placement()),
                Some(DEFAULT_LOG_FORMAT.to_string()),
            ),
            (
                "a managed-instances function stating a group and no format",
                Some(grouped.clone()),
                None,
                Some(placement()),
                Some(LOG_FORMAT_JSON.to_string()),
            ),
            (
                "a function on Lambda's own fleet stating a group and no format",
                Some(grouped),
                None,
                None,
                None,
            ),
            (
                "a function configured for nothing durable that states the plain-text format",
                Some(text),
                None,
                None,
                Some(DEFAULT_LOG_FORMAT.to_string()),
            ),
        ];
        for (case, stated, configured, placed, expected) in rows {
            let stored =
                created_logging_config(stated.as_ref(), configured.as_ref(), placed.as_ref());
            let actual = stored
                .as_ref()
                .and_then(|logging| logging.log_format.clone());
            assert_eq!(
                actual, expected,
                "case {case:?}: expected LogFormat {expected:?}, got {actual:?}"
            );
            // Nothing beside the format is invented: a group the request named is kept.
            assert_eq!(
                stored.and_then(|logging| logging.log_group),
                stated.and_then(|logging| logging.log_group),
                "case {case:?}: the log group must be stored exactly as stated"
            );
        }
    }
}
