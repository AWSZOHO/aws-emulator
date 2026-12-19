// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the `tags` map one SOURCE of `StartReadSetImportJob` carries.
//!
//! `StartReadSetImportJobSourceItem.tags` targets the service's `TagMap`, which carries a
//! length on neither its keys' nor its values' side and NO length of its own
//! (`smithy_query(query="shape",shape="TagMap")`), so the modelled-constraint walk refuses
//! nothing about how many entries a source named: the per-resource tag ceiling this
//! service applies to every tag-storing request is the only bound on it.
//!
//! The rules under test:
//!
//! * a start is served only while every source's tag map is inside that ceiling
//!   (`state::MAX_TAGS`, the "up to 50 tags" the `tags` member of this service's creates
//!   documents): a source one past it is the modelled `ValidationException` (HTTP 400),
//!   whichever source of the request named it;
//! * a refused start persists NOTHING — the sequence store holds no import job for it, so
//!   the sources that WERE inside the ceiling are not half-imported;
//! * a start inside the ceiling imports its sources and the job reports, per source, the
//!   map that source named beside the ids this service records for the read set it became.
//!
//! The rows differ along what the rules generalise over: how many entries the map holds
//! (none at all, an empty map, one, the ceiling, one past it, far past it) and which source
//! of a multi-source request holds it (the only one, the first, a middle one, the last).

use serde_json::{json, Value};
use service_com_amazonaws_omics_omics::state::{
    MAX_TAGS, READ_SET_SAMPLE_ID_TAG, READ_SET_SUBJECT_ID_TAG,
};

use crate::private_workflow_runs::{assert_members, error_code, page_of, tag_map};
use crate::read_set_imports::{
    create_store, emulator_with_bucket, settled_job, stage, start_import, BUCKET, ROLE_ARN,
};
use crate::run_output_objects::Emulator;

/// The FASTQ every source below names: one record of four bases, so each accepted start
/// really imports a read set out of the object store rather than failing on its files.
const FASTQ: &str = "@r1\nACGT\n+\nIIII\n";

/// The keys those files are staged at, one per source a multi-source request names.
const KEYS: &[&str] = &[
    "tag-bounds/first.fastq",
    "tag-bounds/second.fastq",
    "tag-bounds/third.fastq",
];

/// `POST /sequencestore/{store}/importjobs` — the jobs a store holds, which is what a
/// refused start must not have grown.
async fn held_jobs(emulator: &Emulator, store: &str) -> Vec<Value> {
    let (status, body) = emulator
        .call(
            "POST",
            &format!("/sequencestore/{store}/importjobs"),
            Some(&json!({})),
        )
        .await;
    assert_eq!(
        status, 200,
        "expected 200 from ListReadSetImportJobs, got {status} {body:?}"
    );
    // A page that produced no item states its `importJobs` member with null rather than with
    // an empty array (the rule `tests/all/collection_member_presence.rs` pins), so a null
    // reads as the page of none it stands for.
    page_of("the import job listing", "importJobs", &body)
}

/// One source of a start: the file it names, the ids it carries and the tag map under test
/// — `None` for a source that names no `tags` member at all.
fn source(index: usize, tags: Option<usize>) -> Value {
    let mut source = json!({
        "sourceFiles": { "source1": format!("s3://{BUCKET}/{}", KEYS[index]) },
        "sourceFileType": "FASTQ",
        "subjectId": format!("subject-{index}"),
        "sampleId": format!("sample-{index}"),
    });
    if let Some(count) = tags {
        source["tags"] = tag_map(count);
    }
    source
}

/// The tags the job must report for the source at `index`: the ones it named, plus the
/// sample and subject ids this service records for the read set that source becomes.
fn expected_tags(index: usize, tags: Option<usize>) -> Value {
    let mut expected = tag_map(tags.unwrap_or(0));
    expected[READ_SET_SAMPLE_ID_TAG] = json!(format!("sample-{index}"));
    expected[READ_SET_SUBJECT_ID_TAG] = json!(format!("subject-{index}"));
    expected
}

/// Stage every file the sources below name.
async fn stage_sources(emulator: &Emulator) {
    for key in KEYS {
        stage(emulator, key, FASTQ.as_bytes()).await;
    }
}

/// Assert a refusal is the modelled `ValidationException`, and that it says how many
/// entries were presented against the ceiling that admits them.
fn assert_tag_refusal(case: &str, count: usize, status: u16, body: &Value) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400 from StartReadSetImportJob, got {status} {body:?}"
    );
    assert_eq!(
        error_code(body),
        "ValidationException",
        "case {case:?}: expected the modelled validation error, got {body:?}"
    );
    let message = body
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_default();
    assert!(
        message.contains(&count.to_string()) && message.contains(&MAX_TAGS.to_string()),
        "case {case:?}: expected the refusal to name the {count} entries presented and the \
         ceiling of {MAX_TAGS}, got {message:?}"
    );
}

