// SPDX-License-Identifier: CC0-1.0

//! Type definitions reached only by the `list_experiments` operation.
//!
//! The experiment shapes a summary is built from — `ExperimentTarget`, `TargetDefinition`
//! and `ExperimentConfig` — are reached by `CreateExperiment` and `GetExperiment` as well, so
//! they live in `shared_types`; the summary itself is this operation's own.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-cloudwatchomni-cloudwatchomnifrontend.json");

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#ListExperimentsInput")]
#[derive(Debug, Clone, Default)]
pub struct ListExperimentsInput {
    pub max_results: i32,
    pub next_token: Option<String>,
    pub experiment_type: Option<String>,
    pub target_service_name: Option<String>,
    pub created_after: Option<::aws_smithy_types::DateTime>,
    pub created_before: Option<::aws_smithy_types::DateTime>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#ListExperimentsOutput")]
#[derive(Debug, Clone, Default)]
pub struct ListExperimentsOutput {
    pub items: Vec<ExperimentSummary>,
    pub next_token: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#ExperimentSummary")]
#[derive(Debug, Clone)]
pub struct ExperimentSummary {
    pub experiment_id: String,
    pub experiment_arn: String,
    pub name: Option<String>,
    pub target: ExperimentTarget,
    pub experiment_type: String,
    pub experiment_config: ExperimentConfig,
    pub run_count: i32,
    pub target_run_count: i32,
    pub latest_run: Option<ExperimentRunSummary>,
    pub baseline_run_id: Option<String>,
    pub created_at: ::aws_smithy_types::DateTime,
}
