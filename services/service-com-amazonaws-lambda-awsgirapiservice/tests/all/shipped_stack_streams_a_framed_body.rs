// SPDX-License-Identifier: CC0-1.0

//! A body a client the DEPLOYMENT PACKAGE ships FRAMED ITSELF, reaching the object store of this
//! emulator: the client states `transfer-encoding: chunked`, writes the length-prefixed chunks
//! itself and reads the answer back.
//!
//! RULE: the transfer framing of a request is a TRANSPORT concern, decoded before anything reads
//! the body — so a request a handler's own HTTP stack framed arrives at the service as the PAYLOAD
//! those chunks carry, with the framing gone, whatever the payload itself is. A shipped SDK streams
//! every upload that way (its own chunk framing around the object's bytes, and `aws-chunked`
//! framing with a trailing checksum inside it), so a body handed on with its framing still on would
//! reach the store as the length lines and the trailers rather than as the object.
//!
//! The rows differ along what the rule generalises over: how many chunks the client wrote (one,
//! several, none at all), whether the payload inside the framing is itself framed as the SDK's own
//! streamed upload is (`content-encoding: aws-chunked` with a trailing checksum, which the store
//! decodes in its turn) and whether the client framed the body at all — the unframed row, whose
//! bytes travel as they were written. Every row reads the object back through Amazon S3's OWN API,
//! so a write that stored the framing instead of the payload fails here.
//!
//! The suite RUNS a handler, so it takes the target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use std::sync::Arc;

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mappings::{await_function_active, call};
// The one .zip writer this crate's suites package a handler with.
use crate::node_invoke_run::package;

/// Where `CreateFunction` and `Invoke` are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The Region every address below names, and every request is signed for.
const REGION: &str = "us-east-1";

/// The bucket the rows write into.
const BUCKET: &str = "shipped-stack-framed-bodies";

/// The function the suite runs, and a well-formed execution role ARN for it.
const FUNCTION: &str = "shipped-stack-framed-body-writer";
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The credential every request of this suite presents — the harness's own published key.
/// Request authentication is off here, so what it carries is WHICH principal the request speaks
/// for and never a verified signature.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=emulator-test-key/20260101/{REGION}/s3/aws4_request, \
         SignedHeaders=host, Signature=not-verified"
    )
}

/// The handler every row runs: it opens its own socket to the store's endpoint, negotiates the
/// session, and then writes the request through the connection class its own stack is built on —
/// framing the body itself, chunk by chunk, exactly as a shipped HTTP stack does for a streamed
/// upload.
const PROBE_HANDLER: &str = r##"
import base64
import http.client
import socket
import ssl
import zlib

# The port the `https` scheme of a service endpoint URL implies.
PORT = 443


def _aws_chunked(payload):
    """`payload` framed as the SDK's own streamed upload frames it: one chunk and a trailer."""
    checksum = base64.b64encode(zlib.crc32(payload).to_bytes(4, "big")).decode("ascii")
    return (
        b"%x\r\n%s\r\n0\r\nx-amz-checksum-crc32:%s\r\n\r\n"
        % (len(payload), payload, checksum.encode("ascii"))
    )


def _written(case):
    host = case["host"]
    chunks = [chunk.encode("utf-8") for chunk in case["chunks"]]
    if case["aws_chunked"]:
        chunks = [_aws_chunked(b"".join(chunks))]
    opened = socket.create_connection((host, PORT), 30)
    session = ssl.create_default_context().wrap_socket(opened, server_hostname=host)
    connection = http.client.HTTPSConnection(host)
    # The socket this stack opened itself, as its own `connect` leaves it on the connection.
    connection.sock = session
    connection.putrequest("PUT", case["path"])
    for name, value in case["headers"]:
        connection.putheader(name, value)
    connection.endheaders()
    for chunk in chunks:
        if case["framed"]:
            # The client's OWN framing: a hex length, the bytes, and the terminator after them.
            connection.send(b"%x\r\n%s\r\n" % (len(chunk), chunk))
        else:
            connection.send(chunk)
    if case["framed"]:
        connection.send(b"0\r\n\r\n")
    answered = connection.getresponse()
    body = answered.read()
    # The session is left OPEN, as a stack that pools its connections leaves it.
    return {
        "status": answered.status,
        "body": body.decode("utf-8", "replace"),
    }


def handler(event, context):
    return {case["case"]: _written(case) for case in event["cases"]}
"##;

