// SPDX-License-Identifier: CC0-1.0

//! The ANALYSIS of a packet of LENDING DOCUMENTS, driven end to end over the wire
//! (`awsJson1_1`, `POST /` with `X-Amz-Target: Textract.<Operation>`) with the emulator's own
//! Amazon S3 mounted beside textract on one engine.
//!
//! THE RULE UNDER TEST: `StartLendingAnalysis` takes on the Amazon S3 document its
//! `DocumentLocation` names, answers with a `JobId`, and the job it creates settles out of
//! `IN_PROGRESS` into a result `GetLendingAnalysis` reports for that id and no other — ONE
//! `LendingResult` per page of the submission, in page order, each carrying that page's own
//! number "with regard to whole submission", the class the page's own text names (and
//! `UNCLASSIFIED` for a page naming none) with the confidence its text was read with, and the
//! extraction its class calls for: an `ExpenseDocument` for an invoice or a receipt, and
//! otherwise a `LendingDocument` holding the labelled key/value pairs the page really
//! writes. `DocumentMetadata.Pages` is the pages the document holds, and the results are
//! served a page at a time under `MaxResults`/`NextToken`.
//!
//! The table spans what the rule generalises over: how many pages the submission holds (one,
//! two, three), how many DOCUMENTS those pages make up (one document over several pages, and
//! several documents in one packet), which class each page states (a statement, a wage and
//! tax statement, a payslip, an invoice, and a page stating none), which extraction that
//! class calls for, and how the document arrived (a PDF that STATES its characters, and a
//! raster whose characters are RECOGNISED off its pixels). Every page is written or rendered
//! here from known text and stored as a real object, so each assertion is a round trip
//! through real document bytes rather than a comparison against a recorded answer.
//!
//! Every wait is a poll for the CONDITION — a job that has left `IN_PROGRESS` — under a
//! generous deadline, never a wait on how fast the host runs.

use std::time::{Duration, Instant};

use image::ImageFormat;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::document_extraction::{error_code, error_message};
use crate::pdf_documents::pdf_document;
use crate::raster_documents::{encode, render, Paper};
use crate::s3_sourced_documents::{call, emulator, given_bucket, given_object, BUCKET};

/// The sentence Amazon Textract states `InvalidJobIdException` with — taken from the service
/// itself rather than restated here, since it is one sentence for the class and every `Get*`
/// answers with it.
const INVALID_JOB_ID_MESSAGE: &str =
    service_com_amazonaws_textract_textract::state::INVALID_JOB_ID_MESSAGE;

/// The class a page stating no document type is reported as, taken from the service itself.
const UNCLASSIFIED: &str =
    service_com_amazonaws_textract_textract::state::lending::UNCLASSIFIED_PAGE_TYPE;

/// The largest page one `GetLendingAnalysis` read is served, taken from the service itself.
const MAX_RESULTS_PER_PAGE: i64 =
    service_com_amazonaws_textract_textract::state::lending::MAX_RESULTS_PER_PAGE as i64;

/// How long a job is polled for a terminal `JobStatus`. GENEROUS: what is asserted is that
/// the job leaves `IN_PROGRESS` at all, not how quickly it does.
const TERMINAL_DEADLINE: Duration = Duration::from_secs(60);

