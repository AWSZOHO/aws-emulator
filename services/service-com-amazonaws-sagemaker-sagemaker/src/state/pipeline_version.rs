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
    /// "The display name of the pipeline version"
    /// (`PipelineVersionSummary$PipelineVersionDisplayName`) as a call NAMED it, which is
    /// what `UpdatePipelineVersion` sets. `None` while no call has named one, which is
    /// what leaves the version shown under the default name its id gives it
    /// ([`Pipeline::version_display_name`]) — stored apart from that default so a version
    /// a call later renames is told from one nothing ever named.
    pub display_name: Option<String>,
    /// "The description of the pipeline version"
    /// (`PipelineVersionSummary$PipelineVersionDescription`) as a call set it. A version no
    /// call has described holds none, and there is no default to fall back on: a reader
    /// reports the member as absent rather than as an empty description.
    pub description: Option<String>,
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
            // Neither member is named by the call that MINTS a version — only
            // `UpdatePipelineVersion` sets them — so a freshly minted version carries the
            // display name its id defaults to and no description at all.
            display_name: None,
            description: None,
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

/// The most aliases one version of a pipeline may hold once a call has finished changing
/// them: "after the update, the version can have up to 10 aliases" (`AliasOperations`),
/// which is also the length `PipelineVersionAliasList` admits in one request.
pub const PIPELINE_VERSION_ALIASES_PER_VERSION: usize = 10;

impl Pipeline {
    /// The display name the version `version` of this pipeline is shown under, or `None`
    /// for a version id this pipeline does not hold.
    ///
    /// Every version it DOES hold has one: the name a call NAMED it
    /// ([`PipelineVersion::display_name`]), and while no call has named one the default
    /// name its id gives it ([`default_pipeline_version_display_name`]).
    #[must_use]
    pub fn version_display_name(&self, version: i64) -> Option<String> {
        self.versions.get(&version).map(|held| {
            held.display_name
                .clone()
                .unwrap_or_else(|| default_pipeline_version_display_name(version))
        })
    }

    /// "The description of the pipeline version" `version` of this pipeline, as the call
    /// that set it recorded it.
    ///
    /// `None` both for a version id this pipeline does not hold and for a version no call
    /// has described: a description has no default, so there is nothing for a reader to
    /// report until one is set.
    #[must_use]
    pub fn version_description(&self, version: i64) -> Option<String> {
        self.versions
            .get(&version)
            .and_then(|held| held.description.clone())
    }
}

/// How this service states a request that addressed ONE version of a pipeline in BOTH of the
/// ways the operation's input declares — "You can't specify this with `PipelineVersionId`"
/// (`smithy_query(query="doc",shape="DescribePipelineRequest",member="PipelineVersionAlias")`,
/// and the same sentence on `StartPipelineExecutionRequest$PipelineVersionAlias`).
///
/// Neither member wins: an id and an alias are two ways of naming ONE version, so a request
/// carrying both states no single selection and is refused rather than served from a guess at
/// which of them the caller meant.
///
/// Stated once here so the read of a pipeline and the start of an execution word the one
/// refusal the same way — the wording the image-version readers already state their own
/// `Version`/`Alias` pair with.
pub const PIPELINE_VERSION_SELECTED_TWICE: &str =
    "PipelineVersionId and PipelineVersionAlias both select a single pipeline version, so at \
     most one of them may be specified.";

/// How this service states an alias a request asked to add to a version while ANOTHER
/// version of the same pipeline holds it — the refusal `AliasOperations$Add` documents
/// ("if you assigned an alias to another version of the same pipeline, you must remove it
/// from that version before you add it here").
///
/// The ALIAS is the only part of the sentence the request decides: the service states the
/// other holder as "a different version" rather than naming it, so a client is told which
/// alias to remove and from where without the refusal leaking which version holds it.
#[must_use]
pub fn pipeline_version_alias_already_assigned(alias: &str) -> String {
    format!(
        "Alias '{alias}' is already assigned to a different version. Remove it from the other \
         version first."
    )
}

/// How this service states an alias a request named in BOTH the aliases to add and the
/// aliases to remove — "an alias can't appear in both lists" (`AliasOperations`).
#[must_use]
pub fn pipeline_version_alias_in_both_lists(alias: &str) -> String {
    format!("Alias '{alias}' can't appear in both the aliases to add and the aliases to remove.")
}

/// How this service states an alias change that would leave a version holding more than
/// the aliases one version may hold — "after the update, the version can have up to 10
/// aliases" ([`PIPELINE_VERSION_ALIASES_PER_VERSION`]).
#[must_use]
pub fn pipeline_version_alias_limit_exceeded(requested: usize) -> String {
    format!(
        "After the update, the pipeline version can have up to \
         {PIPELINE_VERSION_ALIASES_PER_VERSION} aliases, but the update would leave it with \
         {requested}."
    )
}
