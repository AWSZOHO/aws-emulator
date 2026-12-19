// SPDX-License-Identifier: CC0-1.0

//! The shapes a HyperPod cluster is created and updated from: its instance groups, the
//! storage, networking and orchestration they run under, the policies an update to them
//! follows, and the scheduler configuration a cluster's queues are shaped by.
//!
//! A part of [`super`], which holds the shapes more than one operation reaches: the parent
//! re-exports everything declared here, so every path that named one of these still
//! resolves. Split off so no file in this crate runs past the project's length limit.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-sagemaker-sagemaker.json");

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#ClusterInstanceGroupSpecification")]
#[derive(Debug, Clone, Default)]
pub struct ClusterInstanceGroupSpecification {
    pub instance_count: i32,
    pub min_instance_count: Option<i32>,
    pub instance_group_name: String,
    pub instance_type: Option<String>,
    pub instance_requirements: Option<ClusterInstanceRequirements>,
    pub life_cycle_config: Option<ClusterLifeCycleConfig>,
    pub execution_role: String,
    pub threads_per_core: Option<i32>,
    pub instance_storage_configs: Option<Vec<ClusterInstanceStorageConfig>>,
    pub on_start_deep_health_checks: Option<Vec<String>>,
    pub training_plan_arn: Option<String>,
    pub override_vpc_config: Option<VpcConfig>,
    pub scheduled_update_config: Option<ScheduledUpdateConfig>,
    pub image_id: Option<String>,
    pub auto_patch_config: Option<ClusterAutoPatchConfig>,
    pub image_release_version: Option<String>,
    pub kubernetes_config: Option<ClusterKubernetesConfig>,
    pub slurm_config: Option<ClusterSlurmConfig>,
    pub capacity_requirements: Option<ClusterCapacityRequirements>,
    pub network_interface: Option<ClusterNetworkInterface>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#ClusterInstanceRequirements")]
#[derive(Debug, Clone, Default)]
pub struct ClusterInstanceRequirements {
    pub instance_types: Vec<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#ClusterLifeCycleConfig")]
#[derive(Debug, Clone, Default)]
pub struct ClusterLifeCycleConfig {
    pub source_s3_uri: Option<String>,
    pub on_create: Option<String>,
    pub on_init_complete: Option<String>,
}

#[smithy_macros::smithy(union_for = "com.amazonaws.sagemaker#ClusterInstanceStorageConfig")]
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum ClusterInstanceStorageConfig {
    EbsVolumeConfig(ClusterEbsVolumeConfig),
    FsxLustreConfig(ClusterFsxLustreConfig),
    FsxOpenZfsConfig(ClusterFsxOpenZfsConfig),
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#ClusterEbsVolumeConfig")]
#[derive(Debug, Clone, Default)]
pub struct ClusterEbsVolumeConfig {
    pub volume_size_in_gb: Option<i32>,
    pub volume_kms_key_id: Option<String>,
    pub root_volume: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#ClusterFsxLustreConfig")]
#[derive(Debug, Clone, Default)]
pub struct ClusterFsxLustreConfig {
    pub dns_name: String,
    pub mount_name: String,
    pub mount_path: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#ClusterFsxOpenZfsConfig")]
#[derive(Debug, Clone, Default)]
pub struct ClusterFsxOpenZfsConfig {
    pub dns_name: String,
    pub mount_path: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#ScheduledUpdateConfig")]
#[derive(Debug, Clone, Default)]
pub struct ScheduledUpdateConfig {
    pub schedule_expression: String,
    pub deployment_config: Option<DeploymentConfiguration>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#DeploymentConfiguration")]
#[derive(Debug, Clone, Default)]
pub struct DeploymentConfiguration {
    pub rolling_update_policy: Option<RollingDeploymentPolicy>,
    pub wait_interval_in_seconds: Option<i32>,
    pub auto_rollback_configuration: Option<Vec<AlarmDetails>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#RollingDeploymentPolicy")]
#[derive(Debug, Clone, Default)]
pub struct RollingDeploymentPolicy {
    pub maximum_batch_size: CapacitySizeConfig,
    pub rollback_maximum_batch_size: Option<CapacitySizeConfig>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#CapacitySizeConfig")]
#[derive(Debug, Clone, Default)]
pub struct CapacitySizeConfig {
    pub r#type: String,
    pub value: i32,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#AlarmDetails")]
#[derive(Debug, Clone, Default)]
pub struct AlarmDetails {
    pub alarm_name: String,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#ClusterAutoPatchConfig")]
#[derive(Debug, Clone, Default)]
pub struct ClusterAutoPatchConfig {
    pub patching_strategy: String,
    pub patch_schedule: Option<ClusterPatchSchedule>,
    pub deployment_config: Option<DeploymentConfiguration>,
    pub idle_wait_window_in_seconds: Option<i32>,
    pub drain_policy: Option<ClusterDrainPolicy>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#ClusterPatchSchedule")]
#[derive(Debug, Clone, Default)]
pub struct ClusterPatchSchedule {
    pub next_patch_date: Option<::aws_smithy_types::DateTime>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#ClusterDrainPolicy")]
#[derive(Debug, Clone, Default)]
pub struct ClusterDrainPolicy {
    pub drain_timeout_in_seconds: Option<i32>,
    pub on_drain_timeout: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#ClusterKubernetesConfig")]
#[derive(Debug, Clone, Default)]
pub struct ClusterKubernetesConfig {
    pub labels: Option<std::collections::HashMap<String, String>>,
    pub taints: Option<Vec<ClusterKubernetesTaint>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#ClusterKubernetesTaint")]
#[derive(Debug, Clone, Default)]
pub struct ClusterKubernetesTaint {
    pub key: String,
    pub value: Option<String>,
    pub effect: String,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#ClusterSlurmConfig")]
#[derive(Debug, Clone, Default)]
pub struct ClusterSlurmConfig {
    pub node_type: String,
    pub partition_names: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#ClusterCapacityRequirements")]
#[derive(Debug, Clone, Default)]
pub struct ClusterCapacityRequirements {
    pub spot: Option<ClusterSpotOptions>,
    pub on_demand: Option<ClusterOnDemandOptions>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#ClusterSpotOptions")]
#[derive(Debug, Clone, Default)]
pub struct ClusterSpotOptions {
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#ClusterOnDemandOptions")]
#[derive(Debug, Clone, Default)]
pub struct ClusterOnDemandOptions {
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#ClusterNetworkInterface")]
#[derive(Debug, Clone, Default)]
pub struct ClusterNetworkInterface {
    pub interface_type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#ClusterRestrictedInstanceGroupSpecification")]
#[derive(Debug, Clone, Default)]
pub struct ClusterRestrictedInstanceGroupSpecification {
    pub instance_count: i32,
    pub instance_group_name: String,
    pub instance_type: String,
    pub execution_role: String,
    pub threads_per_core: Option<i32>,
    pub instance_storage_configs: Option<Vec<ClusterInstanceStorageConfig>>,
    pub on_start_deep_health_checks: Option<Vec<String>>,
    pub training_plan_arn: Option<String>,
    pub override_vpc_config: Option<VpcConfig>,
    pub scheduled_update_config: Option<ScheduledUpdateConfig>,
    pub environment_config: Option<EnvironmentConfig>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#EnvironmentConfig")]
#[derive(Debug, Clone, Default)]
pub struct EnvironmentConfig {
    pub f_sx_lustre_config: Option<FSxLustreConfig>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#FSxLustreConfig")]
#[derive(Debug, Clone, Default)]
pub struct FSxLustreConfig {
    pub size_in_gi_b: i32,
    pub per_unit_storage_throughput: i32,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#ClusterRestrictedInstanceGroupsConfig")]
#[derive(Debug, Clone, Default)]
pub struct ClusterRestrictedInstanceGroupsConfig {
    pub shared_environment_config: ClusterSharedEnvironmentConfig,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#ClusterSharedEnvironmentConfig")]
#[derive(Debug, Clone, Default)]
pub struct ClusterSharedEnvironmentConfig {
    pub f_sx_lustre_deletion_policy: String,
    pub f_sx_lustre_config: FSxLustreConfig,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#ClusterOrchestrator")]
#[derive(Debug, Clone, Default)]
pub struct ClusterOrchestrator {
    pub eks: Option<ClusterOrchestratorEksConfig>,
    pub slurm: Option<ClusterOrchestratorSlurmConfig>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#ClusterOrchestratorEksConfig")]
#[derive(Debug, Clone, Default)]
pub struct ClusterOrchestratorEksConfig {
    pub cluster_arn: String,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#ClusterOrchestratorSlurmConfig")]
#[derive(Debug, Clone, Default)]
pub struct ClusterOrchestratorSlurmConfig {
    pub slurm_config_strategy: Option<String>,
    pub accounting_database: Option<ClusterAccountingDatabase>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#ClusterAccountingDatabase")]
#[derive(Debug, Clone, Default)]
pub struct ClusterAccountingDatabase {
    pub endpoint: String,
    pub port: Option<i32>,
    pub name: Option<String>,
    pub secret_arn: String,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#ClusterTieredStorageConfig")]
#[derive(Debug, Clone, Default)]
pub struct ClusterTieredStorageConfig {
    pub mode: String,
    pub instance_memory_allocation_percentage: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#ClusterAutoScalingConfig")]
#[derive(Debug, Clone, Default)]
pub struct ClusterAutoScalingConfig {
    pub mode: String,
    pub auto_scaler_type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#SchedulerConfig")]
#[derive(Debug, Clone, Default)]
pub struct SchedulerConfig {
    pub priority_classes: Option<Vec<PriorityClass>>,
    pub fair_share: Option<String>,
    pub idle_resource_sharing: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#PriorityClass")]
#[derive(Debug, Clone, Default)]
pub struct PriorityClass {
    pub name: String,
    pub weight: i32,
}
