// SPDX-License-Identifier: CC0-1.0

//! ONE submitted document is ONE measurement, whichever of the four read paths reports it.
//!
//! The rule under test, over a table of drawn pages rather than one recorded page. Amazon
//! Textract reports the blocks of one document over four operations —
//! `DetectDocumentText` and `AnalyzeDocument` synchronously, `GetDocumentTextDetection` and
//! `GetDocumentAnalysis` over a job — and every one of them describes the same page:
//!
//! * `Geometry$BoundingBox` is "an axis-aligned coarse representation of the location of the
//!   recognized item on the document page", with Left/Top/Width/Height "as a ratio of overall
//!   document page" and the upper-left of the image as the origin, so every block's box says
//!   WHERE on the submitted document that block's own item sits. A `PAGE` block "contains a
//!   list of child `Block` objects that are detected on a document page", so its box is the
//!   page those children were detected on — the sheet the marks stand on, which is a strict
//!   sub-rectangle of the raster for a page photographed inside a larger frame and the whole
//!   raster for a page submitted AS a page — never a stock rectangle and never the extent of
//!   the ink on it;
//! * `Geometry$Polygon` is, "within the bounding box, a fine-grained polygon around the
//!   recognized item", so the `PAGE` polygon traces the sheet's own four corners, clockwise
//!   from the corner the page's characters were READ from;
//! * `Geometry$RotationAngle` "provides a numerical value corresponding to the rotation of
//!   the WORD block. Possible values are 0, 90, 180, and 270", so every `WORD` reports the
//!   quarter turn its characters were read at;
//! * `Block$Confidence` is "the confidence score that Amazon Textract has in the accuracy of
//!   the recognized text and the accuracy of the geometry points around the recognized text",
//!   so it is a score measured over the characters that block was read from — a figure per
//!   word, not one page-wide number repeated across the page.
//!
//! The four operations share one document model, so what is pinned here — and nowhere else in
//! this crate — is that they share one MEASUREMENT of it: the `PAGE`, `LINE` and `WORD` blocks
//! a job reports are, field for field bar the ids a block list is numbered with, the blocks the
//! synchronous paths report for the same bytes. A client that locates a field synchronously
//! and re-reads the same document through a job has to be shown the same page.
//!
//! The rows differ along what the rule generalises over: the quarter turn the page's
//! characters are drawn at, whether the sheet covers part of the submitted raster or the whole
//! of it, and the coding the raster arrives in. Every page is DRAWN here, on a sheet this suite
//! places itself, and submitted both inline and as a real object of the emulator's own Amazon
//! S3, so each assertion is a round trip through real pixels rather than a comparison against a
//! recorded answer.
//!
//! `crate::turned_sheet_block_geometry` owns the box/polygon/turn composite on the detection
//! path, `crate::measured_geometry_on_both_sync_paths` the agreement of the two SYNCHRONOUS
//! paths, and `crate::asynchronous_text_detection_reading` the characters a job reports; what
//! is new here is the geometry and the confidence held across all four at once.

use std::time::{Duration, Instant};

use image::{GrayImage, ImageFormat, Luma};
use serde_json::{json, Value};
use service_com_amazonaws_textract_textract::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::block_geometry::{assert_same_extent, bbox_of, children, polygon_of, Rect,
    WHOLE_SUBMITTED_PAGE};
use crate::document_extraction::{
    assert_block_graph, block_id, block_text, block_type, blocks_of, find, of_type, related_ids,
};
use crate::page_block_extent::{corners_of, turned};
use crate::raster_documents::{encode, raster_document, render, Paper};
use crate::s3_sourced_documents::{call, emulator, given_bucket, given_object, BUCKET};

/// How long a job is waited on for a terminal `JobStatus`: generous, because what is waited
/// for is the CONDITION and not a span of time. A job's own transition falls due in
/// `state::JOB_COMPLETION_DELAY`.
const TERMINAL_DEADLINE: Duration = Duration::from_secs(60);

/// How long the wait for that condition sleeps between looks.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The lines every row draws on its sheet: a heading of capitals, a labelled field and a
/// total, so the page carries several lines, several words of different lengths, and a field
/// for the analysis paths to derive a `KEY_VALUE_SET` pair from.
const LINES: &[&str] = &[
    "SIMPARITY LEDGER",
    "Account Number: 48213",
    "Total Due 1250.00",
];

