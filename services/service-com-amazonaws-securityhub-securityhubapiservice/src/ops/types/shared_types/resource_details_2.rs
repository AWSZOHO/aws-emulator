// SPDX-License-Identifier: CC0-1.0

//! The finding format's per-resource detail shapes, part 2: `AwsRedshiftClusterDetails`
//! through `GcpScopeConfiguration` in the generator's own order.
//!
//! The second half of the one concern [`super::resource_details_1`] holds the first half of;
//! that module's docs state why it is split. [`super`] re-exports everything declared here,
//! so every path that named one of these shapes still resolves.

#![allow(unused_imports)]

use super::*;

// The derive below expands to an invocation of the LOCAL declarative `smithy!` macro, which
// this line is what emits into this module: a `macro_rules!` is in textual scope only from
// its own definition onwards, so the parent's copy of it does not reach a child module
// declared above it.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-securityhub-securityhubapiservice.json");

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRedshiftClusterDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsRedshiftClusterDetails {
    pub allow_version_upgrade: Option<bool>,
    pub automated_snapshot_retention_period: Option<i32>,
    pub availability_zone: Option<String>,
    pub cluster_availability_status: Option<String>,
    pub cluster_create_time: Option<String>,
    pub cluster_identifier: Option<String>,
    pub cluster_nodes: Option<Vec<AwsRedshiftClusterClusterNode>>,
    pub cluster_parameter_groups: Option<Vec<AwsRedshiftClusterClusterParameterGroup>>,
    pub cluster_public_key: Option<String>,
    pub cluster_revision_number: Option<String>,
    pub cluster_security_groups: Option<Vec<AwsRedshiftClusterClusterSecurityGroup>>,
    pub cluster_snapshot_copy_status: Option<AwsRedshiftClusterClusterSnapshotCopyStatus>,
    pub cluster_status: Option<String>,
    pub cluster_subnet_group_name: Option<String>,
    pub cluster_version: Option<String>,
    pub db_name: Option<String>,
    pub deferred_maintenance_windows: Option<Vec<AwsRedshiftClusterDeferredMaintenanceWindow>>,
    pub elastic_ip_status: Option<AwsRedshiftClusterElasticIpStatus>,
    pub elastic_resize_number_of_node_options: Option<String>,
    pub encrypted: Option<bool>,
    pub endpoint: Option<AwsRedshiftClusterEndpoint>,
    pub enhanced_vpc_routing: Option<bool>,
    pub expected_next_snapshot_schedule_time: Option<String>,
    pub expected_next_snapshot_schedule_time_status: Option<String>,
    pub hsm_status: Option<AwsRedshiftClusterHsmStatus>,
    pub iam_roles: Option<Vec<AwsRedshiftClusterIamRole>>,
    pub kms_key_id: Option<String>,
    pub maintenance_track_name: Option<String>,
    pub manual_snapshot_retention_period: Option<i32>,
    pub master_username: Option<String>,
    pub next_maintenance_window_start_time: Option<String>,
    pub node_type: Option<String>,
    pub number_of_nodes: Option<i32>,
    pub pending_actions: Option<Vec<String>>,
    pub pending_modified_values: Option<AwsRedshiftClusterPendingModifiedValues>,
    pub preferred_maintenance_window: Option<String>,
    pub publicly_accessible: Option<bool>,
    pub resize_info: Option<AwsRedshiftClusterResizeInfo>,
    pub restore_status: Option<AwsRedshiftClusterRestoreStatus>,
    pub snapshot_schedule_identifier: Option<String>,
    pub snapshot_schedule_state: Option<String>,
    pub vpc_id: Option<String>,
    pub vpc_security_groups: Option<Vec<AwsRedshiftClusterVpcSecurityGroup>>,
    pub logging_status: Option<AwsRedshiftClusterLoggingStatus>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRedshiftClusterClusterNode")]
#[derive(Debug, Clone, Default)]
pub struct AwsRedshiftClusterClusterNode {
    pub node_role: Option<String>,
    pub private_ip_address: Option<String>,
    pub public_ip_address: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRedshiftClusterClusterParameterGroup")]
#[derive(Debug, Clone, Default)]
pub struct AwsRedshiftClusterClusterParameterGroup {
    pub cluster_parameter_status_list: Option<Vec<AwsRedshiftClusterClusterParameterStatus>>,
    pub parameter_apply_status: Option<String>,
    pub parameter_group_name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRedshiftClusterClusterParameterStatus")]
#[derive(Debug, Clone, Default)]
pub struct AwsRedshiftClusterClusterParameterStatus {
    pub parameter_name: Option<String>,
    pub parameter_apply_status: Option<String>,
    pub parameter_apply_error_description: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRedshiftClusterClusterSecurityGroup")]
#[derive(Debug, Clone, Default)]
pub struct AwsRedshiftClusterClusterSecurityGroup {
    pub cluster_security_group_name: Option<String>,
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRedshiftClusterClusterSnapshotCopyStatus")]
#[derive(Debug, Clone, Default)]
pub struct AwsRedshiftClusterClusterSnapshotCopyStatus {
    pub destination_region: Option<String>,
    pub manual_snapshot_retention_period: Option<i32>,
    pub retention_period: Option<i32>,
    pub snapshot_copy_grant_name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRedshiftClusterDeferredMaintenanceWindow")]
#[derive(Debug, Clone, Default)]
pub struct AwsRedshiftClusterDeferredMaintenanceWindow {
    pub defer_maintenance_end_time: Option<String>,
    pub defer_maintenance_identifier: Option<String>,
    pub defer_maintenance_start_time: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRedshiftClusterElasticIpStatus")]
#[derive(Debug, Clone, Default)]
pub struct AwsRedshiftClusterElasticIpStatus {
    pub elastic_ip: Option<String>,
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRedshiftClusterEndpoint")]
#[derive(Debug, Clone, Default)]
pub struct AwsRedshiftClusterEndpoint {
    pub address: Option<String>,
    pub port: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRedshiftClusterHsmStatus")]
#[derive(Debug, Clone, Default)]
pub struct AwsRedshiftClusterHsmStatus {
    pub hsm_client_certificate_identifier: Option<String>,
    pub hsm_configuration_identifier: Option<String>,
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRedshiftClusterIamRole")]
#[derive(Debug, Clone, Default)]
pub struct AwsRedshiftClusterIamRole {
    pub apply_status: Option<String>,
    pub iam_role_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRedshiftClusterPendingModifiedValues")]
#[derive(Debug, Clone, Default)]
pub struct AwsRedshiftClusterPendingModifiedValues {
    pub automated_snapshot_retention_period: Option<i32>,
    pub cluster_identifier: Option<String>,
    pub cluster_type: Option<String>,
    pub cluster_version: Option<String>,
    pub encryption_type: Option<String>,
    pub enhanced_vpc_routing: Option<bool>,
    pub maintenance_track_name: Option<String>,
    pub master_user_password: Option<String>,
    pub node_type: Option<String>,
    pub number_of_nodes: Option<i32>,
    pub publicly_accessible: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRedshiftClusterResizeInfo")]
#[derive(Debug, Clone, Default)]
pub struct AwsRedshiftClusterResizeInfo {
    pub allow_cancel_resize: Option<bool>,
    pub resize_type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRedshiftClusterRestoreStatus")]
#[derive(Debug, Clone, Default)]
pub struct AwsRedshiftClusterRestoreStatus {
    pub current_restore_rate_in_mega_bytes_per_second: Option<f64>,
    pub elapsed_time_in_seconds: Option<i64>,
    pub estimated_time_to_completion_in_seconds: Option<i64>,
    pub progress_in_mega_bytes: Option<i64>,
    pub snapshot_size_in_mega_bytes: Option<i64>,
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRedshiftClusterVpcSecurityGroup")]
#[derive(Debug, Clone, Default)]
pub struct AwsRedshiftClusterVpcSecurityGroup {
    pub status: Option<String>,
    pub vpc_security_group_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRedshiftClusterLoggingStatus")]
#[derive(Debug, Clone, Default)]
pub struct AwsRedshiftClusterLoggingStatus {
    pub bucket_name: Option<String>,
    pub last_failure_message: Option<String>,
    pub last_failure_time: Option<String>,
    pub last_successful_delivery_time: Option<String>,
    pub logging_enabled: Option<bool>,
    pub s3_key_prefix: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsElbLoadBalancerDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsElbLoadBalancerDetails {
    pub availability_zones: Option<Vec<String>>,
    pub backend_server_descriptions: Option<Vec<AwsElbLoadBalancerBackendServerDescription>>,
    pub canonical_hosted_zone_name: Option<String>,
    pub canonical_hosted_zone_name_id: Option<String>,
    pub created_time: Option<String>,
    pub dns_name: Option<String>,
    pub health_check: Option<AwsElbLoadBalancerHealthCheck>,
    pub instances: Option<Vec<AwsElbLoadBalancerInstance>>,
    pub listener_descriptions: Option<Vec<AwsElbLoadBalancerListenerDescription>>,
    pub load_balancer_attributes: Option<AwsElbLoadBalancerAttributes>,
    pub load_balancer_name: Option<String>,
    pub policies: Option<AwsElbLoadBalancerPolicies>,
    pub scheme: Option<String>,
    pub security_groups: Option<Vec<String>>,
    pub source_security_group: Option<AwsElbLoadBalancerSourceSecurityGroup>,
    pub subnets: Option<Vec<String>>,
    pub vpc_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsElbLoadBalancerBackendServerDescription")]
#[derive(Debug, Clone, Default)]
pub struct AwsElbLoadBalancerBackendServerDescription {
    pub instance_port: Option<i32>,
    pub policy_names: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsElbLoadBalancerHealthCheck")]
#[derive(Debug, Clone, Default)]
pub struct AwsElbLoadBalancerHealthCheck {
    pub healthy_threshold: Option<i32>,
    pub interval: Option<i32>,
    pub target: Option<String>,
    pub timeout: Option<i32>,
    pub unhealthy_threshold: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsElbLoadBalancerInstance")]
#[derive(Debug, Clone, Default)]
pub struct AwsElbLoadBalancerInstance {
    pub instance_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsElbLoadBalancerListenerDescription")]
#[derive(Debug, Clone, Default)]
pub struct AwsElbLoadBalancerListenerDescription {
    pub listener: Option<AwsElbLoadBalancerListener>,
    pub policy_names: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsElbLoadBalancerListener")]
#[derive(Debug, Clone, Default)]
pub struct AwsElbLoadBalancerListener {
    pub instance_port: Option<i32>,
    pub instance_protocol: Option<String>,
    pub load_balancer_port: Option<i32>,
    pub protocol: Option<String>,
    pub ssl_certificate_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsElbLoadBalancerAttributes")]
#[derive(Debug, Clone, Default)]
pub struct AwsElbLoadBalancerAttributes {
    pub access_log: Option<AwsElbLoadBalancerAccessLog>,
    pub connection_draining: Option<AwsElbLoadBalancerConnectionDraining>,
    pub connection_settings: Option<AwsElbLoadBalancerConnectionSettings>,
    pub cross_zone_load_balancing: Option<AwsElbLoadBalancerCrossZoneLoadBalancing>,
    pub additional_attributes: Option<Vec<AwsElbLoadBalancerAdditionalAttribute>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsElbLoadBalancerAccessLog")]
#[derive(Debug, Clone, Default)]
pub struct AwsElbLoadBalancerAccessLog {
    pub emit_interval: Option<i32>,
    pub enabled: Option<bool>,
    pub s3_bucket_name: Option<String>,
    pub s3_bucket_prefix: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsElbLoadBalancerConnectionDraining")]
#[derive(Debug, Clone, Default)]
pub struct AwsElbLoadBalancerConnectionDraining {
    pub enabled: Option<bool>,
    pub timeout: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsElbLoadBalancerConnectionSettings")]
#[derive(Debug, Clone, Default)]
pub struct AwsElbLoadBalancerConnectionSettings {
    pub idle_timeout: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsElbLoadBalancerCrossZoneLoadBalancing")]
#[derive(Debug, Clone, Default)]
pub struct AwsElbLoadBalancerCrossZoneLoadBalancing {
    pub enabled: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsElbLoadBalancerAdditionalAttribute")]
#[derive(Debug, Clone, Default)]
pub struct AwsElbLoadBalancerAdditionalAttribute {
    pub key: Option<String>,
    pub value: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsElbLoadBalancerPolicies")]
#[derive(Debug, Clone, Default)]
pub struct AwsElbLoadBalancerPolicies {
    pub app_cookie_stickiness_policies: Option<Vec<AwsElbAppCookieStickinessPolicy>>,
    pub lb_cookie_stickiness_policies: Option<Vec<AwsElbLbCookieStickinessPolicy>>,
    pub other_policies: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsElbAppCookieStickinessPolicy")]
#[derive(Debug, Clone, Default)]
pub struct AwsElbAppCookieStickinessPolicy {
    pub cookie_name: Option<String>,
    pub policy_name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsElbLbCookieStickinessPolicy")]
#[derive(Debug, Clone, Default)]
pub struct AwsElbLbCookieStickinessPolicy {
    pub cookie_expiration_period: Option<i64>,
    pub policy_name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsElbLoadBalancerSourceSecurityGroup")]
#[derive(Debug, Clone, Default)]
pub struct AwsElbLoadBalancerSourceSecurityGroup {
    pub group_name: Option<String>,
    pub owner_alias: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsIamGroupDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsIamGroupDetails {
    pub attached_managed_policies: Option<Vec<AwsIamAttachedManagedPolicy>>,
    pub create_date: Option<String>,
    pub group_id: Option<String>,
    pub group_name: Option<String>,
    pub group_policy_list: Option<Vec<AwsIamGroupPolicy>>,
    pub path: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsIamGroupPolicy")]
#[derive(Debug, Clone, Default)]
pub struct AwsIamGroupPolicy {
    pub policy_name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsIamRoleDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsIamRoleDetails {
    pub assume_role_policy_document: Option<String>,
    pub attached_managed_policies: Option<Vec<AwsIamAttachedManagedPolicy>>,
    pub create_date: Option<String>,
    pub instance_profile_list: Option<Vec<AwsIamInstanceProfile>>,
    pub permissions_boundary: Option<AwsIamPermissionsBoundary>,
    pub role_id: Option<String>,
    pub role_name: Option<String>,
    pub role_policy_list: Option<Vec<AwsIamRolePolicy>>,
    pub max_session_duration: Option<i32>,
    pub path: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsIamInstanceProfile")]
#[derive(Debug, Clone, Default)]
pub struct AwsIamInstanceProfile {
    pub arn: Option<String>,
    pub create_date: Option<String>,
    pub instance_profile_id: Option<String>,
    pub instance_profile_name: Option<String>,
    pub path: Option<String>,
    pub roles: Option<Vec<AwsIamInstanceProfileRole>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsIamInstanceProfileRole")]
#[derive(Debug, Clone, Default)]
pub struct AwsIamInstanceProfileRole {
    pub arn: Option<String>,
    pub assume_role_policy_document: Option<String>,
    pub create_date: Option<String>,
    pub path: Option<String>,
    pub role_id: Option<String>,
    pub role_name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsIamRolePolicy")]
#[derive(Debug, Clone, Default)]
pub struct AwsIamRolePolicy {
    pub policy_name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsKmsKeyDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsKmsKeyDetails {
    pub aws_account_id: Option<String>,
    pub creation_date: Option<f64>,
    pub key_id: Option<String>,
    pub key_manager: Option<String>,
    pub key_state: Option<String>,
    pub origin: Option<String>,
    pub description: Option<String>,
    pub key_rotation_status: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsLambdaFunctionDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsLambdaFunctionDetails {
    pub code: Option<AwsLambdaFunctionCode>,
    pub code_sha256: Option<String>,
    pub dead_letter_config: Option<AwsLambdaFunctionDeadLetterConfig>,
    pub environment: Option<AwsLambdaFunctionEnvironment>,
    pub function_name: Option<String>,
    pub handler: Option<String>,
    pub kms_key_arn: Option<String>,
    pub last_modified: Option<String>,
    pub layers: Option<Vec<AwsLambdaFunctionLayer>>,
    pub master_arn: Option<String>,
    pub memory_size: Option<i32>,
    pub revision_id: Option<String>,
    pub role: Option<String>,
    pub runtime: Option<String>,
    pub timeout: Option<i32>,
    pub tracing_config: Option<AwsLambdaFunctionTracingConfig>,
    pub vpc_config: Option<AwsLambdaFunctionVpcConfig>,
    pub version: Option<String>,
    pub architectures: Option<Vec<String>>,
    pub package_type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsLambdaFunctionCode")]
#[derive(Debug, Clone, Default)]
pub struct AwsLambdaFunctionCode {
    pub s3_bucket: Option<String>,
    pub s3_key: Option<String>,
    pub s3_object_version: Option<String>,
    pub zip_file: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsLambdaFunctionDeadLetterConfig")]
#[derive(Debug, Clone, Default)]
pub struct AwsLambdaFunctionDeadLetterConfig {
    pub target_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsLambdaFunctionEnvironment")]
#[derive(Debug, Clone, Default)]
pub struct AwsLambdaFunctionEnvironment {
    pub variables: Option<std::collections::HashMap<String, String>>,
    pub error: Option<AwsLambdaFunctionEnvironmentError>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsLambdaFunctionEnvironmentError")]
#[derive(Debug, Clone, Default)]
pub struct AwsLambdaFunctionEnvironmentError {
    pub error_code: Option<String>,
    pub message: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsLambdaFunctionLayer")]
#[derive(Debug, Clone, Default)]
pub struct AwsLambdaFunctionLayer {
    pub arn: Option<String>,
    pub code_size: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsLambdaFunctionTracingConfig")]
#[derive(Debug, Clone, Default)]
pub struct AwsLambdaFunctionTracingConfig {
    pub mode: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsLambdaFunctionVpcConfig")]
#[derive(Debug, Clone, Default)]
pub struct AwsLambdaFunctionVpcConfig {
    pub security_group_ids: Option<Vec<String>>,
    pub subnet_ids: Option<Vec<String>>,
    pub vpc_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsLambdaLayerVersionDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsLambdaLayerVersionDetails {
    pub version: Option<i64>,
    pub compatible_runtimes: Option<Vec<String>>,
    pub created_date: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRdsDbInstanceDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsRdsDbInstanceDetails {
    pub associated_roles: Option<Vec<AwsRdsDbInstanceAssociatedRole>>,
    pub ca_certificate_identifier: Option<String>,
    pub db_cluster_identifier: Option<String>,
    pub db_instance_identifier: Option<String>,
    pub db_instance_class: Option<String>,
    pub db_instance_port: Option<i32>,
    pub dbi_resource_id: Option<String>,
    pub db_name: Option<String>,
    pub deletion_protection: Option<bool>,
    pub endpoint: Option<AwsRdsDbInstanceEndpoint>,
    pub engine: Option<String>,
    pub engine_version: Option<String>,
    pub iam_database_authentication_enabled: Option<bool>,
    pub instance_create_time: Option<String>,
    pub kms_key_id: Option<String>,
    pub publicly_accessible: Option<bool>,
    pub storage_encrypted: Option<bool>,
    pub tde_credential_arn: Option<String>,
    pub vpc_security_groups: Option<Vec<AwsRdsDbInstanceVpcSecurityGroup>>,
    pub multi_az: Option<bool>,
    pub enhanced_monitoring_resource_arn: Option<String>,
    pub db_instance_status: Option<String>,
    pub master_username: Option<String>,
    pub allocated_storage: Option<i32>,
    pub preferred_backup_window: Option<String>,
    pub backup_retention_period: Option<i32>,
    pub db_security_groups: Option<Vec<String>>,
    pub db_parameter_groups: Option<Vec<AwsRdsDbParameterGroup>>,
    pub availability_zone: Option<String>,
    pub db_subnet_group: Option<AwsRdsDbSubnetGroup>,
    pub preferred_maintenance_window: Option<String>,
    pub pending_modified_values: Option<AwsRdsDbPendingModifiedValues>,
    pub latest_restorable_time: Option<String>,
    pub auto_minor_version_upgrade: Option<bool>,
    pub read_replica_source_db_instance_identifier: Option<String>,
    pub read_replica_db_instance_identifiers: Option<Vec<String>>,
    pub read_replica_db_cluster_identifiers: Option<Vec<String>>,
    pub license_model: Option<String>,
    pub iops: Option<i32>,
    pub option_group_memberships: Option<Vec<AwsRdsDbOptionGroupMembership>>,
    pub character_set_name: Option<String>,
    pub secondary_availability_zone: Option<String>,
    pub status_infos: Option<Vec<AwsRdsDbStatusInfo>>,
    pub storage_type: Option<String>,
    pub domain_memberships: Option<Vec<AwsRdsDbDomainMembership>>,
    pub copy_tags_to_snapshot: Option<bool>,
    pub monitoring_interval: Option<i32>,
    pub monitoring_role_arn: Option<String>,
    pub promotion_tier: Option<i32>,
    pub timezone: Option<String>,
    pub performance_insights_enabled: Option<bool>,
    pub performance_insights_kms_key_id: Option<String>,
    pub performance_insights_retention_period: Option<i32>,
    pub enabled_cloud_watch_logs_exports: Option<Vec<String>>,
    pub processor_features: Option<Vec<AwsRdsDbProcessorFeature>>,
    pub listener_endpoint: Option<AwsRdsDbInstanceEndpoint>,
    pub max_allocated_storage: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRdsDbInstanceAssociatedRole")]
#[derive(Debug, Clone, Default)]
pub struct AwsRdsDbInstanceAssociatedRole {
    pub role_arn: Option<String>,
    pub feature_name: Option<String>,
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRdsDbInstanceEndpoint")]
#[derive(Debug, Clone, Default)]
pub struct AwsRdsDbInstanceEndpoint {
    pub address: Option<String>,
    pub port: Option<i32>,
    pub hosted_zone_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRdsDbInstanceVpcSecurityGroup")]
#[derive(Debug, Clone, Default)]
pub struct AwsRdsDbInstanceVpcSecurityGroup {
    pub vpc_security_group_id: Option<String>,
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRdsDbParameterGroup")]
#[derive(Debug, Clone, Default)]
pub struct AwsRdsDbParameterGroup {
    pub db_parameter_group_name: Option<String>,
    pub parameter_apply_status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRdsDbSubnetGroup")]
#[derive(Debug, Clone, Default)]
pub struct AwsRdsDbSubnetGroup {
    pub db_subnet_group_name: Option<String>,
    pub db_subnet_group_description: Option<String>,
    pub vpc_id: Option<String>,
    pub subnet_group_status: Option<String>,
    pub subnets: Option<Vec<AwsRdsDbSubnetGroupSubnet>>,
    pub db_subnet_group_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRdsDbSubnetGroupSubnet")]
#[derive(Debug, Clone, Default)]
pub struct AwsRdsDbSubnetGroupSubnet {
    pub subnet_identifier: Option<String>,
    pub subnet_availability_zone: Option<AwsRdsDbSubnetGroupSubnetAvailabilityZone>,
    pub subnet_status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRdsDbSubnetGroupSubnetAvailabilityZone")]
#[derive(Debug, Clone, Default)]
pub struct AwsRdsDbSubnetGroupSubnetAvailabilityZone {
    pub name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRdsDbPendingModifiedValues")]
#[derive(Debug, Clone, Default)]
pub struct AwsRdsDbPendingModifiedValues {
    pub db_instance_class: Option<String>,
    pub allocated_storage: Option<i32>,
    pub master_user_password: Option<String>,
    pub port: Option<i32>,
    pub backup_retention_period: Option<i32>,
    pub multi_az: Option<bool>,
    pub engine_version: Option<String>,
    pub license_model: Option<String>,
    pub iops: Option<i32>,
    pub db_instance_identifier: Option<String>,
    pub storage_type: Option<String>,
    pub ca_certificate_identifier: Option<String>,
    pub db_subnet_group_name: Option<String>,
    pub pending_cloud_watch_logs_exports: Option<AwsRdsPendingCloudWatchLogsExports>,
    pub processor_features: Option<Vec<AwsRdsDbProcessorFeature>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRdsPendingCloudWatchLogsExports")]
#[derive(Debug, Clone, Default)]
pub struct AwsRdsPendingCloudWatchLogsExports {
    pub log_types_to_enable: Option<Vec<String>>,
    pub log_types_to_disable: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRdsDbProcessorFeature")]
#[derive(Debug, Clone, Default)]
pub struct AwsRdsDbProcessorFeature {
    pub name: Option<String>,
    pub value: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRdsDbOptionGroupMembership")]
#[derive(Debug, Clone, Default)]
pub struct AwsRdsDbOptionGroupMembership {
    pub option_group_name: Option<String>,
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRdsDbStatusInfo")]
#[derive(Debug, Clone, Default)]
pub struct AwsRdsDbStatusInfo {
    pub status_type: Option<String>,
    pub normal: Option<bool>,
    pub status: Option<String>,
    pub message: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRdsDbDomainMembership")]
#[derive(Debug, Clone, Default)]
pub struct AwsRdsDbDomainMembership {
    pub domain: Option<String>,
    pub status: Option<String>,
    pub fqdn: Option<String>,
    pub iam_role_name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsSnsTopicDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsSnsTopicDetails {
    pub kms_master_key_id: Option<String>,
    pub subscription: Option<Vec<AwsSnsTopicSubscription>>,
    pub topic_name: Option<String>,
    pub owner: Option<String>,
    pub sqs_success_feedback_role_arn: Option<String>,
    pub sqs_failure_feedback_role_arn: Option<String>,
    pub application_success_feedback_role_arn: Option<String>,
    pub firehose_success_feedback_role_arn: Option<String>,
    pub firehose_failure_feedback_role_arn: Option<String>,
    pub http_success_feedback_role_arn: Option<String>,
    pub http_failure_feedback_role_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsSnsTopicSubscription")]
#[derive(Debug, Clone, Default)]
pub struct AwsSnsTopicSubscription {
    pub endpoint: Option<String>,
    pub protocol: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsSqsQueueDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsSqsQueueDetails {
    pub kms_data_key_reuse_period_seconds: Option<i32>,
    pub kms_master_key_id: Option<String>,
    pub queue_name: Option<String>,
    pub dead_letter_target_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafWebAclDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafWebAclDetails {
    pub name: Option<String>,
    pub default_action: Option<String>,
    pub rules: Option<Vec<AwsWafWebAclRule>>,
    pub web_acl_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafWebAclRule")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafWebAclRule {
    pub action: Option<WafAction>,
    pub excluded_rules: Option<Vec<WafExcludedRule>>,
    pub override_action: Option<WafOverrideAction>,
    pub priority: Option<i32>,
    pub rule_id: Option<String>,
    pub r#type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#WafAction")]
#[derive(Debug, Clone, Default)]
pub struct WafAction {
    pub r#type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#WafExcludedRule")]
#[derive(Debug, Clone, Default)]
pub struct WafExcludedRule {
    pub rule_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#WafOverrideAction")]
#[derive(Debug, Clone, Default)]
pub struct WafOverrideAction {
    pub r#type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRdsDbSnapshotDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsRdsDbSnapshotDetails {
    pub db_snapshot_identifier: Option<String>,
    pub db_instance_identifier: Option<String>,
    pub snapshot_create_time: Option<String>,
    pub engine: Option<String>,
    pub allocated_storage: Option<i32>,
    pub status: Option<String>,
    pub port: Option<i32>,
    pub availability_zone: Option<String>,
    pub vpc_id: Option<String>,
    pub instance_create_time: Option<String>,
    pub master_username: Option<String>,
    pub engine_version: Option<String>,
    pub license_model: Option<String>,
    pub snapshot_type: Option<String>,
    pub iops: Option<i32>,
    pub option_group_name: Option<String>,
    pub percent_progress: Option<i32>,
    pub source_region: Option<String>,
    pub source_db_snapshot_identifier: Option<String>,
    pub storage_type: Option<String>,
    pub tde_credential_arn: Option<String>,
    pub encrypted: Option<bool>,
    pub kms_key_id: Option<String>,
    pub timezone: Option<String>,
    pub iam_database_authentication_enabled: Option<bool>,
    pub processor_features: Option<Vec<AwsRdsDbProcessorFeature>>,
    pub dbi_resource_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRdsDbClusterSnapshotDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsRdsDbClusterSnapshotDetails {
    pub availability_zones: Option<Vec<String>>,
    pub snapshot_create_time: Option<String>,
    pub engine: Option<String>,
    pub allocated_storage: Option<i32>,
    pub status: Option<String>,
    pub port: Option<i32>,
    pub vpc_id: Option<String>,
    pub cluster_create_time: Option<String>,
    pub master_username: Option<String>,
    pub engine_version: Option<String>,
    pub license_model: Option<String>,
    pub snapshot_type: Option<String>,
    pub percent_progress: Option<i32>,
    pub storage_encrypted: Option<bool>,
    pub kms_key_id: Option<String>,
    pub db_cluster_identifier: Option<String>,
    pub db_cluster_snapshot_identifier: Option<String>,
    pub iam_database_authentication_enabled: Option<bool>,
    pub db_cluster_snapshot_attributes: Option<Vec<AwsRdsDbClusterSnapshotDbClusterSnapshotAttribute>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRdsDbClusterSnapshotDbClusterSnapshotAttribute")]
#[derive(Debug, Clone, Default)]
pub struct AwsRdsDbClusterSnapshotDbClusterSnapshotAttribute {
    pub attribute_name: Option<String>,
    pub attribute_values: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRdsDbClusterDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsRdsDbClusterDetails {
    pub allocated_storage: Option<i32>,
    pub availability_zones: Option<Vec<String>>,
    pub backup_retention_period: Option<i32>,
    pub database_name: Option<String>,
    pub status: Option<String>,
    pub endpoint: Option<String>,
    pub reader_endpoint: Option<String>,
    pub custom_endpoints: Option<Vec<String>>,
    pub multi_az: Option<bool>,
    pub engine: Option<String>,
    pub engine_version: Option<String>,
    pub port: Option<i32>,
    pub master_username: Option<String>,
    pub preferred_backup_window: Option<String>,
    pub preferred_maintenance_window: Option<String>,
    pub read_replica_identifiers: Option<Vec<String>>,
    pub vpc_security_groups: Option<Vec<AwsRdsDbInstanceVpcSecurityGroup>>,
    pub hosted_zone_id: Option<String>,
    pub storage_encrypted: Option<bool>,
    pub kms_key_id: Option<String>,
    pub db_cluster_resource_id: Option<String>,
    pub associated_roles: Option<Vec<AwsRdsDbClusterAssociatedRole>>,
    pub cluster_create_time: Option<String>,
    pub enabled_cloud_watch_logs_exports: Option<Vec<String>>,
    pub engine_mode: Option<String>,
    pub deletion_protection: Option<bool>,
    pub http_endpoint_enabled: Option<bool>,
    pub activity_stream_status: Option<String>,
    pub copy_tags_to_snapshot: Option<bool>,
    pub cross_account_clone: Option<bool>,
    pub domain_memberships: Option<Vec<AwsRdsDbDomainMembership>>,
    pub db_cluster_parameter_group: Option<String>,
    pub db_subnet_group: Option<String>,
    pub db_cluster_option_group_memberships: Option<Vec<AwsRdsDbClusterOptionGroupMembership>>,
    pub db_cluster_identifier: Option<String>,
    pub db_cluster_members: Option<Vec<AwsRdsDbClusterMember>>,
    pub iam_database_authentication_enabled: Option<bool>,
    pub auto_minor_version_upgrade: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRdsDbClusterAssociatedRole")]
#[derive(Debug, Clone, Default)]
pub struct AwsRdsDbClusterAssociatedRole {
    pub role_arn: Option<String>,
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRdsDbClusterOptionGroupMembership")]
#[derive(Debug, Clone, Default)]
pub struct AwsRdsDbClusterOptionGroupMembership {
    pub db_cluster_option_group_name: Option<String>,
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRdsDbClusterMember")]
#[derive(Debug, Clone, Default)]
pub struct AwsRdsDbClusterMember {
    pub is_cluster_writer: Option<bool>,
    pub promotion_tier: Option<i32>,
    pub db_instance_identifier: Option<String>,
    pub db_cluster_parameter_group_status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsClusterDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsClusterDetails {
    pub cluster_arn: Option<String>,
    pub active_services_count: Option<i32>,
    pub capacity_providers: Option<Vec<String>>,
    pub cluster_settings: Option<Vec<AwsEcsClusterClusterSettingsDetails>>,
    pub configuration: Option<AwsEcsClusterConfigurationDetails>,
    pub default_capacity_provider_strategy: Option<Vec<AwsEcsClusterDefaultCapacityProviderStrategyDetails>>,
    pub cluster_name: Option<String>,
    pub registered_container_instances_count: Option<i32>,
    pub running_tasks_count: Option<i32>,
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsClusterClusterSettingsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsClusterClusterSettingsDetails {
    pub name: Option<String>,
    pub value: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsClusterConfigurationDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsClusterConfigurationDetails {
    pub execute_command_configuration: Option<AwsEcsClusterConfigurationExecuteCommandConfigurationDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsClusterConfigurationExecuteCommandConfigurationDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsClusterConfigurationExecuteCommandConfigurationDetails {
    pub kms_key_id: Option<String>,
    pub log_configuration: Option<AwsEcsClusterConfigurationExecuteCommandConfigurationLogConfigurationDetails>,
    pub logging: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsClusterConfigurationExecuteCommandConfigurationLogConfigurationDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsClusterConfigurationExecuteCommandConfigurationLogConfigurationDetails {
    pub cloud_watch_encryption_enabled: Option<bool>,
    pub cloud_watch_log_group_name: Option<String>,
    pub s3_bucket_name: Option<String>,
    pub s3_encryption_enabled: Option<bool>,
    pub s3_key_prefix: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsClusterDefaultCapacityProviderStrategyDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsClusterDefaultCapacityProviderStrategyDetails {
    pub base: Option<i32>,
    pub capacity_provider: Option<String>,
    pub weight: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsContainerDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsContainerDetails {
    pub name: Option<String>,
    pub image: Option<String>,
    pub mount_points: Option<Vec<AwsMountPoint>>,
    pub privileged: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsMountPoint")]
#[derive(Debug, Clone, Default)]
pub struct AwsMountPoint {
    pub source_volume: Option<String>,
    pub container_path: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskDefinitionDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskDefinitionDetails {
    pub container_definitions: Option<Vec<AwsEcsTaskDefinitionContainerDefinitionsDetails>>,
    pub cpu: Option<String>,
    pub execution_role_arn: Option<String>,
    pub family: Option<String>,
    pub inference_accelerators: Option<Vec<AwsEcsTaskDefinitionInferenceAcceleratorsDetails>>,
    pub ipc_mode: Option<String>,
    pub memory: Option<String>,
    pub network_mode: Option<String>,
    pub pid_mode: Option<String>,
    pub placement_constraints: Option<Vec<AwsEcsTaskDefinitionPlacementConstraintsDetails>>,
    pub proxy_configuration: Option<AwsEcsTaskDefinitionProxyConfigurationDetails>,
    pub requires_compatibilities: Option<Vec<String>>,
    pub task_role_arn: Option<String>,
    pub volumes: Option<Vec<AwsEcsTaskDefinitionVolumesDetails>>,
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskDefinitionContainerDefinitionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskDefinitionContainerDefinitionsDetails {
    pub command: Option<Vec<String>>,
    pub cpu: Option<i32>,
    pub depends_on: Option<Vec<AwsEcsTaskDefinitionContainerDefinitionsDependsOnDetails>>,
    pub disable_networking: Option<bool>,
    pub dns_search_domains: Option<Vec<String>>,
    pub dns_servers: Option<Vec<String>>,
    pub docker_labels: Option<std::collections::HashMap<String, String>>,
    pub docker_security_options: Option<Vec<String>>,
    pub entry_point: Option<Vec<String>>,
    pub environment: Option<Vec<AwsEcsTaskDefinitionContainerDefinitionsEnvironmentDetails>>,
    pub environment_files: Option<Vec<AwsEcsTaskDefinitionContainerDefinitionsEnvironmentFilesDetails>>,
    pub essential: Option<bool>,
    pub extra_hosts: Option<Vec<AwsEcsTaskDefinitionContainerDefinitionsExtraHostsDetails>>,
    pub firelens_configuration: Option<AwsEcsTaskDefinitionContainerDefinitionsFirelensConfigurationDetails>,
    pub health_check: Option<AwsEcsTaskDefinitionContainerDefinitionsHealthCheckDetails>,
    pub hostname: Option<String>,
    pub image: Option<String>,
    pub interactive: Option<bool>,
    pub links: Option<Vec<String>>,
    pub linux_parameters: Option<AwsEcsTaskDefinitionContainerDefinitionsLinuxParametersDetails>,
    pub log_configuration: Option<AwsEcsTaskDefinitionContainerDefinitionsLogConfigurationDetails>,
    pub memory: Option<i32>,
    pub memory_reservation: Option<i32>,
    pub mount_points: Option<Vec<AwsEcsTaskDefinitionContainerDefinitionsMountPointsDetails>>,
    pub name: Option<String>,
    pub port_mappings: Option<Vec<AwsEcsTaskDefinitionContainerDefinitionsPortMappingsDetails>>,
    pub privileged: Option<bool>,
    pub pseudo_terminal: Option<bool>,
    pub readonly_root_filesystem: Option<bool>,
    pub repository_credentials: Option<AwsEcsTaskDefinitionContainerDefinitionsRepositoryCredentialsDetails>,
    pub resource_requirements: Option<Vec<AwsEcsTaskDefinitionContainerDefinitionsResourceRequirementsDetails>>,
    pub secrets: Option<Vec<AwsEcsTaskDefinitionContainerDefinitionsSecretsDetails>>,
    pub start_timeout: Option<i32>,
    pub stop_timeout: Option<i32>,
    pub system_controls: Option<Vec<AwsEcsTaskDefinitionContainerDefinitionsSystemControlsDetails>>,
    pub ulimits: Option<Vec<AwsEcsTaskDefinitionContainerDefinitionsUlimitsDetails>>,
    pub user: Option<String>,
    pub volumes_from: Option<Vec<AwsEcsTaskDefinitionContainerDefinitionsVolumesFromDetails>>,
    pub working_directory: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskDefinitionContainerDefinitionsDependsOnDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskDefinitionContainerDefinitionsDependsOnDetails {
    pub condition: Option<String>,
    pub container_name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskDefinitionContainerDefinitionsEnvironmentDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskDefinitionContainerDefinitionsEnvironmentDetails {
    pub name: Option<String>,
    pub value: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskDefinitionContainerDefinitionsEnvironmentFilesDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskDefinitionContainerDefinitionsEnvironmentFilesDetails {
    pub r#type: Option<String>,
    pub value: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskDefinitionContainerDefinitionsExtraHostsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskDefinitionContainerDefinitionsExtraHostsDetails {
    pub hostname: Option<String>,
    pub ip_address: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskDefinitionContainerDefinitionsFirelensConfigurationDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskDefinitionContainerDefinitionsFirelensConfigurationDetails {
    pub options: Option<std::collections::HashMap<String, String>>,
    pub r#type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskDefinitionContainerDefinitionsHealthCheckDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskDefinitionContainerDefinitionsHealthCheckDetails {
    pub command: Option<Vec<String>>,
    pub interval: Option<i32>,
    pub retries: Option<i32>,
    pub start_period: Option<i32>,
    pub timeout: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskDefinitionContainerDefinitionsLinuxParametersDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskDefinitionContainerDefinitionsLinuxParametersDetails {
    pub capabilities: Option<AwsEcsTaskDefinitionContainerDefinitionsLinuxParametersCapabilitiesDetails>,
    pub devices: Option<Vec<AwsEcsTaskDefinitionContainerDefinitionsLinuxParametersDevicesDetails>>,
    pub init_process_enabled: Option<bool>,
    pub max_swap: Option<i32>,
    pub shared_memory_size: Option<i32>,
    pub swappiness: Option<i32>,
    pub tmpfs: Option<Vec<AwsEcsTaskDefinitionContainerDefinitionsLinuxParametersTmpfsDetails>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskDefinitionContainerDefinitionsLinuxParametersCapabilitiesDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskDefinitionContainerDefinitionsLinuxParametersCapabilitiesDetails {
    pub add: Option<Vec<String>>,
    pub drop: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskDefinitionContainerDefinitionsLinuxParametersDevicesDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskDefinitionContainerDefinitionsLinuxParametersDevicesDetails {
    pub container_path: Option<String>,
    pub host_path: Option<String>,
    pub permissions: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskDefinitionContainerDefinitionsLinuxParametersTmpfsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskDefinitionContainerDefinitionsLinuxParametersTmpfsDetails {
    pub container_path: Option<String>,
    pub mount_options: Option<Vec<String>>,
    pub size: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskDefinitionContainerDefinitionsLogConfigurationDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskDefinitionContainerDefinitionsLogConfigurationDetails {
    pub log_driver: Option<String>,
    pub options: Option<std::collections::HashMap<String, String>>,
    pub secret_options: Option<Vec<AwsEcsTaskDefinitionContainerDefinitionsLogConfigurationSecretOptionsDetails>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskDefinitionContainerDefinitionsLogConfigurationSecretOptionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskDefinitionContainerDefinitionsLogConfigurationSecretOptionsDetails {
    pub name: Option<String>,
    pub value_from: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskDefinitionContainerDefinitionsMountPointsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskDefinitionContainerDefinitionsMountPointsDetails {
    pub container_path: Option<String>,
    pub read_only: Option<bool>,
    pub source_volume: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskDefinitionContainerDefinitionsPortMappingsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskDefinitionContainerDefinitionsPortMappingsDetails {
    pub container_port: Option<i32>,
    pub host_port: Option<i32>,
    pub protocol: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskDefinitionContainerDefinitionsRepositoryCredentialsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskDefinitionContainerDefinitionsRepositoryCredentialsDetails {
    pub credentials_parameter: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskDefinitionContainerDefinitionsResourceRequirementsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskDefinitionContainerDefinitionsResourceRequirementsDetails {
    pub r#type: Option<String>,
    pub value: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskDefinitionContainerDefinitionsSecretsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskDefinitionContainerDefinitionsSecretsDetails {
    pub name: Option<String>,
    pub value_from: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskDefinitionContainerDefinitionsSystemControlsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskDefinitionContainerDefinitionsSystemControlsDetails {
    pub namespace: Option<String>,
    pub value: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskDefinitionContainerDefinitionsUlimitsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskDefinitionContainerDefinitionsUlimitsDetails {
    pub hard_limit: Option<i32>,
    pub name: Option<String>,
    pub soft_limit: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskDefinitionContainerDefinitionsVolumesFromDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskDefinitionContainerDefinitionsVolumesFromDetails {
    pub read_only: Option<bool>,
    pub source_container: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskDefinitionInferenceAcceleratorsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskDefinitionInferenceAcceleratorsDetails {
    pub device_name: Option<String>,
    pub device_type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskDefinitionPlacementConstraintsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskDefinitionPlacementConstraintsDetails {
    pub expression: Option<String>,
    pub r#type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskDefinitionProxyConfigurationDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskDefinitionProxyConfigurationDetails {
    pub container_name: Option<String>,
    pub proxy_configuration_properties: Option<Vec<AwsEcsTaskDefinitionProxyConfigurationProxyConfigurationPropertiesDetails>>,
    pub r#type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskDefinitionProxyConfigurationProxyConfigurationPropertiesDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskDefinitionProxyConfigurationProxyConfigurationPropertiesDetails {
    pub name: Option<String>,
    pub value: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskDefinitionVolumesDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskDefinitionVolumesDetails {
    pub docker_volume_configuration: Option<AwsEcsTaskDefinitionVolumesDockerVolumeConfigurationDetails>,
    pub efs_volume_configuration: Option<AwsEcsTaskDefinitionVolumesEfsVolumeConfigurationDetails>,
    pub host: Option<AwsEcsTaskDefinitionVolumesHostDetails>,
    pub name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskDefinitionVolumesDockerVolumeConfigurationDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskDefinitionVolumesDockerVolumeConfigurationDetails {
    pub autoprovision: Option<bool>,
    pub driver: Option<String>,
    pub driver_opts: Option<std::collections::HashMap<String, String>>,
    pub labels: Option<std::collections::HashMap<String, String>>,
    pub scope: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskDefinitionVolumesEfsVolumeConfigurationDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskDefinitionVolumesEfsVolumeConfigurationDetails {
    pub authorization_config: Option<AwsEcsTaskDefinitionVolumesEfsVolumeConfigurationAuthorizationConfigDetails>,
    pub filesystem_id: Option<String>,
    pub root_directory: Option<String>,
    pub transit_encryption: Option<String>,
    pub transit_encryption_port: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskDefinitionVolumesEfsVolumeConfigurationAuthorizationConfigDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskDefinitionVolumesEfsVolumeConfigurationAuthorizationConfigDetails {
    pub access_point_id: Option<String>,
    pub iam: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskDefinitionVolumesHostDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskDefinitionVolumesHostDetails {
    pub source_path: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#ContainerDetails")]
#[derive(Debug, Clone, Default)]
pub struct ContainerDetails {
    pub container_runtime: Option<String>,
    pub name: Option<String>,
    pub image_id: Option<String>,
    pub image_name: Option<String>,
    pub launched_at: Option<String>,
    pub volume_mounts: Option<Vec<VolumeMount>>,
    pub privileged: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#VolumeMount")]
#[derive(Debug, Clone, Default)]
pub struct VolumeMount {
    pub name: Option<String>,
    pub mount_path: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRdsEventSubscriptionDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsRdsEventSubscriptionDetails {
    pub cust_subscription_id: Option<String>,
    pub customer_aws_id: Option<String>,
    pub enabled: Option<bool>,
    pub event_categories_list: Option<Vec<String>>,
    pub event_subscription_arn: Option<String>,
    pub sns_topic_arn: Option<String>,
    pub source_ids_list: Option<Vec<String>>,
    pub source_type: Option<String>,
    pub status: Option<String>,
    pub subscription_creation_time: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsServiceDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsServiceDetails {
    pub capacity_provider_strategy: Option<Vec<AwsEcsServiceCapacityProviderStrategyDetails>>,
    pub cluster: Option<String>,
    pub deployment_configuration: Option<AwsEcsServiceDeploymentConfigurationDetails>,
    pub deployment_controller: Option<AwsEcsServiceDeploymentControllerDetails>,
    pub desired_count: Option<i32>,
    pub enable_ecs_managed_tags: Option<bool>,
    pub enable_execute_command: Option<bool>,
    pub health_check_grace_period_seconds: Option<i32>,
    pub launch_type: Option<String>,
    pub load_balancers: Option<Vec<AwsEcsServiceLoadBalancersDetails>>,
    pub name: Option<String>,
    pub network_configuration: Option<AwsEcsServiceNetworkConfigurationDetails>,
    pub placement_constraints: Option<Vec<AwsEcsServicePlacementConstraintsDetails>>,
    pub placement_strategies: Option<Vec<AwsEcsServicePlacementStrategiesDetails>>,
    pub platform_version: Option<String>,
    pub propagate_tags: Option<String>,
    pub role: Option<String>,
    pub scheduling_strategy: Option<String>,
    pub service_arn: Option<String>,
    pub service_name: Option<String>,
    pub service_registries: Option<Vec<AwsEcsServiceServiceRegistriesDetails>>,
    pub task_definition: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsServiceCapacityProviderStrategyDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsServiceCapacityProviderStrategyDetails {
    pub base: Option<i32>,
    pub capacity_provider: Option<String>,
    pub weight: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsServiceDeploymentConfigurationDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsServiceDeploymentConfigurationDetails {
    pub deployment_circuit_breaker: Option<AwsEcsServiceDeploymentConfigurationDeploymentCircuitBreakerDetails>,
    pub maximum_percent: Option<i32>,
    pub minimum_healthy_percent: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsServiceDeploymentConfigurationDeploymentCircuitBreakerDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsServiceDeploymentConfigurationDeploymentCircuitBreakerDetails {
    pub enable: Option<bool>,
    pub rollback: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsServiceDeploymentControllerDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsServiceDeploymentControllerDetails {
    pub r#type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsServiceLoadBalancersDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsServiceLoadBalancersDetails {
    pub container_name: Option<String>,
    pub container_port: Option<i32>,
    pub load_balancer_name: Option<String>,
    pub target_group_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsServiceNetworkConfigurationDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsServiceNetworkConfigurationDetails {
    pub aws_vpc_configuration: Option<AwsEcsServiceNetworkConfigurationAwsVpcConfigurationDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsServiceNetworkConfigurationAwsVpcConfigurationDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsServiceNetworkConfigurationAwsVpcConfigurationDetails {
    pub assign_public_ip: Option<String>,
    pub security_groups: Option<Vec<String>>,
    pub subnets: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsServicePlacementConstraintsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsServicePlacementConstraintsDetails {
    pub expression: Option<String>,
    pub r#type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsServicePlacementStrategiesDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsServicePlacementStrategiesDetails {
    pub field: Option<String>,
    pub r#type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsServiceServiceRegistriesDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsServiceServiceRegistriesDetails {
    pub container_name: Option<String>,
    pub container_port: Option<i32>,
    pub port: Option<i32>,
    pub registry_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsAutoScalingLaunchConfigurationDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsAutoScalingLaunchConfigurationDetails {
    pub associate_public_ip_address: Option<bool>,
    pub block_device_mappings: Option<Vec<AwsAutoScalingLaunchConfigurationBlockDeviceMappingsDetails>>,
    pub classic_link_vpc_id: Option<String>,
    pub classic_link_vpc_security_groups: Option<Vec<String>>,
    pub created_time: Option<String>,
    pub ebs_optimized: Option<bool>,
    pub iam_instance_profile: Option<String>,
    pub image_id: Option<String>,
    pub instance_monitoring: Option<AwsAutoScalingLaunchConfigurationInstanceMonitoringDetails>,
    pub instance_type: Option<String>,
    pub kernel_id: Option<String>,
    pub key_name: Option<String>,
    pub launch_configuration_name: Option<String>,
    pub placement_tenancy: Option<String>,
    pub ramdisk_id: Option<String>,
    pub security_groups: Option<Vec<String>>,
    pub spot_price: Option<String>,
    pub user_data: Option<String>,
    pub metadata_options: Option<AwsAutoScalingLaunchConfigurationMetadataOptions>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsAutoScalingLaunchConfigurationBlockDeviceMappingsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsAutoScalingLaunchConfigurationBlockDeviceMappingsDetails {
    pub device_name: Option<String>,
    pub ebs: Option<AwsAutoScalingLaunchConfigurationBlockDeviceMappingsEbsDetails>,
    pub no_device: Option<bool>,
    pub virtual_name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsAutoScalingLaunchConfigurationBlockDeviceMappingsEbsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsAutoScalingLaunchConfigurationBlockDeviceMappingsEbsDetails {
    pub delete_on_termination: Option<bool>,
    pub encrypted: Option<bool>,
    pub iops: Option<i32>,
    pub snapshot_id: Option<String>,
    pub volume_size: Option<i32>,
    pub volume_type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsAutoScalingLaunchConfigurationInstanceMonitoringDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsAutoScalingLaunchConfigurationInstanceMonitoringDetails {
    pub enabled: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsAutoScalingLaunchConfigurationMetadataOptions")]
#[derive(Debug, Clone, Default)]
pub struct AwsAutoScalingLaunchConfigurationMetadataOptions {
    pub http_endpoint: Option<String>,
    pub http_put_response_hop_limit: Option<i32>,
    pub http_tokens: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2VpnConnectionDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2VpnConnectionDetails {
    pub vpn_connection_id: Option<String>,
    pub state: Option<String>,
    pub customer_gateway_id: Option<String>,
    pub customer_gateway_configuration: Option<String>,
    pub r#type: Option<String>,
    pub vpn_gateway_id: Option<String>,
    pub category: Option<String>,
    pub vgw_telemetry: Option<Vec<AwsEc2VpnConnectionVgwTelemetryDetails>>,
    pub options: Option<AwsEc2VpnConnectionOptionsDetails>,
    pub routes: Option<Vec<AwsEc2VpnConnectionRoutesDetails>>,
    pub transit_gateway_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2VpnConnectionVgwTelemetryDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2VpnConnectionVgwTelemetryDetails {
    pub accepted_route_count: Option<i32>,
    pub certificate_arn: Option<String>,
    pub last_status_change: Option<String>,
    pub outside_ip_address: Option<String>,
    pub status: Option<String>,
    pub status_message: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2VpnConnectionOptionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2VpnConnectionOptionsDetails {
    pub static_routes_only: Option<bool>,
    pub tunnel_options: Option<Vec<AwsEc2VpnConnectionOptionsTunnelOptionsDetails>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2VpnConnectionOptionsTunnelOptionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2VpnConnectionOptionsTunnelOptionsDetails {
    pub dpd_timeout_seconds: Option<i32>,
    pub ike_versions: Option<Vec<String>>,
    pub outside_ip_address: Option<String>,
    pub phase1_dh_group_numbers: Option<Vec<i32>>,
    pub phase1_encryption_algorithms: Option<Vec<String>>,
    pub phase1_integrity_algorithms: Option<Vec<String>>,
    pub phase1_lifetime_seconds: Option<i32>,
    pub phase2_dh_group_numbers: Option<Vec<i32>>,
    pub phase2_encryption_algorithms: Option<Vec<String>>,
    pub phase2_integrity_algorithms: Option<Vec<String>>,
    pub phase2_lifetime_seconds: Option<i32>,
    pub pre_shared_key: Option<String>,
    pub rekey_fuzz_percentage: Option<i32>,
    pub rekey_margin_time_seconds: Option<i32>,
    pub replay_window_size: Option<i32>,
    pub tunnel_inside_cidr: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2VpnConnectionRoutesDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2VpnConnectionRoutesDetails {
    pub destination_cidr_block: Option<String>,
    pub state: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcrContainerImageDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcrContainerImageDetails {
    pub registry_id: Option<String>,
    pub repository_name: Option<String>,
    pub architecture: Option<String>,
    pub image_digest: Option<String>,
    pub image_tags: Option<Vec<String>>,
    pub image_published_at: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsOpenSearchServiceDomainDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsOpenSearchServiceDomainDetails {
    pub arn: Option<String>,
    pub access_policies: Option<String>,
    pub domain_name: Option<String>,
    pub id: Option<String>,
    pub domain_endpoint: Option<String>,
    pub engine_version: Option<String>,
    pub encryption_at_rest_options: Option<AwsOpenSearchServiceDomainEncryptionAtRestOptionsDetails>,
    pub node_to_node_encryption_options: Option<AwsOpenSearchServiceDomainNodeToNodeEncryptionOptionsDetails>,
    pub service_software_options: Option<AwsOpenSearchServiceDomainServiceSoftwareOptionsDetails>,
    pub cluster_config: Option<AwsOpenSearchServiceDomainClusterConfigDetails>,
    pub domain_endpoint_options: Option<AwsOpenSearchServiceDomainDomainEndpointOptionsDetails>,
    pub vpc_options: Option<AwsOpenSearchServiceDomainVpcOptionsDetails>,
    pub log_publishing_options: Option<AwsOpenSearchServiceDomainLogPublishingOptionsDetails>,
    pub domain_endpoints: Option<std::collections::HashMap<String, String>>,
    pub advanced_security_options: Option<AwsOpenSearchServiceDomainAdvancedSecurityOptionsDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsOpenSearchServiceDomainEncryptionAtRestOptionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsOpenSearchServiceDomainEncryptionAtRestOptionsDetails {
    pub enabled: Option<bool>,
    pub kms_key_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsOpenSearchServiceDomainNodeToNodeEncryptionOptionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsOpenSearchServiceDomainNodeToNodeEncryptionOptionsDetails {
    pub enabled: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsOpenSearchServiceDomainServiceSoftwareOptionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsOpenSearchServiceDomainServiceSoftwareOptionsDetails {
    pub automated_update_date: Option<String>,
    pub cancellable: Option<bool>,
    pub current_version: Option<String>,
    pub description: Option<String>,
    pub new_version: Option<String>,
    pub update_available: Option<bool>,
    pub update_status: Option<String>,
    pub optional_deployment: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsOpenSearchServiceDomainClusterConfigDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsOpenSearchServiceDomainClusterConfigDetails {
    pub instance_count: Option<i32>,
    pub warm_enabled: Option<bool>,
    pub warm_count: Option<i32>,
    pub dedicated_master_enabled: Option<bool>,
    pub zone_awareness_config: Option<AwsOpenSearchServiceDomainClusterConfigZoneAwarenessConfigDetails>,
    pub dedicated_master_count: Option<i32>,
    pub instance_type: Option<String>,
    pub warm_type: Option<String>,
    pub zone_awareness_enabled: Option<bool>,
    pub dedicated_master_type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsOpenSearchServiceDomainClusterConfigZoneAwarenessConfigDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsOpenSearchServiceDomainClusterConfigZoneAwarenessConfigDetails {
    pub availability_zone_count: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsOpenSearchServiceDomainDomainEndpointOptionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsOpenSearchServiceDomainDomainEndpointOptionsDetails {
    pub custom_endpoint_certificate_arn: Option<String>,
    pub custom_endpoint_enabled: Option<bool>,
    pub enforce_https: Option<bool>,
    pub custom_endpoint: Option<String>,
    pub tls_security_policy: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsOpenSearchServiceDomainVpcOptionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsOpenSearchServiceDomainVpcOptionsDetails {
    pub security_group_ids: Option<Vec<String>>,
    pub subnet_ids: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsOpenSearchServiceDomainLogPublishingOptionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsOpenSearchServiceDomainLogPublishingOptionsDetails {
    pub index_slow_logs: Option<AwsOpenSearchServiceDomainLogPublishingOption>,
    pub search_slow_logs: Option<AwsOpenSearchServiceDomainLogPublishingOption>,
    pub audit_logs: Option<AwsOpenSearchServiceDomainLogPublishingOption>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsOpenSearchServiceDomainLogPublishingOption")]
#[derive(Debug, Clone, Default)]
pub struct AwsOpenSearchServiceDomainLogPublishingOption {
    pub cloud_watch_logs_log_group_arn: Option<String>,
    pub enabled: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsOpenSearchServiceDomainAdvancedSecurityOptionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsOpenSearchServiceDomainAdvancedSecurityOptionsDetails {
    pub enabled: Option<bool>,
    pub internal_user_database_enabled: Option<bool>,
    pub master_user_options: Option<AwsOpenSearchServiceDomainMasterUserOptionsDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsOpenSearchServiceDomainMasterUserOptionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsOpenSearchServiceDomainMasterUserOptionsDetails {
    pub master_user_arn: Option<String>,
    pub master_user_name: Option<String>,
    pub master_user_password: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2VpcEndpointServiceDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2VpcEndpointServiceDetails {
    pub acceptance_required: Option<bool>,
    pub availability_zones: Option<Vec<String>>,
    pub base_endpoint_dns_names: Option<Vec<String>>,
    pub manages_vpc_endpoints: Option<bool>,
    pub gateway_load_balancer_arns: Option<Vec<String>>,
    pub network_load_balancer_arns: Option<Vec<String>>,
    pub private_dns_name: Option<String>,
    pub service_id: Option<String>,
    pub service_name: Option<String>,
    pub service_state: Option<String>,
    pub service_type: Option<Vec<AwsEc2VpcEndpointServiceServiceTypeDetails>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2VpcEndpointServiceServiceTypeDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2VpcEndpointServiceServiceTypeDetails {
    pub service_type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsXrayEncryptionConfigDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsXrayEncryptionConfigDetails {
    pub key_id: Option<String>,
    pub status: Option<String>,
    pub r#type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafRateBasedRuleDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafRateBasedRuleDetails {
    pub metric_name: Option<String>,
    pub name: Option<String>,
    pub rate_key: Option<String>,
    pub rate_limit: Option<i64>,
    pub rule_id: Option<String>,
    pub match_predicates: Option<Vec<AwsWafRateBasedRuleMatchPredicate>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafRateBasedRuleMatchPredicate")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafRateBasedRuleMatchPredicate {
    pub data_id: Option<String>,
    pub negated: Option<bool>,
    pub r#type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafRegionalRateBasedRuleDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafRegionalRateBasedRuleDetails {
    pub metric_name: Option<String>,
    pub name: Option<String>,
    pub rate_key: Option<String>,
    pub rate_limit: Option<i64>,
    pub rule_id: Option<String>,
    pub match_predicates: Option<Vec<AwsWafRegionalRateBasedRuleMatchPredicate>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafRegionalRateBasedRuleMatchPredicate")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafRegionalRateBasedRuleMatchPredicate {
    pub data_id: Option<String>,
    pub negated: Option<bool>,
    pub r#type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcrRepositoryDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcrRepositoryDetails {
    pub arn: Option<String>,
    pub image_scanning_configuration: Option<AwsEcrRepositoryImageScanningConfigurationDetails>,
    pub image_tag_mutability: Option<String>,
    pub lifecycle_policy: Option<AwsEcrRepositoryLifecyclePolicyDetails>,
    pub repository_name: Option<String>,
    pub repository_policy_text: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcrRepositoryImageScanningConfigurationDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcrRepositoryImageScanningConfigurationDetails {
    pub scan_on_push: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcrRepositoryLifecyclePolicyDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcrRepositoryLifecyclePolicyDetails {
    pub lifecycle_policy_text: Option<String>,
    pub registry_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEksClusterDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEksClusterDetails {
    pub arn: Option<String>,
    pub certificate_authority_data: Option<String>,
    pub cluster_status: Option<String>,
    pub endpoint: Option<String>,
    pub name: Option<String>,
    pub resources_vpc_config: Option<AwsEksClusterResourcesVpcConfigDetails>,
    pub role_arn: Option<String>,
    pub version: Option<String>,
    pub logging: Option<AwsEksClusterLoggingDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEksClusterResourcesVpcConfigDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEksClusterResourcesVpcConfigDetails {
    pub security_group_ids: Option<Vec<String>>,
    pub subnet_ids: Option<Vec<String>>,
    pub endpoint_public_access: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEksClusterLoggingDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEksClusterLoggingDetails {
    pub cluster_logging: Option<Vec<AwsEksClusterLoggingClusterLoggingDetails>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEksClusterLoggingClusterLoggingDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEksClusterLoggingClusterLoggingDetails {
    pub enabled: Option<bool>,
    pub types: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsNetworkFirewallFirewallPolicyDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsNetworkFirewallFirewallPolicyDetails {
    pub firewall_policy: Option<FirewallPolicyDetails>,
    pub firewall_policy_arn: Option<String>,
    pub firewall_policy_id: Option<String>,
    pub firewall_policy_name: Option<String>,
    pub description: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#FirewallPolicyDetails")]
#[derive(Debug, Clone, Default)]
pub struct FirewallPolicyDetails {
    pub stateful_rule_group_references: Option<Vec<FirewallPolicyStatefulRuleGroupReferencesDetails>>,
    pub stateless_custom_actions: Option<Vec<FirewallPolicyStatelessCustomActionsDetails>>,
    pub stateless_default_actions: Option<Vec<String>>,
    pub stateless_fragment_default_actions: Option<Vec<String>>,
    pub stateless_rule_group_references: Option<Vec<FirewallPolicyStatelessRuleGroupReferencesDetails>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#FirewallPolicyStatefulRuleGroupReferencesDetails")]
#[derive(Debug, Clone, Default)]
pub struct FirewallPolicyStatefulRuleGroupReferencesDetails {
    pub resource_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#FirewallPolicyStatelessCustomActionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct FirewallPolicyStatelessCustomActionsDetails {
    pub action_definition: Option<StatelessCustomActionDefinition>,
    pub action_name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#StatelessCustomActionDefinition")]
#[derive(Debug, Clone, Default)]
pub struct StatelessCustomActionDefinition {
    pub publish_metric_action: Option<StatelessCustomPublishMetricAction>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#StatelessCustomPublishMetricAction")]
#[derive(Debug, Clone, Default)]
pub struct StatelessCustomPublishMetricAction {
    pub dimensions: Option<Vec<StatelessCustomPublishMetricActionDimension>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#StatelessCustomPublishMetricActionDimension")]
#[derive(Debug, Clone, Default)]
pub struct StatelessCustomPublishMetricActionDimension {
    pub value: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#FirewallPolicyStatelessRuleGroupReferencesDetails")]
#[derive(Debug, Clone, Default)]
pub struct FirewallPolicyStatelessRuleGroupReferencesDetails {
    pub priority: Option<i32>,
    pub resource_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsNetworkFirewallFirewallDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsNetworkFirewallFirewallDetails {
    pub delete_protection: Option<bool>,
    pub description: Option<String>,
    pub firewall_arn: Option<String>,
    pub firewall_id: Option<String>,
    pub firewall_name: Option<String>,
    pub firewall_policy_arn: Option<String>,
    pub firewall_policy_change_protection: Option<bool>,
    pub subnet_change_protection: Option<bool>,
    pub subnet_mappings: Option<Vec<AwsNetworkFirewallFirewallSubnetMappingsDetails>>,
    pub vpc_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsNetworkFirewallFirewallSubnetMappingsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsNetworkFirewallFirewallSubnetMappingsDetails {
    pub subnet_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsNetworkFirewallRuleGroupDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsNetworkFirewallRuleGroupDetails {
    pub capacity: Option<i32>,
    pub description: Option<String>,
    pub rule_group: Option<RuleGroupDetails>,
    pub rule_group_arn: Option<String>,
    pub rule_group_id: Option<String>,
    pub rule_group_name: Option<String>,
    pub r#type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#RuleGroupDetails")]
#[derive(Debug, Clone, Default)]
pub struct RuleGroupDetails {
    pub rule_variables: Option<RuleGroupVariables>,
    pub rules_source: Option<RuleGroupSource>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#RuleGroupVariables")]
#[derive(Debug, Clone, Default)]
pub struct RuleGroupVariables {
    pub ip_sets: Option<RuleGroupVariablesIpSetsDetails>,
    pub port_sets: Option<RuleGroupVariablesPortSetsDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#RuleGroupVariablesIpSetsDetails")]
#[derive(Debug, Clone, Default)]
pub struct RuleGroupVariablesIpSetsDetails {
    pub definition: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#RuleGroupVariablesPortSetsDetails")]
#[derive(Debug, Clone, Default)]
pub struct RuleGroupVariablesPortSetsDetails {
    pub definition: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#RuleGroupSource")]
#[derive(Debug, Clone, Default)]
pub struct RuleGroupSource {
    pub rules_source_list: Option<RuleGroupSourceListDetails>,
    pub rules_string: Option<String>,
    pub stateful_rules: Option<Vec<RuleGroupSourceStatefulRulesDetails>>,
    pub stateless_rules_and_custom_actions: Option<RuleGroupSourceStatelessRulesAndCustomActionsDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#RuleGroupSourceListDetails")]
#[derive(Debug, Clone, Default)]
pub struct RuleGroupSourceListDetails {
    pub generated_rules_type: Option<String>,
    pub target_types: Option<Vec<String>>,
    pub targets: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#RuleGroupSourceStatefulRulesDetails")]
#[derive(Debug, Clone, Default)]
pub struct RuleGroupSourceStatefulRulesDetails {
    pub action: Option<String>,
    pub header: Option<RuleGroupSourceStatefulRulesHeaderDetails>,
    pub rule_options: Option<Vec<RuleGroupSourceStatefulRulesOptionsDetails>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#RuleGroupSourceStatefulRulesHeaderDetails")]
#[derive(Debug, Clone, Default)]
pub struct RuleGroupSourceStatefulRulesHeaderDetails {
    pub destination: Option<String>,
    pub destination_port: Option<String>,
    pub direction: Option<String>,
    pub protocol: Option<String>,
    pub source: Option<String>,
    pub source_port: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#RuleGroupSourceStatefulRulesOptionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct RuleGroupSourceStatefulRulesOptionsDetails {
    pub keyword: Option<String>,
    pub settings: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#RuleGroupSourceStatelessRulesAndCustomActionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct RuleGroupSourceStatelessRulesAndCustomActionsDetails {
    pub custom_actions: Option<Vec<RuleGroupSourceCustomActionsDetails>>,
    pub stateless_rules: Option<Vec<RuleGroupSourceStatelessRulesDetails>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#RuleGroupSourceCustomActionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct RuleGroupSourceCustomActionsDetails {
    pub action_definition: Option<StatelessCustomActionDefinition>,
    pub action_name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#RuleGroupSourceStatelessRulesDetails")]
#[derive(Debug, Clone, Default)]
pub struct RuleGroupSourceStatelessRulesDetails {
    pub priority: Option<i32>,
    pub rule_definition: Option<RuleGroupSourceStatelessRuleDefinition>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#RuleGroupSourceStatelessRuleDefinition")]
#[derive(Debug, Clone, Default)]
pub struct RuleGroupSourceStatelessRuleDefinition {
    pub actions: Option<Vec<String>>,
    pub match_attributes: Option<RuleGroupSourceStatelessRuleMatchAttributes>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#RuleGroupSourceStatelessRuleMatchAttributes")]
#[derive(Debug, Clone, Default)]
pub struct RuleGroupSourceStatelessRuleMatchAttributes {
    pub destination_ports: Option<Vec<RuleGroupSourceStatelessRuleMatchAttributesDestinationPorts>>,
    pub destinations: Option<Vec<RuleGroupSourceStatelessRuleMatchAttributesDestinations>>,
    pub protocols: Option<Vec<i32>>,
    pub source_ports: Option<Vec<RuleGroupSourceStatelessRuleMatchAttributesSourcePorts>>,
    pub sources: Option<Vec<RuleGroupSourceStatelessRuleMatchAttributesSources>>,
    pub tcp_flags: Option<Vec<RuleGroupSourceStatelessRuleMatchAttributesTcpFlags>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#RuleGroupSourceStatelessRuleMatchAttributesDestinationPorts")]
#[derive(Debug, Clone, Default)]
pub struct RuleGroupSourceStatelessRuleMatchAttributesDestinationPorts {
    pub from_port: Option<i32>,
    pub to_port: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#RuleGroupSourceStatelessRuleMatchAttributesDestinations")]
#[derive(Debug, Clone, Default)]
pub struct RuleGroupSourceStatelessRuleMatchAttributesDestinations {
    pub address_definition: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#RuleGroupSourceStatelessRuleMatchAttributesSourcePorts")]
#[derive(Debug, Clone, Default)]
pub struct RuleGroupSourceStatelessRuleMatchAttributesSourcePorts {
    pub from_port: Option<i32>,
    pub to_port: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#RuleGroupSourceStatelessRuleMatchAttributesSources")]
#[derive(Debug, Clone, Default)]
pub struct RuleGroupSourceStatelessRuleMatchAttributesSources {
    pub address_definition: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#RuleGroupSourceStatelessRuleMatchAttributesTcpFlags")]
#[derive(Debug, Clone, Default)]
pub struct RuleGroupSourceStatelessRuleMatchAttributesTcpFlags {
    pub flags: Option<Vec<String>>,
    pub masks: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRdsDbSecurityGroupDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsRdsDbSecurityGroupDetails {
    pub db_security_group_arn: Option<String>,
    pub db_security_group_description: Option<String>,
    pub db_security_group_name: Option<String>,
    pub ec2_security_groups: Option<Vec<AwsRdsDbSecurityGroupEc2SecurityGroup>>,
    pub ip_ranges: Option<Vec<AwsRdsDbSecurityGroupIpRange>>,
    pub owner_id: Option<String>,
    pub vpc_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRdsDbSecurityGroupEc2SecurityGroup")]
#[derive(Debug, Clone, Default)]
pub struct AwsRdsDbSecurityGroupEc2SecurityGroup {
    pub ec2_security_group_id: Option<String>,
    pub ec2_security_group_name: Option<String>,
    pub ec2_security_group_owner_id: Option<String>,
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRdsDbSecurityGroupIpRange")]
#[derive(Debug, Clone, Default)]
pub struct AwsRdsDbSecurityGroupIpRange {
    pub cidr_ip: Option<String>,
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsKinesisStreamDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsKinesisStreamDetails {
    pub name: Option<String>,
    pub arn: Option<String>,
    pub stream_encryption: Option<AwsKinesisStreamStreamEncryptionDetails>,
    pub shard_count: Option<i32>,
    pub retention_period_hours: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsKinesisStreamStreamEncryptionDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsKinesisStreamStreamEncryptionDetails {
    pub encryption_type: Option<String>,
    pub key_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2TransitGatewayDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2TransitGatewayDetails {
    pub id: Option<String>,
    pub description: Option<String>,
    pub default_route_table_propagation: Option<String>,
    pub auto_accept_shared_attachments: Option<String>,
    pub default_route_table_association: Option<String>,
    pub transit_gateway_cidr_blocks: Option<Vec<String>>,
    pub association_default_route_table_id: Option<String>,
    pub propagation_default_route_table_id: Option<String>,
    pub vpn_ecmp_support: Option<String>,
    pub dns_support: Option<String>,
    pub multicast_support: Option<String>,
    pub amazon_side_asn: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEfsAccessPointDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEfsAccessPointDetails {
    pub access_point_id: Option<String>,
    pub arn: Option<String>,
    pub client_token: Option<String>,
    pub file_system_id: Option<String>,
    pub posix_user: Option<AwsEfsAccessPointPosixUserDetails>,
    pub root_directory: Option<AwsEfsAccessPointRootDirectoryDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEfsAccessPointPosixUserDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEfsAccessPointPosixUserDetails {
    pub gid: Option<String>,
    pub secondary_gids: Option<Vec<String>>,
    pub uid: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEfsAccessPointRootDirectoryDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEfsAccessPointRootDirectoryDetails {
    pub creation_info: Option<AwsEfsAccessPointRootDirectoryCreationInfoDetails>,
    pub path: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEfsAccessPointRootDirectoryCreationInfoDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEfsAccessPointRootDirectoryCreationInfoDetails {
    pub owner_gid: Option<String>,
    pub owner_uid: Option<String>,
    pub permissions: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCloudFormationStackDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsCloudFormationStackDetails {
    pub capabilities: Option<Vec<String>>,
    pub creation_time: Option<String>,
    pub description: Option<String>,
    pub disable_rollback: Option<bool>,
    pub drift_information: Option<AwsCloudFormationStackDriftInformationDetails>,
    pub enable_termination_protection: Option<bool>,
    pub last_updated_time: Option<String>,
    pub notification_arns: Option<Vec<String>>,
    pub outputs: Option<Vec<AwsCloudFormationStackOutputsDetails>>,
    pub role_arn: Option<String>,
    pub stack_id: Option<String>,
    pub stack_name: Option<String>,
    pub stack_status: Option<String>,
    pub stack_status_reason: Option<String>,
    pub timeout_in_minutes: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCloudFormationStackDriftInformationDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsCloudFormationStackDriftInformationDetails {
    pub stack_drift_status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCloudFormationStackOutputsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsCloudFormationStackOutputsDetails {
    pub description: Option<String>,
    pub output_key: Option<String>,
    pub output_value: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCloudWatchAlarmDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsCloudWatchAlarmDetails {
    pub actions_enabled: Option<bool>,
    pub alarm_actions: Option<Vec<String>>,
    pub alarm_arn: Option<String>,
    pub alarm_configuration_updated_timestamp: Option<String>,
    pub alarm_description: Option<String>,
    pub alarm_name: Option<String>,
    pub comparison_operator: Option<String>,
    pub datapoints_to_alarm: Option<i32>,
    pub dimensions: Option<Vec<AwsCloudWatchAlarmDimensionsDetails>>,
    pub evaluate_low_sample_count_percentile: Option<String>,
    pub evaluation_periods: Option<i32>,
    pub extended_statistic: Option<String>,
    pub insufficient_data_actions: Option<Vec<String>>,
    pub metric_name: Option<String>,
    pub namespace: Option<String>,
    pub ok_actions: Option<Vec<String>>,
    pub period: Option<i32>,
    pub statistic: Option<String>,
    pub threshold: Option<f64>,
    pub threshold_metric_id: Option<String>,
    pub treat_missing_data: Option<String>,
    pub unit: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCloudWatchAlarmDimensionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsCloudWatchAlarmDimensionsDetails {
    pub name: Option<String>,
    pub value: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2VpcPeeringConnectionDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2VpcPeeringConnectionDetails {
    pub accepter_vpc_info: Option<AwsEc2VpcPeeringConnectionVpcInfoDetails>,
    pub expiration_time: Option<String>,
    pub requester_vpc_info: Option<AwsEc2VpcPeeringConnectionVpcInfoDetails>,
    pub status: Option<AwsEc2VpcPeeringConnectionStatusDetails>,
    pub vpc_peering_connection_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2VpcPeeringConnectionVpcInfoDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2VpcPeeringConnectionVpcInfoDetails {
    pub cidr_block: Option<String>,
    pub cidr_block_set: Option<Vec<VpcInfoCidrBlockSetDetails>>,
    pub ipv6_cidr_block_set: Option<Vec<VpcInfoIpv6CidrBlockSetDetails>>,
    pub owner_id: Option<String>,
    pub peering_options: Option<VpcInfoPeeringOptionsDetails>,
    pub region: Option<String>,
    pub vpc_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#VpcInfoCidrBlockSetDetails")]
#[derive(Debug, Clone, Default)]
pub struct VpcInfoCidrBlockSetDetails {
    pub cidr_block: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#VpcInfoIpv6CidrBlockSetDetails")]
#[derive(Debug, Clone, Default)]
pub struct VpcInfoIpv6CidrBlockSetDetails {
    pub ipv6_cidr_block: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#VpcInfoPeeringOptionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct VpcInfoPeeringOptionsDetails {
    pub allow_dns_resolution_from_remote_vpc: Option<bool>,
    pub allow_egress_from_local_classic_link_to_remote_vpc: Option<bool>,
    pub allow_egress_from_local_vpc_to_remote_classic_link: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2VpcPeeringConnectionStatusDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2VpcPeeringConnectionStatusDetails {
    pub code: Option<String>,
    pub message: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafRegionalRuleGroupDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafRegionalRuleGroupDetails {
    pub metric_name: Option<String>,
    pub name: Option<String>,
    pub rule_group_id: Option<String>,
    pub rules: Option<Vec<AwsWafRegionalRuleGroupRulesDetails>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafRegionalRuleGroupRulesDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafRegionalRuleGroupRulesDetails {
    pub action: Option<AwsWafRegionalRuleGroupRulesActionDetails>,
    pub priority: Option<i32>,
    pub rule_id: Option<String>,
    pub r#type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafRegionalRuleGroupRulesActionDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafRegionalRuleGroupRulesActionDetails {
    pub r#type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafRegionalRuleDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafRegionalRuleDetails {
    pub metric_name: Option<String>,
    pub name: Option<String>,
    pub predicate_list: Option<Vec<AwsWafRegionalRulePredicateListDetails>>,
    pub rule_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafRegionalRulePredicateListDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafRegionalRulePredicateListDetails {
    pub data_id: Option<String>,
    pub negated: Option<bool>,
    pub r#type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafRegionalWebAclDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafRegionalWebAclDetails {
    pub default_action: Option<String>,
    pub metric_name: Option<String>,
    pub name: Option<String>,
    pub rules_list: Option<Vec<AwsWafRegionalWebAclRulesListDetails>>,
    pub web_acl_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafRegionalWebAclRulesListDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafRegionalWebAclRulesListDetails {
    pub action: Option<AwsWafRegionalWebAclRulesListActionDetails>,
    pub override_action: Option<AwsWafRegionalWebAclRulesListOverrideActionDetails>,
    pub priority: Option<i32>,
    pub rule_id: Option<String>,
    pub r#type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafRegionalWebAclRulesListActionDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafRegionalWebAclRulesListActionDetails {
    pub r#type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafRegionalWebAclRulesListOverrideActionDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafRegionalWebAclRulesListOverrideActionDetails {
    pub r#type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafRuleDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafRuleDetails {
    pub metric_name: Option<String>,
    pub name: Option<String>,
    pub predicate_list: Option<Vec<AwsWafRulePredicateListDetails>>,
    pub rule_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafRulePredicateListDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafRulePredicateListDetails {
    pub data_id: Option<String>,
    pub negated: Option<bool>,
    pub r#type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafRuleGroupDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafRuleGroupDetails {
    pub metric_name: Option<String>,
    pub name: Option<String>,
    pub rule_group_id: Option<String>,
    pub rules: Option<Vec<AwsWafRuleGroupRulesDetails>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafRuleGroupRulesDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafRuleGroupRulesDetails {
    pub action: Option<AwsWafRuleGroupRulesActionDetails>,
    pub priority: Option<i32>,
    pub rule_id: Option<String>,
    pub r#type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafRuleGroupRulesActionDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafRuleGroupRulesActionDetails {
    pub r#type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskDetails {
    pub cluster_arn: Option<String>,
    pub task_definition_arn: Option<String>,
    pub version: Option<String>,
    pub created_at: Option<String>,
    pub started_at: Option<String>,
    pub started_by: Option<String>,
    pub group: Option<String>,
    pub volumes: Option<Vec<AwsEcsTaskVolumeDetails>>,
    pub containers: Option<Vec<AwsEcsContainerDetails>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskVolumeDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskVolumeDetails {
    pub name: Option<String>,
    pub host: Option<AwsEcsTaskVolumeHostDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEcsTaskVolumeHostDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEcsTaskVolumeHostDetails {
    pub source_path: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsBackupBackupVaultDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsBackupBackupVaultDetails {
    pub backup_vault_arn: Option<String>,
    pub backup_vault_name: Option<String>,
    pub encryption_key_arn: Option<String>,
    pub notifications: Option<AwsBackupBackupVaultNotificationsDetails>,
    pub access_policy: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsBackupBackupVaultNotificationsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsBackupBackupVaultNotificationsDetails {
    pub backup_vault_events: Option<Vec<String>>,
    pub sns_topic_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsBackupBackupPlanDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsBackupBackupPlanDetails {
    pub backup_plan: Option<AwsBackupBackupPlanBackupPlanDetails>,
    pub backup_plan_arn: Option<String>,
    pub backup_plan_id: Option<String>,
    pub version_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsBackupBackupPlanBackupPlanDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsBackupBackupPlanBackupPlanDetails {
    pub backup_plan_name: Option<String>,
    pub advanced_backup_settings: Option<Vec<AwsBackupBackupPlanAdvancedBackupSettingsDetails>>,
    pub backup_plan_rule: Option<Vec<AwsBackupBackupPlanRuleDetails>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsBackupBackupPlanAdvancedBackupSettingsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsBackupBackupPlanAdvancedBackupSettingsDetails {
    pub backup_options: Option<std::collections::HashMap<String, String>>,
    pub resource_type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsBackupBackupPlanRuleDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsBackupBackupPlanRuleDetails {
    pub target_backup_vault: Option<String>,
    pub start_window_minutes: Option<i64>,
    pub schedule_expression: Option<String>,
    pub rule_name: Option<String>,
    pub rule_id: Option<String>,
    pub enable_continuous_backup: Option<bool>,
    pub completion_window_minutes: Option<i64>,
    pub copy_actions: Option<Vec<AwsBackupBackupPlanRuleCopyActionsDetails>>,
    pub lifecycle: Option<AwsBackupBackupPlanLifecycleDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsBackupBackupPlanRuleCopyActionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsBackupBackupPlanRuleCopyActionsDetails {
    pub destination_backup_vault_arn: Option<String>,
    pub lifecycle: Option<AwsBackupBackupPlanLifecycleDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsBackupBackupPlanLifecycleDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsBackupBackupPlanLifecycleDetails {
    pub delete_after_days: Option<i64>,
    pub move_to_cold_storage_after_days: Option<i64>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsBackupRecoveryPointDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsBackupRecoveryPointDetails {
    pub backup_size_in_bytes: Option<i64>,
    pub backup_vault_arn: Option<String>,
    pub backup_vault_name: Option<String>,
    pub calculated_lifecycle: Option<AwsBackupRecoveryPointCalculatedLifecycleDetails>,
    pub completion_date: Option<String>,
    pub created_by: Option<AwsBackupRecoveryPointCreatedByDetails>,
    pub creation_date: Option<String>,
    pub encryption_key_arn: Option<String>,
    pub iam_role_arn: Option<String>,
    pub is_encrypted: Option<bool>,
    pub last_restore_time: Option<String>,
    pub lifecycle: Option<AwsBackupRecoveryPointLifecycleDetails>,
    pub recovery_point_arn: Option<String>,
    pub resource_arn: Option<String>,
    pub resource_type: Option<String>,
    pub source_backup_vault_arn: Option<String>,
    pub status: Option<String>,
    pub status_message: Option<String>,
    pub storage_class: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsBackupRecoveryPointCalculatedLifecycleDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsBackupRecoveryPointCalculatedLifecycleDetails {
    pub delete_at: Option<String>,
    pub move_to_cold_storage_at: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsBackupRecoveryPointCreatedByDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsBackupRecoveryPointCreatedByDetails {
    pub backup_plan_arn: Option<String>,
    pub backup_plan_id: Option<String>,
    pub backup_plan_version: Option<String>,
    pub backup_rule_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsBackupRecoveryPointLifecycleDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsBackupRecoveryPointLifecycleDetails {
    pub delete_after_days: Option<i64>,
    pub move_to_cold_storage_after_days: Option<i64>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDetails {
    pub launch_template_name: Option<String>,
    pub id: Option<String>,
    pub launch_template_data: Option<AwsEc2LaunchTemplateDataDetails>,
    pub default_version_number: Option<i64>,
    pub latest_version_number: Option<i64>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataDetails {
    pub block_device_mapping_set: Option<Vec<AwsEc2LaunchTemplateDataBlockDeviceMappingSetDetails>>,
    pub capacity_reservation_specification: Option<AwsEc2LaunchTemplateDataCapacityReservationSpecificationDetails>,
    pub cpu_options: Option<AwsEc2LaunchTemplateDataCpuOptionsDetails>,
    pub credit_specification: Option<AwsEc2LaunchTemplateDataCreditSpecificationDetails>,
    pub disable_api_stop: Option<bool>,
    pub disable_api_termination: Option<bool>,
    pub ebs_optimized: Option<bool>,
    pub elastic_gpu_specification_set: Option<Vec<AwsEc2LaunchTemplateDataElasticGpuSpecificationSetDetails>>,
    pub elastic_inference_accelerator_set: Option<Vec<AwsEc2LaunchTemplateDataElasticInferenceAcceleratorSetDetails>>,
    pub enclave_options: Option<AwsEc2LaunchTemplateDataEnclaveOptionsDetails>,
    pub hibernation_options: Option<AwsEc2LaunchTemplateDataHibernationOptionsDetails>,
    pub iam_instance_profile: Option<AwsEc2LaunchTemplateDataIamInstanceProfileDetails>,
    pub image_id: Option<String>,
    pub instance_initiated_shutdown_behavior: Option<String>,
    pub instance_market_options: Option<AwsEc2LaunchTemplateDataInstanceMarketOptionsDetails>,
    pub instance_requirements: Option<AwsEc2LaunchTemplateDataInstanceRequirementsDetails>,
    pub instance_type: Option<String>,
    pub kernel_id: Option<String>,
    pub key_name: Option<String>,
    pub license_set: Option<Vec<AwsEc2LaunchTemplateDataLicenseSetDetails>>,
    pub maintenance_options: Option<AwsEc2LaunchTemplateDataMaintenanceOptionsDetails>,
    pub metadata_options: Option<AwsEc2LaunchTemplateDataMetadataOptionsDetails>,
    pub monitoring: Option<AwsEc2LaunchTemplateDataMonitoringDetails>,
    pub network_interface_set: Option<Vec<AwsEc2LaunchTemplateDataNetworkInterfaceSetDetails>>,
    pub placement: Option<AwsEc2LaunchTemplateDataPlacementDetails>,
    pub private_dns_name_options: Option<AwsEc2LaunchTemplateDataPrivateDnsNameOptionsDetails>,
    pub ram_disk_id: Option<String>,
    pub security_group_id_set: Option<Vec<String>>,
    pub security_group_set: Option<Vec<String>>,
    pub user_data: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataBlockDeviceMappingSetDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataBlockDeviceMappingSetDetails {
    pub device_name: Option<String>,
    pub ebs: Option<AwsEc2LaunchTemplateDataBlockDeviceMappingSetEbsDetails>,
    pub no_device: Option<String>,
    pub virtual_name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataBlockDeviceMappingSetEbsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataBlockDeviceMappingSetEbsDetails {
    pub delete_on_termination: Option<bool>,
    pub encrypted: Option<bool>,
    pub iops: Option<i32>,
    pub kms_key_id: Option<String>,
    pub snapshot_id: Option<String>,
    pub throughput: Option<i32>,
    pub volume_size: Option<i32>,
    pub volume_type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataCapacityReservationSpecificationDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataCapacityReservationSpecificationDetails {
    pub capacity_reservation_preference: Option<String>,
    pub capacity_reservation_target: Option<AwsEc2LaunchTemplateDataCapacityReservationSpecificationCapacityReservationTargetDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataCapacityReservationSpecificationCapacityReservationTargetDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataCapacityReservationSpecificationCapacityReservationTargetDetails {
    pub capacity_reservation_id: Option<String>,
    pub capacity_reservation_resource_group_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataCpuOptionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataCpuOptionsDetails {
    pub core_count: Option<i32>,
    pub threads_per_core: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataCreditSpecificationDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataCreditSpecificationDetails {
    pub cpu_credits: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataElasticGpuSpecificationSetDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataElasticGpuSpecificationSetDetails {
    pub r#type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataElasticInferenceAcceleratorSetDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataElasticInferenceAcceleratorSetDetails {
    pub count: Option<i32>,
    pub r#type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataEnclaveOptionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataEnclaveOptionsDetails {
    pub enabled: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataHibernationOptionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataHibernationOptionsDetails {
    pub configured: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataIamInstanceProfileDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataIamInstanceProfileDetails {
    pub arn: Option<String>,
    pub name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataInstanceMarketOptionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataInstanceMarketOptionsDetails {
    pub market_type: Option<String>,
    pub spot_options: Option<AwsEc2LaunchTemplateDataInstanceMarketOptionsSpotOptionsDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataInstanceMarketOptionsSpotOptionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataInstanceMarketOptionsSpotOptionsDetails {
    pub block_duration_minutes: Option<i32>,
    pub instance_interruption_behavior: Option<String>,
    pub max_price: Option<String>,
    pub spot_instance_type: Option<String>,
    pub valid_until: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataInstanceRequirementsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataInstanceRequirementsDetails {
    pub accelerator_count: Option<AwsEc2LaunchTemplateDataInstanceRequirementsAcceleratorCountDetails>,
    pub accelerator_manufacturers: Option<Vec<String>>,
    pub accelerator_names: Option<Vec<String>>,
    pub accelerator_total_memory_mi_b: Option<AwsEc2LaunchTemplateDataInstanceRequirementsAcceleratorTotalMemoryMiBDetails>,
    pub accelerator_types: Option<Vec<String>>,
    pub bare_metal: Option<String>,
    pub baseline_ebs_bandwidth_mbps: Option<AwsEc2LaunchTemplateDataInstanceRequirementsBaselineEbsBandwidthMbpsDetails>,
    pub burstable_performance: Option<String>,
    pub cpu_manufacturers: Option<Vec<String>>,
    pub excluded_instance_types: Option<Vec<String>>,
    pub instance_generations: Option<Vec<String>>,
    pub local_storage: Option<String>,
    pub local_storage_types: Option<Vec<String>>,
    pub memory_gi_b_per_v_cpu: Option<AwsEc2LaunchTemplateDataInstanceRequirementsMemoryGiBPerVCpuDetails>,
    pub memory_mi_b: Option<AwsEc2LaunchTemplateDataInstanceRequirementsMemoryMiBDetails>,
    pub network_interface_count: Option<AwsEc2LaunchTemplateDataInstanceRequirementsNetworkInterfaceCountDetails>,
    pub on_demand_max_price_percentage_over_lowest_price: Option<i32>,
    pub require_hibernate_support: Option<bool>,
    pub spot_max_price_percentage_over_lowest_price: Option<i32>,
    pub total_local_storage_gb: Option<AwsEc2LaunchTemplateDataInstanceRequirementsTotalLocalStorageGBDetails>,
    pub v_cpu_count: Option<AwsEc2LaunchTemplateDataInstanceRequirementsVCpuCountDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataInstanceRequirementsAcceleratorCountDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataInstanceRequirementsAcceleratorCountDetails {
    pub max: Option<i32>,
    pub min: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataInstanceRequirementsAcceleratorTotalMemoryMiBDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataInstanceRequirementsAcceleratorTotalMemoryMiBDetails {
    pub max: Option<i32>,
    pub min: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataInstanceRequirementsBaselineEbsBandwidthMbpsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataInstanceRequirementsBaselineEbsBandwidthMbpsDetails {
    pub max: Option<i32>,
    pub min: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataInstanceRequirementsMemoryGiBPerVCpuDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataInstanceRequirementsMemoryGiBPerVCpuDetails {
    pub max: Option<f64>,
    pub min: Option<f64>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataInstanceRequirementsMemoryMiBDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataInstanceRequirementsMemoryMiBDetails {
    pub max: Option<i32>,
    pub min: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataInstanceRequirementsNetworkInterfaceCountDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataInstanceRequirementsNetworkInterfaceCountDetails {
    pub max: Option<i32>,
    pub min: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataInstanceRequirementsTotalLocalStorageGBDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataInstanceRequirementsTotalLocalStorageGBDetails {
    pub max: Option<f64>,
    pub min: Option<f64>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataInstanceRequirementsVCpuCountDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataInstanceRequirementsVCpuCountDetails {
    pub max: Option<i32>,
    pub min: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataLicenseSetDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataLicenseSetDetails {
    pub license_configuration_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataMaintenanceOptionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataMaintenanceOptionsDetails {
    pub auto_recovery: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataMetadataOptionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataMetadataOptionsDetails {
    pub http_endpoint: Option<String>,
    pub http_protocol_ipv6: Option<String>,
    pub http_tokens: Option<String>,
    pub http_put_response_hop_limit: Option<i32>,
    pub instance_metadata_tags: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataMonitoringDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataMonitoringDetails {
    pub enabled: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataNetworkInterfaceSetDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataNetworkInterfaceSetDetails {
    pub associate_carrier_ip_address: Option<bool>,
    pub associate_public_ip_address: Option<bool>,
    pub delete_on_termination: Option<bool>,
    pub description: Option<String>,
    pub device_index: Option<i32>,
    pub groups: Option<Vec<String>>,
    pub interface_type: Option<String>,
    pub ipv4_prefix_count: Option<i32>,
    pub ipv4_prefixes: Option<Vec<AwsEc2LaunchTemplateDataNetworkInterfaceSetIpv4PrefixesDetails>>,
    pub ipv6_address_count: Option<i32>,
    pub ipv6_addresses: Option<Vec<AwsEc2LaunchTemplateDataNetworkInterfaceSetIpv6AddressesDetails>>,
    pub ipv6_prefix_count: Option<i32>,
    pub ipv6_prefixes: Option<Vec<AwsEc2LaunchTemplateDataNetworkInterfaceSetIpv6PrefixesDetails>>,
    pub network_card_index: Option<i32>,
    pub network_interface_id: Option<String>,
    pub private_ip_address: Option<String>,
    pub private_ip_addresses: Option<Vec<AwsEc2LaunchTemplateDataNetworkInterfaceSetPrivateIpAddressesDetails>>,
    pub secondary_private_ip_address_count: Option<i32>,
    pub subnet_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataNetworkInterfaceSetIpv4PrefixesDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataNetworkInterfaceSetIpv4PrefixesDetails {
    pub ipv4_prefix: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataNetworkInterfaceSetIpv6AddressesDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataNetworkInterfaceSetIpv6AddressesDetails {
    pub ipv6_address: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataNetworkInterfaceSetIpv6PrefixesDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataNetworkInterfaceSetIpv6PrefixesDetails {
    pub ipv6_prefix: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataNetworkInterfaceSetPrivateIpAddressesDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataNetworkInterfaceSetPrivateIpAddressesDetails {
    pub primary: Option<bool>,
    pub private_ip_address: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataPlacementDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataPlacementDetails {
    pub affinity: Option<String>,
    pub availability_zone: Option<String>,
    pub group_name: Option<String>,
    pub host_id: Option<String>,
    pub host_resource_group_arn: Option<String>,
    pub partition_number: Option<i32>,
    pub spread_domain: Option<String>,
    pub tenancy: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2LaunchTemplateDataPrivateDnsNameOptionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2LaunchTemplateDataPrivateDnsNameOptionsDetails {
    pub enable_resource_name_dns_aaaa_record: Option<bool>,
    pub enable_resource_name_dns_a_record: Option<bool>,
    pub hostname_type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsSageMakerNotebookInstanceDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsSageMakerNotebookInstanceDetails {
    pub accelerator_types: Option<Vec<String>>,
    pub additional_code_repositories: Option<Vec<String>>,
    pub default_code_repository: Option<String>,
    pub direct_internet_access: Option<String>,
    pub failure_reason: Option<String>,
    pub instance_metadata_service_configuration: Option<AwsSageMakerNotebookInstanceMetadataServiceConfigurationDetails>,
    pub instance_type: Option<String>,
    pub kms_key_id: Option<String>,
    pub network_interface_id: Option<String>,
    pub notebook_instance_arn: Option<String>,
    pub notebook_instance_lifecycle_config_name: Option<String>,
    pub notebook_instance_name: Option<String>,
    pub notebook_instance_status: Option<String>,
    pub platform_identifier: Option<String>,
    pub role_arn: Option<String>,
    pub root_access: Option<String>,
    pub security_groups: Option<Vec<String>>,
    pub subnet_id: Option<String>,
    pub url: Option<String>,
    pub volume_size_in_gb: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsSageMakerNotebookInstanceMetadataServiceConfigurationDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsSageMakerNotebookInstanceMetadataServiceConfigurationDetails {
    pub minimum_instance_metadata_service_version: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafv2WebAclDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafv2WebAclDetails {
    pub name: Option<String>,
    pub arn: Option<String>,
    pub managedby_firewall_manager: Option<bool>,
    pub id: Option<String>,
    pub capacity: Option<i64>,
    pub captcha_config: Option<AwsWafv2WebAclCaptchaConfigDetails>,
    pub default_action: Option<AwsWafv2WebAclActionDetails>,
    pub description: Option<String>,
    pub rules: Option<Vec<AwsWafv2RulesDetails>>,
    pub visibility_config: Option<AwsWafv2VisibilityConfigDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafv2WebAclCaptchaConfigDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafv2WebAclCaptchaConfigDetails {
    pub immunity_time_property: Option<AwsWafv2WebAclCaptchaConfigImmunityTimePropertyDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafv2WebAclCaptchaConfigImmunityTimePropertyDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafv2WebAclCaptchaConfigImmunityTimePropertyDetails {
    pub immunity_time: Option<i64>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafv2WebAclActionDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafv2WebAclActionDetails {
    pub allow: Option<AwsWafv2ActionAllowDetails>,
    pub block: Option<AwsWafv2ActionBlockDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafv2ActionAllowDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafv2ActionAllowDetails {
    pub custom_request_handling: Option<AwsWafv2CustomRequestHandlingDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafv2CustomRequestHandlingDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafv2CustomRequestHandlingDetails {
    pub insert_headers: Option<Vec<AwsWafv2CustomHttpHeader>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafv2CustomHttpHeader")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafv2CustomHttpHeader {
    pub name: Option<String>,
    pub value: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafv2ActionBlockDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafv2ActionBlockDetails {
    pub custom_response: Option<AwsWafv2CustomResponseDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafv2CustomResponseDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafv2CustomResponseDetails {
    pub custom_response_body_key: Option<String>,
    pub response_code: Option<i32>,
    pub response_headers: Option<Vec<AwsWafv2CustomHttpHeader>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafv2RulesDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafv2RulesDetails {
    pub action: Option<AwsWafv2RulesActionDetails>,
    pub name: Option<String>,
    pub override_action: Option<String>,
    pub priority: Option<i32>,
    pub visibility_config: Option<AwsWafv2VisibilityConfigDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafv2RulesActionDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafv2RulesActionDetails {
    pub allow: Option<AwsWafv2ActionAllowDetails>,
    pub block: Option<AwsWafv2ActionBlockDetails>,
    pub captcha: Option<AwsWafv2RulesActionCaptchaDetails>,
    pub count: Option<AwsWafv2RulesActionCountDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafv2RulesActionCaptchaDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafv2RulesActionCaptchaDetails {
    pub custom_request_handling: Option<AwsWafv2CustomRequestHandlingDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafv2RulesActionCountDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafv2RulesActionCountDetails {
    pub custom_request_handling: Option<AwsWafv2CustomRequestHandlingDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafv2VisibilityConfigDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafv2VisibilityConfigDetails {
    pub cloud_watch_metrics_enabled: Option<bool>,
    pub metric_name: Option<String>,
    pub sampled_requests_enabled: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsWafv2RuleGroupDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsWafv2RuleGroupDetails {
    pub capacity: Option<i64>,
    pub description: Option<String>,
    pub id: Option<String>,
    pub name: Option<String>,
    pub arn: Option<String>,
    pub rules: Option<Vec<AwsWafv2RulesDetails>>,
    pub scope: Option<String>,
    pub visibility_config: Option<AwsWafv2VisibilityConfigDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2RouteTableDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2RouteTableDetails {
    pub association_set: Option<Vec<AssociationSetDetails>>,
    pub owner_id: Option<String>,
    pub propagating_vgw_set: Option<Vec<PropagatingVgwSetDetails>>,
    pub route_table_id: Option<String>,
    pub route_set: Option<Vec<RouteSetDetails>>,
    pub vpc_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AssociationSetDetails")]
#[derive(Debug, Clone, Default)]
pub struct AssociationSetDetails {
    pub association_state: Option<AssociationStateDetails>,
    pub gateway_id: Option<String>,
    pub main: Option<bool>,
    pub route_table_association_id: Option<String>,
    pub route_table_id: Option<String>,
    pub subnet_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AssociationStateDetails")]
#[derive(Debug, Clone, Default)]
pub struct AssociationStateDetails {
    pub state: Option<String>,
    pub status_message: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#PropagatingVgwSetDetails")]
#[derive(Debug, Clone, Default)]
pub struct PropagatingVgwSetDetails {
    pub gateway_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#RouteSetDetails")]
#[derive(Debug, Clone, Default)]
pub struct RouteSetDetails {
    pub carrier_gateway_id: Option<String>,
    pub core_network_arn: Option<String>,
    pub destination_cidr_block: Option<String>,
    pub destination_ipv6_cidr_block: Option<String>,
    pub destination_prefix_list_id: Option<String>,
    pub egress_only_internet_gateway_id: Option<String>,
    pub gateway_id: Option<String>,
    pub instance_id: Option<String>,
    pub instance_owner_id: Option<String>,
    pub local_gateway_id: Option<String>,
    pub nat_gateway_id: Option<String>,
    pub network_interface_id: Option<String>,
    pub origin: Option<String>,
    pub state: Option<String>,
    pub transit_gateway_id: Option<String>,
    pub vpc_peering_connection_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsAmazonMqBrokerDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsAmazonMqBrokerDetails {
    pub authentication_strategy: Option<String>,
    pub auto_minor_version_upgrade: Option<bool>,
    pub broker_arn: Option<String>,
    pub broker_name: Option<String>,
    pub deployment_mode: Option<String>,
    pub encryption_options: Option<AwsAmazonMqBrokerEncryptionOptionsDetails>,
    pub engine_type: Option<String>,
    pub engine_version: Option<String>,
    pub host_instance_type: Option<String>,
    pub broker_id: Option<String>,
    pub ldap_server_metadata: Option<AwsAmazonMqBrokerLdapServerMetadataDetails>,
    pub logs: Option<AwsAmazonMqBrokerLogsDetails>,
    pub maintenance_window_start_time: Option<AwsAmazonMqBrokerMaintenanceWindowStartTimeDetails>,
    pub publicly_accessible: Option<bool>,
    pub security_groups: Option<Vec<String>>,
    pub storage_type: Option<String>,
    pub subnet_ids: Option<Vec<String>>,
    pub users: Option<Vec<AwsAmazonMqBrokerUsersDetails>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsAmazonMqBrokerEncryptionOptionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsAmazonMqBrokerEncryptionOptionsDetails {
    pub kms_key_id: Option<String>,
    pub use_aws_owned_key: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsAmazonMqBrokerLdapServerMetadataDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsAmazonMqBrokerLdapServerMetadataDetails {
    pub hosts: Option<Vec<String>>,
    pub role_base: Option<String>,
    pub role_name: Option<String>,
    pub role_search_matching: Option<String>,
    pub role_search_subtree: Option<bool>,
    pub service_account_username: Option<String>,
    pub user_base: Option<String>,
    pub user_role_name: Option<String>,
    pub user_search_matching: Option<String>,
    pub user_search_subtree: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsAmazonMqBrokerLogsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsAmazonMqBrokerLogsDetails {
    pub audit: Option<bool>,
    pub general: Option<bool>,
    pub audit_log_group: Option<String>,
    pub general_log_group: Option<String>,
    pub pending: Option<AwsAmazonMqBrokerLogsPendingDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsAmazonMqBrokerLogsPendingDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsAmazonMqBrokerLogsPendingDetails {
    pub audit: Option<bool>,
    pub general: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsAmazonMqBrokerMaintenanceWindowStartTimeDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsAmazonMqBrokerMaintenanceWindowStartTimeDetails {
    pub day_of_week: Option<String>,
    pub time_of_day: Option<String>,
    pub time_zone: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsAmazonMqBrokerUsersDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsAmazonMqBrokerUsersDetails {
    pub pending_change: Option<String>,
    pub username: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsAppSyncGraphQlApiDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsAppSyncGraphQlApiDetails {
    pub api_id: Option<String>,
    pub id: Option<String>,
    pub open_id_connect_config: Option<AwsAppSyncGraphQlApiOpenIdConnectConfigDetails>,
    pub name: Option<String>,
    pub lambda_authorizer_config: Option<AwsAppSyncGraphQlApiLambdaAuthorizerConfigDetails>,
    pub xray_enabled: Option<bool>,
    pub arn: Option<String>,
    pub user_pool_config: Option<AwsAppSyncGraphQlApiUserPoolConfigDetails>,
    pub authentication_type: Option<String>,
    pub log_config: Option<AwsAppSyncGraphQlApiLogConfigDetails>,
    pub additional_authentication_providers: Option<Vec<AwsAppSyncGraphQlApiAdditionalAuthenticationProvidersDetails>>,
    pub waf_web_acl_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsAppSyncGraphQlApiOpenIdConnectConfigDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsAppSyncGraphQlApiOpenIdConnectConfigDetails {
    pub auth_tt_l: Option<i64>,
    pub client_id: Option<String>,
    pub iat_tt_l: Option<i64>,
    pub issuer: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsAppSyncGraphQlApiLambdaAuthorizerConfigDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsAppSyncGraphQlApiLambdaAuthorizerConfigDetails {
    pub authorizer_result_ttl_in_seconds: Option<i32>,
    pub authorizer_uri: Option<String>,
    pub identity_validation_expression: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsAppSyncGraphQlApiUserPoolConfigDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsAppSyncGraphQlApiUserPoolConfigDetails {
    pub app_id_client_regex: Option<String>,
    pub aws_region: Option<String>,
    pub default_action: Option<String>,
    pub user_pool_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsAppSyncGraphQlApiLogConfigDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsAppSyncGraphQlApiLogConfigDetails {
    pub cloud_watch_logs_role_arn: Option<String>,
    pub exclude_verbose_content: Option<bool>,
    pub field_log_level: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsAppSyncGraphQlApiAdditionalAuthenticationProvidersDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsAppSyncGraphQlApiAdditionalAuthenticationProvidersDetails {
    pub authentication_type: Option<String>,
    pub lambda_authorizer_config: Option<AwsAppSyncGraphQlApiLambdaAuthorizerConfigDetails>,
    pub open_id_connect_config: Option<AwsAppSyncGraphQlApiOpenIdConnectConfigDetails>,
    pub user_pool_config: Option<AwsAppSyncGraphQlApiUserPoolConfigDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEventSchemasRegistryDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEventSchemasRegistryDetails {
    pub description: Option<String>,
    pub registry_arn: Option<String>,
    pub registry_name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsGuardDutyDetectorDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsGuardDutyDetectorDetails {
    pub data_sources: Option<AwsGuardDutyDetectorDataSourcesDetails>,
    pub features: Option<Vec<AwsGuardDutyDetectorFeaturesDetails>>,
    pub finding_publishing_frequency: Option<String>,
    pub service_role: Option<String>,
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsGuardDutyDetectorDataSourcesDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsGuardDutyDetectorDataSourcesDetails {
    pub cloud_trail: Option<AwsGuardDutyDetectorDataSourcesCloudTrailDetails>,
    pub dns_logs: Option<AwsGuardDutyDetectorDataSourcesDnsLogsDetails>,
    pub flow_logs: Option<AwsGuardDutyDetectorDataSourcesFlowLogsDetails>,
    pub kubernetes: Option<AwsGuardDutyDetectorDataSourcesKubernetesDetails>,
    pub malware_protection: Option<AwsGuardDutyDetectorDataSourcesMalwareProtectionDetails>,
    pub s3_logs: Option<AwsGuardDutyDetectorDataSourcesS3LogsDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsGuardDutyDetectorDataSourcesCloudTrailDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsGuardDutyDetectorDataSourcesCloudTrailDetails {
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsGuardDutyDetectorDataSourcesDnsLogsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsGuardDutyDetectorDataSourcesDnsLogsDetails {
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsGuardDutyDetectorDataSourcesFlowLogsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsGuardDutyDetectorDataSourcesFlowLogsDetails {
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsGuardDutyDetectorDataSourcesKubernetesDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsGuardDutyDetectorDataSourcesKubernetesDetails {
    pub audit_logs: Option<AwsGuardDutyDetectorDataSourcesKubernetesAuditLogsDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsGuardDutyDetectorDataSourcesKubernetesAuditLogsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsGuardDutyDetectorDataSourcesKubernetesAuditLogsDetails {
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsGuardDutyDetectorDataSourcesMalwareProtectionDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsGuardDutyDetectorDataSourcesMalwareProtectionDetails {
    pub scan_ec2_instance_with_findings: Option<AwsGuardDutyDetectorDataSourcesMalwareProtectionScanEc2InstanceWithFindingsDetails>,
    pub service_role: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsGuardDutyDetectorDataSourcesMalwareProtectionScanEc2InstanceWithFindingsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsGuardDutyDetectorDataSourcesMalwareProtectionScanEc2InstanceWithFindingsDetails {
    pub ebs_volumes: Option<AwsGuardDutyDetectorDataSourcesMalwareProtectionScanEc2InstanceWithFindingsEbsVolumesDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsGuardDutyDetectorDataSourcesMalwareProtectionScanEc2InstanceWithFindingsEbsVolumesDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsGuardDutyDetectorDataSourcesMalwareProtectionScanEc2InstanceWithFindingsEbsVolumesDetails {
    pub reason: Option<String>,
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsGuardDutyDetectorDataSourcesS3LogsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsGuardDutyDetectorDataSourcesS3LogsDetails {
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsGuardDutyDetectorFeaturesDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsGuardDutyDetectorFeaturesDetails {
    pub name: Option<String>,
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsStepFunctionStateMachineDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsStepFunctionStateMachineDetails {
    pub label: Option<String>,
    pub logging_configuration: Option<AwsStepFunctionStateMachineLoggingConfigurationDetails>,
    pub name: Option<String>,
    pub role_arn: Option<String>,
    pub state_machine_arn: Option<String>,
    pub status: Option<String>,
    pub tracing_configuration: Option<AwsStepFunctionStateMachineTracingConfigurationDetails>,
    pub r#type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsStepFunctionStateMachineLoggingConfigurationDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsStepFunctionStateMachineLoggingConfigurationDetails {
    pub destinations: Option<Vec<AwsStepFunctionStateMachineLoggingConfigurationDestinationsDetails>>,
    pub include_execution_data: Option<bool>,
    pub level: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsStepFunctionStateMachineLoggingConfigurationDestinationsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsStepFunctionStateMachineLoggingConfigurationDestinationsDetails {
    pub cloud_watch_logs_log_group: Option<AwsStepFunctionStateMachineLoggingConfigurationDestinationsCloudWatchLogsLogGroupDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsStepFunctionStateMachineLoggingConfigurationDestinationsCloudWatchLogsLogGroupDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsStepFunctionStateMachineLoggingConfigurationDestinationsCloudWatchLogsLogGroupDetails {
    pub log_group_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsStepFunctionStateMachineTracingConfigurationDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsStepFunctionStateMachineTracingConfigurationDetails {
    pub enabled: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsAthenaWorkGroupDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsAthenaWorkGroupDetails {
    pub name: Option<String>,
    pub description: Option<String>,
    pub state: Option<String>,
    pub configuration: Option<AwsAthenaWorkGroupConfigurationDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsAthenaWorkGroupConfigurationDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsAthenaWorkGroupConfigurationDetails {
    pub result_configuration: Option<AwsAthenaWorkGroupConfigurationResultConfigurationDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsAthenaWorkGroupConfigurationResultConfigurationDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsAthenaWorkGroupConfigurationResultConfigurationDetails {
    pub encryption_configuration: Option<AwsAthenaWorkGroupConfigurationResultConfigurationEncryptionConfigurationDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsAthenaWorkGroupConfigurationResultConfigurationEncryptionConfigurationDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsAthenaWorkGroupConfigurationResultConfigurationEncryptionConfigurationDetails {
    pub encryption_option: Option<String>,
    pub kms_key: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEventsEventbusDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEventsEventbusDetails {
    pub arn: Option<String>,
    pub name: Option<String>,
    pub policy: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsDmsEndpointDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsDmsEndpointDetails {
    pub certificate_arn: Option<String>,
    pub database_name: Option<String>,
    pub endpoint_arn: Option<String>,
    pub endpoint_identifier: Option<String>,
    pub endpoint_type: Option<String>,
    pub engine_name: Option<String>,
    pub external_id: Option<String>,
    pub extra_connection_attributes: Option<String>,
    pub kms_key_id: Option<String>,
    pub port: Option<i32>,
    pub server_name: Option<String>,
    pub ssl_mode: Option<String>,
    pub username: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEventsEndpointDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEventsEndpointDetails {
    pub arn: Option<String>,
    pub description: Option<String>,
    pub endpoint_id: Option<String>,
    pub endpoint_url: Option<String>,
    pub event_buses: Option<Vec<AwsEventsEndpointEventBusesDetails>>,
    pub name: Option<String>,
    pub replication_config: Option<AwsEventsEndpointReplicationConfigDetails>,
    pub role_arn: Option<String>,
    pub routing_config: Option<AwsEventsEndpointRoutingConfigDetails>,
    pub state: Option<String>,
    pub state_reason: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEventsEndpointEventBusesDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEventsEndpointEventBusesDetails {
    pub event_bus_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEventsEndpointReplicationConfigDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEventsEndpointReplicationConfigDetails {
    pub state: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEventsEndpointRoutingConfigDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEventsEndpointRoutingConfigDetails {
    pub failover_config: Option<AwsEventsEndpointRoutingConfigFailoverConfigDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEventsEndpointRoutingConfigFailoverConfigDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEventsEndpointRoutingConfigFailoverConfigDetails {
    pub primary: Option<AwsEventsEndpointRoutingConfigFailoverConfigPrimaryDetails>,
    pub secondary: Option<AwsEventsEndpointRoutingConfigFailoverConfigSecondaryDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEventsEndpointRoutingConfigFailoverConfigPrimaryDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEventsEndpointRoutingConfigFailoverConfigPrimaryDetails {
    pub health_check: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEventsEndpointRoutingConfigFailoverConfigSecondaryDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEventsEndpointRoutingConfigFailoverConfigSecondaryDetails {
    pub route: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsDmsReplicationTaskDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsDmsReplicationTaskDetails {
    pub cdc_start_position: Option<String>,
    pub cdc_start_time: Option<String>,
    pub cdc_stop_position: Option<String>,
    pub migration_type: Option<String>,
    pub id: Option<String>,
    pub resource_identifier: Option<String>,
    pub replication_instance_arn: Option<String>,
    pub replication_task_identifier: Option<String>,
    pub replication_task_settings: Option<String>,
    pub source_endpoint_arn: Option<String>,
    pub table_mappings: Option<String>,
    pub target_endpoint_arn: Option<String>,
    pub task_data: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsDmsReplicationInstanceDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsDmsReplicationInstanceDetails {
    pub allocated_storage: Option<i32>,
    pub auto_minor_version_upgrade: Option<bool>,
    pub availability_zone: Option<String>,
    pub engine_version: Option<String>,
    pub kms_key_id: Option<String>,
    pub multi_az: Option<bool>,
    pub preferred_maintenance_window: Option<String>,
    pub publicly_accessible: Option<bool>,
    pub replication_instance_class: Option<String>,
    pub replication_instance_identifier: Option<String>,
    pub replication_subnet_group: Option<AwsDmsReplicationInstanceReplicationSubnetGroupDetails>,
    pub vpc_security_groups: Option<Vec<AwsDmsReplicationInstanceVpcSecurityGroupsDetails>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsDmsReplicationInstanceReplicationSubnetGroupDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsDmsReplicationInstanceReplicationSubnetGroupDetails {
    pub replication_subnet_group_identifier: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsDmsReplicationInstanceVpcSecurityGroupsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsDmsReplicationInstanceVpcSecurityGroupsDetails {
    pub vpc_security_group_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRoute53HostedZoneDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsRoute53HostedZoneDetails {
    pub hosted_zone: Option<AwsRoute53HostedZoneObjectDetails>,
    pub vpcs: Option<Vec<AwsRoute53HostedZoneVpcDetails>>,
    pub name_servers: Option<Vec<String>>,
    pub query_logging_config: Option<AwsRoute53QueryLoggingConfigDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRoute53HostedZoneObjectDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsRoute53HostedZoneObjectDetails {
    pub id: Option<String>,
    pub name: Option<String>,
    pub config: Option<AwsRoute53HostedZoneConfigDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRoute53HostedZoneConfigDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsRoute53HostedZoneConfigDetails {
    pub comment: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRoute53HostedZoneVpcDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsRoute53HostedZoneVpcDetails {
    pub id: Option<String>,
    pub region: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsRoute53QueryLoggingConfigDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsRoute53QueryLoggingConfigDetails {
    pub cloud_watch_logs_log_group_arn: Option<CloudWatchLogsLogGroupArnConfigDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#CloudWatchLogsLogGroupArnConfigDetails")]
#[derive(Debug, Clone, Default)]
pub struct CloudWatchLogsLogGroupArnConfigDetails {
    pub cloud_watch_logs_log_group_arn: Option<String>,
    pub hosted_zone_id: Option<String>,
    pub id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsMskClusterDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsMskClusterDetails {
    pub cluster_info: Option<AwsMskClusterClusterInfoDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsMskClusterClusterInfoDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsMskClusterClusterInfoDetails {
    pub encryption_info: Option<AwsMskClusterClusterInfoEncryptionInfoDetails>,
    pub current_version: Option<String>,
    pub number_of_broker_nodes: Option<i32>,
    pub cluster_name: Option<String>,
    pub client_authentication: Option<AwsMskClusterClusterInfoClientAuthenticationDetails>,
    pub enhanced_monitoring: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsMskClusterClusterInfoEncryptionInfoDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsMskClusterClusterInfoEncryptionInfoDetails {
    pub encryption_in_transit: Option<AwsMskClusterClusterInfoEncryptionInfoEncryptionInTransitDetails>,
    pub encryption_at_rest: Option<AwsMskClusterClusterInfoEncryptionInfoEncryptionAtRestDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsMskClusterClusterInfoEncryptionInfoEncryptionInTransitDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsMskClusterClusterInfoEncryptionInfoEncryptionInTransitDetails {
    pub in_cluster: Option<bool>,
    pub client_broker: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsMskClusterClusterInfoEncryptionInfoEncryptionAtRestDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsMskClusterClusterInfoEncryptionInfoEncryptionAtRestDetails {
    pub data_volume_kms_key_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsMskClusterClusterInfoClientAuthenticationDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsMskClusterClusterInfoClientAuthenticationDetails {
    pub sasl: Option<AwsMskClusterClusterInfoClientAuthenticationSaslDetails>,
    pub unauthenticated: Option<AwsMskClusterClusterInfoClientAuthenticationUnauthenticatedDetails>,
    pub tls: Option<AwsMskClusterClusterInfoClientAuthenticationTlsDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsMskClusterClusterInfoClientAuthenticationSaslDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsMskClusterClusterInfoClientAuthenticationSaslDetails {
    pub iam: Option<AwsMskClusterClusterInfoClientAuthenticationSaslIamDetails>,
    pub scram: Option<AwsMskClusterClusterInfoClientAuthenticationSaslScramDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsMskClusterClusterInfoClientAuthenticationSaslIamDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsMskClusterClusterInfoClientAuthenticationSaslIamDetails {
    pub enabled: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsMskClusterClusterInfoClientAuthenticationSaslScramDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsMskClusterClusterInfoClientAuthenticationSaslScramDetails {
    pub enabled: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsMskClusterClusterInfoClientAuthenticationUnauthenticatedDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsMskClusterClusterInfoClientAuthenticationUnauthenticatedDetails {
    pub enabled: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsMskClusterClusterInfoClientAuthenticationTlsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsMskClusterClusterInfoClientAuthenticationTlsDetails {
    pub certificate_authority_arn_list: Option<Vec<String>>,
    pub enabled: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3AccessPointDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3AccessPointDetails {
    pub access_point_arn: Option<String>,
    pub alias: Option<String>,
    pub bucket: Option<String>,
    pub bucket_account_id: Option<String>,
    pub name: Option<String>,
    pub network_origin: Option<String>,
    pub public_access_block_configuration: Option<AwsS3AccountPublicAccessBlockDetails>,
    pub vpc_configuration: Option<AwsS3AccessPointVpcConfigurationDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3AccessPointVpcConfigurationDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3AccessPointVpcConfigurationDetails {
    pub vpc_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2ClientVpnEndpointDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2ClientVpnEndpointDetails {
    pub client_vpn_endpoint_id: Option<String>,
    pub description: Option<String>,
    pub client_cidr_block: Option<String>,
    pub dns_server: Option<Vec<String>>,
    pub split_tunnel: Option<bool>,
    pub transport_protocol: Option<String>,
    pub vpn_port: Option<i32>,
    pub server_certificate_arn: Option<String>,
    pub authentication_options: Option<Vec<AwsEc2ClientVpnEndpointAuthenticationOptionsDetails>>,
    pub connection_log_options: Option<AwsEc2ClientVpnEndpointConnectionLogOptionsDetails>,
    pub security_group_id_set: Option<Vec<String>>,
    pub vpc_id: Option<String>,
    pub self_service_portal_url: Option<String>,
    pub client_connect_options: Option<AwsEc2ClientVpnEndpointClientConnectOptionsDetails>,
    pub session_timeout_hours: Option<i32>,
    pub client_login_banner_options: Option<AwsEc2ClientVpnEndpointClientLoginBannerOptionsDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2ClientVpnEndpointAuthenticationOptionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2ClientVpnEndpointAuthenticationOptionsDetails {
    pub r#type: Option<String>,
    pub active_directory: Option<AwsEc2ClientVpnEndpointAuthenticationOptionsActiveDirectoryDetails>,
    pub mutual_authentication: Option<AwsEc2ClientVpnEndpointAuthenticationOptionsMutualAuthenticationDetails>,
    pub federated_authentication: Option<AwsEc2ClientVpnEndpointAuthenticationOptionsFederatedAuthenticationDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2ClientVpnEndpointAuthenticationOptionsActiveDirectoryDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2ClientVpnEndpointAuthenticationOptionsActiveDirectoryDetails {
    pub directory_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2ClientVpnEndpointAuthenticationOptionsMutualAuthenticationDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2ClientVpnEndpointAuthenticationOptionsMutualAuthenticationDetails {
    pub client_root_certificate_chain: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2ClientVpnEndpointAuthenticationOptionsFederatedAuthenticationDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2ClientVpnEndpointAuthenticationOptionsFederatedAuthenticationDetails {
    pub saml_provider_arn: Option<String>,
    pub self_service_saml_provider_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2ClientVpnEndpointConnectionLogOptionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2ClientVpnEndpointConnectionLogOptionsDetails {
    pub enabled: Option<bool>,
    pub cloudwatch_log_group: Option<String>,
    pub cloudwatch_log_stream: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2ClientVpnEndpointClientConnectOptionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2ClientVpnEndpointClientConnectOptionsDetails {
    pub enabled: Option<bool>,
    pub lambda_function_arn: Option<String>,
    pub status: Option<AwsEc2ClientVpnEndpointClientConnectOptionsStatusDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2ClientVpnEndpointClientConnectOptionsStatusDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2ClientVpnEndpointClientConnectOptionsStatusDetails {
    pub code: Option<String>,
    pub message: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2ClientVpnEndpointClientLoginBannerOptionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2ClientVpnEndpointClientLoginBannerOptionsDetails {
    pub enabled: Option<bool>,
    pub banner_text: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#CodeRepositoryDetails")]
#[derive(Debug, Clone, Default)]
pub struct CodeRepositoryDetails {
    pub provider_type: Option<String>,
    pub project_name: Option<String>,
    pub code_security_integration_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#Compliance")]
#[derive(Debug, Clone, Default)]
pub struct Compliance {
    pub status: Option<String>,
    pub related_requirements: Option<Vec<String>>,
    pub status_reasons: Option<Vec<StatusReason>>,
    pub security_control_id: Option<String>,
    pub associated_standards: Option<Vec<AssociatedStandard>>,
    pub security_control_parameters: Option<Vec<SecurityControlParameter>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#StatusReason")]
#[derive(Debug, Clone, Default)]
pub struct StatusReason {
    pub reason_code: String,
    pub description: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AssociatedStandard")]
#[derive(Debug, Clone, Default)]
pub struct AssociatedStandard {
    pub standards_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#SecurityControlParameter")]
#[derive(Debug, Clone, Default)]
pub struct SecurityControlParameter {
    pub name: Option<String>,
    pub value: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#Workflow")]
#[derive(Debug, Clone, Default)]
pub struct Workflow {
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#Note")]
#[derive(Debug, Clone, Default)]
pub struct Note {
    pub text: String,
    pub updated_by: String,
    pub updated_at: String,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#Vulnerability")]
#[derive(Debug, Clone, Default)]
pub struct Vulnerability {
    pub id: String,
    pub vulnerable_packages: Option<Vec<SoftwarePackage>>,
    pub cvss: Option<Vec<Cvss>>,
    pub related_vulnerabilities: Option<Vec<String>>,
    pub vendor: Option<VulnerabilityVendor>,
    pub reference_urls: Option<Vec<String>>,
    pub fix_available: Option<String>,
    pub epss_score: Option<f64>,
    pub exploit_available: Option<String>,
    pub last_known_exploit_at: Option<String>,
    pub code_vulnerabilities: Option<Vec<VulnerabilityCodeVulnerabilities>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#SoftwarePackage")]
#[derive(Debug, Clone, Default)]
pub struct SoftwarePackage {
    pub name: Option<String>,
    pub version: Option<String>,
    pub epoch: Option<String>,
    pub release: Option<String>,
    pub architecture: Option<String>,
    pub package_manager: Option<String>,
    pub file_path: Option<String>,
    pub fixed_in_version: Option<String>,
    pub remediation: Option<String>,
    pub source_layer_hash: Option<String>,
    pub source_layer_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#Cvss")]
#[derive(Debug, Clone, Default)]
pub struct Cvss {
    pub version: Option<String>,
    pub base_score: Option<f64>,
    pub base_vector: Option<String>,
    pub source: Option<String>,
    pub adjustments: Option<Vec<Adjustment>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#Adjustment")]
#[derive(Debug, Clone, Default)]
pub struct Adjustment {
    pub metric: Option<String>,
    pub reason: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#VulnerabilityVendor")]
#[derive(Debug, Clone, Default)]
pub struct VulnerabilityVendor {
    pub name: String,
    pub url: Option<String>,
    pub vendor_severity: Option<String>,
    pub vendor_created_at: Option<String>,
    pub vendor_updated_at: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#VulnerabilityCodeVulnerabilities")]
#[derive(Debug, Clone, Default)]
pub struct VulnerabilityCodeVulnerabilities {
    pub cwes: Option<Vec<String>>,
    pub file_path: Option<CodeVulnerabilitiesFilePath>,
    pub source_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#CodeVulnerabilitiesFilePath")]
#[derive(Debug, Clone, Default)]
pub struct CodeVulnerabilitiesFilePath {
    pub end_line: Option<i32>,
    pub file_name: Option<String>,
    pub file_path: Option<String>,
    pub start_line: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#PatchSummary")]
#[derive(Debug, Clone, Default)]
pub struct PatchSummary {
    pub id: String,
    pub installed_count: Option<i32>,
    pub missing_count: Option<i32>,
    pub failed_count: Option<i32>,
    pub installed_other_count: Option<i32>,
    pub installed_rejected_count: Option<i32>,
    pub installed_pending_reboot: Option<i32>,
    pub operation_start_time: Option<String>,
    pub operation_end_time: Option<String>,
    pub reboot_option: Option<String>,
    pub operation: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#Action")]
#[derive(Debug, Clone, Default)]
pub struct Action {
    pub action_type: Option<String>,
    pub network_connection_action: Option<NetworkConnectionAction>,
    pub aws_api_call_action: Option<AwsApiCallAction>,
    pub dns_request_action: Option<DnsRequestAction>,
    pub port_probe_action: Option<PortProbeAction>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#NetworkConnectionAction")]
#[derive(Debug, Clone, Default)]
pub struct NetworkConnectionAction {
    pub connection_direction: Option<String>,
    pub remote_ip_details: Option<ActionRemoteIpDetails>,
    pub remote_port_details: Option<ActionRemotePortDetails>,
    pub local_port_details: Option<ActionLocalPortDetails>,
    pub protocol: Option<String>,
    pub blocked: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#ActionRemoteIpDetails")]
#[derive(Debug, Clone, Default)]
pub struct ActionRemoteIpDetails {
    pub ip_address_v4: Option<String>,
    pub organization: Option<IpOrganizationDetails>,
    pub country: Option<Country>,
    pub city: Option<City>,
    pub geo_location: Option<GeoLocation>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#IpOrganizationDetails")]
#[derive(Debug, Clone, Default)]
pub struct IpOrganizationDetails {
    pub asn: Option<i32>,
    pub asn_org: Option<String>,
    pub isp: Option<String>,
    pub org: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#Country")]
#[derive(Debug, Clone, Default)]
pub struct Country {
    pub country_code: Option<String>,
    pub country_name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#City")]
#[derive(Debug, Clone, Default)]
pub struct City {
    pub city_name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#GeoLocation")]
#[derive(Debug, Clone, Default)]
pub struct GeoLocation {
    pub lon: Option<f64>,
    pub lat: Option<f64>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#ActionRemotePortDetails")]
#[derive(Debug, Clone, Default)]
pub struct ActionRemotePortDetails {
    pub port: Option<i32>,
    pub port_name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#ActionLocalPortDetails")]
#[derive(Debug, Clone, Default)]
pub struct ActionLocalPortDetails {
    pub port: Option<i32>,
    pub port_name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsApiCallAction")]
#[derive(Debug, Clone, Default)]
pub struct AwsApiCallAction {
    pub api: Option<String>,
    pub service_name: Option<String>,
    pub caller_type: Option<String>,
    pub remote_ip_details: Option<ActionRemoteIpDetails>,
    pub domain_details: Option<AwsApiCallActionDomainDetails>,
    pub affected_resources: Option<std::collections::HashMap<String, String>>,
    pub first_seen: Option<String>,
    pub last_seen: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsApiCallActionDomainDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsApiCallActionDomainDetails {
    pub domain: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#DnsRequestAction")]
#[derive(Debug, Clone, Default)]
pub struct DnsRequestAction {
    pub domain: Option<String>,
    pub protocol: Option<String>,
    pub blocked: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#PortProbeAction")]
#[derive(Debug, Clone, Default)]
pub struct PortProbeAction {
    pub port_probe_details: Option<Vec<PortProbeDetail>>,
    pub blocked: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#PortProbeDetail")]
#[derive(Debug, Clone, Default)]
pub struct PortProbeDetail {
    pub local_port_details: Option<ActionLocalPortDetails>,
    pub local_ip_details: Option<ActionLocalIpDetails>,
    pub remote_ip_details: Option<ActionRemoteIpDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#ActionLocalIpDetails")]
#[derive(Debug, Clone, Default)]
pub struct ActionLocalIpDetails {
    pub ip_address_v4: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#FindingProviderFields")]
#[derive(Debug, Clone, Default)]
pub struct FindingProviderFields {
    pub confidence: Option<i32>,
    pub criticality: Option<i32>,
    pub related_findings: Option<Vec<RelatedFinding>>,
    pub severity: Option<FindingProviderSeverity>,
    pub types: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#FindingProviderSeverity")]
#[derive(Debug, Clone, Default)]
pub struct FindingProviderSeverity {
    pub label: Option<String>,
    pub original: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#GeneratorDetails")]
#[derive(Debug, Clone, Default)]
pub struct GeneratorDetails {
    pub name: Option<String>,
    pub description: Option<String>,
    pub labels: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#Detection")]
#[derive(Debug, Clone, Default)]
pub struct Detection {
    pub sequence: Option<Sequence>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#Sequence")]
#[derive(Debug, Clone, Default)]
pub struct Sequence {
    pub uid: Option<String>,
    pub actors: Option<Vec<Actor>>,
    pub endpoints: Option<Vec<NetworkEndpoint>>,
    pub signals: Option<Vec<Signal>>,
    pub sequence_indicators: Option<Vec<Indicator>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#Actor")]
#[derive(Debug, Clone, Default)]
pub struct Actor {
    pub id: Option<String>,
    pub user: Option<ActorUser>,
    pub session: Option<ActorSession>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#ActorUser")]
#[derive(Debug, Clone, Default)]
pub struct ActorUser {
    pub name: Option<String>,
    pub uid: Option<String>,
    pub r#type: Option<String>,
    pub credential_uid: Option<String>,
    pub account: Option<UserAccount>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#UserAccount")]
#[derive(Debug, Clone, Default)]
pub struct UserAccount {
    pub uid: Option<String>,
    pub name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#ActorSession")]
#[derive(Debug, Clone, Default)]
pub struct ActorSession {
    pub uid: Option<String>,
    pub mfa_status: Option<String>,
    pub created_time: Option<i64>,
    pub issuer: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#NetworkEndpoint")]
#[derive(Debug, Clone, Default)]
pub struct NetworkEndpoint {
    pub id: Option<String>,
    pub ip: Option<String>,
    pub domain: Option<String>,
    pub port: Option<i32>,
    pub location: Option<NetworkGeoLocation>,
    pub autonomous_system: Option<NetworkAutonomousSystem>,
    pub connection: Option<NetworkConnection>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#NetworkGeoLocation")]
#[derive(Debug, Clone, Default)]
pub struct NetworkGeoLocation {
    pub city: Option<String>,
    pub country: Option<String>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#NetworkAutonomousSystem")]
#[derive(Debug, Clone, Default)]
pub struct NetworkAutonomousSystem {
    pub name: Option<String>,
    pub number: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#NetworkConnection")]
#[derive(Debug, Clone, Default)]
pub struct NetworkConnection {
    pub direction: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#Signal")]
#[derive(Debug, Clone, Default)]
pub struct Signal {
    pub r#type: Option<String>,
    pub id: Option<String>,
    pub title: Option<String>,
    pub product_arn: Option<String>,
    pub resource_ids: Option<Vec<String>>,
    pub signal_indicators: Option<Vec<Indicator>>,
    pub name: Option<String>,
    pub created_at: Option<i64>,
    pub updated_at: Option<i64>,
    pub first_seen_at: Option<i64>,
    pub last_seen_at: Option<i64>,
    pub severity: Option<f64>,
    pub count: Option<i32>,
    pub actor_ids: Option<Vec<String>>,
    pub endpoint_ids: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#Indicator")]
#[derive(Debug, Clone, Default)]
pub struct Indicator {
    pub key: Option<String>,
    pub values: Option<Vec<String>>,
    pub title: Option<String>,
    pub r#type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsSecurityFindingIdentifier")]
#[derive(Debug, Clone, Default)]
pub struct AwsSecurityFindingIdentifier {
    pub id: String,
    pub product_arn: String,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#ConflictException")]
#[derive(Debug, Clone, Default)]
pub struct ConflictException {
    pub message: Option<String>,
    pub code: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#InternalServerException")]
#[derive(Debug, Clone, Default)]
pub struct InternalServerException {
    pub message: Option<String>,
    pub code: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#ThrottlingException")]
#[derive(Debug, Clone, Default)]
pub struct ThrottlingException {
    pub message: Option<String>,
    pub code: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#ValidationException")]
#[derive(Debug, Clone, Default)]
pub struct ValidationException {
    pub message: Option<String>,
    pub code: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#ResourceConflictException")]
#[derive(Debug, Clone, Default)]
pub struct ResourceConflictException {
    pub message: Option<String>,
    pub code: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#ServiceQuotaExceededException")]
#[derive(Debug, Clone, Default)]
pub struct ServiceQuotaExceededException {
    pub message: Option<String>,
    pub code: Option<String>,
}

#[smithy_macros::smithy(union_for = "com.amazonaws.securityhub#Criteria")]
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum Criteria {
    OcsfFindingCriteria(OcsfFindingFilters),
    ResourceCriteria(ResourcesFilters),
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#OcsfFindingFilters")]
#[derive(Debug, Clone, Default)]
pub struct OcsfFindingFilters {
    pub composite_filters: Option<Vec<CompositeFilter>>,
    pub composite_operator: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#CompositeFilter")]
#[derive(Debug, Clone, Default)]
pub struct CompositeFilter {
    pub string_filters: Option<Vec<OcsfStringFilter>>,
    pub date_filters: Option<Vec<OcsfDateFilter>>,
    pub boolean_filters: Option<Vec<OcsfBooleanFilter>>,
    pub number_filters: Option<Vec<OcsfNumberFilter>>,
    pub map_filters: Option<Vec<OcsfMapFilter>>,
    pub ip_filters: Option<Vec<OcsfIpFilter>>,
    pub nested_composite_filters: Option<Vec<CompositeFilter>>,
    pub operator: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#OcsfStringFilter")]
#[derive(Debug, Clone, Default)]
pub struct OcsfStringFilter {
    pub field_name: Option<String>,
    pub filter: Option<StringFilter>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#OcsfDateFilter")]
#[derive(Debug, Clone, Default)]
pub struct OcsfDateFilter {
    pub field_name: Option<String>,
    pub filter: Option<DateFilter>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#OcsfBooleanFilter")]
#[derive(Debug, Clone, Default)]
pub struct OcsfBooleanFilter {
    pub field_name: Option<String>,
    pub filter: Option<BooleanFilter>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#BooleanFilter")]
#[derive(Debug, Clone, Default)]
pub struct BooleanFilter {
    pub value: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#OcsfNumberFilter")]
#[derive(Debug, Clone, Default)]
pub struct OcsfNumberFilter {
    pub field_name: Option<String>,
    pub filter: Option<NumberFilter>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#OcsfMapFilter")]
#[derive(Debug, Clone, Default)]
pub struct OcsfMapFilter {
    pub field_name: Option<String>,
    pub filter: Option<MapFilter>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#OcsfIpFilter")]
#[derive(Debug, Clone, Default)]
pub struct OcsfIpFilter {
    pub field_name: Option<String>,
    pub filter: Option<IpFilter>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#IpFilter")]
#[derive(Debug, Clone, Default)]
pub struct IpFilter {
    pub cidr: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#ResourcesFilters")]
#[derive(Debug, Clone, Default)]
pub struct ResourcesFilters {
    pub composite_filters: Option<Vec<ResourcesCompositeFilter>>,
    pub composite_operator: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#ResourcesCompositeFilter")]
#[derive(Debug, Clone, Default)]
pub struct ResourcesCompositeFilter {
    pub string_filters: Option<Vec<ResourcesStringFilter>>,
    pub date_filters: Option<Vec<ResourcesDateFilter>>,
    pub number_filters: Option<Vec<ResourcesNumberFilter>>,
    pub map_filters: Option<Vec<ResourcesMapFilter>>,
    pub nested_composite_filters: Option<Vec<ResourcesCompositeFilter>>,
    pub operator: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#ResourcesStringFilter")]
#[derive(Debug, Clone, Default)]
pub struct ResourcesStringFilter {
    pub field_name: Option<String>,
    pub filter: Option<StringFilter>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#ResourcesDateFilter")]
#[derive(Debug, Clone, Default)]
pub struct ResourcesDateFilter {
    pub field_name: Option<String>,
    pub filter: Option<DateFilter>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#ResourcesNumberFilter")]
#[derive(Debug, Clone, Default)]
pub struct ResourcesNumberFilter {
    pub field_name: Option<String>,
    pub filter: Option<NumberFilter>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#ResourcesMapFilter")]
#[derive(Debug, Clone, Default)]
pub struct ResourcesMapFilter {
    pub field_name: Option<String>,
    pub filter: Option<MapFilter>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AutomationRulesActionV2")]
#[derive(Debug, Clone, Default)]
pub struct AutomationRulesActionV2 {
    pub r#type: String,
    pub finding_fields_update: Option<AutomationRulesFindingFieldsUpdateV2>,
    pub external_integration_configuration: Option<ExternalIntegrationConfiguration>,
    pub resource_fields_update: Option<AutomationRulesResourceFieldsUpdateV2>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AutomationRulesFindingFieldsUpdateV2")]
#[derive(Debug, Clone, Default)]
pub struct AutomationRulesFindingFieldsUpdateV2 {
    pub severity_id: Option<i32>,
    pub comment: Option<String>,
    pub status_id: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#ExternalIntegrationConfiguration")]
#[derive(Debug, Clone, Default)]
pub struct ExternalIntegrationConfiguration {
    pub connector_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AutomationRulesResourceFieldsUpdateV2")]
#[derive(Debug, Clone, Default)]
pub struct AutomationRulesResourceFieldsUpdateV2 {
    pub criticality: String,
}

#[smithy_macros::smithy(union_for = "com.amazonaws.securityhub#Policy")]
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum Policy {
    SecurityHub(SecurityHubPolicy),
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#SecurityHubPolicy")]
#[derive(Debug, Clone, Default)]
pub struct SecurityHubPolicy {
    pub service_enabled: Option<bool>,
    pub enabled_standard_identifiers: Option<Vec<String>>,
    pub security_controls_configuration: Option<SecurityControlsConfiguration>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#SecurityControlsConfiguration")]
#[derive(Debug, Clone, Default)]
pub struct SecurityControlsConfiguration {
    pub enabled_security_control_identifiers: Option<Vec<String>>,
    pub disabled_security_control_identifiers: Option<Vec<String>>,
    pub security_control_custom_parameters: Option<Vec<SecurityControlCustomParameter>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#SecurityControlCustomParameter")]
#[derive(Debug, Clone, Default)]
pub struct SecurityControlCustomParameter {
    pub security_control_id: Option<String>,
    pub parameters: Option<std::collections::HashMap<String, ParameterConfiguration>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AzureProviderConfiguration")]
#[derive(Debug, Clone, Default)]
pub struct AzureProviderConfiguration {
    pub aws_config_connector_arn: String,
    pub scope_configuration: AzureScopeConfiguration,
    pub azure_regions: Vec<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AzureScopeConfiguration")]
#[derive(Debug, Clone, Default)]
pub struct AzureScopeConfiguration {
    pub scope_type: String,
    pub scope_values: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#GcpProviderConfiguration")]
#[derive(Debug, Clone, Default)]
pub struct GcpProviderConfiguration {
    pub aws_config_connector_arn: String,
    pub scope_configuration: GcpScopeConfiguration,
    pub gcp_regions: Vec<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#GcpScopeConfiguration")]
#[derive(Debug, Clone, Default)]
pub struct GcpScopeConfiguration {
    pub scope_type: String,
    pub scope_values: Option<Vec<String>>,
}
