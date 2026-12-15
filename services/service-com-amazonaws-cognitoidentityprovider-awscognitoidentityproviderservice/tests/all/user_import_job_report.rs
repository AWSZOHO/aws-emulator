// SPDX-License-Identifier: CC0-1.0

//! What a user import job REPORTS about itself once it has been started: the
//! CloudWatch Logs group its per-row results are vended under, the upload window
//! it closed, and the result of the run it ends with.
//!
//! The rules under test, which hold for every job of every pool rather than for
//! one file:
//!
//! * a started job reports `LogGroupName`, the group this pool's import results
//!   are delivered into — derived from the pool the request names
//!   (`crate::...::state::user_import_log_group`), so the group the job reports
//!   and the group its per-row reports are readable in are one — and a job that
//!   has not been started reports none;
//! * `PreSignedUrl` is "the pre-signed URL target for uploading the CSV file"
//!   (`UserImportJobType.PreSignedUrl`): a READ of a job whose import has been
//!   started reports none, because that upload window is closed, while the calls
//!   that create or MOVE the job answer with the address they hold;
//! * `CompletionMessage` is "the message returned when the user import job is
//!   completed" — a member of its own beside the `Status` that carries the
//!   terminal enum value — so a run that completed, a run that could not read its
//!   file and a job a caller stopped each report the sentence their own end
//!   earned, never the status token;
//! * `CompletionDate` and the three counters report the END of the job: a job
//!   that "has not begun importing users yet" and one stopped before its run
//!   completed report no result (zero counters), and a stop is itself an end, so
//!   it stamps the date and the message from the call that accepted it.
//!
//! Every assertion is driven over the wire, exactly as an SDK drives it, and each
//! table row names the case it asserts.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use cognito_idp::state;
use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// A request's SigV4 credential scope is what routes it to this service. The
/// signature is never checked here: the suite turns request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/cognito-idp/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// The endpoint host the suite's requests address.
const ENDPOINT_HOST: &str = "cognito-idp.us-east-1.amazonaws.com";

/// A CloudWatch Logs role in the account every emulated resource reports.
const LOCAL_ROLE: &str = "arn:aws:iam::000000000000:role/cognito-import";

/// How long a poll for a status the clock owes keeps looking before it gives up.
/// Generous: the loop stops as soon as the status holds, so no host needs
/// anything near this.
const POLL_DEADLINE: Duration = Duration::from_secs(120);

/// How long one look at the stored job waits before the next one.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// One emulator with this service and the OBJECT STORE its pre-signed CSV upload
/// addresses name.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.set_request_authentication(false);
    router
}

