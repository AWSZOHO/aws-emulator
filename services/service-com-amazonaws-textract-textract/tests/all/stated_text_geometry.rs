// SPDX-License-Identifier: CC0-1.0

//! WHERE the characters a PDF document STATES are reported to sit on its page.
//!
//! The rule under test, over a table of written documents rather than one recorded page:
//! `Geometry$BoundingBox` is "an axis-aligned coarse representation of the location of the
//! recognized item on the document page", whose Left/Top/Width/Height are "a ratio of overall
//! document page" width and height with the upper-left corner of the page as the origin — so
//! every block of a document reports where its OWN item sits on the page that was submitted.
//! A page of a text-bearing PDF carries that place with its characters: the text object states
//! the matrix each glyph is drawn by, the size the face is set at and the advance each glyph
//! takes, so a `LINE` sits on the baseline the page states for it and a `WORD` spans the
//! glyphs that spell it — never a cell of a layout grid, which describes no page at all.
//!
//! What a client does with that: the geometry of a `WORD` is what it crops, highlights or
//! redacts a region by, and what it joins recognized text spatially by. A box from a grid
//! drifts from the characters by whole percentages of the page, and every block of the page
//! drifts by the same amount, so nothing in the answer reveals it.
//!
//! The rows differ along what the rule generalises over: how far from the page's corner the
//! text is set, the size the face is set at, the leading between the baselines, how many lines
//! and words the page shows, and the extent of the page box they are measured against.
//!
//! Every document here is WRITTEN by this suite with `pdf-writer`, at positions it chooses, so
//! each assertion is a round trip through a real document whose text positions are known rather
//! than a comparison against a recorded answer. `crate::pdf_documents` owns what such a document
//! is read AS, and `crate::block_geometry` the same rule for a page read off PIXELS.

use serde_json::json;
use service_com_amazonaws_textract_textract::state;

use crate::block_geometry::{bbox_of, children};
use crate::document_extraction::{
    assert_block_graph, block_text, blocks_of, call, harness, of_type,
};

/// One row of the table: the document that is written and where its text is set on it.
struct Case {
    name: &'static str,
    /// The page box, `[llx lly urx ury]` in PDF points (1/72 inch).
    page_box: [f32; 4],
    /// Blank points between the text and the left and top edges of that box.
    margin: f32,
    /// Point size of the text.
    size: f32,
    /// Baseline-to-baseline distance.
    leading: f32,
    lines: &'static [&'static str],
}

fn cases() -> Vec<Case> {
    vec![
        // The ISO 216 A4 page, with the text set well inside it: far enough from the corner
        // that a grid's own first cell could not be mistaken for where the page set it.
        Case {
            name: "three lines set 120 points inside an A4 page",
            page_box: [0.0, 0.0, 595.28, 841.89],
            margin: 120.0,
            size: 12.0,
            leading: 16.0,
            lines: &[
                "SIMPARITY LEDGER",
                "Account Number: 48213",
                "Total Due 1250.00",
            ],
        },
        // The same page with the face set twice as large and the lines twice as far apart, so
        // both the size and the leading are read off the document rather than assumed.
        Case {
            name: "two lines set large and far apart on an A4 page",
            page_box: [0.0, 0.0, 595.28, 841.89],
            margin: 200.0,
            size: 24.0,
            leading: 40.0,
            lines: &["SIMPARITY LEDGER", "Total Due 1250.00"],
        },
        // A page box of another extent entirely: the ratios are of THAT page's width and
        // height, so a document on a small page reports the same text further across it.
        Case {
            name: "one line on a page box a quarter the size",
            page_box: [0.0, 0.0, 300.0, 200.0],
            margin: 40.0,
            size: 10.0,
            leading: 14.0,
            lines: &["TOTAL 1250.00"],
        },
    ]
}

