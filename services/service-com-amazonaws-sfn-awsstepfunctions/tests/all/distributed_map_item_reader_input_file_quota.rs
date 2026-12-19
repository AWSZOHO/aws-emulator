// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the SIZE an `ItemReader` input file may be, driven over both
//! services' own wire protocols through the production `MultiServiceRouter` with Step
//! Functions and Amazon S3 mounted on ONE engine — the shape `core/router/src/lib.rs`
//! mounts them in — so the object a reader is pointed at is the one S3's own handlers
//! stored and the size it is judged on is the one S3 itself reports for it.
//!
//! ONE rule, asserted over a table: **a `Map` state's `ItemReader` reads the object its
//! `Parameters` name only while that object's own reported size is inside the published
//! "Maximum input file size for an `ItemReader`" quota of 10 GB — an in-quota object is
//! read row by row, each row runs as one child workflow execution and the parent execution
//! reaches `SUCCEEDED` with the Map Run counting every row as an item it succeeded at,
//! while an object past that quota is not read at all, so the state fails with
//! `States.ItemReaderFailed` and the Map Run counts no item whatsoever.**
//!
//! The rows differ along what the rule generalises over: how many data rows the dataset
//! holds (one, the recorded three, several), and how the object's reported size stands to
//! the quota — a dataset of a few bytes, and an object ASSEMBLED past the quota the way a
//! client grows one without downloading it ("to copy an object greater than 5 GB, you must
//! use the multipart upload Upload Part - Copy (UploadPartCopy) API", `CopyObject`'s own
//! documentation), whose bytes S3 shares between its parts.
//!
//! The quota figure itself, and the two instants around it, are pinned by this service's
//! own unit tests beside the reader; what this suite adds is that the WHOLE flow settles:
//! the execution reaches a terminal status, and `DescribeMapRun` answers the item counts
//! for it, in both directions of the quota.
//!
//! Nothing here asserts on how fast the host runs: every wait is for the CONDITION (the
//! execution leaving `RUNNING`) under a generous deadline.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_sfn_awsstepfunctions::EmulatedService;

use crate::state_machine_lifecycle::{string, REGION, ROLE_ARN};

/// Step Functions' wire facts, from its model's own `service_info`.
const SFN_TARGET_PREFIX: &str = "AWSStepFunctions";
const SFN_SIGNING_NAME: &str = "states";
const SFN_JSON_VERSION: &str = "1.0";

/// S3's signing name, which is what routes a request to it.
const S3_SIGNING_NAME: &str = "s3";

/// The bucket every dataset below is stored in.
const BUCKET: &str = "reader-quota";

/// How often an execution is looked at again, and how long it is waited for at all: the
/// wait is for the CONDITION, so the deadline is generous.
const POLL: Duration = Duration::from_millis(25);
/// See [`POLL`].
const DEADLINE: Duration = Duration::from_secs(60);

/// The published quota this suite is about: "Maximum input file size for an `ItemReader`"
/// is 10 GB (AWS Step Functions service quotas), which is the figure the reader holds as
/// `MAX_INPUT_FILE_BYTES`.
const INPUT_FILE_QUOTA_BYTES: u64 = 10 * 1_000 * 1_000 * 1_000;

/// The smallest part a completed multipart upload may hold but its last ("Part size: 5 MiB
/// to 5 GiB", Amazon S3 multipart upload limits), which is the size of the one object whose
/// bytes the assembled object's parts all share.
const PART_BYTES: usize = 5 * 1024 * 1024;

/// The ASL error name a state that could not read its `ItemReader` fails with.
const ITEM_READER_FAILED: &str = "States.ItemReaderFailed";

/// Step Functions and S3 over ONE engine.
struct Chain {
    router: MultiServiceRouter,
}

