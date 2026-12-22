// SPDX-License-Identifier: CC0-1.0

//! The finding format's per-resource detail shapes, part 1: `AwsAutoScalingAutoScalingGroupDetails`
//! through `AwsCertificateManagerCertificateRenewalSummary` in the generator's own order.
//!
//! One concern — the shapes a finding's `Resources[].Details` ([`ResourceDetails`]) reaches —
//! held in two files because no file in this repository may exceed its line limit, and the
//! generated set of them is far longer than that on its own. [`super`] re-exports everything
//! declared here, so every path that named one of these shapes still resolves.

#![allow(unused_imports)]

use super::*;

// The derive below expands to an invocation of the LOCAL declarative `smithy!` macro, which
// this line is what emits into this module: a `macro_rules!` is in textual scope only from
// its own definition onwards, so the parent's copy of it does not reach a child module
// declared above it.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-securityhub-securityhubapiservice.json");

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsAutoScalingAutoScalingGroupDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsAutoScalingAutoScalingGroupDetails {
    pub launch_configuration_name: Option<String>,
    pub load_balancer_names: Option<Vec<String>>,
    pub health_check_type: Option<String>,
    pub health_check_grace_period: Option<i32>,
    pub created_time: Option<String>,
    pub mixed_instances_policy: Option<AwsAutoScalingAutoScalingGroupMixedInstancesPolicyDetails>,
    pub availability_zones: Option<Vec<AwsAutoScalingAutoScalingGroupAvailabilityZonesListDetails>>,
    pub launch_template: Option<AwsAutoScalingAutoScalingGroupLaunchTemplateLaunchTemplateSpecification>,
    pub capacity_rebalance: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsAutoScalingAutoScalingGroupMixedInstancesPolicyDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsAutoScalingAutoScalingGroupMixedInstancesPolicyDetails {
    pub instances_distribution: Option<AwsAutoScalingAutoScalingGroupMixedInstancesPolicyInstancesDistributionDetails>,
    pub launch_template: Option<AwsAutoScalingAutoScalingGroupMixedInstancesPolicyLaunchTemplateDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsAutoScalingAutoScalingGroupMixedInstancesPolicyInstancesDistributionDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsAutoScalingAutoScalingGroupMixedInstancesPolicyInstancesDistributionDetails {
    pub on_demand_allocation_strategy: Option<String>,
    pub on_demand_base_capacity: Option<i32>,
    pub on_demand_percentage_above_base_capacity: Option<i32>,
    pub spot_allocation_strategy: Option<String>,
    pub spot_instance_pools: Option<i32>,
    pub spot_max_price: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsAutoScalingAutoScalingGroupMixedInstancesPolicyLaunchTemplateDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsAutoScalingAutoScalingGroupMixedInstancesPolicyLaunchTemplateDetails {
    pub launch_template_specification: Option<AwsAutoScalingAutoScalingGroupMixedInstancesPolicyLaunchTemplateLaunchTemplateSpecification>,
    pub overrides: Option<Vec<AwsAutoScalingAutoScalingGroupMixedInstancesPolicyLaunchTemplateOverridesListDetails>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsAutoScalingAutoScalingGroupMixedInstancesPolicyLaunchTemplateLaunchTemplateSpecification")]
#[derive(Debug, Clone, Default)]
pub struct AwsAutoScalingAutoScalingGroupMixedInstancesPolicyLaunchTemplateLaunchTemplateSpecification {
    pub launch_template_id: Option<String>,
    pub launch_template_name: Option<String>,
    pub version: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsAutoScalingAutoScalingGroupMixedInstancesPolicyLaunchTemplateOverridesListDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsAutoScalingAutoScalingGroupMixedInstancesPolicyLaunchTemplateOverridesListDetails {
    pub instance_type: Option<String>,
    pub weighted_capacity: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsAutoScalingAutoScalingGroupAvailabilityZonesListDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsAutoScalingAutoScalingGroupAvailabilityZonesListDetails {
    pub value: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsAutoScalingAutoScalingGroupLaunchTemplateLaunchTemplateSpecification")]
#[derive(Debug, Clone, Default)]
pub struct AwsAutoScalingAutoScalingGroupLaunchTemplateLaunchTemplateSpecification {
    pub launch_template_id: Option<String>,
    pub launch_template_name: Option<String>,
    pub version: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCodeBuildProjectDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsCodeBuildProjectDetails {
    pub encryption_key: Option<String>,
    pub artifacts: Option<Vec<AwsCodeBuildProjectArtifactsDetails>>,
    pub environment: Option<AwsCodeBuildProjectEnvironment>,
    pub name: Option<String>,
    pub source: Option<AwsCodeBuildProjectSource>,
    pub service_role: Option<String>,
    pub logs_config: Option<AwsCodeBuildProjectLogsConfigDetails>,
    pub vpc_config: Option<AwsCodeBuildProjectVpcConfig>,
    pub secondary_artifacts: Option<Vec<AwsCodeBuildProjectArtifactsDetails>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCodeBuildProjectArtifactsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsCodeBuildProjectArtifactsDetails {
    pub artifact_identifier: Option<String>,
    pub encryption_disabled: Option<bool>,
    pub location: Option<String>,
    pub name: Option<String>,
    pub namespace_type: Option<String>,
    pub override_artifact_name: Option<bool>,
    pub packaging: Option<String>,
    pub path: Option<String>,
    pub r#type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCodeBuildProjectEnvironment")]
#[derive(Debug, Clone, Default)]
pub struct AwsCodeBuildProjectEnvironment {
    pub certificate: Option<String>,
    pub environment_variables: Option<Vec<AwsCodeBuildProjectEnvironmentEnvironmentVariablesDetails>>,
    pub privileged_mode: Option<bool>,
    pub image_pull_credentials_type: Option<String>,
    pub registry_credential: Option<AwsCodeBuildProjectEnvironmentRegistryCredential>,
    pub r#type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCodeBuildProjectEnvironmentEnvironmentVariablesDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsCodeBuildProjectEnvironmentEnvironmentVariablesDetails {
    pub name: Option<String>,
    pub r#type: Option<String>,
    pub value: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCodeBuildProjectEnvironmentRegistryCredential")]
#[derive(Debug, Clone, Default)]
pub struct AwsCodeBuildProjectEnvironmentRegistryCredential {
    pub credential: Option<String>,
    pub credential_provider: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCodeBuildProjectSource")]
#[derive(Debug, Clone, Default)]
pub struct AwsCodeBuildProjectSource {
    pub r#type: Option<String>,
    pub location: Option<String>,
    pub git_clone_depth: Option<i32>,
    pub insecure_ssl: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCodeBuildProjectLogsConfigDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsCodeBuildProjectLogsConfigDetails {
    pub cloud_watch_logs: Option<AwsCodeBuildProjectLogsConfigCloudWatchLogsDetails>,
    pub s3_logs: Option<AwsCodeBuildProjectLogsConfigS3LogsDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCodeBuildProjectLogsConfigCloudWatchLogsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsCodeBuildProjectLogsConfigCloudWatchLogsDetails {
    pub group_name: Option<String>,
    pub status: Option<String>,
    pub stream_name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCodeBuildProjectLogsConfigS3LogsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsCodeBuildProjectLogsConfigS3LogsDetails {
    pub encryption_disabled: Option<bool>,
    pub location: Option<String>,
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCodeBuildProjectVpcConfig")]
#[derive(Debug, Clone, Default)]
pub struct AwsCodeBuildProjectVpcConfig {
    pub vpc_id: Option<String>,
    pub subnets: Option<Vec<String>>,
    pub security_group_ids: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCloudFrontDistributionDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsCloudFrontDistributionDetails {
    pub cache_behaviors: Option<AwsCloudFrontDistributionCacheBehaviors>,
    pub default_cache_behavior: Option<AwsCloudFrontDistributionDefaultCacheBehavior>,
    pub default_root_object: Option<String>,
    pub domain_name: Option<String>,
    pub e_tag: Option<String>,
    pub last_modified_time: Option<String>,
    pub logging: Option<AwsCloudFrontDistributionLogging>,
    pub origins: Option<AwsCloudFrontDistributionOrigins>,
    pub origin_groups: Option<AwsCloudFrontDistributionOriginGroups>,
    pub viewer_certificate: Option<AwsCloudFrontDistributionViewerCertificate>,
    pub status: Option<String>,
    pub web_acl_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCloudFrontDistributionCacheBehaviors")]
#[derive(Debug, Clone, Default)]
pub struct AwsCloudFrontDistributionCacheBehaviors {
    pub items: Option<Vec<AwsCloudFrontDistributionCacheBehavior>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCloudFrontDistributionCacheBehavior")]
#[derive(Debug, Clone, Default)]
pub struct AwsCloudFrontDistributionCacheBehavior {
    pub viewer_protocol_policy: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCloudFrontDistributionDefaultCacheBehavior")]
#[derive(Debug, Clone, Default)]
pub struct AwsCloudFrontDistributionDefaultCacheBehavior {
    pub viewer_protocol_policy: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCloudFrontDistributionLogging")]
#[derive(Debug, Clone, Default)]
pub struct AwsCloudFrontDistributionLogging {
    pub bucket: Option<String>,
    pub enabled: Option<bool>,
    pub include_cookies: Option<bool>,
    pub prefix: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCloudFrontDistributionOrigins")]
#[derive(Debug, Clone, Default)]
pub struct AwsCloudFrontDistributionOrigins {
    pub items: Option<Vec<AwsCloudFrontDistributionOriginItem>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCloudFrontDistributionOriginItem")]
#[derive(Debug, Clone, Default)]
pub struct AwsCloudFrontDistributionOriginItem {
    pub domain_name: Option<String>,
    pub id: Option<String>,
    pub origin_path: Option<String>,
    pub s3_origin_config: Option<AwsCloudFrontDistributionOriginS3OriginConfig>,
    pub custom_origin_config: Option<AwsCloudFrontDistributionOriginCustomOriginConfig>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCloudFrontDistributionOriginS3OriginConfig")]
#[derive(Debug, Clone, Default)]
pub struct AwsCloudFrontDistributionOriginS3OriginConfig {
    pub origin_access_identity: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCloudFrontDistributionOriginCustomOriginConfig")]
#[derive(Debug, Clone, Default)]
pub struct AwsCloudFrontDistributionOriginCustomOriginConfig {
    pub http_port: Option<i32>,
    pub https_port: Option<i32>,
    pub origin_keepalive_timeout: Option<i32>,
    pub origin_protocol_policy: Option<String>,
    pub origin_read_timeout: Option<i32>,
    pub origin_ssl_protocols: Option<AwsCloudFrontDistributionOriginSslProtocols>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCloudFrontDistributionOriginSslProtocols")]
#[derive(Debug, Clone, Default)]
pub struct AwsCloudFrontDistributionOriginSslProtocols {
    pub items: Option<Vec<String>>,
    pub quantity: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCloudFrontDistributionOriginGroups")]
#[derive(Debug, Clone, Default)]
pub struct AwsCloudFrontDistributionOriginGroups {
    pub items: Option<Vec<AwsCloudFrontDistributionOriginGroup>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCloudFrontDistributionOriginGroup")]
#[derive(Debug, Clone, Default)]
pub struct AwsCloudFrontDistributionOriginGroup {
    pub failover_criteria: Option<AwsCloudFrontDistributionOriginGroupFailover>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCloudFrontDistributionOriginGroupFailover")]
#[derive(Debug, Clone, Default)]
pub struct AwsCloudFrontDistributionOriginGroupFailover {
    pub status_codes: Option<AwsCloudFrontDistributionOriginGroupFailoverStatusCodes>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCloudFrontDistributionOriginGroupFailoverStatusCodes")]
#[derive(Debug, Clone, Default)]
pub struct AwsCloudFrontDistributionOriginGroupFailoverStatusCodes {
    pub items: Option<Vec<i32>>,
    pub quantity: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCloudFrontDistributionViewerCertificate")]
#[derive(Debug, Clone, Default)]
pub struct AwsCloudFrontDistributionViewerCertificate {
    pub acm_certificate_arn: Option<String>,
    pub certificate: Option<String>,
    pub certificate_source: Option<String>,
    pub cloud_front_default_certificate: Option<bool>,
    pub iam_certificate_id: Option<String>,
    pub minimum_protocol_version: Option<String>,
    pub ssl_support_method: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2InstanceDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2InstanceDetails {
    pub r#type: Option<String>,
    pub image_id: Option<String>,
    pub ip_v4_addresses: Option<Vec<String>>,
    pub ip_v6_addresses: Option<Vec<String>>,
    pub key_name: Option<String>,
    pub iam_instance_profile_arn: Option<String>,
    pub vpc_id: Option<String>,
    pub subnet_id: Option<String>,
    pub launched_at: Option<String>,
    pub network_interfaces: Option<Vec<AwsEc2InstanceNetworkInterfacesDetails>>,
    pub virtualization_type: Option<String>,
    pub metadata_options: Option<AwsEc2InstanceMetadataOptions>,
    pub monitoring: Option<AwsEc2InstanceMonitoringDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2InstanceNetworkInterfacesDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2InstanceNetworkInterfacesDetails {
    pub network_interface_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2InstanceMetadataOptions")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2InstanceMetadataOptions {
    pub http_endpoint: Option<String>,
    pub http_protocol_ipv6: Option<String>,
    pub http_put_response_hop_limit: Option<i32>,
    pub http_tokens: Option<String>,
    pub instance_metadata_tags: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2InstanceMonitoringDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2InstanceMonitoringDetails {
    pub state: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2NetworkInterfaceDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2NetworkInterfaceDetails {
    pub attachment: Option<AwsEc2NetworkInterfaceAttachment>,
    pub network_interface_id: Option<String>,
    pub security_groups: Option<Vec<AwsEc2NetworkInterfaceSecurityGroup>>,
    pub source_dest_check: Option<bool>,
    pub ip_v6_addresses: Option<Vec<AwsEc2NetworkInterfaceIpV6AddressDetail>>,
    pub private_ip_addresses: Option<Vec<AwsEc2NetworkInterfacePrivateIpAddressDetail>>,
    pub public_dns_name: Option<String>,
    pub public_ip: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2NetworkInterfaceAttachment")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2NetworkInterfaceAttachment {
    pub attach_time: Option<String>,
    pub attachment_id: Option<String>,
    pub delete_on_termination: Option<bool>,
    pub device_index: Option<i32>,
    pub instance_id: Option<String>,
    pub instance_owner_id: Option<String>,
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2NetworkInterfaceSecurityGroup")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2NetworkInterfaceSecurityGroup {
    pub group_name: Option<String>,
    pub group_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2NetworkInterfaceIpV6AddressDetail")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2NetworkInterfaceIpV6AddressDetail {
    pub ip_v6_address: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2NetworkInterfacePrivateIpAddressDetail")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2NetworkInterfacePrivateIpAddressDetail {
    pub private_ip_address: Option<String>,
    pub private_dns_name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2SecurityGroupDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2SecurityGroupDetails {
    pub group_name: Option<String>,
    pub group_id: Option<String>,
    pub owner_id: Option<String>,
    pub vpc_id: Option<String>,
    pub ip_permissions: Option<Vec<AwsEc2SecurityGroupIpPermission>>,
    pub ip_permissions_egress: Option<Vec<AwsEc2SecurityGroupIpPermission>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2SecurityGroupIpPermission")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2SecurityGroupIpPermission {
    pub ip_protocol: Option<String>,
    pub from_port: Option<i32>,
    pub to_port: Option<i32>,
    pub user_id_group_pairs: Option<Vec<AwsEc2SecurityGroupUserIdGroupPair>>,
    pub ip_ranges: Option<Vec<AwsEc2SecurityGroupIpRange>>,
    pub ipv6_ranges: Option<Vec<AwsEc2SecurityGroupIpv6Range>>,
    pub prefix_list_ids: Option<Vec<AwsEc2SecurityGroupPrefixListId>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2SecurityGroupUserIdGroupPair")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2SecurityGroupUserIdGroupPair {
    pub group_id: Option<String>,
    pub group_name: Option<String>,
    pub peering_status: Option<String>,
    pub user_id: Option<String>,
    pub vpc_id: Option<String>,
    pub vpc_peering_connection_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2SecurityGroupIpRange")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2SecurityGroupIpRange {
    pub cidr_ip: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2SecurityGroupIpv6Range")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2SecurityGroupIpv6Range {
    pub cidr_ipv6: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2SecurityGroupPrefixListId")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2SecurityGroupPrefixListId {
    pub prefix_list_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2VolumeDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2VolumeDetails {
    pub create_time: Option<String>,
    pub device_name: Option<String>,
    pub encrypted: Option<bool>,
    pub size: Option<i32>,
    pub snapshot_id: Option<String>,
    pub status: Option<String>,
    pub kms_key_id: Option<String>,
    pub attachments: Option<Vec<AwsEc2VolumeAttachment>>,
    pub volume_id: Option<String>,
    pub volume_type: Option<String>,
    pub volume_scan_status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2VolumeAttachment")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2VolumeAttachment {
    pub attach_time: Option<String>,
    pub delete_on_termination: Option<bool>,
    pub instance_id: Option<String>,
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2VpcDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2VpcDetails {
    pub cidr_block_association_set: Option<Vec<CidrBlockAssociation>>,
    pub ipv6_cidr_block_association_set: Option<Vec<Ipv6CidrBlockAssociation>>,
    pub dhcp_options_id: Option<String>,
    pub state: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#CidrBlockAssociation")]
#[derive(Debug, Clone, Default)]
pub struct CidrBlockAssociation {
    pub association_id: Option<String>,
    pub cidr_block: Option<String>,
    pub cidr_block_state: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#Ipv6CidrBlockAssociation")]
#[derive(Debug, Clone, Default)]
pub struct Ipv6CidrBlockAssociation {
    pub association_id: Option<String>,
    pub ipv6_cidr_block: Option<String>,
    pub cidr_block_state: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2EipDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2EipDetails {
    pub instance_id: Option<String>,
    pub public_ip: Option<String>,
    pub allocation_id: Option<String>,
    pub association_id: Option<String>,
    pub domain: Option<String>,
    pub public_ipv4_pool: Option<String>,
    pub network_border_group: Option<String>,
    pub network_interface_id: Option<String>,
    pub network_interface_owner_id: Option<String>,
    pub private_ip_address: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2SubnetDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2SubnetDetails {
    pub assign_ipv6_address_on_creation: Option<bool>,
    pub availability_zone: Option<String>,
    pub availability_zone_id: Option<String>,
    pub available_ip_address_count: Option<i32>,
    pub cidr_block: Option<String>,
    pub default_for_az: Option<bool>,
    pub map_public_ip_on_launch: Option<bool>,
    pub owner_id: Option<String>,
    pub state: Option<String>,
    pub subnet_arn: Option<String>,
    pub subnet_id: Option<String>,
    pub vpc_id: Option<String>,
    pub ipv6_cidr_block_association_set: Option<Vec<Ipv6CidrBlockAssociation>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2NetworkAclDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2NetworkAclDetails {
    pub is_default: Option<bool>,
    pub network_acl_id: Option<String>,
    pub owner_id: Option<String>,
    pub vpc_id: Option<String>,
    pub associations: Option<Vec<AwsEc2NetworkAclAssociation>>,
    pub entries: Option<Vec<AwsEc2NetworkAclEntry>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2NetworkAclAssociation")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2NetworkAclAssociation {
    pub network_acl_association_id: Option<String>,
    pub network_acl_id: Option<String>,
    pub subnet_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsEc2NetworkAclEntry")]
#[derive(Debug, Clone, Default)]
pub struct AwsEc2NetworkAclEntry {
    pub cidr_block: Option<String>,
    pub egress: Option<bool>,
    pub icmp_type_code: Option<IcmpTypeCode>,
    pub ipv6_cidr_block: Option<String>,
    pub port_range: Option<PortRangeFromTo>,
    pub protocol: Option<String>,
    pub rule_action: Option<String>,
    pub rule_number: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#IcmpTypeCode")]
#[derive(Debug, Clone, Default)]
pub struct IcmpTypeCode {
    pub code: Option<i32>,
    pub r#type: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#PortRangeFromTo")]
#[derive(Debug, Clone, Default)]
pub struct PortRangeFromTo {
    pub from: Option<i32>,
    pub to: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsElbv2LoadBalancerDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsElbv2LoadBalancerDetails {
    pub availability_zones: Option<Vec<AvailabilityZone>>,
    pub canonical_hosted_zone_id: Option<String>,
    pub created_time: Option<String>,
    pub dns_name: Option<String>,
    pub ip_address_type: Option<String>,
    pub scheme: Option<String>,
    pub security_groups: Option<Vec<String>>,
    pub state: Option<LoadBalancerState>,
    pub r#type: Option<String>,
    pub vpc_id: Option<String>,
    pub load_balancer_attributes: Option<Vec<AwsElbv2LoadBalancerAttribute>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AvailabilityZone")]
#[derive(Debug, Clone, Default)]
pub struct AvailabilityZone {
    pub zone_name: Option<String>,
    pub subnet_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#LoadBalancerState")]
#[derive(Debug, Clone, Default)]
pub struct LoadBalancerState {
    pub code: Option<String>,
    pub reason: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsElbv2LoadBalancerAttribute")]
#[derive(Debug, Clone, Default)]
pub struct AwsElbv2LoadBalancerAttribute {
    pub key: Option<String>,
    pub value: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsElasticBeanstalkEnvironmentDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsElasticBeanstalkEnvironmentDetails {
    pub application_name: Option<String>,
    pub cname: Option<String>,
    pub date_created: Option<String>,
    pub date_updated: Option<String>,
    pub description: Option<String>,
    pub endpoint_url: Option<String>,
    pub environment_arn: Option<String>,
    pub environment_id: Option<String>,
    pub environment_links: Option<Vec<AwsElasticBeanstalkEnvironmentEnvironmentLink>>,
    pub environment_name: Option<String>,
    pub option_settings: Option<Vec<AwsElasticBeanstalkEnvironmentOptionSetting>>,
    pub platform_arn: Option<String>,
    pub solution_stack_name: Option<String>,
    pub status: Option<String>,
    pub tier: Option<AwsElasticBeanstalkEnvironmentTier>,
    pub version_label: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsElasticBeanstalkEnvironmentEnvironmentLink")]
#[derive(Debug, Clone, Default)]
pub struct AwsElasticBeanstalkEnvironmentEnvironmentLink {
    pub environment_name: Option<String>,
    pub link_name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsElasticBeanstalkEnvironmentOptionSetting")]
#[derive(Debug, Clone, Default)]
pub struct AwsElasticBeanstalkEnvironmentOptionSetting {
    pub namespace: Option<String>,
    pub option_name: Option<String>,
    pub resource_name: Option<String>,
    pub value: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsElasticBeanstalkEnvironmentTier")]
#[derive(Debug, Clone, Default)]
pub struct AwsElasticBeanstalkEnvironmentTier {
    pub name: Option<String>,
    pub r#type: Option<String>,
    pub version: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsElasticsearchDomainDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsElasticsearchDomainDetails {
    pub access_policies: Option<String>,
    pub domain_endpoint_options: Option<AwsElasticsearchDomainDomainEndpointOptions>,
    pub domain_id: Option<String>,
    pub domain_name: Option<String>,
    pub endpoint: Option<String>,
    pub endpoints: Option<std::collections::HashMap<String, String>>,
    pub elasticsearch_version: Option<String>,
    pub elasticsearch_cluster_config: Option<AwsElasticsearchDomainElasticsearchClusterConfigDetails>,
    pub encryption_at_rest_options: Option<AwsElasticsearchDomainEncryptionAtRestOptions>,
    pub log_publishing_options: Option<AwsElasticsearchDomainLogPublishingOptions>,
    pub node_to_node_encryption_options: Option<AwsElasticsearchDomainNodeToNodeEncryptionOptions>,
    pub service_software_options: Option<AwsElasticsearchDomainServiceSoftwareOptions>,
    pub vpc_options: Option<AwsElasticsearchDomainVPCOptions>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsElasticsearchDomainDomainEndpointOptions")]
#[derive(Debug, Clone, Default)]
pub struct AwsElasticsearchDomainDomainEndpointOptions {
    pub enforce_https: Option<bool>,
    pub tls_security_policy: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsElasticsearchDomainElasticsearchClusterConfigDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsElasticsearchDomainElasticsearchClusterConfigDetails {
    pub dedicated_master_count: Option<i32>,
    pub dedicated_master_enabled: Option<bool>,
    pub dedicated_master_type: Option<String>,
    pub instance_count: Option<i32>,
    pub instance_type: Option<String>,
    pub zone_awareness_config: Option<AwsElasticsearchDomainElasticsearchClusterConfigZoneAwarenessConfigDetails>,
    pub zone_awareness_enabled: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsElasticsearchDomainElasticsearchClusterConfigZoneAwarenessConfigDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsElasticsearchDomainElasticsearchClusterConfigZoneAwarenessConfigDetails {
    pub availability_zone_count: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsElasticsearchDomainEncryptionAtRestOptions")]
#[derive(Debug, Clone, Default)]
pub struct AwsElasticsearchDomainEncryptionAtRestOptions {
    pub enabled: Option<bool>,
    pub kms_key_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsElasticsearchDomainLogPublishingOptions")]
#[derive(Debug, Clone, Default)]
pub struct AwsElasticsearchDomainLogPublishingOptions {
    pub index_slow_logs: Option<AwsElasticsearchDomainLogPublishingOptionsLogConfig>,
    pub search_slow_logs: Option<AwsElasticsearchDomainLogPublishingOptionsLogConfig>,
    pub audit_logs: Option<AwsElasticsearchDomainLogPublishingOptionsLogConfig>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsElasticsearchDomainLogPublishingOptionsLogConfig")]
#[derive(Debug, Clone, Default)]
pub struct AwsElasticsearchDomainLogPublishingOptionsLogConfig {
    pub cloud_watch_logs_log_group_arn: Option<String>,
    pub enabled: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsElasticsearchDomainNodeToNodeEncryptionOptions")]
#[derive(Debug, Clone, Default)]
pub struct AwsElasticsearchDomainNodeToNodeEncryptionOptions {
    pub enabled: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsElasticsearchDomainServiceSoftwareOptions")]
#[derive(Debug, Clone, Default)]
pub struct AwsElasticsearchDomainServiceSoftwareOptions {
    pub automated_update_date: Option<String>,
    pub cancellable: Option<bool>,
    pub current_version: Option<String>,
    pub description: Option<String>,
    pub new_version: Option<String>,
    pub update_available: Option<bool>,
    pub update_status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsElasticsearchDomainVPCOptions")]
#[derive(Debug, Clone, Default)]
pub struct AwsElasticsearchDomainVPCOptions {
    pub availability_zones: Option<Vec<String>>,
    pub security_group_ids: Option<Vec<String>>,
    pub subnet_ids: Option<Vec<String>>,
    pub vpc_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3BucketDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3BucketDetails {
    pub owner_id: Option<String>,
    pub owner_name: Option<String>,
    pub owner_account_id: Option<String>,
    pub created_at: Option<String>,
    pub server_side_encryption_configuration: Option<AwsS3BucketServerSideEncryptionConfiguration>,
    pub bucket_lifecycle_configuration: Option<AwsS3BucketBucketLifecycleConfigurationDetails>,
    pub public_access_block_configuration: Option<AwsS3AccountPublicAccessBlockDetails>,
    pub access_control_list: Option<String>,
    pub bucket_logging_configuration: Option<AwsS3BucketLoggingConfiguration>,
    pub bucket_website_configuration: Option<AwsS3BucketWebsiteConfiguration>,
    pub bucket_notification_configuration: Option<AwsS3BucketNotificationConfiguration>,
    pub bucket_versioning_configuration: Option<AwsS3BucketBucketVersioningConfiguration>,
    pub object_lock_configuration: Option<AwsS3BucketObjectLockConfiguration>,
    pub name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3BucketServerSideEncryptionConfiguration")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3BucketServerSideEncryptionConfiguration {
    pub rules: Option<Vec<AwsS3BucketServerSideEncryptionRule>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3BucketServerSideEncryptionRule")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3BucketServerSideEncryptionRule {
    pub apply_server_side_encryption_by_default: Option<AwsS3BucketServerSideEncryptionByDefault>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3BucketServerSideEncryptionByDefault")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3BucketServerSideEncryptionByDefault {
    pub sse_algorithm: Option<String>,
    pub kms_master_key_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3BucketBucketLifecycleConfigurationDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3BucketBucketLifecycleConfigurationDetails {
    pub rules: Option<Vec<AwsS3BucketBucketLifecycleConfigurationRulesDetails>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3BucketBucketLifecycleConfigurationRulesDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3BucketBucketLifecycleConfigurationRulesDetails {
    pub abort_incomplete_multipart_upload: Option<AwsS3BucketBucketLifecycleConfigurationRulesAbortIncompleteMultipartUploadDetails>,
    pub expiration_date: Option<String>,
    pub expiration_in_days: Option<i32>,
    pub expired_object_delete_marker: Option<bool>,
    pub filter: Option<AwsS3BucketBucketLifecycleConfigurationRulesFilterDetails>,
    pub id: Option<String>,
    pub noncurrent_version_expiration_in_days: Option<i32>,
    pub noncurrent_version_transitions: Option<Vec<AwsS3BucketBucketLifecycleConfigurationRulesNoncurrentVersionTransitionsDetails>>,
    pub prefix: Option<String>,
    pub status: Option<String>,
    pub transitions: Option<Vec<AwsS3BucketBucketLifecycleConfigurationRulesTransitionsDetails>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3BucketBucketLifecycleConfigurationRulesAbortIncompleteMultipartUploadDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3BucketBucketLifecycleConfigurationRulesAbortIncompleteMultipartUploadDetails {
    pub days_after_initiation: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3BucketBucketLifecycleConfigurationRulesFilterDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3BucketBucketLifecycleConfigurationRulesFilterDetails {
    pub predicate: Option<AwsS3BucketBucketLifecycleConfigurationRulesFilterPredicateDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3BucketBucketLifecycleConfigurationRulesFilterPredicateDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3BucketBucketLifecycleConfigurationRulesFilterPredicateDetails {
    pub operands: Option<Vec<AwsS3BucketBucketLifecycleConfigurationRulesFilterPredicateOperandsDetails>>,
    pub prefix: Option<String>,
    pub tag: Option<AwsS3BucketBucketLifecycleConfigurationRulesFilterPredicateTagDetails>,
    pub r#type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3BucketBucketLifecycleConfigurationRulesFilterPredicateOperandsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3BucketBucketLifecycleConfigurationRulesFilterPredicateOperandsDetails {
    pub prefix: Option<String>,
    pub tag: Option<AwsS3BucketBucketLifecycleConfigurationRulesFilterPredicateOperandsTagDetails>,
    pub r#type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3BucketBucketLifecycleConfigurationRulesFilterPredicateOperandsTagDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3BucketBucketLifecycleConfigurationRulesFilterPredicateOperandsTagDetails {
    pub key: Option<String>,
    pub value: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3BucketBucketLifecycleConfigurationRulesFilterPredicateTagDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3BucketBucketLifecycleConfigurationRulesFilterPredicateTagDetails {
    pub key: Option<String>,
    pub value: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3BucketBucketLifecycleConfigurationRulesNoncurrentVersionTransitionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3BucketBucketLifecycleConfigurationRulesNoncurrentVersionTransitionsDetails {
    pub days: Option<i32>,
    pub storage_class: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3BucketBucketLifecycleConfigurationRulesTransitionsDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3BucketBucketLifecycleConfigurationRulesTransitionsDetails {
    pub date: Option<String>,
    pub days: Option<i32>,
    pub storage_class: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3AccountPublicAccessBlockDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3AccountPublicAccessBlockDetails {
    pub block_public_acls: Option<bool>,
    pub block_public_policy: Option<bool>,
    pub ignore_public_acls: Option<bool>,
    pub restrict_public_buckets: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3BucketLoggingConfiguration")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3BucketLoggingConfiguration {
    pub destination_bucket_name: Option<String>,
    pub log_file_prefix: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3BucketWebsiteConfiguration")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3BucketWebsiteConfiguration {
    pub error_document: Option<String>,
    pub index_document_suffix: Option<String>,
    pub redirect_all_requests_to: Option<AwsS3BucketWebsiteConfigurationRedirectTo>,
    pub routing_rules: Option<Vec<AwsS3BucketWebsiteConfigurationRoutingRule>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3BucketWebsiteConfigurationRedirectTo")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3BucketWebsiteConfigurationRedirectTo {
    pub hostname: Option<String>,
    pub protocol: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3BucketWebsiteConfigurationRoutingRule")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3BucketWebsiteConfigurationRoutingRule {
    pub condition: Option<AwsS3BucketWebsiteConfigurationRoutingRuleCondition>,
    pub redirect: Option<AwsS3BucketWebsiteConfigurationRoutingRuleRedirect>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3BucketWebsiteConfigurationRoutingRuleCondition")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3BucketWebsiteConfigurationRoutingRuleCondition {
    pub http_error_code_returned_equals: Option<String>,
    pub key_prefix_equals: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3BucketWebsiteConfigurationRoutingRuleRedirect")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3BucketWebsiteConfigurationRoutingRuleRedirect {
    pub hostname: Option<String>,
    pub http_redirect_code: Option<String>,
    pub protocol: Option<String>,
    pub replace_key_prefix_with: Option<String>,
    pub replace_key_with: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3BucketNotificationConfiguration")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3BucketNotificationConfiguration {
    pub configurations: Option<Vec<AwsS3BucketNotificationConfigurationDetail>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3BucketNotificationConfigurationDetail")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3BucketNotificationConfigurationDetail {
    pub events: Option<Vec<String>>,
    pub filter: Option<AwsS3BucketNotificationConfigurationFilter>,
    pub destination: Option<String>,
    pub r#type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3BucketNotificationConfigurationFilter")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3BucketNotificationConfigurationFilter {
    pub s3_key_filter: Option<AwsS3BucketNotificationConfigurationS3KeyFilter>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3BucketNotificationConfigurationS3KeyFilter")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3BucketNotificationConfigurationS3KeyFilter {
    pub filter_rules: Option<Vec<AwsS3BucketNotificationConfigurationS3KeyFilterRule>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3BucketNotificationConfigurationS3KeyFilterRule")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3BucketNotificationConfigurationS3KeyFilterRule {
    pub name: Option<String>,
    pub value: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3BucketBucketVersioningConfiguration")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3BucketBucketVersioningConfiguration {
    pub is_mfa_delete_enabled: Option<bool>,
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3BucketObjectLockConfiguration")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3BucketObjectLockConfiguration {
    pub object_lock_enabled: Option<String>,
    pub rule: Option<AwsS3BucketObjectLockConfigurationRuleDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3BucketObjectLockConfigurationRuleDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3BucketObjectLockConfigurationRuleDetails {
    pub default_retention: Option<AwsS3BucketObjectLockConfigurationRuleDefaultRetentionDetails>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3BucketObjectLockConfigurationRuleDefaultRetentionDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3BucketObjectLockConfigurationRuleDefaultRetentionDetails {
    pub days: Option<i32>,
    pub mode: Option<String>,
    pub years: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsS3ObjectDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsS3ObjectDetails {
    pub last_modified: Option<String>,
    pub e_tag: Option<String>,
    pub version_id: Option<String>,
    pub content_type: Option<String>,
    pub server_side_encryption: Option<String>,
    pub ssekms_key_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsSecretsManagerSecretDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsSecretsManagerSecretDetails {
    pub rotation_rules: Option<AwsSecretsManagerSecretRotationRules>,
    pub rotation_occurred_within_frequency: Option<bool>,
    pub kms_key_id: Option<String>,
    pub rotation_enabled: Option<bool>,
    pub rotation_lambda_arn: Option<String>,
    pub deleted: Option<bool>,
    pub name: Option<String>,
    pub description: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsSecretsManagerSecretRotationRules")]
#[derive(Debug, Clone, Default)]
pub struct AwsSecretsManagerSecretRotationRules {
    pub automatically_after_days: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsIamAccessKeyDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsIamAccessKeyDetails {
    pub user_name: Option<String>,
    pub status: Option<String>,
    pub created_at: Option<String>,
    pub principal_id: Option<String>,
    pub principal_type: Option<String>,
    pub principal_name: Option<String>,
    pub account_id: Option<String>,
    pub access_key_id: Option<String>,
    pub session_context: Option<AwsIamAccessKeySessionContext>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsIamAccessKeySessionContext")]
#[derive(Debug, Clone, Default)]
pub struct AwsIamAccessKeySessionContext {
    pub attributes: Option<AwsIamAccessKeySessionContextAttributes>,
    pub session_issuer: Option<AwsIamAccessKeySessionContextSessionIssuer>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsIamAccessKeySessionContextAttributes")]
#[derive(Debug, Clone, Default)]
pub struct AwsIamAccessKeySessionContextAttributes {
    pub mfa_authenticated: Option<bool>,
    pub creation_date: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsIamAccessKeySessionContextSessionIssuer")]
#[derive(Debug, Clone, Default)]
pub struct AwsIamAccessKeySessionContextSessionIssuer {
    pub r#type: Option<String>,
    pub principal_id: Option<String>,
    pub arn: Option<String>,
    pub account_id: Option<String>,
    pub user_name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsIamUserDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsIamUserDetails {
    pub attached_managed_policies: Option<Vec<AwsIamAttachedManagedPolicy>>,
    pub create_date: Option<String>,
    pub group_list: Option<Vec<String>>,
    pub path: Option<String>,
    pub permissions_boundary: Option<AwsIamPermissionsBoundary>,
    pub user_id: Option<String>,
    pub user_name: Option<String>,
    pub user_policy_list: Option<Vec<AwsIamUserPolicy>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsIamAttachedManagedPolicy")]
#[derive(Debug, Clone, Default)]
pub struct AwsIamAttachedManagedPolicy {
    pub policy_name: Option<String>,
    pub policy_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsIamPermissionsBoundary")]
#[derive(Debug, Clone, Default)]
pub struct AwsIamPermissionsBoundary {
    pub permissions_boundary_arn: Option<String>,
    pub permissions_boundary_type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsIamUserPolicy")]
#[derive(Debug, Clone, Default)]
pub struct AwsIamUserPolicy {
    pub policy_name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsIamPolicyDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsIamPolicyDetails {
    pub attachment_count: Option<i32>,
    pub create_date: Option<String>,
    pub default_version_id: Option<String>,
    pub description: Option<String>,
    pub is_attachable: Option<bool>,
    pub path: Option<String>,
    pub permissions_boundary_usage_count: Option<i32>,
    pub policy_id: Option<String>,
    pub policy_name: Option<String>,
    pub policy_version_list: Option<Vec<AwsIamPolicyVersion>>,
    pub update_date: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsIamPolicyVersion")]
#[derive(Debug, Clone, Default)]
pub struct AwsIamPolicyVersion {
    pub version_id: Option<String>,
    pub is_default_version: Option<bool>,
    pub create_date: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsApiGatewayV2StageDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsApiGatewayV2StageDetails {
    pub client_certificate_id: Option<String>,
    pub created_date: Option<String>,
    pub description: Option<String>,
    pub default_route_settings: Option<AwsApiGatewayV2RouteSettings>,
    pub deployment_id: Option<String>,
    pub last_updated_date: Option<String>,
    pub route_settings: Option<AwsApiGatewayV2RouteSettings>,
    pub stage_name: Option<String>,
    pub stage_variables: Option<std::collections::HashMap<String, String>>,
    pub access_log_settings: Option<AwsApiGatewayAccessLogSettings>,
    pub auto_deploy: Option<bool>,
    pub last_deployment_status_message: Option<String>,
    pub api_gateway_managed: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsApiGatewayV2RouteSettings")]
#[derive(Debug, Clone, Default)]
pub struct AwsApiGatewayV2RouteSettings {
    pub detailed_metrics_enabled: Option<bool>,
    pub logging_level: Option<String>,
    pub data_trace_enabled: Option<bool>,
    pub throttling_burst_limit: Option<i32>,
    pub throttling_rate_limit: Option<f64>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsApiGatewayAccessLogSettings")]
#[derive(Debug, Clone, Default)]
pub struct AwsApiGatewayAccessLogSettings {
    pub format: Option<String>,
    pub destination_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsApiGatewayV2ApiDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsApiGatewayV2ApiDetails {
    pub api_endpoint: Option<String>,
    pub api_id: Option<String>,
    pub api_key_selection_expression: Option<String>,
    pub created_date: Option<String>,
    pub description: Option<String>,
    pub version: Option<String>,
    pub name: Option<String>,
    pub protocol_type: Option<String>,
    pub route_selection_expression: Option<String>,
    pub cors_configuration: Option<AwsCorsConfiguration>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCorsConfiguration")]
#[derive(Debug, Clone, Default)]
pub struct AwsCorsConfiguration {
    pub allow_origins: Option<Vec<String>>,
    pub allow_credentials: Option<bool>,
    pub expose_headers: Option<Vec<String>>,
    pub max_age: Option<i32>,
    pub allow_methods: Option<Vec<String>>,
    pub allow_headers: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsDynamoDbTableDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsDynamoDbTableDetails {
    pub attribute_definitions: Option<Vec<AwsDynamoDbTableAttributeDefinition>>,
    pub billing_mode_summary: Option<AwsDynamoDbTableBillingModeSummary>,
    pub creation_date_time: Option<String>,
    pub global_secondary_indexes: Option<Vec<AwsDynamoDbTableGlobalSecondaryIndex>>,
    pub global_table_version: Option<String>,
    pub item_count: Option<i32>,
    pub key_schema: Option<Vec<AwsDynamoDbTableKeySchema>>,
    pub latest_stream_arn: Option<String>,
    pub latest_stream_label: Option<String>,
    pub local_secondary_indexes: Option<Vec<AwsDynamoDbTableLocalSecondaryIndex>>,
    pub provisioned_throughput: Option<AwsDynamoDbTableProvisionedThroughput>,
    pub replicas: Option<Vec<AwsDynamoDbTableReplica>>,
    pub restore_summary: Option<AwsDynamoDbTableRestoreSummary>,
    pub sse_description: Option<AwsDynamoDbTableSseDescription>,
    pub stream_specification: Option<AwsDynamoDbTableStreamSpecification>,
    pub table_id: Option<String>,
    pub table_name: Option<String>,
    pub table_size_bytes: Option<i64>,
    pub table_status: Option<String>,
    pub deletion_protection_enabled: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsDynamoDbTableAttributeDefinition")]
#[derive(Debug, Clone, Default)]
pub struct AwsDynamoDbTableAttributeDefinition {
    pub attribute_name: Option<String>,
    pub attribute_type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsDynamoDbTableBillingModeSummary")]
#[derive(Debug, Clone, Default)]
pub struct AwsDynamoDbTableBillingModeSummary {
    pub billing_mode: Option<String>,
    pub last_update_to_pay_per_request_date_time: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsDynamoDbTableGlobalSecondaryIndex")]
#[derive(Debug, Clone, Default)]
pub struct AwsDynamoDbTableGlobalSecondaryIndex {
    pub backfilling: Option<bool>,
    pub index_arn: Option<String>,
    pub index_name: Option<String>,
    pub index_size_bytes: Option<i64>,
    pub index_status: Option<String>,
    pub item_count: Option<i32>,
    pub key_schema: Option<Vec<AwsDynamoDbTableKeySchema>>,
    pub projection: Option<AwsDynamoDbTableProjection>,
    pub provisioned_throughput: Option<AwsDynamoDbTableProvisionedThroughput>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsDynamoDbTableKeySchema")]
#[derive(Debug, Clone, Default)]
pub struct AwsDynamoDbTableKeySchema {
    pub attribute_name: Option<String>,
    pub key_type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsDynamoDbTableProjection")]
#[derive(Debug, Clone, Default)]
pub struct AwsDynamoDbTableProjection {
    pub non_key_attributes: Option<Vec<String>>,
    pub projection_type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsDynamoDbTableProvisionedThroughput")]
#[derive(Debug, Clone, Default)]
pub struct AwsDynamoDbTableProvisionedThroughput {
    pub last_decrease_date_time: Option<String>,
    pub last_increase_date_time: Option<String>,
    pub number_of_decreases_today: Option<i32>,
    pub read_capacity_units: Option<i32>,
    pub write_capacity_units: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsDynamoDbTableLocalSecondaryIndex")]
#[derive(Debug, Clone, Default)]
pub struct AwsDynamoDbTableLocalSecondaryIndex {
    pub index_arn: Option<String>,
    pub index_name: Option<String>,
    pub key_schema: Option<Vec<AwsDynamoDbTableKeySchema>>,
    pub projection: Option<AwsDynamoDbTableProjection>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsDynamoDbTableReplica")]
#[derive(Debug, Clone, Default)]
pub struct AwsDynamoDbTableReplica {
    pub global_secondary_indexes: Option<Vec<AwsDynamoDbTableReplicaGlobalSecondaryIndex>>,
    pub kms_master_key_id: Option<String>,
    pub provisioned_throughput_override: Option<AwsDynamoDbTableProvisionedThroughputOverride>,
    pub region_name: Option<String>,
    pub replica_status: Option<String>,
    pub replica_status_description: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsDynamoDbTableReplicaGlobalSecondaryIndex")]
#[derive(Debug, Clone, Default)]
pub struct AwsDynamoDbTableReplicaGlobalSecondaryIndex {
    pub index_name: Option<String>,
    pub provisioned_throughput_override: Option<AwsDynamoDbTableProvisionedThroughputOverride>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsDynamoDbTableProvisionedThroughputOverride")]
#[derive(Debug, Clone, Default)]
pub struct AwsDynamoDbTableProvisionedThroughputOverride {
    pub read_capacity_units: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsDynamoDbTableRestoreSummary")]
#[derive(Debug, Clone, Default)]
pub struct AwsDynamoDbTableRestoreSummary {
    pub source_backup_arn: Option<String>,
    pub source_table_arn: Option<String>,
    pub restore_date_time: Option<String>,
    pub restore_in_progress: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsDynamoDbTableSseDescription")]
#[derive(Debug, Clone, Default)]
pub struct AwsDynamoDbTableSseDescription {
    pub inaccessible_encryption_date_time: Option<String>,
    pub status: Option<String>,
    pub sse_type: Option<String>,
    pub kms_master_key_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsDynamoDbTableStreamSpecification")]
#[derive(Debug, Clone, Default)]
pub struct AwsDynamoDbTableStreamSpecification {
    pub stream_enabled: Option<bool>,
    pub stream_view_type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsApiGatewayStageDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsApiGatewayStageDetails {
    pub deployment_id: Option<String>,
    pub client_certificate_id: Option<String>,
    pub stage_name: Option<String>,
    pub description: Option<String>,
    pub cache_cluster_enabled: Option<bool>,
    pub cache_cluster_size: Option<String>,
    pub cache_cluster_status: Option<String>,
    pub method_settings: Option<Vec<AwsApiGatewayMethodSettings>>,
    pub variables: Option<std::collections::HashMap<String, String>>,
    pub documentation_version: Option<String>,
    pub access_log_settings: Option<AwsApiGatewayAccessLogSettings>,
    pub canary_settings: Option<AwsApiGatewayCanarySettings>,
    pub tracing_enabled: Option<bool>,
    pub created_date: Option<String>,
    pub last_updated_date: Option<String>,
    pub web_acl_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsApiGatewayMethodSettings")]
#[derive(Debug, Clone, Default)]
pub struct AwsApiGatewayMethodSettings {
    pub metrics_enabled: Option<bool>,
    pub logging_level: Option<String>,
    pub data_trace_enabled: Option<bool>,
    pub throttling_burst_limit: Option<i32>,
    pub throttling_rate_limit: Option<f64>,
    pub caching_enabled: Option<bool>,
    pub cache_ttl_in_seconds: Option<i32>,
    pub cache_data_encrypted: Option<bool>,
    pub require_authorization_for_cache_control: Option<bool>,
    pub unauthorized_cache_control_header_strategy: Option<String>,
    pub http_method: Option<String>,
    pub resource_path: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsApiGatewayCanarySettings")]
#[derive(Debug, Clone, Default)]
pub struct AwsApiGatewayCanarySettings {
    pub percent_traffic: Option<f64>,
    pub deployment_id: Option<String>,
    pub stage_variable_overrides: Option<std::collections::HashMap<String, String>>,
    pub use_stage_cache: Option<bool>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsApiGatewayRestApiDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsApiGatewayRestApiDetails {
    pub id: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub created_date: Option<String>,
    pub version: Option<String>,
    pub binary_media_types: Option<Vec<String>>,
    pub minimum_compression_size: Option<i32>,
    pub api_key_source: Option<String>,
    pub endpoint_configuration: Option<AwsApiGatewayEndpointConfiguration>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsApiGatewayEndpointConfiguration")]
#[derive(Debug, Clone, Default)]
pub struct AwsApiGatewayEndpointConfiguration {
    pub types: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCloudTrailTrailDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsCloudTrailTrailDetails {
    pub cloud_watch_logs_log_group_arn: Option<String>,
    pub cloud_watch_logs_role_arn: Option<String>,
    pub has_custom_event_selectors: Option<bool>,
    pub home_region: Option<String>,
    pub include_global_service_events: Option<bool>,
    pub is_multi_region_trail: Option<bool>,
    pub is_organization_trail: Option<bool>,
    pub kms_key_id: Option<String>,
    pub log_file_validation_enabled: Option<bool>,
    pub name: Option<String>,
    pub s3_bucket_name: Option<String>,
    pub s3_key_prefix: Option<String>,
    pub sns_topic_arn: Option<String>,
    pub sns_topic_name: Option<String>,
    pub trail_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsSsmPatchComplianceDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsSsmPatchComplianceDetails {
    pub patch: Option<AwsSsmPatch>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsSsmPatch")]
#[derive(Debug, Clone, Default)]
pub struct AwsSsmPatch {
    pub compliance_summary: Option<AwsSsmComplianceSummary>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsSsmComplianceSummary")]
#[derive(Debug, Clone, Default)]
pub struct AwsSsmComplianceSummary {
    pub status: Option<String>,
    pub compliant_critical_count: Option<i32>,
    pub compliant_high_count: Option<i32>,
    pub compliant_medium_count: Option<i32>,
    pub execution_type: Option<String>,
    pub non_compliant_critical_count: Option<i32>,
    pub compliant_informational_count: Option<i32>,
    pub non_compliant_informational_count: Option<i32>,
    pub compliant_unspecified_count: Option<i32>,
    pub non_compliant_low_count: Option<i32>,
    pub non_compliant_high_count: Option<i32>,
    pub compliant_low_count: Option<i32>,
    pub compliance_type: Option<String>,
    pub patch_baseline_id: Option<String>,
    pub overall_severity: Option<String>,
    pub non_compliant_medium_count: Option<i32>,
    pub non_compliant_unspecified_count: Option<i32>,
    pub patch_group: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCertificateManagerCertificateDetails")]
#[derive(Debug, Clone, Default)]
pub struct AwsCertificateManagerCertificateDetails {
    pub certificate_authority_arn: Option<String>,
    pub created_at: Option<String>,
    pub domain_name: Option<String>,
    pub domain_validation_options: Option<Vec<AwsCertificateManagerCertificateDomainValidationOption>>,
    pub extended_key_usages: Option<Vec<AwsCertificateManagerCertificateExtendedKeyUsage>>,
    pub failure_reason: Option<String>,
    pub imported_at: Option<String>,
    pub in_use_by: Option<Vec<String>>,
    pub issued_at: Option<String>,
    pub issuer: Option<String>,
    pub key_algorithm: Option<String>,
    pub key_usages: Option<Vec<AwsCertificateManagerCertificateKeyUsage>>,
    pub not_after: Option<String>,
    pub not_before: Option<String>,
    pub options: Option<AwsCertificateManagerCertificateOptions>,
    pub renewal_eligibility: Option<String>,
    pub renewal_summary: Option<AwsCertificateManagerCertificateRenewalSummary>,
    pub serial: Option<String>,
    pub signature_algorithm: Option<String>,
    pub status: Option<String>,
    pub subject: Option<String>,
    pub subject_alternative_names: Option<Vec<String>>,
    pub r#type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCertificateManagerCertificateDomainValidationOption")]
#[derive(Debug, Clone, Default)]
pub struct AwsCertificateManagerCertificateDomainValidationOption {
    pub domain_name: Option<String>,
    pub resource_record: Option<AwsCertificateManagerCertificateResourceRecord>,
    pub validation_domain: Option<String>,
    pub validation_emails: Option<Vec<String>>,
    pub validation_method: Option<String>,
    pub validation_status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCertificateManagerCertificateResourceRecord")]
#[derive(Debug, Clone, Default)]
pub struct AwsCertificateManagerCertificateResourceRecord {
    pub name: Option<String>,
    pub r#type: Option<String>,
    pub value: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCertificateManagerCertificateExtendedKeyUsage")]
#[derive(Debug, Clone, Default)]
pub struct AwsCertificateManagerCertificateExtendedKeyUsage {
    pub name: Option<String>,
    pub o_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCertificateManagerCertificateKeyUsage")]
#[derive(Debug, Clone, Default)]
pub struct AwsCertificateManagerCertificateKeyUsage {
    pub name: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCertificateManagerCertificateOptions")]
#[derive(Debug, Clone, Default)]
pub struct AwsCertificateManagerCertificateOptions {
    pub certificate_transparency_logging_preference: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.securityhub#AwsCertificateManagerCertificateRenewalSummary")]
#[derive(Debug, Clone, Default)]
pub struct AwsCertificateManagerCertificateRenewalSummary {
    pub domain_validation_options: Option<Vec<AwsCertificateManagerCertificateDomainValidationOption>>,
    pub renewal_status: Option<String>,
    pub renewal_status_reason: Option<String>,
    pub updated_at: Option<String>,
}