/// How long one poll waits before asking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// How the row's document arrived.
enum Staged {
    /// A PDF whose pages STATE their own lines.
    Pdf(&'static [&'static [&'static str]]),
    /// One page RENDERED from these lines and stored as a raster, whose characters are
    /// recognised off its pixels.
    Raster(&'static [&'static str], ImageFormat),
}

/// What one page of the submission must be reported as.
struct Expected {
    /// The class the page's own text names.
    page_type: &'static str,
    /// The page's number within the document the packet splits into at it.
    within: i64,
    /// The member of `Extraction` the page's class calls for.
    extraction: &'static str,
}

/// One row: a staged submission, and what each of its pages must be reported as.
struct Row {
    case: &'static str,
    key: &'static str,
    staged: Staged,
    pages: &'static [Expected],
}

/// The paper a rendered page is drawn on: large enough for the recogniser to read the
/// characters back exactly, which is what makes the round trip an assertion about the bytes
/// that were stored.
fn paper() -> Paper {
    Paper {
        scale: 4,
        ..Paper::plain()
    }
}

/// The submissions the rule is asserted over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a one-page bank statement stated by a PDF",
            key: "lending/statement.pdf",
            staged: Staged::Pdf(&[&["BANK STATEMENT", "Account Number: 48213"]]),
            pages: &[Expected {
                page_type: "BANK_STATEMENT",
                within: 1,
                extraction: "LendingDocument",
            }],
        },
        Row {
            case: "one bank statement over two pages",
            key: "lending/statement-two-pages.pdf",
            staged: Staged::Pdf(&[
                &["BANK STATEMENT", "Opening Balance: 40.00"],
                &["BANK STATEMENT", "Closing Balance: 95.00"],
            ]),
            pages: &[
                Expected {
                    page_type: "BANK_STATEMENT",
                    within: 1,
                    extraction: "LendingDocument",
                },
                Expected {
                    page_type: "BANK_STATEMENT",
                    within: 2,
                    extraction: "LendingDocument",
                },
            ],
        },
        Row {
            case: "a packet of three documents of different classes",
            key: "lending/packet.pdf",
            staged: Staged::Pdf(&[
                &["W-2", "Employee Name: A PERSON"],
                &["Earnings Statement", "Gross Pay: 2500.00"],
                &["SIMPARITY LEDGER", "Account Number: 48213"],
            ]),
            pages: &[
                Expected {
                    page_type: "W2",
                    within: 1,
                    extraction: "LendingDocument",
                },
                Expected {
                    page_type: "PAYSLIP",
                    within: 1,
                    extraction: "LendingDocument",
                },
                Expected {
                    page_type: UNCLASSIFIED,
                    within: 1,
                    extraction: "LendingDocument",
                },
            ],
        },
        Row {
            case: "an invoice, whose extraction is an expense document",
            key: "lending/invoice.pdf",
            staged: Staged::Pdf(&[&["INVOICE 7781", "TOTAL: 1250.00"]]),
            pages: &[Expected {
                page_type: "INVOICE",
                within: 1,
                extraction: "ExpenseDocument",
            }],
        },
        Row {
            case: "a bank statement recognised off the pixels of a PNG",
            key: "lending/statement.png",
            staged: Staged::Raster(&["BANK STATEMENT", "Account Number: 48213"], ImageFormat::Png),
            pages: &[Expected {
                page_type: "BANK_STATEMENT",
                within: 1,
                extraction: "LendingDocument",
            }],
        },
    ]
}

/// Stage the row's document in the object store, and hand back the `DocumentLocation` naming
/// it.
async fn given_document(router: &MultiServiceRouter, row: &Row) -> Value {
    match &row.staged {
        Staged::Pdf(pages) => given_object(router, row.key, &pdf_document(pages)).await,
        Staged::Raster(lines, format) => {
            let page = render(lines, paper());
            given_object(router, row.key, &encode(&page, *format)).await;
        }
    }
    json!({ "S3Object": { "Bucket": BUCKET, "Name": row.key } })
}

/// Start a lending analysis over `location` and hand back the `JobId` it answered with.
async fn started(router: &MultiServiceRouter, case: &str, request: &Value) -> String {
    let (status, body) = call(router, "StartLendingAnalysis", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: a start over a readable object must be accepted, got {status} with \
         {body}"
    );
    let job_id = body["JobId"].as_str().unwrap_or_default().to_string();
    assert!(
        !job_id.is_empty(),
        "case {case:?}: the start must issue a JobId, got {body}"
    );
    job_id
}

