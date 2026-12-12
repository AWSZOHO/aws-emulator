// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of the ONE page-assembly rule every paginated listing of this
//! service follows.
//!
//! RULE. A paginated listing serves the records that follow the cursor its `nextToken`
//! carries, cut to the page size the request asked for — or, where it asked for none, to the
//! largest page that listing serves — and hands back a `nextToken` only while a record is
//! left after the page, so the last page of a walk carries none; a `nextToken` the service
//! did not issue is refused with the modelled `ValidationException` (HTTP 400) naming
//! `nextToken` and the listing whose tokens it resumes from, and no page.
//!
//! The rows of each suite are the FIVE listings this service serves
//! (`ListBlueprints`, `ListDataAutomationProjects`, `ListDataAutomationLibraries`,
//! `ListDataAutomationLibraryIngestionJobs`, `ListDataAutomationLibraryEntities`), crossed
//! with the page sizes a walk can ask for and the forms an unissued token can take — so the
//! rule is asserted where it holds rather than for one listing. Every case drives the real
//! `restJson1` wire path (`MultiServiceRouter::dispatch`), exactly as an AWS SDK
//! `bedrock-data-automation` client would.
//!
//! Nothing here waits for a length of time: the one collection an ingestion has to fill is
//! polled for the CONDITION that it holds what was ingested.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_bedrockdataautomation_amazonbedrockkeystonebuildtimeservice::state;
use service_com_amazonaws_bedrockdataautomation_amazonbedrockkeystonebuildtimeservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{encode_label, error_code, string_at};

/// The region every case signs for.
const REGION: &str = "us-east-1";

/// How many records each listing is given before it is walked. Three is the smallest count
/// that distinguishes a page size below, at and above the collection.
const STORED: usize = 3;

/// How long a case waits for the condition it polls for. An ingestion's completion falls due
/// a span after the submission, and this budget is deliberately far wider than that span, so
/// a loaded host only makes the loop go round more often.
const POLL_DEADLINE: Duration = Duration::from_secs(120);

/// How long the poll loop parks between looks. The runtime this workspace enables carries no
/// timer, so the test thread parks rather than awaiting a timer.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// A SigV4 `Authorization` header for this service's signing name (`bedrock`, per
/// `OPERATIONS.md`).
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTKEY/20240101/{REGION}/bedrock/aws4_request, \
         SignedHeaders=host, Signature=0123456789abcdef"
    )
}

fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// Dispatch one request and return its status and decoded JSON body.
async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "bedrock-data-automation.amazonaws.com")
        .header("content-type", "application/json")
        .header("authorization", authorization())
        .body(Bytes::from(
            serde_json::to_vec(body).expect("serializable body"),
        ))
        .expect("a valid test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let decoded = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, decoded)
}

/// One of this service's paginated listings, as a case drives it: the operation whose tokens
/// it issues, the collection path it is bound to, the output member its page lands in, and
/// how one item of that page names the record it reports.
struct Listing {
    operation: &'static str,
    uri: String,
    items: &'static str,
    id_of: fn(&Value, &str) -> String,
}

impl Listing {
    /// Ask this listing for one page.
    async fn page(&self, router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
        call(router, "POST", &self.uri, body).await
    }

    /// The ids one page carries, in the order the page served them.
    fn ids(&self, page: &Value, case: &str) -> Vec<String> {
        page.get(self.items)
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: no {} in {page:?}", self.items))
            .iter()
            .map(|item| (self.id_of)(item, case))
            .collect()
    }
}

/// `CreateBlueprint`, per its modelled `@http` `{method: PUT, uri: /blueprints/, code: 201}`.
async fn create_blueprint(router: &MultiServiceRouter, name: &str) {
    let (status, payload) = call(
        router,
        "PUT",
        "/blueprints/",
        &json!({
            "blueprintName": name,
            "type": "DOCUMENT",
            "schema": r#"{"class":"invoice"}"#,
        }),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {name:?}: expected CreateBlueprint 201, got {status} with {payload:?}"
    );
}

/// `CreateDataAutomationProject`, per its modelled `@http`
/// `{method: PUT, uri: /data-automation-projects/, code: 201}`.
async fn create_project(router: &MultiServiceRouter, name: &str) {
    let (status, payload) = call(
        router,
        "PUT",
        "/data-automation-projects/",
        &json!({ "projectName": name, "standardOutputConfiguration": {} }),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {name:?}: expected CreateDataAutomationProject 201, got {status} with {payload:?}"
    );
}

/// `CreateDataAutomationLibrary`, per its modelled `@http`
/// `{method: PUT, uri: /data-automation-libraries/, code: 201}`. Returns the ARN.
async fn create_library(router: &MultiServiceRouter, name: &str) -> String {
    let (status, payload) = call(
        router,
        "PUT",
        "/data-automation-libraries/",
        &json!({ "libraryName": name }),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {name:?}: expected CreateDataAutomationLibrary 201, got {status} with {payload:?}"
    );
    string_at(&payload, "libraryArn", name)
}

