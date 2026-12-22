// SPDX-License-Identifier: CC0-1.0

//! Where a run of a BATCH gets its parameters from, and what a run read reports about it.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is what
//! a signed AWS SDK request observes. The HTTP harness is the one `private_workflow_runs`
//! owns and the batch body builder is `run_batches`'; only the rows live here.
//!
//! The rule under test: a run carries exactly ONE source for its parameters — the inline
//! document or the S3 URI of a parameters file — whichever the call that started it named for
//! it, and a run read reports that source and no other. For a run of a batch the source is
//! the run setting's own (`InlineSetting$parameters` / `InlineSetting$parametersUri`: "When
//! you specify `parametersUri`, the run uses only this file and doesn't use
//! `defaultRunSetting.parameters`"), falling back to the batch's shared document when the
//! setting names neither; a setting naming BOTH fails that run alone ("If you specify both,
//! only this run fails"), with the failure reason and sentence a run whose parameters the
//! service would not accept carries, while the batch and the runs beside it are taken as
//! asked. `StartRun` names the same two members for one run, and the row below that starts a
//! run on its own holds the rule to the same answer.
//!
//! And no read reports `resourceDigestsUri`: that member is "a presigned HTTPS URL for a JSON
//! file that contains the digest of every input URI of the run", which `GetRun` omits when
//! "Amazon Web Services HealthOmics could not record the file or create the URL" — this
//! emulator serves no object store to record such a file in, so there is no URL to report,
//! whichever source the run's parameters came from.
//!
//! The rows differ along what the rule generalises over: which of the two sources the run's
//! own setting names, neither, both at once, and how the run was dispatched (submitted by a
//! batch, or started on its own).

use serde_json::{json, Value};

use service_com_amazonaws_omics_omics::state::{
    RUN_INVALID_PARAMETERS_FAILURE_REASON, RUN_MODE_BATCH, RUN_MODE_STANDARD,
    RUN_PARAMETERS_AND_URI_MESSAGE,
};

use crate::private_workflow_runs::{
    assert_absent, assert_members, await_run_status, created_id, emulator, get_run, page_of,
    start_run, start_run_body, workflow_for_runs, POLL_INTERVAL, SETTLE_DEADLINE,
};
use crate::run_batches::{batch_body, list_runs_in_batch, start_batch};

/// An S3 URI satisfying the modelled `RunParametersUri` pattern
/// (`^s3://[a-z0-9][a-z0-9.-]{1,61}[a-z0-9]/.+$`), one per row that names a file, so a report
/// names the file ITS run was started with and not merely some file.
const FILE_OF_THE_FILE_ROW: &str = "s3://omics-emulator-bucket/params/one-run.json";
const FILE_OF_THE_BOTH_ROW: &str = "s3://omics-emulator-bucket/params/both-sources.json";
const FILE_OF_THE_STANDALONE_ROW: &str = "s3://omics-emulator-bucket/params/on-its-own.json";

/// The parameter the batch's shared document carries, which a setting naming neither source
/// inherits.
const SHARED_PARAMETER: &str = "sharedSample";

/// The parameter a run setting's own document carries.
const OWN_PARAMETER: &str = "sample";

/// The terminal `RunStatus` every run of these rows comes to: the workflows here carry no
/// definition content, so nothing is carried out for a run whose parameters were accepted
/// either.
/// Source: `smithy_query(query="shape",shape="RunStatus")` -> CANCELLED | COMPLETED | DELETED
/// | FAILED | PENDING | RUNNING | STARTING | STOPPING.
const FAILED: &str = "FAILED";

/// What one row expects a run read to report.
struct Row {
    /// How the row is named in a failure.
    case: String,
    /// The run the read addresses.
    id: String,
    /// The dispatch the run was started in, which the same read reports.
    mode: &'static str,
    /// The `parameters` document the read must report, or `None` where it must report none.
    parameters: Option<Value>,
    /// The `parametersUri` the read must report, or `None` where it must report none.
    parameters_uri: Option<&'static str>,
    /// Whether this is the run whose own setting named both sources, and which therefore
    /// fails on its parameters.
    invalid_parameters: bool,
}