/// A one-page PDF showing `case`'s lines in the Base-14 Helvetica face every PDF reader
/// carries, the first baseline a margin below the top of its page box and every one after it a
/// leading below the one before.
fn written(case: &Case) -> Vec<u8> {
    use pdf_writer::{Content, Finish, Name, Pdf, Rect as PdfRect, Ref, Str};

    let catalog_id = Ref::new(1);
    let page_tree_id = Ref::new(2);
    let font_id = Ref::new(3);
    let page_id = Ref::new(4);
    let content_id = Ref::new(5);
    let font_name = Name(b"F1");

    let mut pdf = Pdf::new();
    pdf.catalog(catalog_id).pages(page_tree_id);
    pdf.pages(page_tree_id).kids([page_id]).count(1);

    let mut content = Content::new();
    content.begin_text();
    content.set_font(font_name, case.size);
    content.set_leading(case.leading);
    content.next_line(case.margin, case.page_box[3] - case.margin);
    for line in case.lines {
        content.show(Str(line.as_bytes()));
        content.next_line(0.0, -case.leading);
    }
    content.end_text();
    let content = content.finish();

    let mut page = pdf.page(page_id);
    page.parent(page_tree_id);
    page.media_box(PdfRect::new(
        case.page_box[0],
        case.page_box[1],
        case.page_box[2],
        case.page_box[3],
    ));
    page.contents(content_id);
    page.resources().fonts().pair(font_name, font_id);
    page.finish();
    pdf.stream(content_id, &content);
    pdf.type1_font(font_id).base_font(Name(b"Helvetica"));
    pdf.finish()
}

/// The page's width and height in PDF points.
fn extent(case: &Case) -> (f64, f64) {
    (
        f64::from(case.page_box[2] - case.page_box[0]),
        f64::from(case.page_box[3] - case.page_box[1]),
    )
}

/// How far a reported edge may sit from the stated one, in points of the page: a few, because
/// how far a glyph reaches above and below its baseline is the share of the stated size a Latin
/// face's ascender and descender take rather than a number the document carries.
const TOLERANCE_POINTS: f64 = 4.0;

