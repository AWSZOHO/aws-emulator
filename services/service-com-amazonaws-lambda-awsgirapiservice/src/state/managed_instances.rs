// SPDX-License-Identifier: CC0-1.0

//! What a function placed on a capacity provider's MANAGED INSTANCES reports about that
//! placement.
//!
//! `CapacityProviderConfig` is "configuration for the capacity provider that manages compute
//! resources for Lambda functions", whose one required
//! `LambdaManagedInstancesCapacityProviderConfig` names the provider the function's execution
//! environments run on — so a configuration carrying one is a function running on Lambda
//! Managed Instances ([`runs_on_managed_instances`], the one reading of that question, which
//! [`super::max_timeout_seconds`] asks of the same member for the `Timeout` ceiling).
//!
//! Three things about such a function differ from one Lambda places on its own fleet, and all
//! three are read through this module so the create's answer, `PublishVersion`,
//! `UpdateFunctionCode`, `UpdateFunctionConfiguration`, `GetFunction`,
//! `GetFunctionConfiguration` and a listing entry cannot disagree
//! ([`super::FunctionRecord::configuration`] is the single projection they all go through):
//!
//! * the placement is always in force, so every optional member of it is reported — at the
//!   value the request stated, and at the placement's own default where it stated none
//!   ([`reported_capacity_provider_config`]), exactly as a read of the capacity provider
//!   itself reports the configuration it runs under ([`super::capacity_provider_configuration`]);
//! * the function carries a `ConfigSha256`, the hash of the configuration the provider is
//!   running ([`config_sha256`]);
//! * the function carries NO `SnapStart` setting ([`reports_snap_start`]).
//!
//! And a version PUBLISHED from such a configuration is a resource the provider has to take
//! on, so it reports its own creation until the clock makes that due
//! ([`super::FunctionVersionRecord::creating_due`]).

use super::{CapacityProviderConfig, FunctionConfig};
use crate::ops::types::LambdaManagedInstancesCapacityProviderConfig;

/// Whether the configuration `capacity_provider_config` describes runs on Lambda Managed
/// Instances: a function that names a capacity provider does, and one Lambda places on its own
/// fleet does not.
#[must_use]
pub fn runs_on_managed_instances(
    capacity_provider_config: Option<&CapacityProviderConfig>,
) -> bool {
    capacity_provider_config.is_some()
}

/// The memory in GiB allocated per vCPU to the execution environments of a managed-instances
/// function whose placement names none — "the amount of memory in GiB allocated per vCPU for
/// execution environments", modelled `@range(min: 2, max: 8)`, so this default is the floor of
/// what the member admits.
///
/// RECORDED behaviour for the default itself: the model states none, and AWS is recorded
/// reporting it for a function created with a placement that named only its provider (corpus
/// `simparity-wire-aws-v1`, fixtures
/// `create-function-timeout-ceiling-standard-and-managed-instances` and
/// `lambda-function-scaling-config-published-version`).
pub const DEFAULT_EXECUTION_ENVIRONMENT_MEMORY_GIB_PER_VCPU: f64 = 2.0;

/// The number of concurrent execution environments each compute instance of a managed-instances
/// function may run when its placement names none — "the maximum number of concurrent execution
/// environments that can run on each compute instance", modelled `@range(min: 1, max: 1600)`.
///
/// RECORDED from the same answers as
/// [`DEFAULT_EXECUTION_ENVIRONMENT_MEMORY_GIB_PER_VCPU`].
pub const DEFAULT_PER_EXECUTION_ENVIRONMENT_MAX_CONCURRENCY: i32 = 16;

/// The `CapacityProviderConfig` a function is PLACED under: the provider it names, with each
/// optional member of the placement at the value it was configured with and at the
/// placement's own default where it was configured with none.
///
/// Both optional members are settings of compute that is always running the function — the
/// memory each vCPU is given and how many environments share an instance — so a caller reading
/// the function back is told the values in effect rather than only the ones it happened to
/// state. `None` for a function that names no capacity provider: there is no placement to
/// report defaults for.
#[must_use]
pub fn reported_capacity_provider_config(
    stored: Option<&CapacityProviderConfig>,
) -> Option<CapacityProviderConfig> {
    stored.map(|stored| {
        let placement = &stored.lambda_managed_instances_capacity_provider_config;
        CapacityProviderConfig {
            lambda_managed_instances_capacity_provider_config:
                LambdaManagedInstancesCapacityProviderConfig {
                    capacity_provider_arn: placement.capacity_provider_arn.clone(),
                    per_execution_environment_max_concurrency: Some(
                        placement
                            .per_execution_environment_max_concurrency
                            .unwrap_or(DEFAULT_PER_EXECUTION_ENVIRONMENT_MAX_CONCURRENCY),
                    ),
                    execution_environment_memory_gi_b_per_v_cpu: Some(
                        placement
                            .execution_environment_memory_gi_b_per_v_cpu
                            .unwrap_or(DEFAULT_EXECUTION_ENVIRONMENT_MEMORY_GIB_PER_VCPU),
                    ),
                },
        }
    })
}