impl Chain {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            engine,
        ));
        Self { router }
    }

    /// Call one Step Functions operation, requiring a 200.
    async fn sfn(&self, operation: &str, body: &Value) -> Value {
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{SFN_SIGNING_NAME}/\
             aws4_request, SignedHeaders=host;x-amz-target, Signature=0123456789abcdef"
        );
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("{SFN_SIGNING_NAME}.{REGION}.amazonaws.com"))
            .header(
                "content-type",
                format!("application/x-amz-json-{SFN_JSON_VERSION}"),
            )
            .header("x-amz-target", format!("{SFN_TARGET_PREFIX}.{operation}"))
            .header("authorization", authorization)
            .body(Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed: Value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        assert_eq!(
            status, 200,
            "case {operation}: expected 200, got {status} with body {parsed:?}"
        );
        parsed
    }

    /// Put one S3 request on the wire, PATH-STYLE against the Region's own endpoint.
    async fn s3(
        &self,
        method: &str,
        uri: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> (u16, Vec<u8>) {
        let host = format!("{S3_SIGNING_NAME}.{REGION}.amazonaws.com");
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{S3_SIGNING_NAME}/\
             aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
        );
        let mut builder = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{uri}"))
            .header("host", host)
            .header("authorization", authorization);
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let request = builder
            .body(Bytes::copy_from_slice(body))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        (status, response.into_body().to_vec())
    }

    /// The bucket the datasets are stored in.
    async fn bucket(&self) {
        let configuration = format!(
            "<CreateBucketConfiguration><LocationConstraint>{REGION}</LocationConstraint>\
             </CreateBucketConfiguration>"
        );
        let (status, body) = self
            .s3("PUT", &format!("/{BUCKET}"), &[], configuration.as_bytes())
            .await;
        assert_eq!(
            status,
            200,
            "the bucket must be created first, got {status} with body {:?}",
            String::from_utf8_lossy(&body)
        );
    }

    /// One object, stored through S3's own `PutObject`.
    async fn object(&self, key: &str, body: &[u8]) {
        let (status, answered) = self
            .s3("PUT", &format!("/{BUCKET}/{key}"), &[], body)
            .await;
        assert_eq!(
            status,
            200,
            "the object {key:?} must be stored first, got {status} with body {:?}",
            String::from_utf8_lossy(&answered)
        );
    }

    /// The `ContentLength` S3 reports for `key` — "the size of the body in bytes" — which
    /// is the size the reader judges the published quota on.
    async fn content_length(&self, key: &str) -> u64 {
        let host = format!("{S3_SIGNING_NAME}.{REGION}.amazonaws.com");
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{S3_SIGNING_NAME}/\
             aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
        );
        let request = http::Request::builder()
            .method("HEAD")
            .uri(format!("https://{host}/{BUCKET}/{key}"))
            .header("host", host)
            .header("authorization", authorization)
            .body(Bytes::new())
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        assert_eq!(status, 200, "the object {key:?} must be stored, got {status}");
        response
            .headers()
            .get("content-length")
            .and_then(|value| value.to_str().ok()?.parse::<u64>().ok())
            .unwrap_or_else(|| panic!("HeadObject reports a content-length for {key:?}"))
    }

    /// Assemble an object of at least `at_least` bytes out of REPEATED SERVER-SIDE COPIES
    /// of `source`, and report the key it ended up under.
    ///
    /// One multipart upload whose every part is a copy of that one object: nothing travels
    /// through the client, and every part names the bytes that arrived once — which is the
    /// documented way to grow an object past what a single request carries ("to copy an
    /// object greater than 5 GB, you must use the multipart upload Upload Part - Copy
    /// (UploadPartCopy) API", `CopyObject`'s own documentation).
    async fn assembled_past(&self, key: &str, source: &str, at_least: u64) -> String {
        let held = self.content_length(source).await;
        let parts = u32::try_from(at_least.div_ceil(held).max(2)).expect("the part count fits");
        let upload = self.initiated(key).await;
        let mut etags = Vec::with_capacity(parts as usize);
        for part_number in 1..=parts {
            etags.push(self.part_copied(key, &upload, part_number, source).await);
        }
        self.completed(key, &upload, &etags).await;
        key.to_string()
    }

    /// `POST /<bucket>/<key>?uploads` — `CreateMultipartUpload`, answering the upload id.
    async fn initiated(&self, key: &str) -> String {
        let (status, body) = self
            .s3("POST", &format!("/{BUCKET}/{key}?uploads"), &[], b"")
            .await;
        let text = String::from_utf8_lossy(&body).to_string();
        assert_eq!(status, 200, "an initiation must be served, got {status}: {text}");
        text.split("<UploadId>")
            .nth(1)
            .and_then(|rest| rest.split("</UploadId>").next())
            .map(str::to_string)
            .unwrap_or_else(|| panic!("an initiation reports an UploadId, got {text}"))
    }

    /// `PUT /<bucket>/<key>?partNumber=<n>&uploadId=<id>` carrying `x-amz-copy-source` —
    /// `UploadPartCopy`, answering the part's entity tag.
    async fn part_copied(
        &self,
        key: &str,
        upload_id: &str,
        part_number: u32,
        source: &str,
    ) -> String {
        let (status, body) = self
            .s3(
                "PUT",
                &format!(
                    "/{BUCKET}/{key}?partNumber={part_number}&uploadId={upload_id}\
                     &x-id=UploadPartCopy"
                ),
                &[("x-amz-copy-source", &format!("/{BUCKET}/{source}"))],
                b"",
            )
            .await;
        let text = String::from_utf8_lossy(&body).to_string();
        assert_eq!(
            status, 200,
            "a server-side part copy must be served, got {status}: {text}"
        );
        text.split("<ETag>")
            .nth(1)
            .and_then(|rest| rest.split("</ETag>").next())
            .map(|etag| etag.replace("&quot;", "\""))
            .unwrap_or_else(|| panic!("a part copy reports an ETag, got {text}"))
    }

    /// `POST /<bucket>/<key>?uploadId=<id>` — `CompleteMultipartUpload`, naming `etags` in
    /// part-number order.
    async fn completed(&self, key: &str, upload_id: &str, etags: &[String]) {
        let mut document = String::from("<CompleteMultipartUpload>");
        for (index, etag) in etags.iter().enumerate() {
            document.push_str(&format!(
                "<Part><PartNumber>{}</PartNumber><ETag>{etag}</ETag></Part>",
                index + 1
            ));
        }
        document.push_str("</CompleteMultipartUpload>");
        let (status, body) = self
            .s3(
                "POST",
                &format!("/{BUCKET}/{key}?uploadId={upload_id}"),
                &[],
                document.as_bytes(),
            )
            .await;
        assert_eq!(
            status,
            200,
            "a completion must be served, got {status}: {:?}",
            String::from_utf8_lossy(&body)
        );
    }

    /// Create the state machine `name`, start one execution of it over `key` and report
    /// what that execution ended as, with the Map Run it started.
    async fn ran(&self, case: &str, name: &str, key: &str) -> (Value, Value) {
        let created = self
            .sfn(
                "CreateStateMachine",
                &json!({
                    "name": name,
                    "definition": definition().to_string(),
                    "roleArn": ROLE_ARN,
                }),
            )
            .await;
        let machine = string(&created, "stateMachineArn");
        let started = self
            .sfn(
                "StartExecution",
                &json!({
                    "stateMachineArn": machine,
                    "name": "only",
                    "input": json!({ "bucket": BUCKET, "key": key }).to_string(),
                }),
            )
            .await;
        let execution = string(&started, "executionArn");
        let deadline = Instant::now() + DEADLINE;
        let described = loop {
            let described = self
                .sfn("DescribeExecution", &json!({ "executionArn": execution }))
                .await;
            if described.get("status").and_then(Value::as_str) != Some("RUNNING") {
                break described;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the execution was still RUNNING after the deadline, last seen \
                 as {described:?}"
            );
            tokio::time::sleep(POLL).await;
        };
        let listed = self
            .sfn("ListMapRuns", &json!({ "executionArn": execution }))
            .await;
        let runs = listed
            .get("mapRuns")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            runs.len(),
            1,
            "case {case:?}: expected the one Map Run the state started, got {runs:?}"
        );
        let map_run = string(&runs[0], "mapRunArn");
        let run = self
            .sfn("DescribeMapRun", &json!({ "mapRunArn": map_run }))
            .await;
        (described, run)
    }
}

