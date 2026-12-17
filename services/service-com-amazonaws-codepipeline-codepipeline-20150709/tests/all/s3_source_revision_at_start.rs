// SPDX-License-Identifier: CC0-1.0

//! WHICH version of an Amazon S3 source object a pipeline execution is running on, and
//! from WHEN that is knowable.
//!
//! The rule under test: `SourceRevision` is "information about the version (or revision) of
//! a source artifact that initiated a pipeline execution", so an execution runs the version
//! its source object held when that execution STARTED — a version written afterwards
//! initiated a LATER execution of the pipeline and is not this one's to deliver — and the
//! execution reports that version from the instant it starts, before the action that reads
//! the object has run. An object with no version to settle (one in a bucket that mints
//! none) leaves its action to resolve what the object carries when it runs.
//!
//! The rows span what the rule generalises over: what started the execution (the pipeline's
//! own creation, a `StartPipelineExecution`, a start whose `sourceRevisions` override states
//! the version itself), whether a later version lands between the start and the run, whether
//! the object states a revision summary of its own, and whether the bucket mints version ids
//! at all.
//!
//! The harness comes from `tests/all/execution_engine.rs`, so the bytes really move through
//! the emulated S3 service and every assertion goes through the router.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};

use crate::execution_engine::{
    artifact_bucket, creation_run, declaration, deploy_stage, source_stage, wait_for_terminal,
    Emulator,
};

/// The bucket the source object lives in.
const SOURCE_BUCKET: &str = "start-revision-source";

/// The bucket the deploy action delivers the artifact to.
const DEPLOY_BUCKET: &str = "start-revision-deploy";

/// The source object's key.
const SOURCE_KEY: &str = "app.zip";

/// The artifact the source action produces and the deploy action delivers.
const ARTIFACT: &str = "SourceArtifact";

/// The key the deploy action delivers the artifact under.
const DELIVERED: &str = "delivered";

/// The action name `source_stage` gives the source action.
const SOURCE_ACTION: &str = "Src";

/// The object metadata key whose content IS a source object's revision summary
/// (`SourceRevision$revisionSummary`: "for Amazon S3 buckets or actions, the user-provided
/// content of a `codepipeline-artifact-revision-summary` key specified in the object
/// metadata").
const SUMMARY_KEY: &str = "codepipeline-artifact-revision-summary";

/// The fixed words the Amazon S3 source provider names a version by, before the version id,
/// when the object states no summary of its own.
const VERSION_PREFIX: &str = "Amazon S3 version id: ";

/// The bytes of the two writes of the source object: the version written before the
/// pipeline existed, then the one written after it.
const FIRST_BYTES: &[u8] = b"the version the pipeline was created on";
/// See [`FIRST_BYTES`].
const LATER_BYTES: &[u8] = b"the version written afterwards";

/// How far a hold moves a step's due instant: well past anything a row does, so a step held
/// this way waits for the row to release it rather than for the clock.
const HELD_FOR: Duration = Duration::from_secs(3_600);

/// How the execution under test was started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Started {
    /// By the pipeline's own creation, before the later version was written.
    TheCreation,
    /// By a `StartPipelineExecution` made once the later version existed.
    AStart,
    /// By a `StartPipelineExecution` whose `S3_OBJECT_VERSION_ID` override states the
    /// FIRST version, while the object's current version is the later one.
    AStartPinningTheFirstVersion,
}

/// Which version of the source object the row's execution must source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sources {
    /// The version the object held when the execution started.
    TheFirstVersion,
    /// The version written after the pipeline was created: what an execution started once
    /// it existed runs, and what a source with no version to settle reads when it runs.
    TheLaterVersion,
}

/// What one row writes and expects.
#[derive(Debug)]
struct Row {
    /// What this case is, named in every assertion of it.
    case: &'static str,
    /// Whether the source bucket mints version ids.
    versioned: bool,
    /// The content of the source object's revision-summary metadata key, when the row's
    /// object states one.
    stated_summary: Option<&'static str>,
    /// What started the execution under test.
    started: Started,
    /// Which version that execution must source.
    sources: Sources,
}