/// The job `job_id`'s answer once it has left `IN_PROGRESS`.
///
/// Waits for the CONDITION — a terminal `JobStatus` — looking again until it holds or the
/// generous [`TERMINAL_DEADLINE`] passes, so nothing here depends on how fast the host runs.
async fn settled(router: &MultiServiceRouter, case: &str, job_id: &str, request: &Value) -> Value {
    let deadline = Instant::now() + TERMINAL_DEADLINE;
    loop {
        let (status, body) = call(router, "GetLendingAnalysis", request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the job {job_id:?} must be readable, got {status} with {body}"
        );
        if body["JobStatus"].as_str() != Some("IN_PROGRESS") {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: job {job_id:?} never left IN_PROGRESS"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Every result of the settled job `job_id`, collected the way a client collects them: asking
/// for `max_results` at a time where a row asks for paging, and following `NextToken` until
/// the result is exhausted. Answers the results and the first response they came in.
async fn results_of_job(
    router: &MultiServiceRouter,
    case: &str,
    job_id: &str,
    max_results: Option<i64>,
) -> (Vec<Value>, Value) {
    let page_request = |next: &Option<String>| {
        let mut request = json!({ "JobId": job_id });
        if let Some(max_results) = max_results {
            request["MaxResults"] = json!(max_results);
        }
        if let Some(token) = next {
            request["NextToken"] = json!(token);
        }
        request
    };

    let mut collected: Vec<Value> = Vec::new();
    let mut next: Option<String> = None;
    let first = settled(router, case, job_id, &page_request(&next)).await;
    let mut body = first.clone();
    loop {
        assert_eq!(
            body["JobStatus"].as_str(),
            Some("SUCCEEDED"),
            "case {case:?}: a readable document's job must succeed, got {body}"
        );
        collected.extend(
            body["Results"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: the read reported no Results: {body}"))
                .iter()
                .cloned(),
        );
        next = body["NextToken"].as_str().map(ToString::to_string);
        if next.is_none() {
            return (collected, first);
        }
        let (status, answered) = call(router, "GetLendingAnalysis", &page_request(&next)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the next page of job {job_id:?} must be readable, got {status} with \
             {answered}"
        );
        body = answered;
    }
}

/// The one `Prediction` a classification member carries, as (its value, its confidence).
fn prediction(case: &str, member: &str, predictions: &Value) -> (String, f64) {
    let held = predictions
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: {member} is no list: {predictions}"));
    assert_eq!(
        held.len(),
        1,
        "case {case:?}: one {member} prediction is reported, got {predictions}"
    );
    let value = held[0]["Value"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a {member} prediction states no Value: {held:?}"))
        .to_string();
    let confidence = held[0]["Confidence"].as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: a {member} prediction states no Confidence: {held:?}")
    });
    (value, confidence)
}

/// RULE: the analysis of a submission reports one result per page, in page order, each
/// carrying its page number, the class its own text names and the extraction that class calls
/// for.
#[tokio::test]
async fn a_lending_analysis_reports_one_result_for_every_page_of_the_submission() {
    let router = emulator();
    given_bucket(&router).await;

    for row in rows() {
        let case = row.case;
        let location = given_document(&router, &row).await;
        let job_id = started(&router, case, &json!({ "DocumentLocation": location })).await;
        let (results, first) = results_of_job(&router, case, &job_id, None).await;

        let pages = i64::try_from(row.pages.len()).expect("a small page count");
        assert_eq!(
            first["DocumentMetadata"]["Pages"].as_i64(),
            Some(pages),
            "case {case:?}: expected DocumentMetadata.Pages {pages}, got {}",
            first["DocumentMetadata"]
        );
        assert!(
            first["AnalyzeLendingModelVersion"].as_str().is_some(),
            "case {case:?}: the read must state the model version it analysed with, got {first}"
        );
        assert_eq!(
            results.len(),
            row.pages.len(),
            "case {case:?}: expected one result per page ({}), got {}: {results:?}",
            row.pages.len(),
            results.len()
        );

        for (index, expected) in row.pages.iter().enumerate() {
            let result = &results[index];
            let page = i64::try_from(index + 1).expect("a small page count");
            assert_eq!(
                result["Page"].as_i64(),
                Some(page),
                "case {case:?}: expected the result of page {page} at index {index}, got {result}"
            );

            let classification = &result["PageClassification"];
            let (page_type, type_confidence) =
                prediction(case, "PageType", &classification["PageType"]);
            assert_eq!(
                page_type, expected.page_type,
                "case {case:?}: expected page {page} classified as {:?}, got {page_type:?}",
                expected.page_type
            );
            assert!(
                (0.0..=100.0).contains(&type_confidence) && type_confidence > 0.0,
                "case {case:?}: page {page} must state the confidence its text was read with, \
                 got {type_confidence}"
            );
            let (within, _) = prediction(case, "PageNumber", &classification["PageNumber"]);
            assert_eq!(
                within,
                expected.within.to_string(),
                "case {case:?}: expected page {page} to be page {} of its own document, got \
                 {within:?}",
                expected.within
            );

            let extractions = result["Extractions"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: page {page} reports no Extractions"));
            assert_eq!(
                extractions.len(),
                1,
                "case {case:?}: page {page} yields one extraction, got {extractions:?}"
            );
            let extraction = &extractions[0];
            assert!(
                extraction.get(expected.extraction).is_some(),
                "case {case:?}: expected page {page} to carry a {}, got {extraction}",
                expected.extraction
            );
            for other in ["LendingDocument", "ExpenseDocument", "IdentityDocument"]
                .into_iter()
                .filter(|member| *member != expected.extraction)
            {
                assert!(
                    extraction.get(other).is_none(),
                    "case {case:?}: page {page} carries a {}, so it carries no {other}: \
                     {extraction}",
                    expected.extraction
                );
            }
            // An expense page's extraction is the invoice or receipt that page is, numbered
            // by its place in the submission.
            if expected.extraction == "ExpenseDocument" {
                let expense = &extraction["ExpenseDocument"];
                assert_eq!(
                    expense["ExpenseIndex"].as_i64(),
                    Some(page),
                    "case {case:?}: expected the expense document of page {page} to be numbered \
                     {page}, got {expense}"
                );
                let summary = expense["SummaryFields"].as_array();
                assert!(
                    summary.is_some_and(|fields| !fields.is_empty()),
                    "case {case:?}: the labelled lines of page {page} must be reported as \
                     summary fields, got {expense}"
                );
            }
        }
    }
}

/// RULE, the half about what a `LendingDocument` holds: the labelled key/value pairs the page
/// really writes, each stating the text it was read from, where on the page it sits and the
/// confidence it was read with, and nothing for a page that labels nothing.
#[tokio::test]
async fn a_lending_document_holds_the_key_value_pairs_its_page_writes() {
    // (the lines the page states, the key/value pairs it must be read as)
    #[derive(Clone, Copy)]
    struct Fields {
        case: &'static str,
        key: &'static str,
        lines: &'static [&'static str],
        expected: &'static [(&'static str, &'static str)],
    }
    let rows: &[Fields] = &[
        Fields {
            case: "one labelled line",
            key: "lending/fields-one.pdf",
            lines: &["BANK STATEMENT", "Account Number: 48213"],
            expected: &[("Account Number", "48213")],
        },
        Fields {
            case: "several labelled lines",
            key: "lending/fields-many.pdf",
            lines: &[
                "BANK STATEMENT",
                "Account Number: 48213",
                "Opening Balance: 40.00",
                "Closing Balance: 95.00",
            ],
            expected: &[
                ("Account Number", "48213"),
                ("Opening Balance", "40.00"),
                ("Closing Balance", "95.00"),
            ],
        },
        Fields {
            case: "a page that labels nothing",
            key: "lending/fields-none.pdf",
            lines: &["BANK STATEMENT"],
            expected: &[],
        },
    ];

    let router = emulator();
    given_bucket(&router).await;

    for row in rows {
        let Fields {
            case,
            key,
            lines,
            expected,
        } = *row;
        given_object(&router, key, &pdf_document(&[lines])).await;
        let location = json!({ "S3Object": { "Bucket": BUCKET, "Name": key } });
        let job_id = started(&router, case, &json!({ "DocumentLocation": location })).await;
        let (results, _) = results_of_job(&router, case, &job_id, None).await;
        assert_eq!(
            results.len(),
            1,
            "case {case:?}: one page is one result, got {results:?}"
        );

        let document = &results[0]["Extractions"][0]["LendingDocument"];
        let fields = document["LendingFields"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: the lending document holds no fields list: {document}"));
        let read: Vec<(String, String)> = fields
            .iter()
            .map(|field| {
                (
                    field["KeyDetection"]["Text"].as_str().unwrap_or_default().to_string(),
                    field["ValueDetections"][0]["Text"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                )
            })
            .collect();
        let wanted: Vec<(String, String)> = expected
            .iter()
            .map(|(label, value)| ((*label).to_string(), (*value).to_string()))
            .collect();
        assert_eq!(
            read, wanted,
            "case {case:?}: expected the fields {wanted:?}, got {read:?}"
        );

        for field in fields {
            assert_eq!(
                field["Type"].as_str(),
                Some("BANK_STATEMENT"),
                "case {case:?}: a field states the type of the document it was read from, got \
                 {field}"
            );
            for half in [&field["KeyDetection"], &field["ValueDetections"][0]] {
                assert!(
                    half["Geometry"]["BoundingBox"].is_object(),
                    "case {case:?}: a detection states where on the page it was read, got {half}"
                );
                let confidence = half["Confidence"].as_f64();
                assert!(
                    confidence.is_some_and(|score| (0.0..=100.0).contains(&score) && score > 0.0),
                    "case {case:?}: a detection states the confidence it was read with, got \
                     {half}"
                );
            }
        }
        // No signature is detected on any page, so the page reports none rather than one
        // nothing measured.
        assert_eq!(
            document["SignatureDetections"].as_array().map(Vec::len),
            Some(0),
            "case {case:?}: expected no signature detection, got {document}"
        );
    }
}

/// RULE: the results are served a page at a time — a read collects the same results in one
/// page as over several, a `MaxResults` above the documented ceiling is served rather than
/// refused, and a cursor this job never issued is refused.
#[tokio::test]
async fn the_results_of_one_job_are_served_a_page_at_a_time() {
    let case = "a packet of three pages";
    let router = emulator();
    given_bucket(&router).await;
    let key = "lending/paged.pdf";
    given_object(
        &router,
        key,
        &pdf_document(&[
            &["BANK STATEMENT", "Account Number: 48213"],
            &["BANK STATEMENT", "Opening Balance: 40.00"],
            &["BANK STATEMENT", "Closing Balance: 95.00"],
        ]),
    )
    .await;
    let location = json!({ "S3Object": { "Bucket": BUCKET, "Name": key } });
    let job_id = started(&router, case, &json!({ "DocumentLocation": location })).await;

    // The rows differ along the page size asked for: none at all, one result at a time, every
    // result at once, and more than the service serves in one page.
    let (whole, _) = results_of_job(&router, case, &job_id, None).await;
    for max_results in [None, Some(1), Some(3), Some(MAX_RESULTS_PER_PAGE + 1)] {
        let (collected, _) = results_of_job(&router, case, &job_id, max_results).await;
        assert_eq!(
            collected, whole,
            "case {case:?}: MaxResults {max_results:?} must collect the same results, got \
             {collected:?}"
        );
    }

    // A cursor minted for another job names nothing in this one.
    let other_key = "lending/paged-other.pdf";
    given_object(
        &router,
        other_key,
        &pdf_document(&[&["BANK STATEMENT", "Account Number: 7781"], &["BANK STATEMENT"]]),
    )
    .await;
    let other = started(
        &router,
        case,
        &json!({ "DocumentLocation": { "S3Object": { "Bucket": BUCKET, "Name": other_key } } }),
    )
    .await;
    let page = settled(
        &router,
        case,
        &other,
        &json!({ "JobId": &other, "MaxResults": 1 }),
    )
    .await;
    let token = page["NextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a truncated read must answer a NextToken: {page}"))
        .to_string();
    let (status, body) = call(
        &router,
        "GetLendingAnalysis",
        &json!({ "JobId": &job_id, "NextToken": token }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: a cursor of another job must be refused, got {status} with {body}"
    );
    assert_eq!(
        error_code(&body),
        "InvalidParameterException",
        "case {case:?}: expected InvalidParameterException, got {body}"
    );
}

/// RULE: a `JobId` this operation never issued is the modelled `InvalidJobIdException`,
/// whether no job carries it or the job it names was started by another operation.
#[tokio::test]
async fn only_a_lending_job_is_read_by_this_operation() {
    let router = emulator();
    given_bucket(&router).await;
    let key = "lending/other-kind.png";
    let page = render(&["SIMPARITY LEDGER", "Account Number: 48213"], paper());
    given_object(&router, key, &encode(&page, ImageFormat::Png)).await;
    let location = json!({ "S3Object": { "Bucket": BUCKET, "Name": key } });

    let detection = call(
        &router,
        "StartDocumentTextDetection",
        &json!({ "DocumentLocation": location }),
    )
    .await
    .1["JobId"]
        .as_str()
        .expect("the text-detection start answers a JobId")
        .to_string();

    // (the case, the JobId read)
    let rows: Vec<(&str, String)> = vec![
        ("a JobId no start ever issued", "0".repeat(64)),
        ("the JobId of a text-detection job", detection),
    ];
    for (case, job_id) in rows {
        let (status, body) = call(&router, "GetLendingAnalysis", &json!({ "JobId": job_id })).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the read to be refused, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidJobIdException",
            "case {case:?}: expected InvalidJobIdException, got {body}"
        );
        assert_eq!(
            error_message(&body),
            INVALID_JOB_ID_MESSAGE,
            "case {case:?}: expected the message {INVALID_JOB_ID_MESSAGE:?}, got {:?}",
            error_message(&body)
        );
    }
}