/// The recorded definition: one DISTRIBUTED `Map` state whose items come from the CSV
/// object its `Parameters` name, each item running as one EXPRESS child workflow
/// execution.
fn definition() -> Value {
    json!({
        "StartAt": "Fan",
        "States": {
            "Fan": {
                "Type": "Map",
                "MaxConcurrency": 4,
                "ItemReader": {
                    "Resource": "arn:aws:states:::s3:getObject",
                    "ReaderConfig": {
                        "InputType": "CSV",
                        "CSVHeaderLocation": "GIVEN",
                        "CSVHeaders": ["a", "b", "c", "d"],
                    },
                    "Parameters": { "Bucket.$": "$.bucket", "Key.$": "$.key" },
                },
                "ItemProcessor": {
                    "ProcessorConfig": { "Mode": "DISTRIBUTED", "ExecutionType": "EXPRESS" },
                    "StartAt": "P",
                    "States": { "P": { "Type": "Pass", "End": true } },
                },
                "End": true,
            },
        },
    })
}

/// The `(total, succeeded, failed)` item counts a described Map Run reports.
fn counts(case: &str, described: &Value) -> (i64, i64, i64) {
    let read = |member: &str| {
        described
            .pointer(&format!("/itemCounts/{member}"))
            .and_then(Value::as_i64)
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected an itemCounts.{member} in {described:?}")
            })
    };
    (read("total"), read("succeeded"), read("failed"))
}

