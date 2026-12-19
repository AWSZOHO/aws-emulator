// SPDX-License-Identifier: CC0-1.0

//! WHERE a Spark calculation's output is saved, and what a read of the calculation reports
//! about it — driven end to end over the same router the emulator boots, with Amazon S3
//! mounted beside Athena so the objects the read NAMES are then fetched the way a client
//! fetches them.
//!
//! THE RULE UNDER TEST: Athena saves the objects a calculation's run wrote under the working
//! directory of the SESSION it ran in, in that directory's folder for the session's
//! calculations: `<working directory>/session/<SessionId>/<CalculationExecutionId>/`, holding
//! `stdout` ("the Amazon S3 location of the stdout file for the calculation"), `stderr` ("the
//! stderr error messages file") and the `results` folder `ResultS3Uri` names ("the Amazon S3
//! location of the folder for the calculation results"); `ResultType` is "the data format of
//! the calculation result", the media type Athena saves a calculation result in. And
//! `CalculationStatistics$Progress`, "the progress of the calculation", is reported by every
//! read whose statistics are available — the status read as much as the full read.
//!
//! The rows differ along what the rule generalises over: how the session's working directory
//! is written (with a trailing separator and without, a nested prefix, the bucket root), which
//! is the one part of the layout the request supplies.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{
    self, SessionRecord, CALCULATION_PROGRESS, CALCULATION_RESULT_CONTENT_TYPE,
    CALCULATION_STATE_COMPLETED, PYSPARK_ENGINE_VERSION, SESSION_STATE_IDLE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::call;
use crate::query_result_objects::{object, parse_location};

/// The Spark enabled workgroup the sessions below run in.
const WORK_GROUP: &str = "calculation-result-layout";

/// The execution role that workgroup accesses user resources through, inside the modelled
/// `RoleArn` pattern.
const EXECUTION_ROLE: &str = "arn:aws:iam::000000000000:role/AthenaSparkExecution";

/// The bucket every working directory below is in.
const BUCKET: &str = "athena-calculation-layout";

/// The workgroup's own results location, which is where a session that names no other one
/// writes.
const OUTPUT_LOCATION: &str = "s3://athena-calculation-layout/work-group/";

/// A span long enough that a record seeded with it is past every span this emulator owes, for
/// as long as any test run takes.
const WELL_PAST_ANY_RUN: Duration = Duration::from_secs(3_600);

/// How long a wait for a transition the clock owes keeps looking, and how long it waits
/// between looks: the CONDITION is what is waited on, under a deadline far above the span the
/// transition is due after.
const POLL_INTERVAL: Duration = Duration::from_millis(50);
/// See [`POLL_INTERVAL`].
const POLL_LOOKS: u32 = 1_200;

/// The cell every row below submits, and the bytes its stdout object holds: the line the cell
/// printed, with nothing after it.
const CODE_BLOCK: &str = "print(6 * 7)";
/// See [`CODE_BLOCK`].
const PRINTED: &str = "42";

/// Athena and Amazon S3 mounted on ONE shared engine, with the bucket the sessions write into
/// held in it.
fn engine_and_router() -> (Arc<engine::InMemoryEngine>, MultiServiceRouter) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_athena_amazonathena::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    crate::results_bucket::hold_bucket(&engine, BUCKET);
    (engine, router)
}

