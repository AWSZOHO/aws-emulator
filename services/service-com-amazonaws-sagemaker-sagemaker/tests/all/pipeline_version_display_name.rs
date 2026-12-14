// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the DISPLAY NAME a pipeline version is identified by, as
//! `DescribePipeline` and `ListPipelineVersions` report it.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, on the
//! harness `inference_deployment_lifecycle` declares.
//!
//! The RULE under test, asserted over a TABLE of versions rather than one recorded call:
//! every version a pipeline HOLDS is identified to a client by a display name, so both
//! readers report `PipelineVersionDisplayName` for it — the default one the version's own
//! id gives it while no call has named one — and the two readers report the one name for
//! the one version, whether the describe named that version by id, by alias or not at all.

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{str_field, Emulator};
use crate::pipeline_lifecycle::{create_body, definition, step, token};

/// The display name a version no call has named is shown under: the letter `V` and the
/// version's own id, which is how SageMaker labels the versions of a pipeline. Spelled out
/// here rather than imported from the crate, so the name itself is under test.
fn default_display_name(version: i64) -> String {
    format!("V{version}")
}

/// `DescribePipeline` for `name`, with `extra`'s members laid over the body.
async fn describe(emulator: &Emulator, name: &str, extra: Value) -> Value {
    let mut body = json!({ "PipelineName": name });
    for (member, value) in extra.as_object().expect("a JSON object of extra members") {
        body[member] = value.clone();
    }
    emulator.ok("DescribePipeline", &body).await
}

/// The display name `ListPipelineVersions` reports for the version `version` of `name`.
async fn listed_display_name(emulator: &Emulator, name: &str, version: i64) -> Option<String> {
    let listed = emulator
        .ok("ListPipelineVersions", &json!({ "PipelineName": name }))
        .await;
    listed
        .get("PipelineVersionSummaries")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("a PipelineVersionSummaries list, got {listed}"))
        .iter()
        .find(|summary| summary.get("PipelineVersionId").and_then(Value::as_i64) == Some(version))
        .map(|summary| str_field(summary, "PipelineVersionDisplayName"))
}

/// RULE: every version a pipeline holds carries a display name — the default its own id
/// gives it while no call has named one — and every reader of that version reports it: the
/// describe of the version named by id, named by one of its aliases, or not named at all
/// (the pipeline's latest), and the version listing alike.
#[tokio::test]
async fn every_pipeline_version_is_reported_under_its_display_name() {
    let emulator = Emulator::new();
    let name = "versiondisplay";
    // The create mints the pipeline's first version, carrying the alias it assigned.
    let mut created = create_body(
        name,
        &definition(json!([step("First", &[])])),
        &token("create-versiondisplay"),
    );
    created["PipelineVersionAliases"] = json!(["released"]);
    emulator.ok("CreatePipeline", &created).await;

    // Rows differ along what the rule generalises over: how many versions the pipeline
    // holds by then, and which of them the pipeline's latest is. Each round mints one
    // further version with a definition of its own, as `UpdatePipeline` does.
    let mut held: Vec<i64> = vec![1];
    for round in 0..3_usize {
        let case = format!("versions-held-{}", held.len());

        // Each version the pipeline holds is reported under its own display name, by both
        // readers, however the version was addressed.
        for version in &held {
            let by_id = describe(&emulator, name, json!({ "PipelineVersionId": version })).await;
            assert_eq!(
                str_field(&by_id, "PipelineVersionDisplayName"),
                default_display_name(*version),
                "case {case}: the describe of version {version} reports its display name, \
                 got {by_id:?}"
            );
            assert_eq!(
                listed_display_name(&emulator, name, *version).await,
                Some(default_display_name(*version)),
                "case {case}: the version listing reports the same display name for version \
                 {version}"
            );
        }

        // A describe that names no version reads the pipeline's LATEST, so it reports that
        // version's display name.
        let latest = *held.iter().max().expect("the pipeline holds a version");
        let unnamed = describe(&emulator, name, json!({})).await;
        assert_eq!(
            str_field(&unnamed, "PipelineVersionDisplayName"),
            default_display_name(latest),
            "case {case}: a describe naming no version reads the latest one, got {unnamed:?}"
        );

        // An alias resolves to the version it is assigned to, so the describe reports that
        // version's display name rather than the latest one's.
        let by_alias = describe(&emulator, name, json!({ "PipelineVersionAlias": "released" })).await;
        assert_eq!(
            str_field(&by_alias, "PipelineVersionDisplayName"),
            default_display_name(1),
            "case {case}: a describe naming an alias reads the version holding it, got \
             {by_alias:?}"
        );

        let updated = emulator
            .ok(
                "UpdatePipeline",
                &json!({
                    "PipelineName": name,
                    "PipelineDefinition": definition(json!([step(&format!("Step{round}"), &[])])),
                }),
            )
            .await;
        held.push(
            updated
                .get("PipelineVersionId")
                .and_then(Value::as_i64)
                .unwrap_or_else(|| panic!("case {case}: a PipelineVersionId on {updated}")),
        );
    }
}