/// A CSV dataset of `rows` data rows, each row four columns — the shape the reader's
/// `CSVHeaders` names.
fn csv_rows(rows: usize) -> Vec<u8> {
    let mut text = String::new();
    for row in 0..rows {
        text.push_str(&format!("{row},b{row},c{row},d{row}\n"));
    }
    text.into_bytes()
}

/// RULE: an in-quota `ItemReader` object is READ — every data row becomes one child
/// workflow execution, the parent execution succeeds and the Map Run counts every row —
/// while an object past the published 10 GB input-file quota is NOT read, so the state
/// fails with `States.ItemReaderFailed` and the Map Run counts nothing at all.
#[tokio::test]
async fn the_input_file_quota_decides_whether_a_dataset_is_read() {
    let chain = Chain::new();
    chain.bucket().await;

    // The in-quota datasets, differing in how many data rows they hold.
    for rows in [1usize, 3, 7] {
        chain
            .object(&format!("inside/{rows}-rows.csv"), &csv_rows(rows))
            .await;
    }
    // And one object assembled PAST the quota out of repeated server-side copies, which is
    // how a client grows an object without carrying its bytes: the parts share the bytes of
    // the one 5 MiB object that really arrived, so the dataset reports more than 10 GB
    // while this process holds 5 MiB.
    chain
        .object("chunk.csv", &b"1,2,3,4\n".repeat(PART_BYTES / 8))
        .await;
    let giant = chain
        .assembled_past("past/giant.csv", "chunk.csv", INPUT_FILE_QUOTA_BYTES + 1)
        .await;
    let reported = chain.content_length(&giant).await;
    assert!(
        reported > INPUT_FILE_QUOTA_BYTES,
        "the assembled object must report more than the {INPUT_FILE_QUOTA_BYTES} bytes an \
         'ItemReader' input file may hold, got {reported}"
    );

    // (case, the key the reader is pointed at, the rows it holds for an in-quota object)
    let rows: [(&str, String, Option<usize>); 4] = [
        ("a one-row CSV", "inside/1-rows.csv".to_string(), Some(1)),
        (
            // The recorded case.
            "the recorded three-row CSV",
            "inside/3-rows.csv".to_string(),
            Some(3),
        ),
        ("a seven-row CSV", "inside/7-rows.csv".to_string(), Some(7)),
        (
            "an object assembled past the input-file quota",
            giant,
            None,
        ),
    ];

    for (index, (case, key, inside)) in rows.into_iter().enumerate() {
        let (described, run) = chain
            .ran(case, &format!("reader-quota-{index}"), &key)
            .await;
        match inside {
            Some(items) => {
                assert_eq!(
                    described.get("status").and_then(Value::as_str),
                    Some("SUCCEEDED"),
                    "case {case:?}: expected the execution to succeed, got {described:?}"
                );
                let items = i64::try_from(items).expect("a row count fits");
                assert_eq!(
                    counts(case, &run),
                    (items, items, 0),
                    "case {case:?}: expected every data row counted as an item the run \
                     succeeded at, got {run:?}"
                );
                assert_eq!(
                    run.get("status").and_then(Value::as_str),
                    Some("SUCCEEDED"),
                    "case {case:?}: expected the Map Run to succeed, got {run:?}"
                );
            }
            None => {
                assert_eq!(
                    (
                        described.get("status").and_then(Value::as_str),
                        described.get("error").and_then(Value::as_str),
                    ),
                    (Some("FAILED"), Some(ITEM_READER_FAILED)),
                    "case {case:?}: expected the state to fail for a file past the quota, got \
                     {described:?}"
                );
                let cause = described
                    .get("cause")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                assert!(
                    cause.contains(BUCKET) && cause.contains(&key),
                    "case {case:?}: expected the cause to name the bucket and key the request \
                     carried, got {cause:?}"
                );
                assert_eq!(
                    counts(case, &run),
                    (0, 0, 0),
                    "case {case:?}: expected a run that read no item at all, got {run:?}"
                );
            }
        }
    }
}
