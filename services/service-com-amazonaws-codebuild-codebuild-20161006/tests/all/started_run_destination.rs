// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for what a started RUN reports about itself, driven over the wire the
//! router serves through the harness [`super::project_build_lifecycle`] owns.
//!
//! Two rules are under test, each over a table that spans the class it generalises over:
//!
//! 1. A run states the WHOLE descriptor of the output destination it was started with —
//!    where its output goes (the S3 ARN its `location`, `path`, `namespaceType` and `name`
//!    compose, not the bucket alone), the naming members that composed it, and the
//!    encryption flag — so a client that handed over an `artifactsOverride` can confirm from
//!    the answer that the override took effect, and one that derives the artifact's object
//!    key from the answer builds the right S3 reference. It holds on the start and on every
//!    later read of the record.
//! 2. A batch build is in the phase it was SUBMITTED into the instant it is started; the
//!    move to the next phase of its own lifecycle is one the clock owes it.
//!
//! The log destination a run delivers to is reported beside both: `encryptionDisabled` is
//! stated on a run's `logs.s3Logs` and on a batch's `logConfig.s3Logs` with the value the
//! destination is configured with, whether or not the project configured one at all.

use serde_json::{json, Value};

use crate::project_build_lifecycle::{
    batch_enabled, call, create_project, emulator, merged, read_build, read_until_complete,
    start_build, stored_build_batch, CONDITION_DEADLINE, LOOK_AGAIN_AFTER,
};
use crate::read_response_shape::at;

/// The phase a batch build is submitted into, `BuildBatchPhaseType`'s first value
/// (`smithy_query(query="shape",shape="BuildBatchPhaseType")`: COMBINE_ARTIFACTS |
/// DOWNLOAD_BATCHSPEC | FAILED | IN_PROGRESS | STOPPED | SUBMITTED | SUCCEEDED).
const SUBMITTED: &str = "SUBMITTED";

/// A project configured to upload to `bucket` and to deliver its build logs there.
fn project_writing_to(bucket: &str) -> Value {
    json!({
        "artifacts": {"type": "S3", "location": bucket},
        "logsConfig": {"s3Logs": {"status": "ENABLED", "location": bucket}},
    })
}

/// One row of the table below: the case, the `artifactsOverride` the start carries, and
/// the (member, value) pairs the reported descriptor must state.
type DescriptorRow = (&'static str, Option<Value>, Vec<(&'static str, Value)>);