/// RULE: an execution sources the version its Amazon S3 source object held when the
/// execution STARTED, and reports that version from its start — before the action that
/// reads the object has run.
#[tokio::test]
async fn an_execution_reports_and_delivers_the_object_version_it_started_on() {
    let rows = vec![
        Row {
            case: "the pipeline's own creation, with a later version written before its \
                   source action ran",
            versioned: true,
            stated_summary: None,
            started: Started::TheCreation,
            sources: Sources::TheFirstVersion,
        },
        Row {
            case: "a start made once the later version existed",
            versioned: true,
            stated_summary: None,
            started: Started::AStart,
            sources: Sources::TheLaterVersion,
        },
        Row {
            case: "a start whose S3_OBJECT_VERSION_ID override states the earlier version",
            versioned: true,
            stated_summary: None,
            started: Started::AStartPinningTheFirstVersion,
            sources: Sources::TheFirstVersion,
        },
        Row {
            case: "an object whose metadata states the revision summary",
            versioned: true,
            stated_summary: Some("release 4.2: the quarterly cut"),
            started: Started::TheCreation,
            sources: Sources::TheFirstVersion,
        },
        Row {
            case: "a bucket that mints no version ids, so the start settles no version",
            versioned: false,
            stated_summary: None,
            started: Started::TheCreation,
            sources: Sources::TheLaterVersion,
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let Row {
            case,
            versioned,
            stated_summary,
            started,
            sources,
        } = row;
        // One pipeline and one emulator per row, so what a row reads back is what its own
        // execution delivered.
        let emulator = Emulator::new();
        let pipeline = format!("start-revision-{index}");
        emulator.bucket(&artifact_bucket(&pipeline)).await;
        emulator.bucket(DEPLOY_BUCKET).await;
        match versioned {
            true => emulator.bucket(SOURCE_BUCKET).await,
            false => emulator.unversioned_bucket(SOURCE_BUCKET).await,
        }

        let metadata: Vec<(&str, &str)> = stated_summary
            .map(|summary| vec![(SUMMARY_KEY, summary)])
            .unwrap_or_default();
        // The version the object holds BEFORE the pipeline exists.
        let (first_version, first_etag) = emulator
            .put_object_with_metadata(SOURCE_BUCKET, SOURCE_KEY, &metadata, FIRST_BYTES)
            .await;
        assert_eq!(
            versioned,
            first_version.is_some(),
            "case {case:?}: a versioned bucket mints a version id and an unversioned one \
             does not, got {first_version:?}"
        );

        emulator
            .ok(
                "CreatePipeline",
                &declaration(
                    &pipeline,
                    json!([
                        source_stage(SOURCE_BUCKET, SOURCE_KEY, ARTIFACT),
                        deploy_stage("Deploy", ARTIFACT, DEPLOY_BUCKET, DELIVERED, false),
                    ]),
                    // PARALLEL: the run the creation owes waits for no other execution, so
                    // a row that starts one of its own is not held behind the held run.
                    Some("PARALLEL"),
                ),
            )
            .await;
        // Creating a pipeline runs it once. Every step that run owes is held before
        // anything else happens, so the later version lands while its source action has not
        // read the object yet — whatever the host's speed.
        let created = creation_run(&emulator, &pipeline).await;
        emulator.hold_steps_of(case, &created, SystemTime::now() + HELD_FOR);

        // The version written AFTER the pipeline was created: the one an execution started
        // from here sources, and the one the earlier run must NOT deliver.
        let (later_version, later_etag) = emulator
            .put_object_with_metadata(SOURCE_BUCKET, SOURCE_KEY, &metadata, LATER_BYTES)
            .await;

        let execution = match started {
            Started::TheCreation => created.clone(),
            Started::AStart | Started::AStartPinningTheFirstVersion => {
                let mut request = json!({"name": pipeline});
                if started == Started::AStartPinningTheFirstVersion {
                    request["sourceRevisions"] = json!([{
                        "actionName": SOURCE_ACTION,
                        // `SourceRevisionType` `S3_OBJECT_VERSION_ID`: the value is the
                        // object version the action is to source.
                        "revisionType": "S3_OBJECT_VERSION_ID",
                        "revisionValue": first_version.clone().unwrap_or_else(|| {
                            panic!("case {case:?}: a pinning row needs a version id")
                        }),
                    }]);
                }
                let answered = emulator.ok("StartPipelineExecution", &request).await;
                let id = answered["pipelineExecutionId"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: the start reports an execution id, got {answered}")
                    })
                    .to_string();
                emulator.hold_steps_of(case, &id, SystemTime::now() + HELD_FOR);
                id
            }
        };

        // What the row expects: the version the execution sources, the provider's summary
        // of it, and the bytes that version carries.
        let (version, etag, expected_bytes) = match sources {
            Sources::TheFirstVersion => (first_version.clone(), first_etag.clone(), FIRST_BYTES),
            Sources::TheLaterVersion => (later_version.clone(), later_etag.clone(), LATER_BYTES),
        };
        // `RevisionSummary` is modelled `@length(min: 1, max: 2048)`, so an object stating
        // no summary is summarised by the provider's own words for the version.
        let expected_summary = stated_summary
            .filter(|summary| !summary.is_empty())
            .map(str::to_string)
            .or_else(|| {
                version
                    .as_ref()
                    .map(|version| format!("{VERSION_PREFIX}{version}"))
            });

        // Reported from the START: an object version the start settled is named before the
        // action that reads the object has run at all, and an object with no version to
        // settle leaves the execution with nothing to report yet.
        let expected_at_start: Vec<Value> = version
            .iter()
            .map(|version| revision_entry(Some(version), expected_summary.as_deref()))
            .collect();
        assert_eq!(
            reported_revisions(&emulator, &pipeline, &execution).await,
            expected_at_start,
            "case {case:?}: expected the execution to report the version it started on"
        );
        let before = action_status(&emulator, &pipeline, &execution, SOURCE_ACTION).await;
        assert!(
            before.is_none_or(|status| status != "Succeeded"),
            "case {case:?}: the revision must be reported before the source action has \
             run, but it had already settled"
        );

        // Released, the execution runs the version it was started on: the bytes delivered
        // are that version's, and the revision it reports is still the same one.
        emulator.hold_steps_of(case, &execution, SystemTime::now());
        let settled = wait_for_terminal(&emulator, &pipeline, &execution).await;
        assert_eq!(
            settled["pipelineExecution"]["status"],
            json!("Succeeded"),
            "case {case:?}: the version the row sources can be read, so the execution must \
             finish, got {settled}"
        );
        let (status, delivered) = emulator.get_object(DEPLOY_BUCKET, DELIVERED).await;
        assert_eq!(
            (status, delivered.as_slice()),
            (200, expected_bytes),
            "case {case:?}: expected the sourced version's bytes to be delivered, got \
             {:?}",
            String::from_utf8_lossy(&delivered)
        );
        let expected_after_run = version.clone().or_else(|| etag.clone());
        assert_eq!(
            reported_revisions(&emulator, &pipeline, &execution).await,
            vec![revision_entry(
                expected_after_run.as_deref(),
                expected_summary.as_deref(),
            )],
            "case {case:?}: expected the run to report the same revision the start settled"
        );
    }
}