/// The run id a batch submitted for `run_setting_id`, read off `ListRunsInBatch` — the
/// correlation that operation exists for ("use `ListRunsInBatch` to map each `runSettingId`
/// to the HealthOmics-generated `runId`").
fn submitted_run_id(case: &str, page: &[Value], run_setting_id: &str) -> String {
    page.iter()
        .find(|entry| entry.get("runSettingId").and_then(Value::as_str) == Some(run_setting_id))
        .and_then(|entry| entry.get("runId").and_then(Value::as_str))
        .unwrap_or_else(|| {
            panic!("case {case:?}: no run was submitted for run setting {run_setting_id} in {page:?}")
        })
        .to_string()
}

/// RULE: a run reports the one parameters source the call that started it named for it, a run
/// setting naming both fails on its own parameters and nothing beside it does, and no run
/// reports a presigned URL for a digest file nothing recorded.
#[tokio::test]
async fn a_run_reports_the_one_parameters_source_its_setting_named() {
    let router = emulator();
    let workflow_id = workflow_for_runs(&router, "batch-parameter-source").await;

    // ONE batch carrying every row, so "only this run fails" is asserted of runs the same
    // batch submitted together and not of four batches.
    let settings = json!([
        {
            "runSettingId": "document",
            "parameters": { OWN_PARAMETER: "NA12878" },
        },
        {
            "runSettingId": "file",
            "parametersUri": FILE_OF_THE_FILE_ROW,
        },
        {
            "runSettingId": "both",
            "parameters": { OWN_PARAMETER: "NA12878" },
            "parametersUri": FILE_OF_THE_BOTH_ROW,
        },
        { "runSettingId": "neither" },
    ]);
    let body = batch_body(
        &workflow_id,
        "batch-parameter-source",
        &settings,
        &json!({ "parameters": { SHARED_PARAMETER: "NA12891" } }),
        &json!({}),
    );
    let (status, response) = start_batch(&router, &body).await;
    let batch_id = created_id("a batch of four parameter sources", status, &response);

    // Every run the batch planned is submitted before any of them is read, so the spans the
    // clock owes them overlap instead of adding up.
    let page = {
        let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
        loop {
            let (status, page) = list_runs_in_batch(&router, &batch_id, "").await;
            assert_eq!(
                status, 200,
                "batch {batch_id}: expected 200 from ListRunsInBatch, got {page:?}"
            );
            let runs = page_of("the batch's runs", "runs", &page);
            // A run the batch has only PLANNED is listed with its `runSettingId` and no
            // `runId`, so what is waited for is every setting's run being submitted.
            let submitted = runs
                .iter()
                .filter(|entry| entry.get("runId").and_then(Value::as_str).is_some())
                .count();
            if submitted == 4 {
                break runs;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "batch {batch_id}: expected its four runs to be submitted, last read {page:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    };

    let mut rows: Vec<Row> = vec![
        Row {
            case: "a run setting naming a document".to_string(),
            id: submitted_run_id("a run setting naming a document", &page, "document"),
            mode: RUN_MODE_BATCH,
            parameters: Some(json!({ OWN_PARAMETER: "NA12878" })),
            parameters_uri: None,
            invalid_parameters: false,
        },
        Row {
            case: "a run setting naming a parameters file".to_string(),
            id: submitted_run_id("a run setting naming a parameters file", &page, "file"),
            mode: RUN_MODE_BATCH,
            parameters: None,
            parameters_uri: Some(FILE_OF_THE_FILE_ROW),
            invalid_parameters: false,
        },
        Row {
            case: "a run setting naming both sources".to_string(),
            id: submitted_run_id("a run setting naming both sources", &page, "both"),
            mode: RUN_MODE_BATCH,
            parameters: None,
            parameters_uri: Some(FILE_OF_THE_BOTH_ROW),
            invalid_parameters: true,
        },
        Row {
            case: "a run setting naming neither source".to_string(),
            id: submitted_run_id("a run setting naming neither source", &page, "neither"),
            mode: RUN_MODE_BATCH,
            parameters: Some(json!({ SHARED_PARAMETER: "NA12891" })),
            parameters_uri: None,
            invalid_parameters: false,
        },
    ];

    // And the same rule for a run started on its own, so what is asserted is the run's
    // parameters source and not one dispatch's handling of it.
    let standalone = start_run_body(
        &workflow_id,
        "standalone-parameter-source",
        &json!({ "parametersUri": FILE_OF_THE_STANDALONE_ROW }),
    );
    let (status, response) = start_run(&router, &standalone).await;
    let id = created_id("a run started on its own naming a file", status, &response);
    rows.push(Row {
        case: "a run started on its own naming a parameters file".to_string(),
        id,
        mode: RUN_MODE_STANDARD,
        parameters: None,
        parameters_uri: Some(FILE_OF_THE_STANDALONE_ROW),
        invalid_parameters: false,
    });

    for row in &rows {
        let Row {
            case,
            id,
            mode,
            parameters,
            parameters_uri,
            invalid_parameters,
        } = row;

        // Read once the run has stopped, which is where the outcome its parameters settled is
        // reported; the status is polled for rather than waited out.
        let read = await_run_status(&router, id, FAILED).await;

        match parameters {
            Some(expected) => {
                let reported = read.get("parameters").cloned().unwrap_or(Value::Null);
                assert_members(case, "GetRun", expected, &reported);
            }
            None => assert_absent(case, &["parameters"], &read),
        }
        match parameters_uri {
            Some(expected) => assert_eq!(
                read.get("parametersUri").and_then(Value::as_str),
                Some(*expected),
                "case {case:?}: expected parametersUri {expected:?}, got {:?} in {read:?}",
                read.get("parametersUri")
            ),
            None => assert_absent(case, &["parametersUri"], &read),
        }

        // The dispatch the run was started in, reported beside its parameters.
        assert_eq!(
            read.get("runMode").and_then(Value::as_str),
            Some(*mode),
            "case {case:?}: expected runMode {mode:?}, got {:?} in {read:?}",
            read.get("runMode")
        );

        // No digest file was recorded for any run, so no presigned URL for one is reported.
        assert_absent(case, &["resourceDigestsUri"], &read);

        let reason = read.get("failureReason").and_then(Value::as_str);
        if *invalid_parameters {
            assert_eq!(
                reason,
                Some(RUN_INVALID_PARAMETERS_FAILURE_REASON),
                "case {case:?}: expected the run to fail on its parameters, got {reason:?} \
                 in {read:?}"
            );
            assert_eq!(
                read.get("statusMessage").and_then(Value::as_str),
                Some(RUN_PARAMETERS_AND_URI_MESSAGE),
                "case {case:?}: expected the rule's own sentence, got {:?} in {read:?}",
                read.get("statusMessage")
            );
        } else {
            assert_ne!(
                reason,
                Some(RUN_INVALID_PARAMETERS_FAILURE_REASON),
                "case {case:?}: expected the run's parameters to be accepted, got {reason:?} \
                 in {read:?}"
            );
        }

        // A read states the source without changing it: the next read says the same.
        let (status, again) = get_run(&router, id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 reading run {id} again, got {again:?}"
        );
        assert_eq!(
            again.get("parameters"),
            read.get("parameters"),
            "case {case:?}: a second read must report the same parameters, got {again:?}"
        );
        assert_eq!(
            again.get("parametersUri"),
            read.get("parametersUri"),
            "case {case:?}: a second read must report the same parametersUri, got {again:?}"
        );
    }
}