/// Create the Spark enabled workgroup the sessions below run in.
async fn given_spark_work_group(router: &MultiServiceRouter) {
    let (status, created) = call(
        router,
        "CreateWorkGroup",
        &json!({
            "Name": WORK_GROUP,
            "Configuration": {
                "EngineVersion": { "SelectedEngineVersion": PYSPARK_ENGINE_VERSION },
                "ExecutionRole": EXECUTION_ROLE,
                "ResultConfiguration": { "OutputLocation": OUTPUT_LOCATION },
            },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the Spark workgroup {WORK_GROUP} must be created, got {status} with {created:?}"
    );
}

/// Seed one running session whose working directory is `working_directory`, and hand back its
/// `SessionId`.
///
/// Seeded through this service's own [`SessionRecord`] so the session is past the span its
/// resources are due after without waiting for it, and so each row's working directory is the
/// one under test; every call under test is made over the wire.
fn given_session(engine: &engine::InMemoryEngine, working_directory: &str) -> String {
    let id = state::new_session_id(None);
    let started_at = SystemTime::now()
        .checked_sub(WELL_PAST_ANY_RUN)
        .expect("an instant this far back exists");
    let mut record = SessionRecord::started(id.clone(), WORK_GROUP.to_string(), None, started_at);
    record.configuration.working_directory = Some(working_directory.to_string());
    let seeded = record.state_at(SystemTime::now());
    assert_eq!(
        seeded, SESSION_STATE_IDLE,
        "a seeded session must be able to accept a calculation, got {seeded:?}"
    );
    let store = state::service_state(engine).expect("this service's state");
    store.lock().sessions.insert(record);
    id
}

/// Submit [`CODE_BLOCK`] into `session_id` and hand back its `CalculationExecutionId`.
async fn given_calculation(router: &MultiServiceRouter, case: &str, session_id: &str) -> String {
    let (status, submitted) = call(
        router,
        "StartCalculationExecution",
        &json!({ "SessionId": session_id, "CodeBlock": CODE_BLOCK }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the submission must be accepted, got {status} with {submitted:?}"
    );
    submitted["CalculationExecutionId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: a submission must answer with an id, got {submitted:?}")
        })
        .to_string()
}

/// `GetCalculationExecution` for `id`, which must be served.
async fn read(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let (status, body) = call(
        router,
        "GetCalculationExecution",
        &json!({ "CalculationExecutionId": id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetCalculationExecution({id}) must answer 200, got {status} with {body:?}"
    );
    body
}

/// Poll the calculation `id` until it reports `wanted`, and answer the read that reported it.
async fn settled_in(router: &MultiServiceRouter, case: &str, id: &str, wanted: &str) -> Value {
    let mut last = Value::Null;
    for _ in 0..POLL_LOOKS {
        last = read(router, case, id).await;
        if last["Status"]["State"].as_str() == Some(wanted) {
            return last;
        }
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("case {case:?}: the calculation {id} never reported {wanted:?}, last read {last:?}");
}

/// The body of the object `uri` names, which must be there.
async fn fetched(router: &MultiServiceRouter, case: &str, uri: &str) -> String {
    let (bucket, key) = parse_location(case, uri);
    let (status, body) = object(router, &bucket, &key).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the object {uri} the read names must be there, got {status} with \
         {body:?}"
    );
    body
}

/// RULE: a calculation's output is saved under its session's working directory, in that
/// directory's folder for the session's calculations, and a read of the calculation names
/// exactly those locations, the format a result is saved in, and the progress it reports.
#[tokio::test]
async fn a_calculations_output_is_saved_under_its_sessions_working_directory() {
    let (engine, router) = engine_and_router();
    given_spark_work_group(&router).await;

    // (case, the session's working directory, the folder its calculations are saved under)
    let rows: &[(&str, &str, &str)] = &[
        (
            "a working directory written with a trailing separator",
            "s3://athena-calculation-layout/calc/",
            "s3://athena-calculation-layout/calc",
        ),
        (
            "the same directory written without one",
            "s3://athena-calculation-layout/calc",
            "s3://athena-calculation-layout/calc",
        ),
        (
            "a nested prefix",
            "s3://athena-calculation-layout/team/notebooks/spark/",
            "s3://athena-calculation-layout/team/notebooks/spark",
        ),
        (
            "the bucket root",
            "s3://athena-calculation-layout/",
            "s3://athena-calculation-layout",
        ),
    ];

    for (case, working_directory, directory) in rows {
        // A session of its own per row: "IDLE - The session is able to accept a calculation",
        // so one session runs one cell at a time.
        let session = given_session(&engine, working_directory);
        let id = given_calculation(&router, case, &session).await;
        let found = settled_in(&router, case, &id, CALCULATION_STATE_COMPLETED).await;

        let folder = format!("{directory}/session/{session}/{id}");
        let result = &found["Result"];
        assert_eq!(
            (
                result["StdOutS3Uri"].as_str(),
                result["StdErrorS3Uri"].as_str(),
                result["ResultS3Uri"].as_str(),
                result["ResultType"].as_str(),
            ),
            (
                Some(format!("{folder}/stdout").as_str()),
                Some(format!("{folder}/stderr").as_str()),
                Some(format!("{folder}/results").as_str()),
                Some(CALCULATION_RESULT_CONTENT_TYPE),
            ),
            "case {case:?}: expected the output of this calculation under {folder:?}, got \
             {found:?}"
        );

        // The objects the read names are THERE, so the folder a run wrote under and the folder
        // a read names are one place.
        let printed = fetched(&router, case, &format!("{folder}/stdout")).await;
        assert_eq!(
            printed, PRINTED,
            "case {case:?}: the stdout object must hold what the cell printed, got {printed:?}"
        );
        let errors = fetched(&router, case, &format!("{folder}/stderr")).await;
        assert_eq!(
            errors, "",
            "case {case:?}: a cell that wrote nothing to its error stream leaves it empty, got \
             {errors:?}"
        );

        // The progress is reported by BOTH reads of the calculation, which are the two reads
        // its statistics are reported by.
        assert_eq!(
            found["Statistics"]["Progress"].as_str(),
            Some(CALCULATION_PROGRESS),
            "case {case:?}: GetCalculationExecution must report the calculation's progress, got \
             {found:?}"
        );
        let (status, reported) = call(
            &router,
            "GetCalculationExecutionStatus",
            &json!({ "CalculationExecutionId": id }),
        )
        .await;
        assert_eq!(
            (status, reported["Statistics"]["Progress"].as_str()),
            (200, Some(CALCULATION_PROGRESS)),
            "case {case:?}: GetCalculationExecutionStatus must report the calculation's \
             progress, got {status} with {reported:?}"
        );
    }
}