/// The sheet a row draws, in pixels. Square, so the drawn text fits on it at any of its
/// quarter turns and the sheet a row expects back is the same rectangle for every turn.
const SHEET: (u32, u32) = (400, 400);

/// The raster a framed row submits, in pixels: larger than the sheet on every side, so there
/// is ground around the sheet for the page's own extent to be measured against.
const RASTER: (u32, u32) = (520, 520);

/// Where the sheet's top-left corner sits on that raster.
const AT: (u32, u32) = (56, 64);

/// Where the drawn text's top-left corner sits on the sheet, leaving the page's own margins
/// around it.
const TEXT_AT: (u32, u32) = (16, 20);

/// The tone of the ground around the sheet: lighter than the sheet, which carries the page's
/// dark ink.
const GROUND: u8 = 250;

/// A sheet of its own tone, carrying dark text, so the ground around it stands clear of the
/// sheet while the page's INK is still the one thing on the raster that is ink.
fn sheet_paper() -> Paper {
    Paper {
        background: 200,
        ink: 0,
        ..Paper::plain()
    }
}

/// One row of the table.
struct Case {
    name: &'static str,
    /// Clockwise quarter turns the page's characters are drawn at.
    turns: u8,
    /// Whether the sheet stands on a larger ground: `false` submits the sheet itself, whose
    /// border is the page's OWN margins, so the page covers the whole raster.
    framed: bool,
    format: ImageFormat,
    /// The object key this row's bytes are staged under, for the two job paths.
    key: &'static str,
    /// How far a reported edge may sit from the drawn one, in pixels of the submitted raster:
    /// one for a row whose pixels arrive as they were drawn, a few for one coded lossily,
    /// whose edges arrive with the ringing such a coding leaves around them.
    tolerance: f64,
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "an upright page on a sheet inside a ground",
            turns: 0,
            framed: true,
            format: ImageFormat::Png,
            key: "ledger-upright.png",
            tolerance: 1.0,
        },
        // The same sheet with its characters drawn upside down: the page is read at that turn,
        // which decides the corner every polygon starts at and the angle every WORD reports,
        // while the sheet it stands on is the same sheet.
        Case {
            name: "the same page drawn upside down on that sheet",
            turns: 2,
            framed: true,
            format: ImageFormat::Png,
            key: "ledger-upside-down.png",
            tolerance: 1.0,
        },
        // CONTROL: the sheet itself is what is submitted, so what lies around the marks is the
        // page's own ground and the page covers the whole raster — in a lossy coding, which
        // moves every tone of the page about.
        Case {
            name: "the sheet itself, coded lossily, submitted inside no frame",
            turns: 0,
            framed: false,
            format: ImageFormat::Jpeg,
            key: "ledger-unframed.jpg",
            tolerance: 4.0,
        },
    ]
}

/// The sheet a row draws: its own ground, carrying this row's text drawn at its turn.
fn sheet_of(turns: u8) -> GrayImage {
    let paper = sheet_paper();
    let drawn = turned(&render(LINES, paper), turns);
    let mut sheet = GrayImage::from_pixel(SHEET.0, SHEET.1, Luma([paper.background]));
    for y in 0..drawn.height() {
        for x in 0..drawn.width() {
            let (column, row) = (TEXT_AT.0 + x, TEXT_AT.1 + y);
            if column < SHEET.0 && row < SHEET.1 {
                sheet.put_pixel(column, row, *drawn.get_pixel(x, y));
            }
        }
    }
    sheet
}

/// The raster a row submits: its sheet, on the ground it lies on.
fn raster_of(case: &Case) -> GrayImage {
    let sheet = sheet_of(case.turns);
    if !case.framed {
        return sheet;
    }
    let mut raster = GrayImage::from_pixel(RASTER.0, RASTER.1, Luma([GROUND]));
    for y in 0..sheet.height() {
        for x in 0..sheet.width() {
            let (column, row) = (AT.0 + x, AT.1 + y);
            if column < RASTER.0 && row < RASTER.1 {
                raster.put_pixel(column, row, *sheet.get_pixel(x, y));
            }
        }
    }
    raster
}

/// Where this row really put its page on the raster it submitted: the sheet, for a framed row,
/// and the whole of what was submitted for the row that submits the sheet itself.
fn drawn_page(case: &Case) -> Rect {
    if !case.framed {
        return WHOLE_SUBMITTED_PAGE;
    }
    Rect {
        left: f64::from(AT.0) / f64::from(RASTER.0),
        top: f64::from(AT.1) / f64::from(RASTER.1),
        width: f64::from(SHEET.0) / f64::from(RASTER.0),
        height: f64::from(SHEET.1) / f64::from(RASTER.1),
    }
}

