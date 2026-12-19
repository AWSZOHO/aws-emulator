// SPDX-License-Identifier: CC0-1.0

//! A client library the DEPLOYMENT PACKAGE ships, reaching the object store at the address an
//! SDK builds when NO endpoint is configured: the bucket's name as a label in front of the
//! service's own endpoint host, resolved and dialled by the library's own HTTP stack.
//!
//! RULE: a service endpoint of this emulator is also addressed VIRTUAL-HOSTED — the name of
//! what is addressed as a label in front of the endpoint host, `<bucket>.s3.<region>.amazonaws.com`
//! ("the bucket name is part of the domain name", `GetObject`'s own documentation) — so such a
//! host resolves inside the execution environment to the same address its endpoint host does and
//! a connection opened there is answered by this emulator's own router. That is what lets a
//! function package its own SDK and configure no endpoint at all: every AWS SDK builds that
//! address by default. A host naming a RESOURCE whose own listener this emulator publishes — the
//! service label standing behind the Region one — is not a service endpoint and still resolves to
//! nothing.
//!
//! The rows differ along what the rule generalises over: the SCHEME the library dialled (the clear
//! and the encrypted port a service endpoint answers on), WHICH endpoint carries the bucket label
//! (the Regional one and the global one), WHICH bucket is addressed (two names of this account,
//! one of them carrying hyphens and digits), the METHOD the request makes (a read and a write),
//! and whether the store SERVES or REFUSES it — beside the resource host that names no endpoint.
//! The closing assertions read every write back through Amazon S3's OWN API, so a request that
//! answered without storing anything fails here.
//!
//! The suite RUNS a handler, so it takes the target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use std::sync::Arc;

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mappings::{await_function_active, call};
// The one .zip writer this crate's suites package a handler with, exported by the suite that
// first needed it rather than written again here.
use crate::node_invoke_run::package;

/// Where `CreateFunction` and `Invoke` are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The Region every address below names, and every request is signed for.
const REGION: &str = "us-east-1";

/// The buckets the rows address: a plain name, and one carrying hyphens and digits — the two
/// shapes a bucket label of a host takes.
const BUCKET: &str = "vendored-client-default-endpoint";
const OTHER_BUCKET: &str = "vendored-client-7-objects";

/// The object this suite seeds the first bucket with, and its bytes.
const SEEDED_KEY: &str = "reports/seeded.txt";
const SEEDED_BODY: &str = "the bytes a client wrote";

/// The objects the handler writes through the default endpoint, and their bytes.
const WRITTEN_KEY: &str = "reports/written-by-the-function.txt";
const WRITTEN_BODY: &str = "written through the default endpoint";
const OTHER_KEY: &str = "written-at-the-global-endpoint.txt";
const OTHER_BODY: &str = "written at the global endpoint";

/// A key no bucket of this suite holds, which is the row the store REFUSES.
const ABSENT_KEY: &str = "reports/absent.txt";

/// The content type the handler states on its own writes, which the store must report for the
/// objects it stored.
const CONTENT_TYPE: &str = "text/plain";

/// The function every row runs, and a well-formed execution role ARN for it.
const FUNCTION: &str = "vendored-client-default-endpoint-probe";
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The credential every request of this suite presents — the harness's own published key, the
/// one the sibling suites sign with. Request authentication is off here, so what it carries is
/// WHICH principal the request speaks for and never a verified signature.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=emulator-test-key/20260101/{REGION}/s3/aws4_request, \
         SignedHeaders=host, Signature=not-verified"
    )
}

/// The handler every row runs: it resolves the host the row names, opens its OWN socket to it,
/// writes the request a client of the object store writes and reports what it read back.
///
/// Nothing of the runtime's own HTTP client is used — the bytes are written to the socket and
/// read off it — so what this reports is what answers at that address, exactly as it is for a
/// library the deployment package ships.
const PROBE_HANDLER: &str = r##"
import socket
import ssl


def _resolved(host):
    try:
        answered = socket.getaddrinfo(host, 443, socket.AF_UNSPEC, socket.SOCK_STREAM)
    except OSError as failed:
        return {"ok": False, "error_type": type(failed).__name__}
    return {"ok": True, "addresses": sorted({entry[4][0] for entry in answered})}