/// One `SourceRevision` as the reads report it: a member the service has nothing for is
/// left out of the structure rather than carrying a null, so the expectation leaves it out
/// too.
fn revision_entry(revision_id: Option<&str>, summary: Option<&str>) -> Value {
    let mut entry = ::serde_json::Map::new();
    entry.insert("actionName".to_string(), json!(SOURCE_ACTION));
    if let Some(revision_id) = revision_id {
        entry.insert("revisionId".to_string(), json!(revision_id));
    }
    if let Some(summary) = summary {
        entry.insert("revisionSummary".to_string(), json!(summary));
    }
    Value::Object(entry)
}

/// The `sourceRevisions` `ListPipelineExecutions` reports for one execution.
async fn reported_revisions(emulator: &Emulator, pipeline: &str, execution: &str) -> Vec<Value> {
    let listed = emulator
        .ok("ListPipelineExecutions", &json!({"pipelineName": pipeline}))
        .await;
    listed["pipelineExecutionSummaries"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|summary| summary["pipelineExecutionId"] == json!(execution))
        .and_then(|summary| summary["sourceRevisions"].as_array().cloned())
        .unwrap_or_else(|| {
            panic!("the execution {execution} is listed with its source revisions, got {listed}")
        })
}

/// The status `ListActionExecutions` reports for one action of one execution, or `None`
/// where that action has not started.
async fn action_status(
    emulator: &Emulator,
    pipeline: &str,
    execution: &str,
    action: &str,
) -> Option<String> {
    let listed = emulator
        .ok(
            "ListActionExecutions",
            &json!({
                "pipelineName": pipeline,
                "filter": {"pipelineExecutionId": execution},
            }),
        )
        .await;
    listed["actionExecutionDetails"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|detail| detail["actionName"] == json!(action))
        .and_then(|detail| detail["status"].as_str().map(str::to_string))
}