/// The block list a synchronous read of `document` answers with.
async fn read_now(
    router: &MultiServiceRouter,
    case: &Case,
    operation: &str,
    request: &Value,
) -> Vec<Value> {
    let (status, body) = call(router, operation, request).await;
    assert_eq!(
        status, 200,
        "case {:?}: {operation} over a readable page must answer 200, got {status} with {body}",
        case.name
    );
    let blocks = blocks_of(&body);
    assert_block_graph(case.name, &body, &blocks, None);
    blocks
}

/// The block list a job over this row's staged object answers with, once the job has left
/// `IN_PROGRESS`.
///
/// Waits for the CONDITION — a terminal `JobStatus` — looking again until it holds or the
/// generous [`TERMINAL_DEADLINE`] passes, so nothing here depends on how fast the host runs.
async fn read_through_a_job(
    router: &MultiServiceRouter,
    case: &Case,
    start: &str,
    read: &str,
    features: Option<&[&str]>,
) -> Vec<Value> {
    let mut request =
        json!({ "DocumentLocation": { "S3Object": { "Bucket": BUCKET, "Name": case.key } } });
    if let Some(features) = features {
        request["FeatureTypes"] = json!(features);
    }
    let (status, body) = call(router, start, &request).await;
    assert_eq!(
        status, 200,
        "case {:?}: {start} over a staged, readable object must be accepted, got {status} with \
         {body}",
        case.name
    );
    let job_id = body["JobId"].as_str().unwrap_or_default().to_string();
    assert!(
        !job_id.is_empty(),
        "case {:?}: {start} must issue a JobId, got {body}",
        case.name
    );

    let deadline = Instant::now() + TERMINAL_DEADLINE;
    let settled = loop {
        let (status, body) = call(router, read, &json!({ "JobId": job_id })).await;
        assert_eq!(
            status, 200,
            "case {:?}: the job {job_id:?} must be readable through {read}, got {status} with \
             {body}",
            case.name
        );
        if body["JobStatus"].as_str() != Some("IN_PROGRESS") {
            break body;
        }
        assert!(
            Instant::now() < deadline,
            "case {:?}: the job {job_id:?} never left IN_PROGRESS",
            case.name
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };
    assert_eq!(
        settled["JobStatus"].as_str(),
        Some("SUCCEEDED"),
        "case {:?}: a job over a readable object must succeed, got {settled}",
        case.name
    );
    let blocks = blocks_of(&settled);
    assert_block_graph(case.name, &settled, &blocks, None);
    blocks
}

/// The `PAGE`, `LINE` and `WORD` blocks of an answer, each stripped of the members that
/// NUMBER a block list rather than describe the page: `Block$Id` "is only unique for a single
/// operation", and `Relationships` names blocks by those ids, so what is compared across the
/// read paths is everything else — the type, the text, the kind of text, the score, the page
/// and the whole of the geometry.
fn described_text_layer(blocks: &[Value]) -> Vec<Value> {
    blocks
        .iter()
        .filter(|block| matches!(block_type(block), "PAGE" | "LINE" | "WORD"))
        .map(|block| {
            let mut described = block.clone();
            if let Some(object) = described.as_object_mut() {
                object.remove("Id");
                object.remove("Relationships");
            }
            described
        })
        .collect()
}

/// The `KEY` half of every field an analysis answered, with the `VALUE` half it is linked to.
///
/// `Block$EntityTypes` documents KEY and VALUE as the entity types FORMS analysis returns, and
/// `Block$Relationships` "describe how blocks are related to each other": a KEY carries the
/// `VALUE` link to its partner alongside the `CHILD` list of the words that spell it.
fn fields<'a>(case: &str, blocks: &'a [Value]) -> Vec<(&'a Value, &'a Value)> {
    of_type(blocks, "KEY_VALUE_SET")
        .into_iter()
        .filter(|block| {
            block.get("EntityTypes").and_then(Value::as_array).is_some_and(|types| {
                types.iter().any(|entity| entity.as_str() == Some("KEY"))
            })
        })
        .map(|key| {
            let linked = related_ids(key, "VALUE");
            let [value_id] = linked.as_slice() else {
                panic!(
                    "case {case:?}: the KEY half of a field carries the VALUE link to its \
                     partner, got {linked:?} on {key}"
                );
            };
            let value = find(blocks, value_id).unwrap_or_else(|| {
                panic!("case {case:?}: the VALUE half {value_id} a KEY names must be answered")
            });
            assert_eq!(
                value.get("EntityTypes"),
                Some(&json!(["VALUE"])),
                "case {case:?}: the half a KEY links to is the VALUE half of the field, got \
                 {value}"
            );
            (key, value)
        })
        .collect()
}

