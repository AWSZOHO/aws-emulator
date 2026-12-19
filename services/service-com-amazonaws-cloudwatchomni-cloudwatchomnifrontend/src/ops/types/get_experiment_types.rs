// SPDX-License-Identifier: CC0-1.0

//! Type definitions reached only by the `get_experiment` operation.
//!
//! The experiment itself is `ExperimentDetails`, which `CreateExperiment` answers too, so it
//! lives in `shared_types`; only this operation's own input and output are declared here.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-cloudwatchomni-cloudwatchomnifrontend.json");

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#GetExperimentInput")]
#[derive(Debug, Clone, Default)]
pub struct GetExperimentInput {
    pub experiment_id: String,
}

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#GetExperimentOutput")]
#[derive(Debug, Clone)]
pub struct GetExperimentOutput {
    pub experiment: ExperimentDetails,
}
