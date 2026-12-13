// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of the PAGE a raster carries when the sheet stands only a FEW GREY
//! LEVELS from the ground around it.
//!
//! `BoundingBox` is "the bounding box around the detected page, text, …" and a `PAGE` block
//! "contains a list of child `Block` objects that are detected on a document page", so a `PAGE`
//! reports the extent its children were detected IN — the sheet the page's marks stand on,
//! measured off the submitted pixels. `crate::page_block_extent` and
//! `crate::photographed_page_extent` own that rule for a sheet standing well clear of the
//! ground around it; what this suite pins is the part of it a MARGIN decides.
//!
//! A sheet and the mount around it are two grounds of one raster, and what tells them apart is
//! the STEP between their tones: a step wider than either ground's own pixels vary is a
//! boundary however narrow it is, so a white sheet on a mount a few levels darker is detected
//! over that sheet exactly as one on a mount tens of levels darker is. A margin wide enough for
//! a scan's noise must therefore not reach as far as the other ground — where it does, the
//! sheet is swallowed and the whole raster comes back as the page, which is the degenerate
//! answer a client cannot deskew, crop or margin-check against.
//!
//! The rows differ along what the rule generalises over: how wide the step between the two
//! grounds is (one level, a few, tens), which way round they stand (a light sheet on a darker
//! mount and a dark sheet on a lighter one), how light the pair is, the polarity of the ink,
//! how wide the mount is, the coding the raster is submitted in, the quarter turn it is
//! submitted at, and the synchronous read path it is read through. The control row draws no
//! mount at all, where the whole raster IS the page.
//!
//! Every page here is drawn by this test, and the sheet each row expects is measured off the
//! very pixels it submitted — never from a recorded answer.

use image::{GrayImage, ImageFormat, Luma};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::block_geometry::{assert_same_extent, bbox_of, Rect, WHOLE_SUBMITTED_PAGE};
use crate::block_outlines::assert_inscribed;
use crate::document_extraction::{
    assert_block_graph, block_id, block_type, blocks_of, call, collapse, harness, of_type,
};
use crate::page_block_extent::turned;
use crate::raster_documents::{raster_document, render, Paper};

/// One row of the table: the page that is submitted, the mount painted around it, and how the
/// raster is submitted and read.
struct Case {
    name: &'static str,
    /// The tone of the page's own ground, and the tone of its ink.
    ground: u8,
    ink: u8,
    /// The tone of the MOUNT around the sheet and how many pixels of the raster it covers on
    /// each side; `None` draws no mount, so the raster is all sheet.
    mount: Option<(u8, u32)>,
    format: ImageFormat,
    /// Clockwise quarter turns applied to the raster before it is submitted.
    turns: u8,
    operation: &'static str,
    /// The `FeatureTypes` of an `AnalyzeDocument` row; empty for text detection.
    features: Vec<&'static str>,
}

impl Case {
    /// A row of dark ink on a white sheet inside `mount`, read through the plain
    /// text-detection path.
    fn mounted(name: &'static str, mount: (u8, u32)) -> Self {
        Self {
            name,
            ground: 255,
            ink: 0,
            mount: Some(mount),
            format: ImageFormat::Png,
            turns: 0,
            operation: "DetectDocumentText",
            features: Vec::new(),
        }
    }
}

/// The lines every row draws: a heading, a labelled field and a total, so an analysis row has a
/// key/value pair to derive from the page inside the mount.
const LINES: [&str; 3] = ["SIMPARITY LEDGER", "Account Number: 48213", "Total Due 1250.00"];

fn cases() -> Vec<Case> {
    vec![
        // The crux of the rule: a mount a FEW levels darker than the sheet. A margin that reads
        // one ground as one ground reaches further than this step, so it is the step itself that
        // has to tell the two grounds apart.
        Case::mounted("a white sheet on a mount a few levels darker", (248, 8)),
        // The narrowest step there is: one grey level, which is still a step.
        Case::mounted("a white sheet on a mount one level darker", (254, 8)),
        // A step of tens of levels, which no margin ever reached across: the same answer, from
        // the same rule.
        Case::mounted("a white sheet on a mount tens of levels darker", (200, 8)),
        // The other way round: a sheet DARKER than the mount around it, so the rule does not
        // depend on which of the two grounds is the lighter.
        Case {
            ground: 232,
            ..Case::mounted("a sheet a few levels darker than its lighter mount", (240, 8))
        },
        // Light ink on a dark sheet, a few levels from its mount: neither the polarity of the
        // ink nor how light the two grounds are decides where the sheet ends.
        Case {
            ground: 60,
            ink: 240,
            ..Case::mounted("a dark sheet in light ink on a mount a few levels lighter", (68, 8))
        },
        // A wider mount: a different sheet, so a different PAGE box off the same ink.
        Case::mounted("the same page on a wider mount a few levels darker", (248, 20)),
        // A lossy coding, which moves every tone of the raster about: the step the two grounds
        // stand apart is measured on the pixels that arrived.
        Case {
            format: ImageFormat::Jpeg,
            ..Case::mounted("a mounted sheet submitted in a lossy coding", (232, 12))
        },
        // Submitted turned: the sheet is measured in the frame the raster arrived in.
        Case {
            turns: 1,
            ..Case::mounted("a mounted sheet submitted a quarter turn clockwise", (248, 8))
        },
        // The analysis path, with both feature sets: both synchronous read paths derive their
        // blocks from the same reading, so the page is the same page whichever was asked.
        Case {
            operation: "AnalyzeDocument",
            features: vec!["FORMS", "TABLES"],
            ..Case::mounted("the analysis path over a mounted sheet", (248, 8))
        },
        // The CONTROL: no mount at all. The raster is all sheet, so the page is the whole of
        // what was submitted — two tones that step apart by nothing are one ground.
        Case {
            mount: None,
            ..Case::mounted("a page submitted as a page, with no mount around it", (0, 0))
        },
    ]
}