/// RULE: a build states the whole descriptor of the destination it runs with, on the start
/// and on every later read.
///
/// The rows differ along what the rule generalises over: whether the start overrides the
/// project's destination at all, both published `ArtifactNamespace` values (NONE |
/// BUILD_ID, from `smithy_query(query="shape",shape="ArtifactNamespace")`), both published
/// `ArtifactPackaging` values (NONE | ZIP), whether a path is configured, and both values
/// of the encryption flag.
#[tokio::test]
async fn a_build_states_the_destination_it_runs_with() {
    // (case, the `artifactsOverride` the start carries, the expected members)
    let rows: Vec<DescriptorRow> = vec![
        (
            "no override at all: the project's own destination",
            None,
            vec![
                // The project's destination resolved the naming members AWS documents
                // defaults for, so the run states them in their wire token form.
                ("namespaceType", json!("none")),
                ("packaging", json!("none")),
                ("encryptionDisabled", json!(false)),
                ("path", Value::Null),
            ],
        ),
        (
            "an override naming the object, its path and the build",
            Some(json!({
                "type": "S3",
                "location": "run-bucket",
                "name": "bundle.zip",
                "path": "MyArtifacts",
                "namespaceType": "BUILD_ID",
                "packaging": "ZIP",
            })),
            vec![
                ("name", json!("bundle.zip")),
                ("path", json!("MyArtifacts")),
                ("namespaceType", json!("buildId")),
                ("packaging", json!("zip")),
                ("encryptionDisabled", json!(false)),
            ],
        ),
        (
            "an override that keeps the build out of the location and opts out of encryption",
            Some(json!({
                "type": "S3",
                "location": "run-bucket",
                "name": "bundle",
                "namespaceType": "NONE",
                "packaging": "NONE",
                "encryptionDisabled": true,
            })),
            vec![
                ("name", json!("bundle")),
                ("namespaceType", json!("none")),
                ("packaging", json!("none")),
                ("encryptionDisabled", json!(true)),
                ("path", Value::Null),
            ],
        ),
        (
            "an override that produces no output at all",
            Some(json!({"type": "NO_ARTIFACTS"})),
            vec![
                ("location", json!("")),
                ("packaging", Value::Null),
                ("encryptionDisabled", json!(false)),
            ],
        ),
    ];

    for (index, (case, artifacts_override, expected)) in rows.into_iter().enumerate() {
        let router = emulator();
        let project = format!("run-destination-{index:02}");
        create_project(&router, &project, project_writing_to("run-bucket")).await;

        let mut request = json!({"projectName": project});
        if let (Value::Object(target), Some(artifacts)) = (&mut request, artifacts_override) {
            target.insert("artifactsOverride".to_string(), artifacts);
        }
        let started = start_build(&router, request).await;
        for (member, want) in &expected {
            let path = format!("artifacts.{member}");
            assert_eq!(
                &at(&started, &path),
                want,
                "case {case:?} / StartBuild: expected {path} = {want}, got {started}"
            );
        }
        // The log destination the build delivers to states whether its output is
        // encrypted, whatever the project configured.
        assert_eq!(
            at(&started, "logs.s3Logs.encryptionDisabled"),
            json!(false),
            "case {case:?} / StartBuild: expected the S3 log encryption flag, got {started}"
        );

        let id = started["id"].as_str().unwrap_or_default().to_string();
        // The descriptor is PERSISTED on the build record, so the read reports it too —
        // and so does the record once the clock has moved the build to its outcome, which
        // only replaces what the upload itself answered.
        let read = read_build(&router, &id).await;
        assert_eq!(
            at(&read, "artifacts"),
            at(&started, "artifacts"),
            "case {case:?} / BatchGetBuilds: expected the started descriptor, got {read}"
        );
        let settled = read_until_complete(&router, &id).await;
        for (member, want) in &expected {
            let path = format!("artifacts.{member}");
            assert_eq!(
                &at(&settled, &path),
                want,
                "case {case:?} / the settled build: expected {path} = {want}, got {settled}"
            );
        }
        assert_eq!(
            at(&settled, "logs.s3Logs.encryptionDisabled"),
            json!(false),
            "case {case:?} / the settled build: expected the S3 log encryption flag, got \
             {settled}"
        );
    }
}

/// RULE, on WHERE the output goes: `location` is the S3 reference of the object the
/// destination's own members compose, so two destinations that differ in those members
/// report different locations.
///
/// The rows are written from the composition AWS states on `ProjectArtifacts$name`: "if
/// `path` is set to MyArtifacts, `namespaceType` is set to BUILD_ID, and `name` is set to
/// MyArtifact.zip, then the output artifact is stored in
/// MyArtifacts/<build-ID>/MyArtifact.zip".
#[tokio::test]
async fn a_build_states_where_its_output_goes() {
    let router = emulator();
    create_project(&router, "run-location", project_writing_to("run-bucket")).await;

    // (case, the override, the location it composes with `{uuid}` for the build's own half)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "a bucket, a path and the build",
            json!({
                "type": "S3",
                "location": "run-bucket",
                "path": "MyArtifacts",
                "namespaceType": "BUILD_ID",
                "name": "MyArtifact.zip",
            }),
            "arn:aws:s3:::run-bucket/MyArtifacts/{uuid}/MyArtifact.zip",
        ),
        (
            "the same destination without the build in it",
            json!({
                "type": "S3",
                "location": "run-bucket",
                "path": "MyArtifacts",
                "namespaceType": "NONE",
                "name": "MyArtifact.zip",
            }),
            "arn:aws:s3:::run-bucket/MyArtifacts/MyArtifact.zip",
        ),
        (
            "a bucket carrying a prefix, and no path",
            json!({
                "type": "S3",
                "location": "run-bucket/team",
                "name": "MyArtifact.zip",
            }),
            "arn:aws:s3:::run-bucket/team/MyArtifact.zip",
        ),
        (
            "a destination asking for the root of its bucket",
            json!({"type": "S3", "location": "run-bucket", "name": "/"}),
            "arn:aws:s3:::run-bucket/",
        ),
    ];

    for (case, artifacts, expected) in rows {
        let started = start_build(
            &router,
            json!({"projectName": "run-location", "artifactsOverride": artifacts}),
        )
        .await;
        let id = started["id"].as_str().unwrap_or_default().to_string();
        // The build's own half of its id is what the `BUILD_ID` namespace names.
        let uuid = id.split_once(':').map(|(_, uuid)| uuid).unwrap_or_default();
        let want = expected.replace("{uuid}", uuid);
        assert_eq!(
            at(&started, "artifacts.location"),
            json!(want),
            "case {case:?}: expected the location {want:?}, got {started}"
        );
    }
}

