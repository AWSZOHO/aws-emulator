// SPDX-License-Identifier: CC0-1.0

//! The PIPELINE VERSION slice of this service's state: one version of a pipeline's
//! definition as the call that minted it recorded it, and the run of that version a
//! version listing reports back.
//!
//! A version is minted by the call that supplies a definition — `CreatePipeline` for the
//! first one, each `UpdatePipeline` that carries a definition for every later one — so
//! everything a reader reports about one version (the definition it carries, the instant
//! it was minted at, the aliases that call assigned it) is recorded TOGETHER here rather
//! than in a map per member.
//!
//! Every name is re-exported from [`super`], so a handler keeps naming `crate::state::…`.

use super::*;

/// One VERSION of a pipeline's definition, keyed in [`Pipeline::versions`] by the id the
/// call that minted it answered.
#[derive(Debug, Clone)]
pub struct PipelineVersion {
    /// The definition this version carries, which a read or a run naming this version
    /// resolves to ([`Pipeline::definition_of`]). A later version changes nothing about
    /// it: each version keeps the definition it was minted with.
    pub definition: String,
    /// "The creation time of the pipeline version"
    /// (`PipelineVersionSummary$CreationTime`) — the instant the call that minted this
    /// version ran at, recorded when it happened and replayed unchanged.
    pub creation_time: SystemTime,
    /// The aliases the minting call assigned to this version ("the version aliases to
    /// assign to the new version of the pipeline"), so a pipeline's older versions keep
    /// the aliases they were minted with. A call that assigned none leaves this empty,
    /// which has no alias to report or resolve.
    pub aliases: Vec<String>,
    /// "The most recent pipeline execution created from this pipeline version"
    /// (`PipelineVersionSummary$LastExecutionPipelineExecutionArn`): the ARN
    /// `StartPipelineExecution` minted for the LAST run it started of this version, so
    /// each version of a pipeline records the run it last performed and a version nothing
    /// ran holds none.
    ///
    /// Recorded by the start rather than searched for when a listing is read: a run of
    /// another version of the same pipeline is not this version's last run, and two runs
    /// started inside one timestamp's resolution are still ordered by which start
    /// happened second.
    pub last_execution_arn: Option<String>,
}

impl PipelineVersion {
    /// The version a call minted at `creation_time`, carrying `definition` and the
    /// aliases that call assigned. Nothing has run it yet: the version a start performs
    /// is what records the run.
    #[must_use]
    pub fn new(definition: String, creation_time: SystemTime, aliases: Vec<String>) -> Self {
        Self {
            definition,
            creation_time,
            aliases,
            last_execution_arn: None,
        }
    }
}

/// The display name a pipeline version is shown under when no call has named one: the
/// letter `V` and the version's own id, which is how SageMaker labels the versions of a
/// pipeline.
///
/// A version is identified to a client by this name ("the display name of the pipeline
/// version", `DescribePipeline$PipelineVersionDisplayName`, a `PipelineVersionName` of
/// length 1..82), so every version a pipeline holds carries one from the moment it is
/// minted — the same way a pipeline whose create named no `PipelineDisplayName` is still
/// displayed under a name ([`Pipeline::display_name`]). The id is the only thing that
/// distinguishes one version of a pipeline from another, so the default name is derived
/// from it.
#[must_use]
pub fn default_pipeline_version_display_name(version: i64) -> String {
    format!("V{version}")
}

impl Pipeline {
    /// The display name the version `version` of this pipeline is shown under, or `None`
    /// for a version id this pipeline does not hold.
    ///
    /// Every version it DOES hold has one: a version no call has named is shown under the
    /// default name its id gives it ([`default_pipeline_version_display_name`]).
    #[must_use]
    pub fn version_display_name(&self, version: i64) -> Option<String> {
        self.versions
            .contains_key(&version)
            .then(|| default_pipeline_version_display_name(version))
    }
}