#[tokio::test]
async fn a_stated_page_reports_the_geometry_its_own_text_objects_state() {
    for case in cases() {
        let router = harness();
        let document = json!({ "Bytes": aws_smithy_types::base64::encode(written(&case)) });
        let (_, page_height) = extent(&case);
        let tol = TOLERANCE_POINTS / page_height;

        let (status, body) = call(
            &router,
            "DetectDocumentText",
            &json!({ "Document": document }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: a readable PDF must be read, got {status} with {body}",
            case.name
        );
        let blocks = blocks_of(&body);
        assert_block_graph(case.name, &body, &blocks, None);

        // The page a PDF states is its own page box, so the PAGE block covers the whole of it.
        let pages = of_type(&blocks, "PAGE");
        assert_eq!(
            pages.len(),
            1,
            "case {:?}: a one-page document is one PAGE block, got {}",
            case.name,
            pages.len()
        );
        let page_box = bbox_of(case.name, pages[0]);
        assert!(
            page_box.left.abs() < 1e-6
                && page_box.top.abs() < 1e-6
                && (page_box.width - 1.0).abs() < 1e-6
                && (page_box.height - 1.0).abs() < 1e-6,
            "case {:?}: the page a PDF states is the whole of its own page box, got \
             {page_box:?}",
            case.name
        );

        let lines = of_type(&blocks, "LINE");
        assert_eq!(
            lines.len(),
            case.lines.len(),
            "case {:?}: one LINE per line of text the page shows, got {:?}",
            case.name,
            lines.iter().map(|line| block_text(line)).collect::<Vec<_>>()
        );

        for (row, line) in lines.iter().enumerate() {
            let line_box = bbox_of(case.name, line);
            // The baseline this line was set on, as a fraction of the page's height from its
            // top: a margin below the top for the first line, a leading below that per line
            // after it. The glyphs stand ABOVE that baseline, so the box's top is above it and
            // its bottom just below.
            let baseline =
                (f64::from(case.margin) + f64::from(case.leading) * row as f64) / page_height;
            // The size the page states the face at, as a fraction of the page's height: the
            // box around a line set in it is that tall, reaching from the ascender of its
            // glyphs to their descender.
            let size = f64::from(case.size) / page_height;
            assert!(
                line_box.top < baseline && line_box.bottom() >= baseline,
                "case {:?}: LINE {row} was set on the baseline at {baseline} of the page's \
                 height, so its glyphs stand above that baseline and its box reaches past it, \
                 got {line_box:?}",
                case.name
            );
            assert!(
                line_box.bottom() - baseline <= 0.4 * size,
                "case {:?}: LINE {row}'s box ends just under the baseline at {baseline}, by no \
                 more than the descender of a face set at {} points, got {line_box:?}",
                case.name,
                case.size
            );
            assert!(
                (line_box.height - size).abs() <= 1.0 / page_height,
                "case {:?}: LINE {row} is set at {} points, so its box is that tall ({size} of \
                 the page's height), got {line_box:?}",
                case.name,
                case.size
            );
            // ... and it starts at the left margin the page set it at.
            let stated_left = f64::from(case.margin) / extent(&case).0;
            assert!(
                (line_box.left - stated_left).abs() <= TOLERANCE_POINTS / extent(&case).0,
                "case {:?}: LINE {row} was set {} points in from the left of the page, which is \
                 {stated_left} of its width, got {line_box:?}",
                case.name,
                case.margin
            );
            // ... and nowhere near the cell the character grid an UNMEASURED document is laid
            // out on would give it, whose rows are `state::PAGE_MARGIN` plus
            // `state::LINE_PITCH` apart and whose every line is the same height.
            let grid_top = f64::from(state::PAGE_MARGIN);
            assert!(
                row > 0 || (line_box.top - grid_top).abs() > 0.02,
                "case {:?}: LINE {row} reports the baseline the page states, not the first row \
                 of the layout grid at {grid_top}, got {line_box:?}",
                case.name
            );

            // Each word spans the glyphs that spell it: inside the line, in reading order, and
            // not the grid's cell for its own characters.
            let words = children(&blocks, line);
            let written: Vec<&str> = case.lines[row].split_whitespace().collect();
            assert_eq!(
                words
                    .iter()
                    .map(|word| block_text(word))
                    .collect::<Vec<&str>>(),
                written,
                "case {:?}: LINE {row} reports the words the page shows on it",
                case.name
            );
            let mut reached = line_box.left - tol;
            for (word, text) in words.iter().zip(written.iter()) {
                let word_box = bbox_of(case.name, word);
                assert!(
                    word_box.width > 0.0 && word_box.height > 0.0,
                    "case {:?}: WORD {text:?} spans the glyphs that spell it, got {word_box:?}",
                    case.name
                );
                assert!(
                    word_box.within(&line_box, tol),
                    "case {:?}: WORD {text:?} stands in the LINE {line_box:?} that parents it, \
                     got {word_box:?}",
                    case.name
                );
                assert!(
                    word_box.left >= reached,
                    "case {:?}: the words of a line are reported in reading order and do not \
                     share a box, got {text:?} at {word_box:?} after {reached}",
                    case.name
                );
                reached = word_box.right() - tol;
                assert!(
                    word_box.top >= line_box.top - 1e-6
                        && word_box.bottom() <= line_box.bottom() + 1e-6,
                    "case {:?}: WORD {text:?} stands on its line's own band {line_box:?}, got \
                     {word_box:?}",
                    case.name
                );
                let grid = text.chars().count() as f64 * f64::from(state::CHAR_WIDTH);
                assert!(
                    (word_box.width - grid).abs() > 1e-6,
                    "case {:?}: WORD {text:?} spans the advance the page states for its glyphs, \
                     not the {} character-grid cells of {grid} the layout grid would give it, \
                     got {word_box:?}",
                    case.name,
                    text.chars().count()
                );
            }
        }
    }
}
