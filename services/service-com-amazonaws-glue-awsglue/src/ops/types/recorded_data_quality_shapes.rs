// SPDX-License-Identifier: CC0-1.0

//! The data quality shapes this service answers with that carry a member the model SNAPSHOT
//! does not declare.
//!
//! The snapshot in `smithy-model/` is kept exactly as shipped, and the derive admits only
//! members the model it is given declares — so each of these shapes is declared here instead,
//! from the small overlay model beside the snapshot (`local-additions.json`), which restates
//! the snapshot's own member list and adds the ones AWS answers with. Nothing about the wire
//! is hand-written: the member names, the shape ids and the traits all come from that file.
//!
//! | Shape | What the overlay adds |
//! |---|---|
//! | `CancelDataQualityRulesetEvaluationRunResponse` | `RunId`, `Status` — the run a cancel was asked for and the status that cancel left it in, which the cancel answers with so a caller learns whether the run was still in flight without a second read |
//! | `DataQualityEvaluationRunAdditionalRunOptions` | `Engine` — the engine an evaluation run runs on, which every read of a run answers beside the options its start named |
//!
//! WHERE THIS MODULE IS DECLARED: `src/ops/types_local/mod.rs`, for the reason stated there —
//! `types/mod.rs` carries `@generated`, so a model update would drop a hand-authored module's
//! `mod` line from it.
#![allow(unused_imports)]

// The shapes these ones' members target are the MODELLED ones, rendered from the snapshot
// beside the other generated types, reached by their absolute path rather than through
// `super` because this module is declared from `crate::service::types_local`.
use crate::ops::types::*;

smithy_macros::smithy_model!("smithy-model/local-additions.json");

/// The OUTPUT of `CancelDataQualityRulesetEvaluationRun`, which carries two members the
/// snapshot's empty response shape does not: the `RunId` the cancel was asked for and the
/// `Status` it left that run in.
///
/// The recorded cancel answers both, which is what tells a caller whether the run it asked to
/// stop was still in flight (`STOPPING`) or had already finished — the run's own status,
/// exactly as `GetDataQualityRulesetEvaluationRun` reports it at the same instant.
#[smithy_macros::smithy(
    shape = "com.amazonaws.glue#CancelDataQualityRulesetEvaluationRunResponse",
    model = "smithy-model/local-additions.json"
)]
#[derive(Debug, Clone, Default)]
pub struct CancelDataQualityRulesetEvaluationRunOutput {
    pub run_id: Option<String>,
    pub status: Option<String>,
}

/// The `AdditionalRunOptions` of a data quality ruleset EVALUATION RUN, which carry one member
/// beyond the snapshot's: the `Engine` the run runs on, of the modelled `DataQualityEngine`
/// value set (`SPARK | PYTHON`, the one `DataQualityTelemetry$Engine` names an engine from).
///
/// Every recorded read of an evaluation run answers that member beside the anomaly-detection
/// options the run is running under ([`crate::state::evaluation_run_options`]), so it is on the
/// wire of this shape; the snapshot declares the ten options a start may name and no engine.
/// The other members, their targets and the value sets the boundary holds the two observation
/// members to are restated from the snapshot by the overlay model, so a value outside one of
/// those sets earns exactly the constraint refusal it earned before.
#[smithy_macros::smithy(
    shape = "com.amazonaws.glue#DataQualityEvaluationRunAdditionalRunOptions",
    model = "smithy-model/local-additions.json"
)]
#[derive(Debug, Clone, Default)]
pub struct DataQualityEvaluationRunAdditionalRunOptions {
    pub cloud_watch_metrics_enabled: Option<bool>,
    pub results_s3_prefix: Option<String>,
    pub composite_rule_evaluation_method: Option<String>,
    pub custom_log_group_prefix: Option<String>,
    pub row_level_results: Option<RowLevelResultsOptions>,
    pub profiling_results: Option<ProfilingResultsOptions>,
    pub observation_scope: Option<String>,
    pub observation_mode: Option<String>,
    pub data_quality_rule_results: Option<DataQualityRuleResultsOptions>,
    pub observation_results: Option<ObservationResultsOptions>,
    pub engine: Option<String>,
}