/// The ingestion-job collection path of one library.
fn jobs_uri(library_arn: &str) -> String {
    format!(
        "/data-automation-libraries/{}/library-ingestion-jobs/",
        encode_label(library_arn)
    )
}

/// The entity collection path of one (library, entity type) pair.
fn entities_uri(library_arn: &str, entity_type: &str) -> String {
    format!(
        "/data-automation-libraries/{}/entityType/{}/entities/",
        encode_label(library_arn),
        encode_label(entity_type)
    )
}

/// One upsert submission carrying the vocabulary entities the case names.
fn upsert_submission(entity_ids: &[&str]) -> Value {
    let entries: Vec<Value> = entity_ids
        .iter()
        .map(|entity_id| {
            json!({ "vocabulary": {
                "entityId": entity_id,
                "language": "EN",
                "phrases": [{ "text": "mockingbird" }],
            }})
        })
        .collect();
    json!({
        "entityType": "VOCABULARY",
        "operationType": "UPSERT",
        "inputConfiguration": { "inlinePayload": { "upsertEntitiesInfo": entries } },
        "outputConfiguration": { "s3Uri": "s3://bda-ingestion/output/" },
    })
}

/// `InvokeDataAutomationLibraryIngestionJob` for a submission that must be accepted.
async fn submit(router: &MultiServiceRouter, library_arn: &str, case: &str, body: &Value) {
    let (status, payload) = call(router, "PUT", &jobs_uri(library_arn), body).await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected InvokeDataAutomationLibraryIngestionJob 201, got {status} with \
         {payload:?}"
    );
}

/// Every listing of this service, each given [`STORED`] records to page over.
///
/// The ingestion-job and entity listings are scoped to a library, so each gets its own: the
/// jobs listing a library carrying one submission per record, the entity listing a library
/// whose single submission describes them all.
async fn listings(router: &MultiServiceRouter) -> Vec<Listing> {
    for index in 0..STORED {
        create_blueprint(router, &format!("page-blueprint-{index}")).await;
        create_project(router, &format!("page-project-{index}")).await;
        create_library(router, &format!("page-library-{index}")).await;
    }
    let jobs_library = create_library(router, "page-jobs-library").await;
    for index in 0..STORED {
        let entity_id = format!("job-entity-{index}");
        submit(
            router,
            &jobs_library,
            "the jobs listing's fixture",
            &upsert_submission(&[entity_id.as_str()]),
        )
        .await;
    }
    let entities_library = create_library(router, "page-entities-library").await;
    submit(
        router,
        &entities_library,
        "the entity listing's fixture",
        &upsert_submission(&["page-entity-0", "page-entity-1", "page-entity-2"]),
    )
    .await;

    let entities = Listing {
        operation: "ListDataAutomationLibraryEntities",
        uri: entities_uri(&entities_library, "VOCABULARY"),
        items: "entities",
        id_of: |item, case| {
            let summary = item
                .get("vocabulary")
                .unwrap_or_else(|| panic!("case {case:?}: no vocabulary summary in {item:?}"));
            string_at(summary, "entityId", case)
        },
    };
    // An ingestion's completion falls due a span after the submission, so the entity
    // collection is polled for the condition that it holds what was ingested.
    let started = Instant::now();
    loop {
        let answer = entities.page(router, &json!({})).await;
        if answer.0 == 200 && entities.ids(&answer.1, "the entity fixture").len() == STORED {
            break;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "the entity fixture never held {STORED} entities; last answer was {answer:?}"
        );
        // The runtime this workspace enables carries no timer, so the test thread parks
        // between looks; a test may wait for a due instant, a handler may not.
        std::thread::sleep(POLL_INTERVAL);
    }

    vec![
        Listing {
            operation: "ListBlueprints",
            uri: "/blueprints/".to_string(),
            items: "blueprints",
            id_of: |item, case| string_at(item, "blueprintArn", case),
        },
        Listing {
            operation: "ListDataAutomationProjects",
            uri: "/data-automation-projects/".to_string(),
            items: "projects",
            id_of: |item, case| string_at(item, "projectArn", case),
        },
        Listing {
            operation: "ListDataAutomationLibraries",
            uri: "/data-automation-libraries/".to_string(),
            items: "libraries",
            id_of: |item, case| string_at(item, "libraryArn", case),
        },
        Listing {
            operation: "ListDataAutomationLibraryIngestionJobs",
            uri: jobs_uri(&jobs_library),
            items: "jobs",
            id_of: |item, case| string_at(item, "jobArn", case),
        },
        entities,
    ]
}