/// Call `operation` with `body`, requiring success, and return its response body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", ENDPOINT_HOST)
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        )
        .header("authorization", AUTHORIZATION)
        .body(Bytes::from(body.to_string()))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    assert_eq!(
        status, 200,
        "{operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// Create a pool named `name` and return its minted `UserPoolId`.
async fn pool(router: &MultiServiceRouter, name: &str) -> String {
    let created = ok(router, "CreateUserPool", &json!({ "PoolName": name })).await;
    created["UserPool"]["Id"]
        .as_str()
        .expect("a minted pool id")
        .to_string()
}

/// The stored job as `DescribeUserImportJob` renders it.
async fn describe(router: &MultiServiceRouter, user_pool_id: &str, job_id: &str) -> Value {
    let read = ok(
        router,
        "DescribeUserImportJob",
        &json!({ "UserPoolId": user_pool_id, "JobId": job_id }),
    )
    .await;
    read["UserImportJob"].clone()
}

/// Read the stored job until its `Status` is `wanted`, and return it as it read
/// then. The CONDITION is what this waits for: the clock owes the move, so the
/// loop looks again until the job reports it or [`POLL_DEADLINE`] passes.
async fn poll_until_status(
    router: &MultiServiceRouter,
    case: &str,
    user_pool_id: &str,
    job_id: &str,
    wanted: &str,
) -> Value {
    let deadline = std::time::Instant::now() + POLL_DEADLINE;
    loop {
        let job = describe(router, user_pool_id, job_id).await;
        if job.get("Status").and_then(Value::as_str) == Some(wanted) {
            return job;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected the job to reach {wanted}, last read {job}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Create a job of `user_pool_id`, upload `file` to its `PreSignedUrl` and answer
/// the created job as the create rendered it, beside its `JobId`.
async fn created_job_with_file(
    router: &MultiServiceRouter,
    case: &str,
    user_pool_id: &str,
    file: &'static str,
) -> (Value, String) {
    let created = ok(
        router,
        "CreateUserImportJob",
        &json!({
            "UserPoolId": user_pool_id,
            "JobName": "report-job",
            "CloudWatchLogsRoleArn": LOCAL_ROLE,
        }),
    )
    .await;
    let job = created["UserImportJob"].clone();
    let job_id = job["JobId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a minted job id, got {job}"))
        .to_string();
    let url = job["PreSignedUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a created job publishes its target, got {job}"));
    let path = crate::user_import_csv_presigned_target::locator_target(case, url);
    let (encryption_header, encryption) =
        crate::user_import_csv_presigned_target::ENCRYPTION_HEADER;
    let request = http::Request::builder()
        .method("PUT")
        .uri(&path)
        .header("host", ENDPOINT_HOST)
        .header("content-type", "text/csv")
        .header(encryption_header, encryption)
        .body(Bytes::from(file))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
    assert_eq!(
        response.status().as_u16(),
        200,
        "case {case:?}: the upload target {path} must accept the CSV, got {}",
        response.status()
    );
    (job, job_id)
}

/// Assert that `job` reports `expected` under `member`, naming the case and the
/// value it actually read.
fn reports(case: &str, job: &Value, member: &str, expected: &Value) {
    assert_eq!(
        job.get(member).unwrap_or(&Value::Null),
        expected,
        "case {case:?}: expected {member} {expected}, got {job}"
    );
}

/// One row of the run table: the pool the job belongs to, the file it imports and
/// the end that run earns. The rows differ along what the rule generalises over —
/// the pool's name (which the log group is derived from), the number of data rows
/// the file carries, and whether the run could read the file at all.
struct RunCase {
    case: &'static str,
    pool_name: &'static str,
    file: &'static str,
    imported: i64,
    terminal: &'static str,
    message: &'static str,
}

#[tokio::test]
async fn a_started_job_reports_its_log_group_its_closed_window_and_its_run() {
    let cases = vec![
        RunCase {
            case: "a header row and one user",
            pool_name: "import-report-pool",
            file: "cognito:username,email\nalice,alice@example.com\n",
            imported: 1,
            terminal: "Succeeded",
            message: state::IMPORT_COMPLETED_MESSAGE,
        },
        RunCase {
            case: "a header row and three users, pool named with the separators a group name holds",
            pool_name: "import.report_pool-two",
            file: "cognito:username,email\na,a@example.com\nb,b@example.com\nc,c@example.com\n",
            imported: 3,
            terminal: "Succeeded",
            message: state::IMPORT_COMPLETED_MESSAGE,
        },
        RunCase {
            case: "a header row alone",
            pool_name: "ImportReportPool3",
            file: "cognito:username,email\n",
            imported: 0,
            terminal: "Succeeded",
            message: state::IMPORT_COMPLETED_MESSAGE,
        },
        RunCase {
            case: "a header this pool's import cannot read",
            pool_name: "import-report-unreadable-pool",
            file: "not_a_column,email\nalice,alice@example.com\n",
            imported: 0,
            terminal: "Failed",
            message: state::IMPORT_FAILED_MESSAGE,
        },
    ];

    for row in cases {
        let case = row.case;
        let router = router();
        let user_pool_id = pool(&router, row.pool_name).await;
        // The group is DERIVED from the pool the request names, so the expected
        // value is built from this run's own pool rather than from a literal.
        let log_group = state::user_import_log_group(&user_pool_id, row.pool_name);

        let (created, job_id) = created_job_with_file(&router, case, &user_pool_id, row.file).await;
        // A job that has not been started has logged nothing and still takes the
        // upload its address admits.
        assert!(
            created.get("LogGroupName").is_none(),
            "case {case:?}: a job that was never started reports no LogGroupName, got {created}"
        );
        assert!(
            created["PreSignedUrl"].is_string(),
            "case {case:?}: a job waiting to be started publishes its upload target, got {created}"
        );

        let started = ok(
            &router,
            "StartUserImportJob",
            &json!({ "UserPoolId": user_pool_id, "JobId": job_id }),
        )
        .await["UserImportJob"]
            .clone();
        reports(case, &started, "LogGroupName", &json!(log_group));
        assert!(
            started["PreSignedUrl"].is_string(),
            "case {case:?}: the call that moved the job answers with its target, got {started}"
        );
        // The READ of the started job no longer takes an upload: that window is
        // closed, so no later read of it reports a target.
        let pending = describe(&router, &user_pool_id, &job_id).await;
        assert!(
            pending.get("PreSignedUrl").is_none(),
            "case {case:?}: a read of a started job reports no upload target, got {pending}"
        );
        reports(case, &pending, "LogGroupName", &json!(log_group));
        // "You have started the job, but it has not begun importing users yet",
        // so the start reports the result of no completed run.
        for counter in ["ImportedUsers", "SkippedUsers", "FailedUsers"] {
            reports(case, &started, counter, &json!(0));
        }
        for absent in ["CompletionMessage", "CompletionDate"] {
            assert!(
                started.get(absent).is_none(),
                "case {case:?}: a job that has not completed reports no {absent}, got {started}"
            );
        }

        let completed = poll_until_status(&router, case, &user_pool_id, &job_id, row.terminal).await;
        reports(case, &completed, "LogGroupName", &json!(log_group));
        reports(case, &completed, "CompletionMessage", &json!(row.message));
        reports(case, &completed, "ImportedUsers", &json!(row.imported));
        assert!(
            completed.get("CompletionDate").is_some(),
            "case {case:?}: a completed job carries its CompletionDate, got {completed}"
        );
        assert!(
            completed.get("PreSignedUrl").is_none(),
            "case {case:?}: a completed job takes no further upload, got {completed}"
        );

        // The listing renders the stored job exactly as the reader does, so one
        // rule serves every read of it.
        let listed = ok(
            &router,
            "ListUserImportJobs",
            &json!({ "UserPoolId": user_pool_id, "MaxResults": 10 }),
        )
        .await;
        let jobs = listed["UserImportJobs"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: the listing carries jobs, got {listed}"))
            .clone();
        let listed_job = jobs
            .iter()
            .find(|job| job["JobId"] == json!(job_id))
            .unwrap_or_else(|| panic!("case {case:?}: the job is listed, got {listed}"))
            .clone();
        assert_eq!(
            listed_job, completed,
            "case {case:?}: the listing must render the stored job, got {listed_job}"
        );
    }
}

/// One row of the stop table: when the stop is asked for, which is the state a
/// stop acts on.
struct StopCase {
    case: &'static str,
    /// Whether the stop waits for the clock to make the `InProgress` move due.
    once_in_progress: bool,
}

#[tokio::test]
async fn a_stopped_job_reports_the_stop_as_its_own_end() {
    let cases = vec![
        StopCase {
            case: "stopped while the import is pending",
            once_in_progress: false,
        },
        StopCase {
            case: "stopped once the import is in progress",
            once_in_progress: true,
        },
    ];

    for row in cases {
        let case = row.case;
        let router = router();
        let pool_name = "import-stop-report-pool";
        let user_pool_id = pool(&router, pool_name).await;
        let log_group = state::user_import_log_group(&user_pool_id, pool_name);
        let (_, job_id) = created_job_with_file(
            &router,
            case,
            &user_pool_id,
            "cognito:username,email\nalice,alice@example.com\n",
        )
        .await;
        ok(
            &router,
            "StartUserImportJob",
            &json!({ "UserPoolId": user_pool_id, "JobId": job_id }),
        )
        .await;
        if row.once_in_progress {
            poll_until_status(&router, case, &user_pool_id, &job_id, "InProgress").await;
        }

        let stopped = ok(
            &router,
            "StopUserImportJob",
            &json!({ "UserPoolId": user_pool_id, "JobId": job_id }),
        )
        .await["UserImportJob"]
            .clone();
        // The stop is the END of the job, so the call that accepted it stamps the
        // date and the message, while the status is still the transient one.
        reports(case, &stopped, "Status", &json!("Stopping"));
        reports(
            case,
            &stopped,
            "CompletionMessage",
            &json!(state::IMPORT_STOPPED_MESSAGE),
        );
        assert!(
            stopped.get("CompletionDate").is_some(),
            "case {case:?}: a stopped job reports when it stopped importing, got {stopped}"
        );
        reports(case, &stopped, "LogGroupName", &json!(log_group));
        assert!(
            stopped["PreSignedUrl"].is_string(),
            "case {case:?}: the call that moved the job answers with its target, got {stopped}"
        );
        // The run never reached an end of its own, so there is no result of a
        // completed run to report.
        for counter in ["ImportedUsers", "SkippedUsers", "FailedUsers"] {
            reports(case, &stopped, counter, &json!(0));
        }

        // The stopped job's record stays what the stop made it, both while the
        // clock still owes the `Stopped` move and once it has made it.
        let settled = poll_until_status(&router, case, &user_pool_id, &job_id, "Stopped").await;
        reports(
            case,
            &settled,
            "CompletionMessage",
            &json!(state::IMPORT_STOPPED_MESSAGE),
        );
        reports(case, &settled, "LogGroupName", &json!(log_group));
        reports(case, &settled, "ImportedUsers", &json!(0));
        assert_eq!(
            settled.get("CompletionDate"),
            stopped.get("CompletionDate"),
            "case {case:?}: the stop's own instant must not move, got {settled}"
        );
        assert!(
            settled.get("PreSignedUrl").is_none(),
            "case {case:?}: a read of a stopped job reports no upload target, got {settled}"
        );
    }
}
