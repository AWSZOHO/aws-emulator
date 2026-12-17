// SPDX-License-Identifier: CC0-1.0

//! Which timestamp members of this model declare the `date-time` form.
//!
//! # The rule
//!
//! A timestamp member whose model declares `@timestampFormat("date-time")` is read from,
//! and written to, this service's restJson1 wire as an RFC 3339 / ISO 8601 date-time
//! STRING, never as the epoch-seconds NUMBER the protocol defaults to. The correction
//! itself is NOT here: the workspace owns it once, at the protocol seam, in
//! [`service_common::date_time_json`], which `src/service.rs` takes through
//! `Service::override_protocol`.
//!
//! # Why this model needs the SELECTIVE form
//!
//! This model declares BOTH forms. Its `DateTime` timestamp shape declares `date-time`
//! (`smithy_query(query="shape", shape="DateTime")`) and so does every member that targets
//! the prelude `smithy.api#Timestamp` directly (`smithy_query(query="operation",
//! operation="GetProject")` reports `"timestampFormat": "date-time"` on `createdAt` and
//! `lastUpdatedAt`), while its `CreatedAt` and `UpdatedAt` shapes declare none
//! (`smithy_query(query="shape", shape="CreatedAt,UpdatedAt")`) and so keep the protocol's
//! own epoch-seconds form. So the protocol is built with
//! `DateTimeRestJson::for_members([`DATE_TIME_MEMBERS`])` rather than over every
//! format-less member.
//!
//! The list is a transcription of the model, so it is not trusted: the suite re-derives it
//! from `smithy-model/com-amazonaws-datazone-datazone.json` and fails if a member the model
//! declares `date-time` on is missing from it, or if a member it declares another form on
//! is named here
//! (`tests/all/project_wire_form.rs::the_service_names_exactly_the_date_time_members_its_model_declares`).