/// The words a half of a field parents, joined in the order it names them: what that half of
/// the field SAYS, read through the `CHILD` relationship a client reads it through.
fn spelled_by(blocks: &[Value], half: &Value) -> String {
    related_ids(half, "CHILD")
        .iter()
        .filter_map(|id| find(blocks, id))
        .map(block_text)
        .collect::<Vec<&str>>()
        .join(" ")
}

#[tokio::test]
async fn every_read_path_reports_one_measurement_of_one_document() {
    for case in cases() {
        let raster = raster_of(&case);
        let (width, height) = (f64::from(raster.width()), f64::from(raster.height()));
        let tol = case.tolerance / width.min(height);
        let document = raster_document(&raster, case.format);

        let router = emulator();
        given_bucket(&router).await;
        // The very bytes the inline reads are handed, staged as an object, so the two channels
        // carry one document and any difference between the answers is a difference of
        // measurement rather than of input.
        given_object(&router, case.key, &encode(&raster, case.format)).await;

        let detected = read_now(
            &router,
            &case,
            "DetectDocumentText",
            &json!({ "Document": document }),
        )
        .await;
        let analysed = read_now(
            &router,
            &case,
            "AnalyzeDocument",
            &json!({ "Document": document, "FeatureTypes": ["FORMS"] }),
        )
        .await;
        let detected_by_job = read_through_a_job(
            &router,
            &case,
            "StartDocumentTextDetection",
            "GetDocumentTextDetection",
            None,
        )
        .await;
        let analysed_by_job = read_through_a_job(
            &router,
            &case,
            "StartDocumentAnalysis",
            "GetDocumentAnalysis",
            Some(&["FORMS"]),
        )
        .await;

        // One document, four read paths: the PAGE, LINE and WORD blocks are one set of blocks,
        // down to the last bit of every coordinate and every score.
        let expected = described_text_layer(&detected);
        assert!(
            !expected.is_empty(),
            "case {:?}: a page of drawn ink is read as PAGE, LINE and WORD blocks, got \
             {detected:?}",
            case.name
        );
        for (path, blocks) in [
            ("AnalyzeDocument", &analysed),
            ("GetDocumentTextDetection", &detected_by_job),
            ("GetDocumentAnalysis", &analysed_by_job),
        ] {
            assert_eq!(
                described_text_layer(blocks),
                expected,
                "case {:?}: {path} describes the same document DetectDocumentText did, so it \
                 reports the same PAGE/LINE/WORD blocks",
                case.name
            );
        }

        // The PAGE is the page that was really drawn: the sheet, measured where this row put
        // it, and the whole raster only for the row whose border is the page's own ground.
        let pages = of_type(&detected, "PAGE");
        assert_eq!(
            pages.len(),
            1,
            "case {:?}: one submitted raster is one PAGE block, got {} of them",
            case.name,
            pages.len()
        );
        let page_box = bbox_of(case.name, pages[0]);
        let drawn = drawn_page(&case);
        assert_same_extent(case.name, "the page drawn on the raster", &page_box, &drawn, tol);
        if case.framed {
            assert!(
                page_box.left > 0.0
                    && page_box.top > 0.0
                    && page_box.right() < 1.0
                    && page_box.bottom() < 1.0,
                "case {:?}: a sheet covering part of the raster is a page strictly inside it, \
                 got {page_box:?}",
                case.name
            );
        }

        // ... outlined by that sheet's own corners, clockwise from the corner its characters
        // were read from.
        let polygon = polygon_of(case.name, pages[0]);
        assert_eq!(
            polygon.len(),
            4,
            "case {:?}: the PAGE outlines the four corners of the sheet, got {polygon:?}",
            case.name
        );
        let leading = corners_of(&page_box)[usize::from(case.turns) % 4];
        assert!(
            (polygon[0].0 - leading.0).abs() <= tol && (polygon[0].1 - leading.1).abs() <= tol,
            "case {:?}: the polygon starts at the corner the page was read from {leading:?}, \
             got {:?} of {polygon:?}",
            case.name,
            polygon[0]
        );

        // Every WORD is measured on that page: its own ink, inside the LINE that parents it and
        // inside the page both were detected on, at the turn the characters were read at, with
        // a score of its own rather than one page-wide number.
        let turn = f64::from(u32::from(case.turns) % 4) * 90.0;
        let mut scores: Vec<f64> = Vec::new();
        for line in of_type(&detected, "LINE") {
            let line_box = bbox_of(case.name, line);
            let words = children(&detected, line);
            assert!(
                !words.is_empty(),
                "case {:?}: a LINE of drawn ink parents the words it was read from, got {line}",
                case.name
            );
            for word in words {
                let word_box = bbox_of(case.name, word);
                assert!(
                    word_box.within(&line_box, 2.0 * tol) && word_box.within(&page_box, 2.0 * tol),
                    "case {:?}: WORD {:?} was read inside the LINE {line_box:?} on the page \
                     {page_box:?}, so its box {word_box:?} lies in both",
                    case.name,
                    block_text(word)
                );
                // ... and it is the extent of that word's own ink, not the cell the character
                // grid an unmeasured document is laid out on would give it, which every page
                // drawn here sets its words far wider than.
                let grid = block_text(word).chars().count() as f64 * f64::from(state::CHAR_WIDTH);
                assert!(
                    (word_box.width - grid).abs() > 0.02,
                    "case {:?}: WORD {:?} reports the extent of its own ink, not the \
                     character-grid cell {grid} wide, got {word_box:?}",
                    case.name,
                    block_text(word)
                );
                let angle = word
                    .get("Geometry")
                    .and_then(|geometry| geometry.get("RotationAngle"))
                    .and_then(Value::as_f64);
                assert_eq!(
                    angle,
                    Some(turn),
                    "case {:?}: a page read at {turn} degrees reports that as the \
                     RotationAngle of WORD {} , got {word}",
                    case.name,
                    block_id(word)
                );
                let score = word.get("Confidence").and_then(Value::as_f64).unwrap_or(-1.0);
                assert!(
                    score > 0.0 && score <= 100.0,
                    "case {:?}: WORD {:?} reports the score its own characters were read with, \
                     which is a percentage above zero, got {score}",
                    case.name,
                    block_text(word)
                );
                scores.push(score);
            }
        }
        assert!(
            scores.len() > 1 && scores.iter().any(|score| *score != scores[0]),
            "case {:?}: a Confidence is measured over the characters its own block was read \
             from, so the words of a page do not all carry one page-wide number, got {scores:?}",
            case.name
        );

        // The analysis paths add the page's fields on top of that same text layer, linked the
        // way FORMS analysis links them, and both of them answer the same fields.
        let analysed_fields = fields(case.name, &analysed);
        assert!(
            !analysed_fields.is_empty(),
            "case {:?}: a page that labels a value is analysed into a KEY_VALUE_SET pair for \
             it, got {analysed:?}",
            case.name
        );
        for (key, value) in &analysed_fields {
            for (half, block) in [("KEY", key), ("VALUE", value)] {
                let spelled = related_ids(block, "CHILD");
                assert!(
                    !spelled.is_empty(),
                    "case {:?}: the {half} half of a field parents the words that spell it, got \
                     {block}",
                    case.name
                );
                for id in &spelled {
                    let child = find(&analysed, id).unwrap_or_else(|| {
                        panic!(
                            "case {:?}: the word {id} a {half} half names must be answered",
                            case.name
                        )
                    });
                    assert_eq!(
                        block_type(child),
                        "WORD",
                        "case {:?}: the children of a {half} half are the WORD blocks of the \
                         page, got {child}",
                        case.name
                    );
                }
            }
        }
        let spelled_fields = |blocks: &[Value]| -> Vec<(String, String)> {
            fields(case.name, blocks)
                .iter()
                .map(|(key, value)| (spelled_by(blocks, key), spelled_by(blocks, value)))
                .collect()
        };
        assert_eq!(
            spelled_fields(&analysed_by_job),
            spelled_fields(&analysed),
            "case {:?}: one document analysed twice holds the same fields, whichever path \
             analysed it",
            case.name
        );
    }
}
