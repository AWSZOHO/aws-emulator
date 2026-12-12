// SPDX-License-Identifier: CC0-1.0

//! The WIRE FORM of what every reader answers once the resource it resolves has been
//! reclaimed by its own `Delete*`.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — and reads the response
//! off the router RAW, so the status line, the `x-amzn-errortype` header a restJson1 client
//! resolves the error shape from, the media type and the body bytes are each asserted as a
//! signed AWS SDK request observes them.
//!
//! The rule under test: a `Delete*` reclaims the record it names, so the FIRST later call
//! that resolves that id — whatever the operation reports on success, a document or a stored
//! file's bytes — answers the modelled `ResourceNotFoundException`: HTTP 404, the
//! `x-amzn-errortype` header naming that shape, an `application/json` error document, and
//! the sentence this service states for that kind of resource. A reclaimed id and an id no
//! create ever handed out are indistinguishable, down to that sentence. Because the refusal
//! is owed at the first look, a client's delete-then-wait-for-404 loop terminates on its
//! first attempt instead of running to its cap.
//!
//! The rows differ along what the rule generalises over: the kind of resource reclaimed
//! (a run cache, a run group, a workflow, a reference genome), whether the reader reports a
//! document or an `@httpPayload` blob, and which of a reference's modelled files and parts
//! the data read asks for.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::private_workflow_runs::{
    call, created_id, emulator, workflow_for_runs, REGION as CONTROL_REGION,
};
use crate::reference_imports::{
    create_store, emulator_with_bucket, settled_job, stage, start_import, BUCKET, ROLE_ARN,
};
use crate::run_output_objects::REGION as STORAGE_REGION;

/// The error shape every reader below answers with, and the value its `x-amzn-errortype`
/// header carries.
/// Source: `smithy_query(query="operation",operation="GetRunCache,GetReferenceMetadata,
/// GetReference")` — each models `ResourceNotFoundException` with `httpError` 404.
const NOT_FOUND_SHAPE: &str = "ResourceNotFoundException";

/// The status the model binds to that shape.
const NOT_FOUND_STATUS: u16 = 404;

/// The media type a restJson1 error document is carried with, whatever media type the
/// operation's SUCCESS uses.
const ERROR_MEDIA_TYPE: &str = "application/json";

/// An S3 location satisfying the modelled `S3UriForBucketOrObject` pattern.
const CACHE_LOCATION: &str = "s3://omics-reclaimed-reads/cache/";

/// The object key the genome of the reference rows is staged at, inside the bucket the
/// reference-import harness owns.
const GENOME_KEY: &str = "genomes/reclaimed.fasta";

/// The FASTA staged there: the bytes the reference's `SOURCE` file holds, and the text that
/// must NOT come back once the reference is reclaimed.
const GENOME: &str = ">chr1\nACGTACGTAC\nACGTACGTAC\n";

/// The bases of that genome: what a data read of the reclaimed reference must not serve.
const GENOME_BASES: &str = "ACGTACGTAC";

/// An id admissible for every numeric id resolved below (`^[0-9]+$`) that no create in this
/// emulator hands out, at the published width of the control-plane ids (1..18).
const UNHELD_CONTROL_ID: &str = "999999999999999999";

/// The same, at the published width of the modelled `ReferenceId` (10..36).
const UNHELD_REFERENCE_ID: &str = "999999999999999999999999999999999999";

/// What one request answered on the wire, before anything is parsed out of it.
struct Answer {
    status: u16,
    error_type: Option<String>,
    media_type: Option<String>,
    body: Vec<u8>,
}