/// Every member of this model that declares `@timestampFormat("date-time")`, by the
/// absolute member id its generated member schema carries (`"<namespace>#<Shape>$<member>"`).
///
/// Ninety-two members over the resources whose instants the model publishes in the
/// date-time form: a project and a project profile, an account pool, a connection's and an
/// environment's credentials, a data source and its runs and activities, a designation, and
/// the environment plane (blueprints, profiles, configurations).
pub const DATE_TIME_MEMBERS: &[&str] = &[
    "com.amazonaws.datazone#ConnectionCredentials$expiration",
    "com.amazonaws.datazone#CreateAccountPoolOutput$createdAt",
    "com.amazonaws.datazone#CreateAccountPoolOutput$lastUpdatedAt",
    "com.amazonaws.datazone#CreateDataSourceOutput$createdAt",
    "com.amazonaws.datazone#CreateDataSourceOutput$lastRunAt",
    "com.amazonaws.datazone#CreateDataSourceOutput$updatedAt",
    "com.amazonaws.datazone#CreateDesignationOutput$createdAt",
    "com.amazonaws.datazone#CreateDesignationOutput$lastUpdatedAt",
    "com.amazonaws.datazone#CreateEnvironmentBlueprintOutput$createdAt",
    "com.amazonaws.datazone#CreateEnvironmentBlueprintOutput$updatedAt",
    "com.amazonaws.datazone#CreateEnvironmentOutput$createdAt",
    "com.amazonaws.datazone#CreateEnvironmentOutput$updatedAt",
    "com.amazonaws.datazone#CreateEnvironmentProfileOutput$createdAt",
    "com.amazonaws.datazone#CreateEnvironmentProfileOutput$updatedAt",
    "com.amazonaws.datazone#CreateProjectOutput$createdAt",
    "com.amazonaws.datazone#CreateProjectOutput$lastUpdatedAt",
    "com.amazonaws.datazone#CreateProjectProfileOutput$createdAt",
    "com.amazonaws.datazone#CreateProjectProfileOutput$lastUpdatedAt",
    "com.amazonaws.datazone#DataSourceRunActivity$createdAt",
    "com.amazonaws.datazone#DataSourceRunActivity$updatedAt",
    "com.amazonaws.datazone#DataSourceRunSummary$createdAt",
    "com.amazonaws.datazone#DataSourceRunSummary$startedAt",
    "com.amazonaws.datazone#DataSourceRunSummary$stoppedAt",
    "com.amazonaws.datazone#DataSourceRunSummary$updatedAt",
    "com.amazonaws.datazone#DataSourceSummary$createdAt",
    "com.amazonaws.datazone#DataSourceSummary$lastRunAt",
    "com.amazonaws.datazone#DataSourceSummary$updatedAt",
    "com.amazonaws.datazone#DeleteDataSourceOutput$createdAt",
    "com.amazonaws.datazone#DeleteDataSourceOutput$lastRunAt",
    "com.amazonaws.datazone#DeleteDataSourceOutput$updatedAt",
    "com.amazonaws.datazone#DesignationSummary$createdAt",
    "com.amazonaws.datazone#DesignationSummary$updatedAt",
    "com.amazonaws.datazone#EnvironmentBlueprintConfigurationItem$createdAt",
    "com.amazonaws.datazone#EnvironmentBlueprintConfigurationItem$updatedAt",
    "com.amazonaws.datazone#EnvironmentBlueprintSummary$createdAt",
    "com.amazonaws.datazone#EnvironmentBlueprintSummary$updatedAt",
    "com.amazonaws.datazone#EnvironmentProfileSummary$createdAt",
    "com.amazonaws.datazone#EnvironmentProfileSummary$updatedAt",
    "com.amazonaws.datazone#EnvironmentSummary$createdAt",
    "com.amazonaws.datazone#EnvironmentSummary$updatedAt",
    "com.amazonaws.datazone#GetAccountPoolOutput$createdAt",
    "com.amazonaws.datazone#GetAccountPoolOutput$lastUpdatedAt",
    "com.amazonaws.datazone#GetDataSourceOutput$createdAt",
    "com.amazonaws.datazone#GetDataSourceOutput$lastRunAt",
    "com.amazonaws.datazone#GetDataSourceOutput$updatedAt",
    "com.amazonaws.datazone#GetDataSourceRunOutput$createdAt",
    "com.amazonaws.datazone#GetDataSourceRunOutput$startedAt",
    "com.amazonaws.datazone#GetDataSourceRunOutput$stoppedAt",
    "com.amazonaws.datazone#GetDataSourceRunOutput$updatedAt",
    "com.amazonaws.datazone#GetDesignationOutput$createdAt",
    "com.amazonaws.datazone#GetDesignationOutput$lastUpdatedAt",
    "com.amazonaws.datazone#GetEnvironmentBlueprintConfigurationOutput$createdAt",
    "com.amazonaws.datazone#GetEnvironmentBlueprintConfigurationOutput$updatedAt",
    "com.amazonaws.datazone#GetEnvironmentBlueprintOutput$createdAt",
    "com.amazonaws.datazone#GetEnvironmentBlueprintOutput$updatedAt",
    "com.amazonaws.datazone#GetEnvironmentCredentialsOutput$expiration",
    "com.amazonaws.datazone#GetEnvironmentOutput$createdAt",
    "com.amazonaws.datazone#GetEnvironmentOutput$updatedAt",
    "com.amazonaws.datazone#GetEnvironmentProfileOutput$createdAt",
    "com.amazonaws.datazone#GetEnvironmentProfileOutput$updatedAt",
    "com.amazonaws.datazone#GetProjectOutput$createdAt",
    "com.amazonaws.datazone#GetProjectOutput$lastUpdatedAt",
    "com.amazonaws.datazone#GetProjectProfileOutput$createdAt",
    "com.amazonaws.datazone#GetProjectProfileOutput$lastUpdatedAt",
    "com.amazonaws.datazone#ProjectProfileSummary$createdAt",
    "com.amazonaws.datazone#ProjectProfileSummary$lastUpdatedAt",
    "com.amazonaws.datazone#ProjectSummary$createdAt",
    "com.amazonaws.datazone#ProjectSummary$updatedAt",
    "com.amazonaws.datazone#PutEnvironmentBlueprintConfigurationOutput$createdAt",
    "com.amazonaws.datazone#PutEnvironmentBlueprintConfigurationOutput$updatedAt",
    "com.amazonaws.datazone#SparkEmrPropertiesOutput$credentialsExpiration",
    "com.amazonaws.datazone#StartDataSourceRunOutput$createdAt",
    "com.amazonaws.datazone#StartDataSourceRunOutput$startedAt",
    "com.amazonaws.datazone#StartDataSourceRunOutput$stoppedAt",
    "com.amazonaws.datazone#StartDataSourceRunOutput$updatedAt",
    "com.amazonaws.datazone#UpdateAccountPoolOutput$createdAt",
    "com.amazonaws.datazone#UpdateAccountPoolOutput$lastUpdatedAt",
    "com.amazonaws.datazone#UpdateDataSourceOutput$createdAt",
    "com.amazonaws.datazone#UpdateDataSourceOutput$lastRunAt",
    "com.amazonaws.datazone#UpdateDataSourceOutput$updatedAt",
    "com.amazonaws.datazone#UpdateDesignationOutput$createdAt",
    "com.amazonaws.datazone#UpdateDesignationOutput$lastUpdatedAt",
    "com.amazonaws.datazone#UpdateEnvironmentBlueprintOutput$createdAt",
    "com.amazonaws.datazone#UpdateEnvironmentBlueprintOutput$updatedAt",
    "com.amazonaws.datazone#UpdateEnvironmentOutput$createdAt",
    "com.amazonaws.datazone#UpdateEnvironmentOutput$updatedAt",
    "com.amazonaws.datazone#UpdateEnvironmentProfileOutput$createdAt",
    "com.amazonaws.datazone#UpdateEnvironmentProfileOutput$updatedAt",
    "com.amazonaws.datazone#UpdateProjectOutput$createdAt",
    "com.amazonaws.datazone#UpdateProjectOutput$lastUpdatedAt",
    "com.amazonaws.datazone#UpdateProjectProfileOutput$createdAt",
    "com.amazonaws.datazone#UpdateProjectProfileOutput$lastUpdatedAt",
];
