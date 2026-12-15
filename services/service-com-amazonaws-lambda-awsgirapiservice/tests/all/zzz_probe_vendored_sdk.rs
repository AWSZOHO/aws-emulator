// SPDX-License-Identifier: CC0-1.0

//! WHAT A CLIENT IS TOLD when the copy of a library a function ships cannot be imported, over
//! the wire through `Invoke` with `LogType=Tail`.
//!
//! A module a mount of the function's own files ships is the module the runtime imports and
//! runs, under a name the runtime's own library also holds included
//! (`crate::python_shipped_library_copy` pins which copy is imported). So a shipped copy whose
//! own import fails fails the INITIALIZATION: nothing else is bound under that name, and the
//! caller is answered the error the import raised rather than a result some other module
//! produced.
//!
//! RULE: a run whose shipped copy of such a module could not be imported answers the import
//! error — `Runtime.ImportModuleError` naming the handler's module and what was missing — and
//! says the same in its own log.
//!
//! The suite RUNS a handler, so it takes the target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use std::sync::Arc;

use base64::Engine as _;
use serde_json::json;
use service_com_amazonaws_lambda_awsgirapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mappings::{await_function_active, call};
use crate::invoke_request_id::one_invocation_stream_at_a_time;
use crate::node_invoke_run::package;

/// A SigV4-shaped credential whose scope names this service: request authentication is off in
/// these tests, so the signature itself is never checked.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDTEST/20260101/us-east-1/lambda/aws4_request, \
     SignedHeaders=host, Signature=0000";

/// The execution role the function of this suite runs as.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/shipped-copy-report";

/// Where a function is created, and where one is invoked.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The header `Invoke$LogType` is bound to, and the value that asks for the tail.
const LOG_TYPE_HEADER: &str = "x-amz-log-type";
/// See [`LOG_TYPE_HEADER`].
const TAIL: &str = "Tail";

/// The header `Invoke$LogResult` is bound to — "the last 4 KB of the execution log".
const LOG_RESULT_HEADER: &str = "x-amz-log-result";

/// The header `Invoke$FunctionError` is bound to.
const FUNCTION_ERROR_HEADER: &str = "x-amz-function-error";

/// The handler the suite runs: it reports the file its SDK was imported from, which it never
/// reaches here because the copy its own package ships does not import.
const HANDLER_SOURCE: &str = "import boto3\n\
     \n\
     def handler(event, context):\n    \
         return {'file': boto3.__file__, 'client': bool(boto3.client('sqs'))}\n";

/// The copy of the SDK's upper half the package ships, whose own import raises in this
/// runtime the way a published distribution's does when a module it needs is not there.
const RAISING_BOTO3: &str = "import boto3.native_support\n\nMARKER = 'the package'\n";

/// The module that copy asks for and nothing ships, which is what the import reports.
const MISSING_MODULE: &str = "boto3.native_support";

/// The function this suite creates.
const FUNCTION: &str = "shipped-copy-reported";

/// Dispatch one `Invoke`, asking for the log tail: the status, the function error header, the
/// payload and the decoded tail.
async fn invoke_with_tail(router: &MultiServiceRouter) -> (u16, Option<String>, String, String) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!(
            "http://lambda.us-east-1.amazonaws.com{FUNCTIONS_URI}/{FUNCTION}/invocations"
        ))
        .header("host", "lambda.us-east-1.amazonaws.com")
        .header("authorization", AUTHORIZATION)
        .header("content-type", "application/json")
        .header(LOG_TYPE_HEADER, TAIL)
        .body(bytes::Bytes::from_static(b"{}"))
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    let tail = parts
        .headers
        .get(LOG_RESULT_HEADER)
        .and_then(|value| value.to_str().ok())
        .and_then(|encoded| {
            base64::engine::general_purpose::STANDARD
                .decode(encoded)
                .ok()
        })
        .map(|bytes| String::from_utf8_lossy(&bytes).to_string())
        .unwrap_or_default();
    let failed = parts
        .headers
        .get(FUNCTION_ERROR_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    (
        parts.status.as_u16(),
        failed,
        String::from_utf8_lossy(&body).to_string(),
        tail,
    )
}

#[tokio::test]
async fn a_run_whose_shipped_copy_cannot_be_imported_reports_the_import_error() {
    let _stream = one_invocation_stream_at_a_time().await;
    let case = "a package whose own copy of the SDK could not be imported";
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));

    let created = call(
        &router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": FUNCTION,
            "Role": ROLE,
            "Runtime": "python3.13",
            "Handler": "index.handler",
            "Timeout": 30,
            "MemorySize": 512,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD.encode(package(&[
                    ("index.py", HANDLER_SOURCE),
                    ("boto3/__init__.py", RAISING_BOTO3),
                ])),
            },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: expected CreateFunction to answer 201, got {} {}",
        created.status,
        created.text()
    );
    await_function_active(&router, case, FUNCTION).await;

    let (status, failed, body, tail) = invoke_with_tail(&router).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from Invoke, got {status} {body}"
    );
    // The run was NOT served: nothing else was bound under the name the package shipped, so
    // the initialization failed with the import error.
    assert_eq!(
        failed.as_deref(),
        Some("Unhandled"),
        "case {case:?}: expected the invocation to report an unhandled failure, got {failed:?} \
         with {body}"
    );
    let document: serde_json::Value =
        serde_json::from_str(&body).unwrap_or(serde_json::Value::Null);
    assert_eq!(
        document["errorType"],
        json!("Runtime.ImportModuleError"),
        "case {case:?}: expected the import error the runtime reports, got {body}"
    );
    let message = document["errorMessage"].as_str().unwrap_or_default();
    for expected in ["Unable to import module 'index'", MISSING_MODULE] {
        assert!(
            message.contains(expected),
            "case {case:?}: expected the message to carry {expected:?}, got {message:?}"
        );
    }
    // And the log says the same, which is what a client reads out of the function's log group.
    for expected in [
        "[ERROR] Runtime.ImportModuleError:",
        "Unable to import module 'index'",
        MISSING_MODULE,
    ] {
        assert!(
            tail.contains(expected),
            "case {case:?}: expected the log to carry {expected:?}, got {tail:?}"
        );
    }
}