/// The raster `case` submits: the page it draws, with its mount painted around it.
fn raster(case: &Case) -> GrayImage {
    let paper = Paper {
        margin: 24,
        background: case.ground,
        ink: case.ink,
        ..Paper::plain()
    };
    let mut page = render(&LINES, paper);
    if let Some((tone, width)) = case.mount {
        for y in 0..page.height() {
            for x in 0..page.width() {
                let edge = x < width
                    || y < width
                    || x + width >= page.width()
                    || y + width >= page.height();
                if edge {
                    page.put_pixel(x, y, Luma([tone]));
                }
            }
        }
    }
    turned(&page, case.turns)
}

/// The SHEET this row drew, measured by this test off the raster it submitted: what the mount
/// does not cover, or the whole raster for a row that drew none.
fn drawn_sheet(case: &Case, page: &GrayImage) -> Rect {
    let Some((tone, width)) = case.mount else {
        return WHOLE_SUBMITTED_PAGE;
    };
    assert_eq!(
        page.get_pixel(0, 0).0[0],
        tone,
        "case {:?}: the mount this row drew reaches the raster's own corner",
        case.name
    );
    let (across, down) = (f64::from(page.width()), f64::from(page.height()));
    Rect {
        left: f64::from(width) / across,
        top: f64::from(width) / down,
        width: f64::from(page.width() - 2 * width) / across,
        height: f64::from(page.height() - 2 * width) / down,
    }
}

/// Read `page` through the row's operation and answer the blocks it came back with.
async fn read(router: &MultiServiceRouter, case: &Case, page: &GrayImage) -> Vec<Value> {
    let document = raster_document(page, case.format);
    let request = if case.features.is_empty() {
        json!({ "Document": document })
    } else {
        json!({ "Document": document, "FeatureTypes": case.features })
    };
    let (status, body) = call(router, case.operation, &request).await;
    assert_eq!(
        status, 200,
        "case {:?}: a readable page must answer 200, got {status} with {body}",
        case.name
    );
    let blocks = blocks_of(&body);
    assert_block_graph(case.name, &body, &blocks, None);
    blocks
}

/// RULE: the `PAGE` block reports the sheet the page's marks stand on, and a sheet standing a
/// step of even one grey level from the mount around it is that sheet — never the whole raster.
#[tokio::test]
async fn a_page_block_reports_the_sheet_a_step_from_its_mount() {
    let router = harness();
    for case in cases() {
        let page = raster(&case);
        let drawn = drawn_sheet(&case, &page);
        let blocks = read(&router, &case, &page).await;
        let reported = bbox_of(case.name, of_type(&blocks, "PAGE")[0]);
        // Two pixels of the raster on each edge: the boundary between two grounds is the pixel
        // the step crosses, and a lossy coding moves that pixel by one.
        let tol = 2.0 / f64::from(page.width().min(page.height()));
        assert_same_extent(
            case.name,
            "the sheet the page's marks stand on",
            &reported,
            &drawn,
            tol,
        );
        // The same thing said as what the degenerate answer gets wrong: a mounted sheet is not
        // the whole of what was submitted.
        if case.mount.is_some() {
            assert!(
                reported.width < 0.99 && reported.height < 0.99,
                "case {:?}: the mount around the sheet is no part of any page, so the PAGE is \
                 detected over part of the raster, got {reported:?}",
                case.name
            );
        }
        // Every block read off the page sits inside the page it was detected on, and outlines
        // the marks its own box bounds.
        for block in &blocks {
            assert_inscribed(case.name, block);
            if block_type(block) == "PAGE" {
                continue;
            }
            let block_box = bbox_of(case.name, block);
            assert!(
                block_box.within(&reported, tol),
                "case {:?}: {} block {} at {block_box:?} must sit inside the page it was \
                 detected on {reported:?}",
                case.name,
                block_type(block),
                block_id(block)
            );
        }
    }
}

/// The ink inside the mount is still READ: the sheet measured smaller than the raster is the
/// sheet the page's characters are read on, so the lines drawn on it come back as the lines
/// they are.
#[tokio::test]
async fn the_page_inside_the_mount_is_still_read() {
    let router = harness();
    let drawn: Vec<String> = LINES.iter().map(|line| collapse(line)).collect();
    for case in cases() {
        // A page submitted turned is read at that turn, which `crate::turned_sheet_block_geometry`
        // owns; here every row is read in the frame it was drawn in.
        if case.turns != 0 {
            continue;
        }
        let page = raster(&case);
        let blocks = read(&router, &case, &page).await;
        let lines: Vec<String> = of_type(&blocks, "LINE")
            .iter()
            .map(|line| collapse(line.get("Text").and_then(Value::as_str).unwrap_or_default()))
            .collect();
        assert_eq!(
            lines, drawn,
            "case {:?}: the lines drawn on the sheet are the lines read off it",
            case.name
        );
    }
}
