// SPDX-License-Identifier: CC0-1.0

//! The settings a Studio domain, its user profiles and its spaces are configured by: the
//! per-application settings a user's apps start with, the file systems and storage they
//! mount, and the domain-wide settings those defaults sit under.
//!
//! A part of [`super`], which holds the shapes more than one operation reaches: the parent
//! re-exports everything declared here, so every path that named one of these still
//! resolves. Split off so no file in this crate runs past the project's length limit.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-sagemaker-sagemaker.json");

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#UserSettings")]
#[derive(Debug, Clone, Default)]
pub struct UserSettings {
    pub execution_role: Option<String>,
    pub security_groups: Option<Vec<String>>,
    pub sharing_settings: Option<SharingSettings>,
    pub jupyter_server_app_settings: Option<JupyterServerAppSettings>,
    pub kernel_gateway_app_settings: Option<KernelGatewayAppSettings>,
    pub tensor_board_app_settings: Option<TensorBoardAppSettings>,
    pub r_studio_server_pro_app_settings: Option<RStudioServerProAppSettings>,
    pub r_session_app_settings: Option<RSessionAppSettings>,
    pub canvas_app_settings: Option<CanvasAppSettings>,
    pub code_editor_app_settings: Option<CodeEditorAppSettings>,
    pub jupyter_lab_app_settings: Option<JupyterLabAppSettings>,
    pub space_storage_settings: Option<DefaultSpaceStorageSettings>,
    pub default_landing_uri: Option<String>,
    pub studio_web_portal: Option<String>,
    pub custom_posix_user_config: Option<CustomPosixUserConfig>,
    pub custom_file_system_configs: Option<Vec<CustomFileSystemConfig>>,
    pub studio_web_portal_settings: Option<StudioWebPortalSettings>,
    pub auto_mount_home_efs: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#SharingSettings")]
#[derive(Debug, Clone, Default)]
pub struct SharingSettings {
    pub notebook_output_option: Option<String>,
    pub s3_output_path: Option<String>,
    pub s3_kms_key_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#JupyterServerAppSettings")]
#[derive(Debug, Clone, Default)]
pub struct JupyterServerAppSettings {
    pub default_resource_spec: Option<ResourceSpec>,
    pub lifecycle_config_arns: Option<Vec<String>>,
    pub code_repositories: Option<Vec<CodeRepository>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#CodeRepository")]
#[derive(Debug, Clone, Default)]
pub struct CodeRepository {
    pub repository_url: String,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#KernelGatewayAppSettings")]
#[derive(Debug, Clone, Default)]
pub struct KernelGatewayAppSettings {
    pub default_resource_spec: Option<ResourceSpec>,
    pub custom_images: Option<Vec<CustomImage>>,
    pub lifecycle_config_arns: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#CustomImage")]
#[derive(Debug, Clone, Default)]
pub struct CustomImage {
    pub image_name: String,
    pub image_version_number: Option<i32>,
    pub app_image_config_name: String,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#TensorBoardAppSettings")]
#[derive(Debug, Clone, Default)]
pub struct TensorBoardAppSettings {
    pub default_resource_spec: Option<ResourceSpec>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#RStudioServerProAppSettings")]
#[derive(Debug, Clone, Default)]
pub struct RStudioServerProAppSettings {
    pub access_status: Option<String>,
    pub user_group: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#RSessionAppSettings")]
#[derive(Debug, Clone, Default)]
pub struct RSessionAppSettings {
    pub default_resource_spec: Option<ResourceSpec>,
    pub custom_images: Option<Vec<CustomImage>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#CanvasAppSettings")]
#[derive(Debug, Clone, Default)]
pub struct CanvasAppSettings {
    pub time_series_forecasting_settings: Option<TimeSeriesForecastingSettings>,
    pub model_register_settings: Option<ModelRegisterSettings>,
    pub workspace_settings: Option<WorkspaceSettings>,
    pub identity_provider_o_auth_settings: Option<Vec<IdentityProviderOAuthSetting>>,
    pub direct_deploy_settings: Option<DirectDeploySettings>,
    pub kendra_settings: Option<KendraSettings>,
    pub generative_ai_settings: Option<GenerativeAiSettings>,
    pub emr_serverless_settings: Option<EmrServerlessSettings>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#TimeSeriesForecastingSettings")]
#[derive(Debug, Clone, Default)]
pub struct TimeSeriesForecastingSettings {
    pub status: Option<String>,
    pub amazon_forecast_role_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#ModelRegisterSettings")]
#[derive(Debug, Clone, Default)]
pub struct ModelRegisterSettings {
    pub status: Option<String>,
    pub cross_account_model_register_role_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#WorkspaceSettings")]
#[derive(Debug, Clone, Default)]
pub struct WorkspaceSettings {
    pub s3_artifact_path: Option<String>,
    pub s3_kms_key_id: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#IdentityProviderOAuthSetting")]
#[derive(Debug, Clone, Default)]
pub struct IdentityProviderOAuthSetting {
    pub data_source_name: Option<String>,
    pub status: Option<String>,
    pub secret_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#DirectDeploySettings")]
#[derive(Debug, Clone, Default)]
pub struct DirectDeploySettings {
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#KendraSettings")]
#[derive(Debug, Clone, Default)]
pub struct KendraSettings {
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#GenerativeAiSettings")]
#[derive(Debug, Clone, Default)]
pub struct GenerativeAiSettings {
    pub amazon_bedrock_role_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#EmrServerlessSettings")]
#[derive(Debug, Clone, Default)]
pub struct EmrServerlessSettings {
    pub execution_role_arn: Option<String>,
    pub status: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#CodeEditorAppSettings")]
#[derive(Debug, Clone, Default)]
pub struct CodeEditorAppSettings {
    pub default_resource_spec: Option<ResourceSpec>,
    pub custom_images: Option<Vec<CustomImage>>,
    pub lifecycle_config_arns: Option<Vec<String>>,
    pub app_lifecycle_management: Option<AppLifecycleManagement>,
    pub built_in_lifecycle_config_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#AppLifecycleManagement")]
#[derive(Debug, Clone, Default)]
pub struct AppLifecycleManagement {
    pub idle_settings: Option<IdleSettings>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#IdleSettings")]
#[derive(Debug, Clone, Default)]
pub struct IdleSettings {
    pub lifecycle_management: Option<String>,
    pub idle_timeout_in_minutes: Option<i32>,
    pub min_idle_timeout_in_minutes: Option<i32>,
    pub max_idle_timeout_in_minutes: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#JupyterLabAppSettings")]
#[derive(Debug, Clone, Default)]
pub struct JupyterLabAppSettings {
    pub default_resource_spec: Option<ResourceSpec>,
    pub custom_images: Option<Vec<CustomImage>>,
    pub lifecycle_config_arns: Option<Vec<String>>,
    pub code_repositories: Option<Vec<CodeRepository>>,
    pub app_lifecycle_management: Option<AppLifecycleManagement>,
    pub emr_settings: Option<EmrSettings>,
    pub built_in_lifecycle_config_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#EmrSettings")]
#[derive(Debug, Clone, Default)]
pub struct EmrSettings {
    pub assumable_role_arns: Option<Vec<String>>,
    pub execution_role_arns: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#DefaultSpaceStorageSettings")]
#[derive(Debug, Clone, Default)]
pub struct DefaultSpaceStorageSettings {
    pub default_ebs_storage_settings: Option<DefaultEbsStorageSettings>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#DefaultEbsStorageSettings")]
#[derive(Debug, Clone, Default)]
pub struct DefaultEbsStorageSettings {
    pub default_ebs_volume_size_in_gb: i32,
    pub maximum_ebs_volume_size_in_gb: i32,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#CustomPosixUserConfig")]
#[derive(Debug, Clone, Default)]
pub struct CustomPosixUserConfig {
    pub uid: i64,
    pub gid: i64,
}

#[smithy_macros::smithy(union_for = "com.amazonaws.sagemaker#CustomFileSystemConfig")]
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum CustomFileSystemConfig {
    EFSFileSystemConfig(EFSFileSystemConfig),
    FSxLustreFileSystemConfig(FSxLustreFileSystemConfig),
    S3FileSystemConfig(S3FileSystemConfig),
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#EFSFileSystemConfig")]
#[derive(Debug, Clone, Default)]
pub struct EFSFileSystemConfig {
    pub file_system_id: String,
    pub file_system_path: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#FSxLustreFileSystemConfig")]
#[derive(Debug, Clone, Default)]
pub struct FSxLustreFileSystemConfig {
    pub file_system_id: String,
    pub file_system_path: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#S3FileSystemConfig")]
#[derive(Debug, Clone, Default)]
pub struct S3FileSystemConfig {
    pub mount_path: Option<String>,
    pub s3_uri: String,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#StudioWebPortalSettings")]
#[derive(Debug, Clone, Default)]
pub struct StudioWebPortalSettings {
    pub hidden_ml_tools: Option<Vec<String>>,
    pub hidden_app_types: Option<Vec<String>>,
    pub hidden_instance_types: Option<Vec<String>>,
    pub hidden_sage_maker_image_version_aliases: Option<Vec<HiddenSageMakerImage>>,
    pub execution_role_session_name_mode: Option<String>,
    pub hidden_space_features: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#HiddenSageMakerImage")]
#[derive(Debug, Clone, Default)]
pub struct HiddenSageMakerImage {
    pub sage_maker_image_name: Option<String>,
    pub version_aliases: Option<Vec<String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#DomainSettings")]
#[derive(Debug, Clone, Default)]
pub struct DomainSettings {
    pub security_group_ids: Option<Vec<String>>,
    pub r_studio_server_pro_domain_settings: Option<RStudioServerProDomainSettings>,
    pub execution_role_identity_config: Option<String>,
    pub trusted_identity_propagation_settings: Option<TrustedIdentityPropagationSettings>,
    pub docker_settings: Option<DockerSettings>,
    pub amazon_q_settings: Option<AmazonQSettings>,
    pub unified_studio_settings: Option<UnifiedStudioSettings>,
    pub ip_address_type: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#RStudioServerProDomainSettings")]
#[derive(Debug, Clone, Default)]
pub struct RStudioServerProDomainSettings {
    pub domain_execution_role_arn: String,
    pub r_studio_connect_url: Option<String>,
    pub r_studio_package_manager_url: Option<String>,
    pub default_resource_spec: Option<ResourceSpec>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#TrustedIdentityPropagationSettings")]
#[derive(Debug, Clone, Default)]
pub struct TrustedIdentityPropagationSettings {
    pub status: String,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#DockerSettings")]
#[derive(Debug, Clone, Default)]
pub struct DockerSettings {
    pub enable_docker_access: Option<String>,
    pub vpc_only_trusted_accounts: Option<Vec<String>>,
    pub rootless_docker: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#AmazonQSettings")]
#[derive(Debug, Clone, Default)]
pub struct AmazonQSettings {
    pub status: Option<String>,
    pub q_profile_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#UnifiedStudioSettings")]
#[derive(Debug, Clone, Default)]
pub struct UnifiedStudioSettings {
    pub studio_web_portal_access: Option<String>,
    pub domain_account_id: Option<String>,
    pub domain_region: Option<String>,
    pub domain_id: Option<String>,
    pub project_id: Option<String>,
    pub environment_id: Option<String>,
    pub project_s3_path: Option<String>,
    pub single_sign_on_application_arn: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.sagemaker#DefaultSpaceSettings")]
#[derive(Debug, Clone, Default)]
pub struct DefaultSpaceSettings {
    pub execution_role: Option<String>,
    pub security_groups: Option<Vec<String>>,
    pub jupyter_server_app_settings: Option<JupyterServerAppSettings>,
    pub kernel_gateway_app_settings: Option<KernelGatewayAppSettings>,
    pub jupyter_lab_app_settings: Option<JupyterLabAppSettings>,
    pub space_storage_settings: Option<DefaultSpaceStorageSettings>,
    pub custom_posix_user_config: Option<CustomPosixUserConfig>,
    pub custom_file_system_configs: Option<Vec<CustomFileSystemConfig>>,
}
