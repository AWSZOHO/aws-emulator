// SPDX-License-Identifier: CC0-1.0

//! Type definitions reached only by the `create_experiment` operation.
//!
//! The shapes an experiment itself is made of — `ExperimentDetails`, `ExperimentTarget`,
//! `TargetDefinition`, `ExperimentConfig` and `DatasetExperimentConfig` — are reached by
//! `GetExperiment` as well, so they live in `shared_types` beside the other shapes more than
//! one operation reaches. Only this operation's own input and output are declared here.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-cloudwatchomni-cloudwatchomnifrontend.json");

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#CreateExperimentInput")]
#[derive(Debug, Clone)]
pub struct CreateExperimentInput {
    pub client_token: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub target: ExperimentTarget,
    pub experiment_type: String,
    pub experiment_config: ExperimentConfig,
    pub tags: Option<std::collections::HashMap<String, String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#CreateExperimentOutput")]
#[derive(Debug, Clone)]
pub struct CreateExperimentOutput {
    pub experiment: ExperimentDetails,
}