def _spoken(case):
    host = case["host"]
    body = case["body"].encode("utf-8")
    try:
        opened = socket.create_connection((host, case["port"]), 10)
    except OSError as failed:
        return {"ok": False, "error_type": type(failed).__name__}
    try:
        if case["tls"]:
            context = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
            context.check_hostname = False
            context.verify_mode = ssl.CERT_NONE
            opened = context.wrap_socket(opened, server_hostname=host)
        request = (
            "%s %s HTTP/1.1\r\n"
            "Host: %s\r\n"
            "Authorization: %s\r\n"
            "Content-Type: %s\r\n"
            "Content-Length: %d\r\n"
            "Connection: close\r\n"
            "\r\n"
        ) % (
            case["method"],
            case["path"],
            host,
            case["authorization"],
            case["content_type"],
            len(body),
        )
        opened.sendall(request.encode("ascii") + body)
        read = b""
        while True:
            chunk = opened.recv(65536)
            if not chunk:
                break
            read += chunk
    except OSError as failed:
        return {"ok": False, "error_type": type(failed).__name__}
    finally:
        try:
            opened.close()
        except OSError:
            pass
    answer = read.decode("utf-8", "replace")
    head, _, payload = answer.partition("\r\n\r\n")
    lines = head.split("\r\n")
    return {"ok": True, "status_line": lines[0] if lines else "", "body": payload}


def handler(event, context):
    return {
        "resolved": {case["case"]: _resolved(case["host"]) for case in event["cases"]},
        "spoken": {case["case"]: _spoken(case) for case in event["cases"]},
    }
"##;