/// Whether a function holding `capacity_provider_config` reports a `SnapStart` setting at all.
///
/// `SnapStart` "create[s] a snapshot of the initialized execution environment when you publish
/// a function version", which is a feature of the execution environments LAMBDA manages: the
/// environments of a managed-instances function run on the capacity provider's own compute, so
/// there is no such setting to report for one and AWS reports no member — while every function
/// Lambda places itself reports one, defaulted where the caller set no `ApplyOn`.
///
/// RECORDED behaviour: AWS answers a managed-instances function's create and read with no
/// `SnapStart` member at all (corpus `simparity-wire-aws-v1`, the two fixtures
/// [`DEFAULT_EXECUTION_ENVIRONMENT_MEMORY_GIB_PER_VCPU`] names).
#[must_use]
pub fn reports_snap_start(capacity_provider_config: Option<&CapacityProviderConfig>) -> bool {
    !runs_on_managed_instances(capacity_provider_config)
}

/// The `ConfigSha256` a function reports — "the SHA256 hash of the function configuration" —
/// or `None` for a function that reports none.
///
/// It is the value a client compares across reads to detect that the configuration the compute
/// is running has DRIFTED from the one it deployed, so it is a digest of the configuration's
/// own content: the same configuration always hashes to the same value, and a change to any
/// member of it changes the hash. The two stamps that are not configuration — when it was last
/// written and which revision it is at, both minted per write — are left out, so the digest
/// answers "is this the same configuration?" rather than "was it written again?".
///
/// Only a function running on Lambda Managed Instances reports it: the hash is what the
/// capacity provider's compute is matched against, and AWS is recorded answering a function it
/// places on its own fleet with no `ConfigSha256` member at all (corpus
/// `simparity-wire-aws-v1`, the standard function of
/// `create-function-timeout-ceiling-standard-and-managed-instances`).
#[must_use]
pub fn config_sha256(config: &FunctionConfig) -> Option<String> {
    if !runs_on_managed_instances(config.capacity_provider_config.as_ref()) {
        return None;
    }
    // The digest is taken over the configuration record itself rather than over a hand-written
    // list of its members, so a member added to the configuration later is hashed with it
    // instead of silently leaving the digest unchanged. Every field of it orders
    // deterministically (its maps are ordered maps), so one configuration renders to one text.
    let hashed = FunctionConfig {
        last_modified: String::new(),
        revision_id: String::new(),
        ..config.clone()
    };
    Some(super::code_sha256(format!("{hashed:?}").as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One placement naming `provider` and carrying the two optional members as given.
    fn placement(
        concurrency: Option<i32>,
        memory: Option<f64>,
    ) -> CapacityProviderConfig {
        CapacityProviderConfig {
            lambda_managed_instances_capacity_provider_config:
                LambdaManagedInstancesCapacityProviderConfig {
                    capacity_provider_arn:
                        "arn:aws:lambda:us-east-1:000000000000:capacity-provider:fleet".to_string(),
                    per_execution_environment_max_concurrency: concurrency,
                    execution_environment_memory_gi_b_per_v_cpu: memory,
                },
        }
    }

    /// RULE: every optional member of a placement is reported — at the configured value, and at
    /// the placement's default where none was configured.
    ///
    /// The rows span what the rule generalises over: which of the two members is configured,
    /// each bound of each member's range, and a placement that configures neither.
    #[test]
    fn a_placement_reports_the_values_in_effect_for_both_of_its_optional_members() {
        // (the case, the stored placement, the concurrency in effect, the memory in effect)
        let rows: Vec<(&str, CapacityProviderConfig, i32, f64)> = vec![
            (
                "a placement naming only its provider",
                placement(None, None),
                DEFAULT_PER_EXECUTION_ENVIRONMENT_MAX_CONCURRENCY,
                DEFAULT_EXECUTION_ENVIRONMENT_MEMORY_GIB_PER_VCPU,
            ),
            (
                "a placement naming only the per-environment concurrency",
                placement(Some(64), None),
                64,
                DEFAULT_EXECUTION_ENVIRONMENT_MEMORY_GIB_PER_VCPU,
            ),
            (
                "a placement naming only the memory per vCPU",
                placement(None, Some(8.0)),
                DEFAULT_PER_EXECUTION_ENVIRONMENT_MAX_CONCURRENCY,
                8.0,
            ),
            (
                "a placement at the low bound of both ranges",
                placement(Some(1), Some(2.0)),
                1,
                2.0,
            ),
            (
                "a placement at the high bound of both ranges",
                placement(Some(1600), Some(8.0)),
                1600,
                8.0,
            ),
        ];
        for (case, stored, concurrency, memory) in rows {
            let reported = reported_capacity_provider_config(Some(&stored))
                .unwrap_or_else(|| panic!("case {case:?}: a stored placement is reported"));
            let placement = reported.lambda_managed_instances_capacity_provider_config;
            assert_eq!(
                (
                    placement.per_execution_environment_max_concurrency,
                    placement.execution_environment_memory_gi_b_per_v_cpu
                ),
                (Some(concurrency), Some(memory)),
                "case {case:?}: expected the concurrency {concurrency} and the memory {memory} \
                 in effect, got {placement:?}"
            );
            assert_eq!(
                placement.capacity_provider_arn,
                stored
                    .lambda_managed_instances_capacity_provider_config
                    .capacity_provider_arn,
                "case {case:?}: the provider named must be reported exactly as stored"
            );
        }
        assert!(
            reported_capacity_provider_config(None).is_none(),
            "case \"a function that names no capacity provider\": expected no placement at all"
        );
    }

    /// One stored configuration of a function Lambda places on its own fleet, every member of
    /// it stated so the digest below is taken over a whole record rather than an empty one.
    fn function_config() -> FunctionConfig {
        FunctionConfig {
            name: "digest-fn".to_string(),
            role: "arn:aws:iam::000000000000:role/service-role/lambda-exec".to_string(),
            runtime: Some("python3.13".to_string()),
            handler: Some("index.handler".to_string()),
            description: None,
            timeout: 3,
            memory_size: 128,
            package_type: "Zip".to_string(),
            architectures: vec!["x86_64".to_string()],
            environment: None,
            layers: Vec::new(),
            ephemeral_storage_mb: 512,
            tracing_mode: "PassThrough".to_string(),
            kms_key_arn: None,
            code_size: 64,
            code_sha256: Some("Zm9v".to_string()),
            last_modified: "2026-12-01T00:00:00.000+0000".to_string(),
            revision_id: "11111111-1111-4111-8111-111111111111".to_string(),
            vpc_config: None,
            vpc_id: None,
            dead_letter_config: None,
            file_system_configs: Vec::new(),
            image_config: None,
            snap_start_apply_on: None,
            logging_config: None,
            capacity_provider_config: None,
            durable_config: None,
            runtime_config: None,
            accelerator_config: None,
            tenancy_config: None,
            signing_profile_version_arn: None,
            signing_job_arn: None,
        }
    }

    /// RULE: only a function running on Lambda Managed Instances reports a `SnapStart` setting
    /// and a `ConfigSha256`; the digest is of the configuration's content, so it is stable
    /// across reads and changes with any member of it.
    #[test]
    fn only_a_managed_instances_function_carries_a_configuration_digest_and_no_snap_start() {
        let on_fleet = function_config();
        let managed = FunctionConfig {
            capacity_provider_config: Some(placement(None, None)),
            ..on_fleet.clone()
        };

        assert!(
            reports_snap_start(on_fleet.capacity_provider_config.as_ref()),
            "case \"a function on Lambda's own fleet\": expected a SnapStart setting"
        );
        assert!(
            !reports_snap_start(managed.capacity_provider_config.as_ref()),
            "case \"a managed-instances function\": expected no SnapStart setting"
        );
        assert_eq!(
            config_sha256(&on_fleet),
            None,
            "case \"a function on Lambda's own fleet\": expected no ConfigSha256"
        );

        let digest = config_sha256(&managed)
            .unwrap_or_else(|| panic!("a managed-instances function reports a ConfigSha256"));
        assert_eq!(
            config_sha256(&managed).as_deref(),
            Some(digest.as_str()),
            "a second read of one configuration must report the same digest, got {digest}"
        );

        // A change to any member of the configuration changes the digest; a fresh write stamp
        // of the SAME configuration does not, because neither stamp is configuration.
        let rows: Vec<(&str, FunctionConfig, bool)> = vec![
            (
                "the same configuration written again",
                FunctionConfig {
                    last_modified: "2026-01-01T00:00:00.000+0000".to_string(),
                    revision_id: "00000000-0000-4000-8000-000000000000".to_string(),
                    ..managed.clone()
                },
                false,
            ),
            (
                "another memory size",
                FunctionConfig {
                    memory_size: managed.memory_size + 128,
                    ..managed.clone()
                },
                true,
            ),
            (
                "another timeout",
                FunctionConfig {
                    timeout: managed.timeout + 1,
                    ..managed.clone()
                },
                true,
            ),
            (
                "another per-environment concurrency on the placement",
                FunctionConfig {
                    capacity_provider_config: Some(placement(Some(64), None)),
                    ..managed.clone()
                },
                true,
            ),
            (
                "an environment variable added",
                FunctionConfig {
                    environment: Some(
                        [("STAGE".to_string(), "prod".to_string())]
                            .into_iter()
                            .collect(),
                    ),
                    ..managed.clone()
                },
                true,
            ),
        ];
        for (case, changed, differs) in rows {
            let actual = config_sha256(&changed);
            assert_eq!(
                actual.as_deref() != Some(digest.as_str()),
                differs,
                "case {case:?}: expected the digest to {} the one of the configuration it came \
                 from ({digest}), got {actual:?}",
                if differs { "differ from" } else { "match" }
            );
        }
    }
}
