// SPDX-License-Identifier: CC0-1.0

//! What the OBJECTS a Spark calculation's run saves are — their media type and their bytes —
//! read back the way a client reads them: over the same router the emulator boots, with Amazon
//! S3 mounted beside Athena, so what is asserted is what `GetObject` really serves for the
//! locations `GetCalculationExecution` names.
//!
//! THE RULE UNDER TEST: the two console-stream objects a calculation's run saves are stored as
//! OPAQUE bytes — Athena declares no text media type for a stream, so a read of one is served
//! `application/octet-stream` ([`OPAQUE_BYTES`]) — and each holds the lines
//! that stream wrote with nothing after the last one: the terminator of the last line is a
//! terminator, not content. Everything else of the stream is untouched, so a run that wrote
//! several lines saves all of them with their own separators between them, and a run that
//! wrote nothing saves an empty object.
//!
//! The rows differ along WHAT THE STREAM HELD: one terminated line, several lines, a line left
//! unterminated, characters outside ASCII, nothing at all, and a cell that raised — which is
//! the row whose ERROR stream carries the text.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{
    self, SessionRecord, CALCULATION_STATE_COMPLETED, CALCULATION_STATE_FAILED,
    PYSPARK_ENGINE_VERSION, SESSION_STATE_IDLE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::call;
use crate::query_result_objects::{parse_location, s3_served};

/// The media type a read of either object must be served with.
///
/// Spelled out here rather than read off the service's own
/// `state::CALCULATION_OUTPUT_CONTENT_TYPE`: what is under test IS the value Athena stores a
/// console stream under, so this suite has to fail if that value ever becomes a text media
/// type again.
const OPAQUE_BYTES: &str = "application/octet-stream";

/// The Spark enabled workgroup the sessions below run in.
const WORK_GROUP: &str = "calculation-output-objects";

/// The execution role that workgroup accesses user resources through, inside the modelled
/// `RoleArn` pattern.
const EXECUTION_ROLE: &str = "arn:aws:iam::000000000000:role/AthenaSparkExecution";

/// Where that workgroup writes, which is the working directory a session started in it runs
/// under and therefore the folder its calculations save their streams under.
const OUTPUT_LOCATION: &str = "s3://athena-calculation-output/calculations/";

/// A span long enough that a record seeded with it is past every span this emulator owes, for
/// as long as any test run takes.
const WELL_PAST_ANY_RUN: Duration = Duration::from_secs(3_600);

/// How long a wait for the state a calculation settles in keeps looking, and how long it waits
/// between looks: the CONDITION is what is waited on, under a deadline far above the span the
/// transition is due after.
const POLL_INTERVAL: Duration = Duration::from_millis(50);
/// See [`POLL_INTERVAL`].
const POLL_LOOKS: u32 = 1_200;

/// One row of the table: a cell, and what the two objects its run leaves must hold.
struct Row {
    /// What this row is, named in every assertion it makes.
    case: &'static str,
    /// The code block submitted.
    code: &'static str,
    /// The state the calculation must settle in.
    terminal: &'static str,
    /// The bytes the stdout object must hold, exactly.
    stdout: &'static str,
    /// Text the stderr object must carry, for a row whose cell wrote to that stream.
    stderr_carries: Option<&'static str>,
}

/// Athena and Amazon S3 mounted on ONE shared engine, with the bucket the workgroup writes into
/// held in it: a calculation's output is SAVED as objects, so what the control plane names is
/// what a client then fetches out of the object store.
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
    crate::results_bucket::hold_results_bucket(&engine, OUTPUT_LOCATION);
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
        "setup: the Spark workgroup {WORK_GROUP} must be created, got {status} with {created:?}"
    );
}

/// Seed one running session into `engine`'s store and hand back its `SessionId`.
///
/// Seeded through this service's own [`SessionRecord`] so the session is past the span its
/// resources are due after without waiting for it; every call under test is made over the wire.
fn given_session(engine: &engine::InMemoryEngine) -> String {
    let id = state::new_session_id(None);
    let started_at = SystemTime::now()
        .checked_sub(WELL_PAST_ANY_RUN)
        .expect("an instant this far back exists");
    let mut record = SessionRecord::started(id.clone(), WORK_GROUP.to_string(), None, started_at);
    record.configuration.working_directory = Some(OUTPUT_LOCATION.to_string());
    let seeded = record.state_at(SystemTime::now());
    assert_eq!(
        seeded, SESSION_STATE_IDLE,
        "setup: a seeded session must be able to accept a calculation, got {seeded:?}"
    );
    let store = state::service_state(engine).expect("this service's state");
    store.lock().sessions.insert(record);
    id
}