/// What a row expects of the answer the function read off its own socket.
enum Expected {
    /// The store answered: this status, and — where the row asserts on it — text the body
    /// carries.
    Answered(u16, Option<&'static str>),
    /// Nothing answered: the error a host with no address of this environment answers with, by
    /// its Python class.
    Refused(&'static str),
}

/// One row: the address the library dialled, the request it wrote, and what must come back.
struct Row {
    case: &'static str,
    host: String,
    port: u16,
    tls: bool,
    method: &'static str,
    path: &'static str,
    body: &'static str,
    /// The address the host must resolve to, or `None` for one that resolves to nothing.
    resolves: Option<&'static str>,
    expected: Expected,
}

/// The rows: the virtual-hosted address of a bucket on the Regional and the global endpoint, over
/// both ports a service endpoint answers on, read and written, served and refused — and a host
/// naming a resource rather than a service.
fn rows() -> Vec<Row> {
    let regional = format!("{BUCKET}.s3.{REGION}.amazonaws.com");
    vec![
        Row {
            case: "the default virtual-hosted address over the encrypted port",
            host: regional.clone(),
            port: 443,
            tls: true,
            method: "GET",
            path: SEEDED_KEY,
            body: "",
            resolves: Some("127.0.0.1"),
            expected: Expected::Answered(200, Some(SEEDED_BODY)),
        },
        Row {
            case: "the same address over the clear port",
            host: regional.clone(),
            port: 80,
            tls: false,
            method: "GET",
            path: SEEDED_KEY,
            body: "",
            resolves: Some("127.0.0.1"),
            expected: Expected::Answered(200, Some(SEEDED_BODY)),
        },
        Row {
            case: "a write at the default virtual-hosted address",
            host: regional.clone(),
            port: 443,
            tls: true,
            method: "PUT",
            path: WRITTEN_KEY,
            body: WRITTEN_BODY,
            resolves: Some("127.0.0.1"),
            expected: Expected::Answered(200, None),
        },
        Row {
            case: "another bucket of this account, at the global endpoint",
            host: format!("{OTHER_BUCKET}.s3.amazonaws.com"),
            port: 443,
            tls: true,
            method: "PUT",
            path: OTHER_KEY,
            body: OTHER_BODY,
            resolves: Some("127.0.0.1"),
            expected: Expected::Answered(200, None),
        },
        Row {
            case: "a key the bucket does not hold, whose refusal is the store's own",
            host: regional,
            port: 443,
            tls: true,
            method: "GET",
            path: ABSENT_KEY,
            body: "",
            resolves: Some("127.0.0.1"),
            expected: Expected::Answered(404, Some("NoSuchKey")),
        },
        Row {
            case: "a host naming a resource rather than a service endpoint",
            host: format!("probe-1.cluster-abc.{REGION}.docdb.amazonaws.com"),
            port: 443,
            tls: false,
            method: "GET",
            path: SEEDED_KEY,
            body: "",
            resolves: None,
            expected: Expected::Refused("gaierror"),
        },
    ]
}

/// Lambda on one engine with Amazon S3 mounted beside it, as the production router mounts them:
/// the request the function's own client writes comes back into THIS router, so what answers it
/// is that service's own handler and what it stores is what this suite reads back.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        ::service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router
}

/// One request to Amazon S3, made as a CLIENT makes one — PATH-STYLE, at the endpoint's own host:
/// the status, the content type reported and the body.
async fn s3(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: &[u8],
) -> (u16, String, String) {
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://s3.{REGION}.amazonaws.com{path}"))
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header("authorization", authorization())
        .body(bytes::Bytes::from(body.to_vec()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    (
        response.status().as_u16(),
        content_type,
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// RULE, over the table: the virtual-hosted address of a bucket — the address an SDK with no
/// endpoint configured builds — resolves to this machine inside a function and is answered there
/// by the object store itself, whichever endpoint and port the library dialled, and the writes it
/// made are really stored.
#[tokio::test]
async fn a_function_supplied_client_reaches_the_store_at_its_default_endpoint() {
    let _stream = crate::invoke_request_id::one_invocation_stream_at_a_time().await;
    let case = "a client the package ships, configured with no endpoint";
    let router = emulator();
    for bucket in [BUCKET, OTHER_BUCKET] {
        let (created, _, body) = s3(&router, "PUT", &format!("/{bucket}"), b"").await;
        assert_eq!(
            created, 200,
            "case {case:?}: expected CreateBucket for {bucket:?} to answer 200, got \
             {created}: {body}"
        );
    }
    let (seeded, _, body) = s3(
        &router,
        "PUT",
        &format!("/{BUCKET}/{SEEDED_KEY}"),
        SEEDED_BODY.as_bytes(),
    )
    .await;
    assert_eq!(
        seeded, 200,
        "case {case:?}: expected PutObject to answer 200, got {seeded}: {body}"
    );

    let created = call(
        &router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": FUNCTION,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Timeout": 60,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(package(&[("index.py", PROBE_HANDLER)])),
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

    let rows = rows();
    let cases: Vec<Value> = rows
        .iter()
        .map(|row| {
            json!({
                "case": row.case,
                "host": row.host,
                "port": row.port,
                "tls": row.tls,
                "method": row.method,
                "path": format!("/{}", row.path),
                "body": row.body,
                "content_type": CONTENT_TYPE,
                "authorization": authorization(),
            })
        })
        .collect();
    let answered = call(
        &router,
        "POST",
        &format!("{FUNCTIONS_URI}/{FUNCTION}/invocations"),
        &json!({ "cases": cases }),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: expected HTTP 200 from Invoke, got {} {}",
        answered.status,
        answered.text()
    );
    assert_eq!(
        answered.header("x-amz-function-error"),
        None,
        "case {case:?}: the handler must run to completion, got {}",
        answered.text()
    );
    let payload = answered.json();

    for row in &rows {
        let case = row.case;
        let resolved = &payload["resolved"][case];
        match row.resolves {
            Some(address) => assert_eq!(
                resolved["addresses"],
                json!([address]),
                "case {case:?}: expected {:?} to resolve to {address}, got {resolved}",
                row.host
            ),
            None => assert_eq!(
                resolved["ok"],
                json!(false),
                "case {case:?}: expected {:?} to resolve to nothing, got {resolved}",
                row.host
            ),
        }

        let spoken = &payload["spoken"][case];
        match row.expected {
            Expected::Refused(class) => assert_eq!(
                spoken["error_type"],
                json!(class),
                "case {case:?}: expected the {class} a host with no address answers with, got \
                 {spoken}"
            ),
            Expected::Answered(status, carries) => {
                assert_eq!(
                    spoken["ok"],
                    json!(true),
                    "case {case:?}: the connection must be answered, got {spoken}"
                );
                let status_line = spoken["status_line"].as_str().unwrap_or_default();
                assert!(
                    status_line.starts_with(&format!("HTTP/1.1 {status}")),
                    "case {case:?}: expected the store's own status {status}, got \
                     {status_line:?} in {spoken}"
                );
                if let Some(carries) = carries {
                    let body = spoken["body"].as_str().unwrap_or_default();
                    assert!(
                        body.contains(carries),
                        "case {case:?}: expected the answered body to carry {carries:?}, got \
                         {spoken}"
                    );
                }
            }
        }
    }

    // The writes are backed by the store itself: what the handler sent at the default endpoint is
    // what a client reads through that service's own API, content type and all.
    for (bucket, key, written) in [
        (BUCKET, WRITTEN_KEY, WRITTEN_BODY),
        (OTHER_BUCKET, OTHER_KEY, OTHER_BODY),
    ] {
        let (status, content_type, body) =
            s3(&router, "GET", &format!("/{bucket}/{key}"), b"").await;
        assert_eq!(
            status, 200,
            "case {key:?}: expected the handler's write to be readable, got {status}: {body}"
        );
        assert_eq!(
            body, written,
            "case {key:?}: expected the bytes the handler sent, got {body:?}"
        );
        assert_eq!(
            content_type, CONTENT_TYPE,
            "case {key:?}: expected the content type the handler stated, got {content_type:?}"
        );
    }
}