/// RULE: every listing cuts its page to the size the request asked for — or, absent one, to
/// the largest page it serves — and hands back a token only while a record is left after the
/// page, so walking the pages of any listing serves its whole collection once, in its order,
/// whatever page size is asked for, and the page that completes the walk carries no token.
#[tokio::test]
async fn every_listing_assembles_its_pages_by_the_one_shared_rule() {
    let router = emulator();
    let listings = listings(&router).await;

    for listing in &listings {
        // The unpaged listing is the order and the membership every walk must reproduce.
        let whole_case = format!("{} unpaged", listing.operation);
        let (status, whole) = listing.page(&router, &json!({})).await;
        assert_eq!(
            status, 200,
            "case {whole_case:?}: expected 200, got {status} with {whole:?}"
        );
        let expected = listing.ids(&whole, &whole_case);
        // Each listing was given at least [`STORED`] records; the store-wide library listing
        // also sees the libraries the two scoped listings are of, which is why the page sizes
        // below are taken from the collection this listing actually serves.
        assert!(
            expected.len() >= STORED,
            "case {whole_case:?}: expected at least the {STORED} stored records, got {whole:?}"
        );
        let count = expected.len() as i32;
        assert!(
            whole.get("nextToken").is_none(),
            "case {whole_case:?}: a page that completes a listing carries no token, got \
             {whole:?}"
        );

        // The rows differ along the page size asked for: one at a time, a size that does not
        // divide the collection, exactly the collection, more than it, and none at all.
        let sizes: [(&str, Option<i32>); 5] = [
            ("one at a time", Some(1)),
            ("a size that does not divide the collection", Some(2)),
            ("exactly the collection", Some(count)),
            ("more than the collection", Some(count + 1)),
            ("no page size at all", None),
        ];
        for (row, max_results) in sizes {
            let case = format!("{} {row}", listing.operation);
            let mut walked: Vec<String> = Vec::new();
            let mut token: Option<String> = None;
            let mut pages = 0usize;
            loop {
                let mut body = json!({});
                if let Some(size) = max_results {
                    body["maxResults"] = json!(size);
                }
                if let Some(cursor) = &token {
                    body["nextToken"] = json!(cursor);
                }
                let (status, page) = listing.page(&router, &body).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected 200, got {status} with {page:?}"
                );
                let served = listing.ids(&page, &case);
                if let Some(size) = max_results {
                    assert!(
                        served.len() <= size as usize,
                        "case {case:?}: a page must carry at most {size} record(s), got {} in \
                         {page:?}",
                        served.len()
                    );
                }
                walked.extend(served);
                pages += 1;
                token = page
                    .get("nextToken")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                match &token {
                    // A token means a record is left after this page.
                    Some(_) => assert!(
                        walked.len() < expected.len(),
                        "case {case:?}: a token was handed back after {} of {} record(s)",
                        walked.len(),
                        expected.len()
                    ),
                    None => break,
                }
                assert!(
                    pages <= expected.len(),
                    "case {case:?}: the walk served {pages} page(s) for {} record(s) and is \
                     still handing back a token",
                    expected.len()
                );
            }
            assert_eq!(
                walked, expected,
                "case {case:?}: expected every stored record once, in the listing's order, got \
                 {walked:?}"
            );
        }
    }
}

/// RULE: a listing resumes only from a `nextToken` the service itself issued, so one it did
/// not mint is refused with the modelled `ValidationException` (HTTP 400), the service's
/// sentence for an unissued token and a `fieldList` naming `nextToken` and the listing whose
/// tokens it resumes from — and no page.
#[tokio::test]
async fn every_listing_refuses_a_next_token_it_did_not_issue() {
    let router = emulator();
    let listings = listings(&router).await;

    // The rows differ along the FORM of the token: not base64 at all, base64 of bytes that
    // are not a cursor, and base64 of a cursor whose ARN field is empty.
    let tokens: [(&str, &str); 3] = [
        ("not base64", "not-a-token-this-service-issued"),
        ("base64 of something that is not a cursor", "aGVsbG8="),
        ("a cursor with no ARN", "MTIzOjQ1Njo="),
    ];
    for listing in &listings {
        for (row, token) in tokens {
            let case = format!("{} with {row}", listing.operation);
            let (status, payload) = listing
                .page(&router, &json!({ "nextToken": token }))
                .await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected the modelled refusal, got {status} with {payload:?}"
            );
            assert_eq!(
                error_code(&payload),
                "ValidationException",
                "case {case:?}: wrong error code in {payload:?}"
            );
            assert_eq!(
                payload.get("message").and_then(Value::as_str),
                Some(state::UNISSUED_NEXT_TOKEN_MESSAGE),
                "case {case:?}: expected the service's sentence for an unissued token, got \
                 {payload:?}"
            );
            assert_eq!(
                payload.get("fieldList"),
                Some(&json!([{
                    "name": state::NEXT_TOKEN_FIELD,
                    "message": format!(
                        "must be a nextToken returned by a previous {} call",
                        listing.operation
                    ),
                }])),
                "case {case:?}: expected the refusal to name nextToken and this listing, got \
                 {payload:?}"
            );
            assert!(
                payload.get(listing.items).is_none(),
                "case {case:?}: a refusal must not carry a page, got {payload:?}"
            );
        }
    }
}