/// One row: what the client wrote, how it framed it, and the object those bytes have to become.
struct Row {
    case: &'static str,
    key: &'static str,
    /// The pieces the client wrote, in order; their concatenation is the payload.
    chunks: Vec<&'static str>,
    /// Whether the client framed the body with the chunked transfer encoding it declared.
    framed: bool,
    /// Whether the payload inside that framing is itself the SDK's own `aws-chunked` upload.
    aws_chunked: bool,
}

impl Row {
    /// The bytes the store has to hold for this row: the payload the client wrote, whatever
    /// framing carried it.
    fn payload(&self) -> String {
        self.chunks.concat()
    }

    /// The headers the client states for this row, beside the standing ones.
    fn headers(&self) -> Vec<(String, String)> {
        let mut headers = vec![
            ("host".to_string(), format!("s3.{REGION}.amazonaws.com")),
            ("authorization".to_string(), authorization()),
            ("content-type".to_string(), "text/plain".to_string()),
        ];
        if self.framed {
            headers.push((
                "transfer-encoding".to_string(),
                "chunked".to_string(),
            ));
        } else {
            headers.push((
                "content-length".to_string(),
                self.payload().len().to_string(),
            ));
        }
        if self.aws_chunked {
            headers.push(("content-encoding".to_string(), "aws-chunked".to_string()));
            headers.push((
                "x-amz-decoded-content-length".to_string(),
                self.payload().len().to_string(),
            ));
            headers.push((
                "x-amz-trailer".to_string(),
                "x-amz-checksum-crc32".to_string(),
            ));
        }
        headers
    }
}

/// The rows: one chunk, several chunks, no chunk at all, the SDK's own streamed upload inside the
/// framing, and the unframed body beside them.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one chunk of the client's own framing",
            key: "framed/one-chunk.txt",
            chunks: vec!["the bytes this stack wrote"],
            framed: true,
            aws_chunked: false,
        },
        Row {
            case: "several chunks, whose order is the payload",
            key: "framed/several-chunks.txt",
            chunks: vec!["first-", "second-", "third"],
            framed: true,
            aws_chunked: false,
        },
        Row {
            case: "a framed body carrying no chunk at all",
            key: "framed/no-chunk.txt",
            chunks: vec![],
            framed: true,
            aws_chunked: false,
        },
        Row {
            case: "the SDK's own streamed upload inside the framing",
            key: "framed/streamed-upload.txt",
            chunks: vec!["streamed through the SDK"],
            framed: true,
            aws_chunked: true,
        },
        Row {
            case: "a body the client did not frame",
            key: "unframed/stated-length.txt",
            chunks: vec!["written with a stated length"],
            framed: false,
            aws_chunked: false,
        },
    ]
}

/// Lambda on one engine with Amazon S3 mounted beside it, as the production router mounts them.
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

/// One request to Amazon S3, made as a CLIENT makes one — path-style, at the endpoint's own host.
async fn s3(router: &MultiServiceRouter, method: &str, path: &str, body: &[u8]) -> (u16, String) {
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://s3.{REGION}.amazonaws.com{path}"))
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header("authorization", authorization())
        .body(bytes::Bytes::from(body.to_vec()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// RULE, over the table: the payload a client framed itself is what the store is handed, and what
/// it stores, whatever framing the client put around it.
#[tokio::test]
async fn a_body_a_shipped_stack_framed_itself_is_stored_as_its_payload() {
    let _stream = crate::invoke_request_id::one_invocation_stream_at_a_time().await;
    let case = "a shipped stack framing its own body";
    let router = emulator();
    let (created, body) = s3(&router, "PUT", &format!("/{BUCKET}"), b"").await;
    assert_eq!(
        created, 200,
        "case {case:?}: expected CreateBucket to answer 200, got {created}: {body}"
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
                "host": format!("{BUCKET}.s3.{REGION}.amazonaws.com"),
                "path": format!("/{}", row.key),
                "chunks": row.chunks,
                "framed": row.framed,
                "aws_chunked": row.aws_chunked,
                "headers": row.headers()
                    .into_iter()
                    .map(|(name, value)| json!([name, value]))
                    .collect::<Vec<Value>>(),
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
        let written = &payload[case];
        assert_eq!(
            written["status"],
            json!(200),
            "case {case:?}: expected the store to answer the write, got {written}"
        );
        // And the object IS the payload the client wrote, read back through the store's own API.
        let (status, body) = s3(&router, "GET", &format!("/{BUCKET}/{}", row.key), b"").await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the write to be readable, got {status}: {body}"
        );
        assert_eq!(
            body,
            row.payload(),
            "case {case:?}: expected the payload the client wrote, got {body:?}"
        );
    }
}