/// RULE: a batch build is in the phase it was submitted into the instant it is started, and
/// leaves it only once the clock owes it the move.
///
/// The rows differ along what the rule generalises over: whether the project's own batch
/// configuration or the start's override enabled the batch, and whether the batchspec
/// declares any build to fan out into.
#[tokio::test]
async fn a_started_batch_build_is_in_the_phase_it_was_submitted_into() {
    // (case, the project's extra members, the start's extra members)
    let rows: Vec<(&str, Value, Value)> = vec![
        (
            "a batch-enabled project, nothing declared to fan out into",
            merged(project_writing_to("batch-bucket"), batch_enabled()),
            json!({}),
        ),
        (
            "a project whose batchspec declares two builds",
            merged(
                json!({
                    "source": {
                        "type": "NO_SOURCE",
                        "buildspec": "version: 0.2\nbatch:\n  build-list:\n    - identifier: one\n    - identifier: two\n",
                    },
                    "logsConfig": {"s3Logs": {"status": "ENABLED", "location": "batch-bucket"}},
                }),
                batch_enabled(),
            ),
            json!({}),
        ),
        (
            "a project the start itself batch-enables",
            project_writing_to("batch-bucket"),
            json!({"buildBatchConfigOverride": {"timeoutInMins": 120}}),
        ),
    ];

    for (index, (case, project_extra, start_extra)) in rows.into_iter().enumerate() {
        let router = emulator();
        let project = format!("batch-phase-{index:02}");
        create_project(&router, &project, project_extra).await;

        let mut request = json!({"projectName": project});
        if let (Value::Object(target), Value::Object(members)) = (&mut request, start_extra) {
            target.extend(members);
        }
        let (status, body) = call(&router, "StartBuildBatch", request.clone()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: StartBuildBatch expected 200, got {status} with {body}"
        );
        let batch = body["buildBatch"].clone();
        assert_eq!(
            at(&batch, "currentPhase"),
            json!(SUBMITTED),
            "case {case:?}: a started batch must be in {SUBMITTED}, got {batch}"
        );
        // The phase it is IN is the open one: it has not ended, so it carries no outcome.
        assert_eq!(
            at(&batch, "phases.0.phaseType"),
            json!(SUBMITTED),
            "case {case:?}: expected {SUBMITTED} as the batch's phase, got {batch}"
        );
        assert_eq!(
            at(&batch, "phases.0.endTime"),
            Value::Null,
            "case {case:?}: the phase a batch sits in has not ended, got {batch}"
        );
        // The log destination the batch delivers to states whether its output is
        // encrypted, on the start and on the read.
        assert_eq!(
            at(&batch, "logConfig.s3Logs.encryptionDisabled"),
            json!(false),
            "case {case:?}: expected the S3 log encryption flag, got {batch}"
        );

        // The move out of that phase is OWED: the batch reports a later phase of its own
        // lifecycle once the clock has made it due, with no call having moved it.
        let id = batch["id"].as_str().unwrap_or_default().to_string();
        let deadline = tokio::time::Instant::now() + CONDITION_DEADLINE;
        let moved = loop {
            let read = stored_build_batch(&router, &id).await;
            assert_eq!(
                at(&read, "logConfig.s3Logs.encryptionDisabled"),
                json!(false),
                "case {case:?}: BatchGetBuildBatches must state the log encryption flag, got \
                 {read}"
            );
            if at(&read, "currentPhase") != json!(SUBMITTED) {
                break read;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "case {case:?}: expected the batch to leave {SUBMITTED}, last read {read}"
            );
            tokio::time::sleep(LOOK_AGAIN_AFTER).await;
        };
        // Whatever it moved on to, the phase it was submitted into is now a FINISHED one.
        assert_eq!(
            at(&moved, "phases.0.phaseType"),
            json!(SUBMITTED),
            "case {case:?}: the batch's first phase stays the one it was submitted into, got \
             {moved}"
        );
        assert!(
            !at(&moved, "phases.0.endTime").is_null(),
            "case {case:?}: the phase the batch left must report its end, got {moved}"
        );
    }
}