/// Submit `code` into `session_id` and hand back its `CalculationExecutionId`.
async fn given_calculation(
    router: &MultiServiceRouter,
    case: &str,
    session_id: &str,
    code: &str,
) -> String {
    let (status, submitted) = call(
        router,
        "StartCalculationExecution",
        &json!({ "SessionId": session_id, "CodeBlock": code }),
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

/// Poll the calculation `id` until it reports `wanted`, and answer the read that reported it.
async fn settled_in(router: &MultiServiceRouter, case: &str, id: &str, wanted: &str) -> Value {
    let mut last = Value::Null;
    for _ in 0..POLL_LOOKS {
        let (status, body) = call(
            router,
            "GetCalculationExecution",
            &json!({ "CalculationExecutionId": id }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetCalculationExecution({id}) must answer 200, got {status} with \
             {body:?}"
        );
        if body["Status"]["State"].as_str() == Some(wanted) {
            return body;
        }
        last = body;
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("case {case:?}: the calculation {id} never reported {wanted:?}, last read {last:?}");
}

/// `GetObject` on the location `uri` names, answering the media type it was served with and its
/// bytes as text.
async fn served(router: &MultiServiceRouter, case: &str, uri: &str) -> (Option<String>, String) {
    let (bucket, key) = parse_location(case, uri);
    let (status, media_type, body) = s3_served(router, "GET", &format!("/{bucket}/{key}")).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the object {uri} the read names must be there, got {status} with {body:?}"
    );
    (media_type, body)
}

/// The URI the read `found` reports for one member of its `Result`.
fn location(case: &str, found: &Value, member: &str) -> String {
    found["Result"][member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a {member}, got {found:?}"))
        .to_string()
}

/// RULE: every console-stream object a calculation's run saves is served as opaque bytes, and
/// holds the lines that stream wrote with nothing after the last one.
#[tokio::test]
async fn a_calculations_stream_objects_are_served_as_opaque_bytes_without_a_trailing_terminator()
{
    let (engine, router) = engine_and_router();
    given_spark_work_group(&router).await;

    let rows: &[Row] = &[
        Row {
            case: "one terminated line",
            code: "print(6 * 7)",
            terminal: CALCULATION_STATE_COMPLETED,
            stdout: "42",
            stderr_carries: None,
        },
        Row {
            // Only the LAST line's terminator goes: the separators between the lines are the
            // stream's own content.
            case: "several terminated lines",
            code: "for n in range(3):\n    print(n)\n",
            terminal: CALCULATION_STATE_COMPLETED,
            stdout: "0\n1\n2",
            stderr_carries: None,
        },
        Row {
            // A stream whose last line was never terminated is saved as it stands.
            case: "a line the cell left unterminated",
            code: "import sys\nsys.stdout.write('tail')",
            terminal: CALCULATION_STATE_COMPLETED,
            stdout: "tail",
            stderr_carries: None,
        },
        Row {
            case: "characters outside ASCII",
            code: "print('héllo wörld ✓'.upper())",
            terminal: CALCULATION_STATE_COMPLETED,
            stdout: "HÉLLO WÖRLD ✓",
            stderr_carries: None,
        },
        Row {
            case: "a cell that wrote nothing at all",
            code: "x = 1 + 1",
            terminal: CALCULATION_STATE_COMPLETED,
            stdout: "",
            stderr_carries: None,
        },
        Row {
            // The row whose ERROR stream carries the text, which the same rule covers.
            case: "a cell that raised after printing",
            code: "print('before')\nraise ValueError('no')",
            terminal: CALCULATION_STATE_FAILED,
            stdout: "before",
            stderr_carries: Some("ValueError"),
        },
    ];

    for row in rows {
        let Row {
            case,
            code,
            terminal,
            stdout,
            stderr_carries,
        } = row;
        // A session of its own per row: "IDLE - The session is able to accept a calculation",
        // so one session runs one cell at a time.
        let session = given_session(&engine);
        let id = given_calculation(&router, case, &session, code).await;
        let found = settled_in(&router, case, &id, terminal).await;

        let out_uri = location(case, &found, "StdOutS3Uri");
        let (media_type, body) = served(&router, case, &out_uri).await;
        assert_eq!(
            media_type.as_deref(),
            Some(OPAQUE_BYTES),
            "case {case:?}: the stdout object must be served as {OPAQUE_BYTES}, got {media_type:?}"
        );
        assert_eq!(
            &body, stdout,
            "case {case:?}: expected the stdout object to hold {stdout:?}, got {body:?}"
        );

        let error_uri = location(case, &found, "StdErrorS3Uri");
        let (media_type, errors) = served(&router, case, &error_uri).await;
        assert_eq!(
            media_type.as_deref(),
            Some(OPAQUE_BYTES),
            "case {case:?}: the stderr object must be served as {OPAQUE_BYTES}, got {media_type:?}"
        );
        match stderr_carries {
            Some(named) => assert!(
                errors.contains(named),
                "case {case:?}: expected the stderr object to carry {named:?}, got {errors:?}"
            ),
            None => assert_eq!(
                &errors, "",
                "case {case:?}: a cell that wrote nothing to its error stream leaves it empty, \
                 got {errors:?}"
            ),
        }
        // The rule over BOTH streams, whatever each one held: nothing follows the last line.
        for (stream, text) in [("stdout", &body), ("stderr", &errors)] {
            assert!(
                !text.ends_with('\n') && !text.ends_with('\r'),
                "case {case:?}: the {stream} object must end with its last line's characters, \
                 got {text:?}"
            );
        }
    }
}
