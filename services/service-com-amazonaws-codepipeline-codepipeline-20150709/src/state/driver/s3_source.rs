// SPDX-License-Identifier: CC0-1.0

//! Which object VERSION an Amazon S3 SOURCE action is sourcing at the instant an execution
//! STARTS.
//!
//! # The rule this module implements
//!
//! `SourceRevision` is "information about the version (or revision) of a source artifact
//! that initiated a pipeline execution", so the revision belongs to the execution from the
//! moment it STARTS rather than from the moment its source action gets to run: an object
//! version written afterwards initiated a LATER execution of the pipeline and is not this
//! one's to deliver. Asking Amazon S3 what version the declared object holds at the start
//! is what settles that — it is what pins the run to that version, and what lets the
//! execution report the version it is running on before the action that reads it has run
//! and for however long the pipeline then waits.
//!
//! Nothing here invents a revision: the version and the provider's summary of it are read
//! from Amazon S3 itself over the framework's in-process callback, so only a version that
//! bucket really holds is ever recorded. An object the start cannot read, and one in a
//! bucket that holds no versions for it, contributes nothing: its action's own run resolves
//! what the object carries when it runs, and reports what reading it answered.

use super::StartedSourceRevision;

/// The revision each Amazon S3 source action of `declaration` is sourcing AT THIS INSTANT:
/// the version of the object its configuration names, under the key an `S3_OBJECT_KEY`
/// override names instead and at the version an `S3_OBJECT_VERSION_ID` override pins — the
/// same object the action's own run reads
/// ([`s3_source_pin`](crate::state::execution::s3_source_pin)).
///
/// The object's metadata is read rather than its bytes: what the start settles is WHICH
/// version the execution sources, and the bytes of that version are the run's to move.
pub async fn resolved_s3_source_revisions(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    declaration: &crate::ops::types::PipelineDeclaration,
    overrides: &[crate::ops::types::SourceRevisionOverride],
) -> Vec<StartedSourceRevision> {
    let s3 = super::s3_client(callback, region);
    let mut resolved = Vec::new();
    for action in declaration
        .stages
        .iter()
        .flat_map(|stage| stage.actions.iter())
    {
        if action.action_type_id.category != super::CATEGORY_SOURCE
            || action.action_type_id.provider != super::PROVIDER_S3
        {
            continue;
        }
        let configuration = action.configuration.clone().unwrap_or_default();
        let pin = crate::state::execution::s3_source_pin(overrides, &action.name);
        let key = pin
            .key
            .or_else(|| configuration.get(super::CONFIG_S3_OBJECT_KEY).cloned());
        let (Some(bucket), Some(key)) = (configuration.get(super::CONFIG_S3_BUCKET), key) else {
            // A declaration naming no bucket or no object names no revision at all, which
            // the action's own run reports as the configuration error it is.
            continue;
        };
        let read = s3
            .head_object()
            .bucket(bucket)
            .key(&key)
            .set_version_id(pin.version_id)
            .send()
            .await;
        // An object — or a version of it — Amazon S3 does not hold is a revision this start
        // settles nothing about: the action's own run reads the object and reports what
        // reading it answered.
        let Ok(object) = read else { continue };
        // Only a version of the object is a version this execution can be pinned to: an
        // object in a bucket that holds no versions has none, so its run reads whatever the
        // object carries then, exactly as it did before any start could ask.
        let Some(version) = object.version_id().map(str::to_string) else {
            continue;
        };
        let summary = super::s3_revision_summary(object.metadata(), Some(&version));
        resolved.push(StartedSourceRevision {
            action_name: action.name.clone(),
            artifact_names: action
                .output_artifacts
                .clone()
                .unwrap_or_default()
                .into_iter()
                .map(|artifact| artifact.name)
                .collect(),
            revision_id: Some(version),
            revision_summary: summary,
        });
    }
    resolved
}