#[tokio::test]
async fn a_sources_tag_map_is_taken_only_inside_the_tag_ceiling() {
    let emulator = emulator_with_bucket().await;
    stage_sources(&emulator).await;

    // One row per way a source's tag map can sit against the ceiling: the bound itself, one
    // past it, far past it, and the forms a request can carry below it.
    let rows: &[(&str, Option<usize>, bool)] = &[
        ("no tags member at all", None, true),
        ("an empty tag map", Some(0), true),
        ("one tag", Some(1), true),
        ("at the tag ceiling", Some(MAX_TAGS), true),
        ("one past the tag ceiling", Some(MAX_TAGS + 1), false),
        ("far past the tag ceiling", Some(MAX_TAGS + 10), false),
    ];
    for (case, tags, accepted) in rows {
        // A store of its own per row, so what one row's store holds is what that row's
        // start did and nothing else.
        let store = create_store(&emulator, case).await;
        let (status, body) = start_import(
            &emulator,
            &store,
            &json!({ "roleArn": ROLE_ARN, "sources": [source(0, *tags)] }),
        )
        .await;
        if !*accepted {
            assert_tag_refusal(case, tags.unwrap_or(0), status, &body);
            let held = held_jobs(&emulator, &store).await;
            assert!(
                held.is_empty(),
                "case {case:?}: a refused start stores no import job, got {held:?}"
            );
            continue;
        }
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from StartReadSetImportJob, got {status} {body:?}"
        );
        let job_id = body
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: the start reported no job id, got {body:?}"))
            .to_string();
        let settled = settled_job(&emulator, &store, &job_id, case).await;
        assert_members(
            case,
            "GetReadSetImportJob",
            &json!({ "status": "COMPLETED" }),
            &settled,
        );
        let entry = settled
            .get("sources")
            .and_then(Value::as_array)
            .and_then(|sources| sources.first().cloned())
            .unwrap_or_else(|| {
                panic!("case {case:?}: the job reported no source, got {settled:?}")
            });
        assert_members(
            case,
            "GetReadSetImportJob",
            &json!({ "status": "FINISHED", "tags": expected_tags(0, *tags) }),
            &entry,
        );
        assert!(
            entry.get("readSetId").is_some(),
            "case {case:?}: a source inside the ceiling becomes a read set, got {entry:?}"
        );
    }
}

#[tokio::test]
async fn one_over_tagged_source_refuses_the_whole_start_wherever_it_sits() {
    let emulator = emulator_with_bucket().await;
    stage_sources(&emulator).await;

    // The same three-source request, with the map past the ceiling moved to each position
    // in turn, and one row where every source is inside it: the rule is about the sources a
    // request names, not about the one it names first.
    let rows: &[(&str, Option<usize>)] = &[
        ("the first source of three", Some(0)),
        ("a middle source of three", Some(1)),
        ("the last source of three", Some(2)),
        ("every source inside the ceiling", None),
    ];
    for (case, over_tagged) in rows {
        let store = create_store(&emulator, case).await;
        let sources: Vec<Value> = (0..KEYS.len())
            .map(|index| {
                let tags = if *over_tagged == Some(index) {
                    MAX_TAGS + 1
                } else {
                    index
                };
                source(index, Some(tags))
            })
            .collect();
        let (status, body) = start_import(
            &emulator,
            &store,
            &json!({ "roleArn": ROLE_ARN, "sources": sources }),
        )
        .await;
        let Some(index) = *over_tagged else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 from StartReadSetImportJob, got {status} {body:?}"
            );
            let job_id = body
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: the start reported no job id, got {body:?}")
                })
                .to_string();
            let settled = settled_job(&emulator, &store, &job_id, case).await;
            let entries = settled
                .get("sources")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            assert_eq!(
                entries.len(),
                KEYS.len(),
                "case {case:?}: expected one entry per source, got {entries:?}"
            );
            for (index, entry) in entries.iter().enumerate() {
                assert_members(
                    case,
                    "GetReadSetImportJob",
                    &json!({ "tags": expected_tags(index, Some(index)) }),
                    entry,
                );
            }
            continue;
        };
        assert_tag_refusal(case, MAX_TAGS + 1, status, &body);
        let held = held_jobs(&emulator, &store).await;
        assert!(
            held.is_empty(),
            "case {case:?}: an over-tagged source at position {index} leaves the store \
             holding no import job, got {held:?}"
        );
    }
}