impl Answer {
    /// The body as a document, or `Value::Null` when it is not one — which is how a
    /// stored file's bytes read.
    fn document(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    /// The body as text, for a failure report that has to show whatever came back.
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    /// The error shape the header named, with any namespace qualifier dropped the way a
    /// restJson1 client resolves it.
    fn shape(&self) -> String {
        self.error_type
            .as_deref()
            .unwrap_or("<no x-amzn-errortype header>")
            .rsplit('#')
            .next()
            .unwrap_or("<no x-amzn-errortype header>")
            .to_string()
    }
}

/// Dispatch one signed request against `router` and read the response off it raw.
async fn wire(router: &MultiServiceRouter, region: &str, method: &str, uri: &str) -> Answer {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("omics.{region}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDOMICSTEST/20260101/{region}/omics/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        )
        .body(bytes::Bytes::new())
        .expect("a well-formed test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let header = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
    };
    let error_type = header("x-amzn-errortype");
    let media_type = header("content-type");
    Answer {
        status,
        error_type,
        media_type,
        body: response.into_body().to_vec(),
    }
}

/// Assert `answer` is the modelled refusal of a resource the registry no longer holds, in
/// the form a restJson1 client reads it: the modelled status, the header it resolves the
/// shape from, a JSON error document rather than whatever the success carries, and the
/// sentence this service states for that kind of resource.
fn assert_reclaimed(case: &str, reader: &str, answer: &Answer, sentence: &str) {
    assert_eq!(
        answer.status,
        NOT_FOUND_STATUS,
        "case {case:?}: expected {NOT_FOUND_STATUS} from {reader} for a reclaimed resource, \
         got {} with body {:?}",
        answer.status,
        answer.text()
    );
    assert_eq!(
        answer.shape(),
        NOT_FOUND_SHAPE,
        "case {case:?}: expected {reader} to name {NOT_FOUND_SHAPE} in x-amzn-errortype, got \
         {:?}",
        answer.error_type
    );
    assert_eq!(
        answer.media_type.as_deref(),
        Some(ERROR_MEDIA_TYPE),
        "case {case:?}: expected {reader} to answer an {ERROR_MEDIA_TYPE} error document, got \
         {:?}",
        answer.media_type
    );
    let document = answer.document();
    assert_eq!(
        document.get("message").and_then(Value::as_str),
        Some(sentence),
        "case {case:?}: expected {reader} to answer {sentence:?}, got {:?}",
        answer.text()
    );
}

/// The sentence this service states for a run cache it does not hold. Fixed text with the id
/// the REQUEST carried as its only variable part.
fn run_cache_sentence(id: &str) -> String {
    format!("Run Cache {id} was not found")
}

/// The sentence for a run group it does not hold.
fn run_group_sentence(id: &str) -> String {
    format!("Run group {id} not found")
}

/// The sentence for a workflow it does not hold.
fn workflow_sentence(id: &str) -> String {
    format!("Workflow {id} not found")
}

/// The sentence for a reference it does not hold: the WHOLE message is fixed text, naming no
/// part of the request.
const REFERENCE_SENTENCE: &str = "The specified reference does not exist.";

/// One control-plane row: a reclaimable resource, the reader that resolves it, and how the
/// service words its absence.
struct ControlRow {
    case: &'static str,
    /// The id of the created resource.
    id: String,
    /// `DELETE` path of the resource.
    delete: String,
    /// The method the reader is addressed with.
    method: &'static str,
    /// The reader's operation name, for the failure report.
    operation: &'static str,
    /// The path the reader is addressed at.
    path: String,
    /// What the service answers for an id of this kind it does not hold.
    sentence: String,
    /// The same reader addressed with an id no create handed out, and the sentence it must
    /// answer with — so a reclaimed id and one that never was are indistinguishable.
    unheld: (String, String),
}

#[tokio::test]
async fn every_control_plane_reader_of_a_reclaimed_resource_answers_the_modelled_404_document() {
    let router = emulator();

    // One row per kind of reclaimable control-plane resource this service holds, so the rule
    // is asserted across the resource families and not over one record.
    let (status, body) = call(
        &router,
        "POST",
        "/runCache",
        Some(&json!({ "requestId": "reclaimed", "cacheS3Location": CACHE_LOCATION })),
    )
    .await;
    let cache = created_id("a run cache", status, &body);
    let (status, body) = call(
        &router,
        "POST",
        "/runGroup",
        Some(&json!({ "requestId": "reclaimed", "name": "autumn cohort", "maxCpus": 8 })),
    )
    .await;
    let group = created_id("a run group", status, &body);
    let workflow = workflow_for_runs(&router, "reclaimed").await;

    let rows = vec![
        ControlRow {
            case: "a run cache",
            id: cache.clone(),
            delete: format!("/runCache/{cache}"),
            method: "GET",
            operation: "GetRunCache",
            path: format!("/runCache/{cache}"),
            sentence: run_cache_sentence(&cache),
            unheld: (
                format!("/runCache/{UNHELD_CONTROL_ID}"),
                run_cache_sentence(UNHELD_CONTROL_ID),
            ),
        },
        ControlRow {
            case: "a run group",
            id: group.clone(),
            delete: format!("/runGroup/{group}"),
            method: "GET",
            operation: "GetRunGroup",
            path: format!("/runGroup/{group}"),
            sentence: run_group_sentence(&group),
            unheld: (
                format!("/runGroup/{UNHELD_CONTROL_ID}"),
                run_group_sentence(UNHELD_CONTROL_ID),
            ),
        },
        ControlRow {
            case: "a workflow",
            id: workflow.clone(),
            delete: format!("/workflow/{workflow}"),
            method: "GET",
            operation: "GetWorkflow",
            path: format!("/workflow/{workflow}"),
            sentence: workflow_sentence(&workflow),
            unheld: (
                format!("/workflow/{UNHELD_CONTROL_ID}"),
                workflow_sentence(UNHELD_CONTROL_ID),
            ),
        },
    ];

    for row in &rows {
        // The resource is there first, so the 404 below is about the delete and not about a
        // create that stored nothing.
        let before = wire(&router, CONTROL_REGION, row.method, &row.path).await;
        assert_eq!(
            before.status,
            200,
            "case {:?}: expected 200 from {} before the delete, got {} with body {:?}",
            row.case,
            row.operation,
            before.status,
            before.text()
        );
        assert_eq!(
            before.document().get("id").and_then(Value::as_str),
            Some(row.id.as_str()),
            "case {:?}: expected {} to report the created id, got {:?}",
            row.case,
            row.operation,
            before.text()
        );

        let (status, body) = call(&router, "DELETE", &row.delete, None).await;
        assert!(
            (200..300).contains(&status),
            "case {:?}: expected the delete to succeed, got {status} with {body:?}",
            row.case
        );

        // The FIRST look after the delete already answers the refusal: no poll, no wait.
        let after = wire(&router, CONTROL_REGION, row.method, &row.path).await;
        assert_reclaimed(row.case, row.operation, &after, &row.sentence);

        // An id no create ever handed out answers the identical document, so a reclaimed
        // record is gone rather than merely marked.
        let (path, sentence) = &row.unheld;
        let never = wire(&router, CONTROL_REGION, row.method, path).await;
        assert_reclaimed(row.case, row.operation, &never, sentence);
        assert_eq!(
            never.shape(),
            after.shape(),
            "case {:?}: a reclaimed id and one that never was must answer the same shape",
            row.case
        );
    }
}

#[tokio::test]
async fn a_reclaimed_reference_serves_the_refusal_document_instead_of_its_file_bytes() {
    // A reference exists only because an import put it there, so this case drives the import
    // through the harness `reference_imports` owns: the object store that holds the genome is
    // mounted beside this service on ONE engine, and the job's terminal status — owed to the
    // CLOCK — is polled for rather than waited out.
    let emulator = emulator_with_bucket().await;
    stage(&emulator, GENOME_KEY, GENOME.as_bytes()).await;
    let store = create_store(&emulator, "the reclaimed store").await;
    let (status, body) = start_import(
        &emulator,
        &store,
        &json!({
            "roleArn": ROLE_ARN,
            "sources": [{
                "sourceFile": format!("s3://{BUCKET}/{GENOME_KEY}"),
                "name": "ref-reclaimed",
            }],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected 200 from StartReferenceImportJob, got {body:?}"
    );
    let job = body
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the start reported no job id, got {body:?}"))
        .to_string();
    let settled = settled_job(&emulator, &store, &job, "the reclaimed genome").await;
    assert_eq!(
        settled.get("status").and_then(Value::as_str),
        Some("COMPLETED"),
        "expected the staged genome to import, got {settled:?}"
    );
    let reference = settled
        .get("sources")
        .and_then(Value::as_array)
        .and_then(|sources| sources.first())
        .and_then(|source| source.get("referenceId"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the completed job named no reference, got {settled:?}"))
        .to_string();

    // The data read of the reference's own source file: the address that serves the genome's
    // bytes while the reference is there, and the one cause 4 of the report found still
    // serving them afterwards.
    let source_path =
        format!("/referencestore/{store}/reference/{reference}?partNumber=1&file=SOURCE");

    // The rows: every implemented reader of the pair, so the rule covers the operation that
    // reports a DOCUMENT and the one whose success is the stored file's own bytes, over each
    // modelled `ReferenceFile` the imported genome holds.
    // Source: `smithy_query(query="shape",shape="ReferenceFile")` -> SOURCE | INDEX.
    let readers: Vec<(&str, String)> = vec![
        (
            "GetReferenceMetadata",
            format!("/referencestore/{store}/reference/{reference}/metadata"),
        ),
        (
            "GetReference, the default file",
            format!("/referencestore/{store}/reference/{reference}?partNumber=1"),
        ),
        ("GetReference, file=SOURCE", source_path.clone()),
        (
            "GetReference, file=INDEX",
            format!("/referencestore/{store}/reference/{reference}?partNumber=1&file=INDEX"),
        ),
    ];

    // Every one of those addresses SERVES while the reference is there, so each refusal below
    // is the delete's doing and not an address that answered nothing to begin with.
    for (operation, path) in &readers {
        let before = wire(emulator.router(), STORAGE_REGION, "GET", path).await;
        assert_eq!(
            before.status,
            200,
            "case {operation:?}: expected 200 before the delete, got {} with body {:?}",
            before.status,
            before.text()
        );
    }
    // And the data read of the source file serves the staged genome itself: the bytes cause 4
    // of the report found still coming back after the delete.
    let before = wire(emulator.router(), STORAGE_REGION, "GET", &source_path).await;
    assert_eq!(
        before.text(),
        GENOME,
        "expected GetReference to serve the staged genome before the delete, got {:?}",
        before.text()
    );

    let (status, body) = emulator
        .call(
            "DELETE",
            &format!("/referencestore/{store}/reference/{reference}"),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "expected 200 from DeleteReference, got {body:?}"
    );

    for (operation, path) in &readers {
        let answer = wire(emulator.router(), STORAGE_REGION, "GET", path).await;
        assert_reclaimed("a reclaimed reference", operation, &answer, REFERENCE_SENTENCE);
        // The refusal document is what comes back, not the bytes of a genome the caller has
        // deleted.
        assert!(
            !answer.text().contains(GENOME_BASES),
            "case \"a reclaimed reference\": {operation} must not serve the reclaimed genome's \
             bytes, got {:?}",
            answer.text()
        );
    }

    // An id the registry never held answers the identical document under the same store.
    for (operation, path) in [
        (
            "GetReferenceMetadata",
            format!("/referencestore/{store}/reference/{UNHELD_REFERENCE_ID}/metadata"),
        ),
        (
            "GetReference",
            format!("/referencestore/{store}/reference/{UNHELD_REFERENCE_ID}?partNumber=1"),
        ),
    ] {
        let answer = wire(emulator.router(), STORAGE_REGION, "GET", &path).await;
        assert_reclaimed(
            "an id no import ever produced",
            operation,
            &answer,
            REFERENCE_SENTENCE,
        );
    }
}
