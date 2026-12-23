// SPDX-License-Identifier: CC0-1.0

//! Reading a document set in a SERIF face, end to end over the wire (`awsJson1_1`, `POST /`
//! with `X-Amz-Target: Textract.<Operation>`).
//!
//! THE RULE UNDER TEST, over a table of pages rather than one recorded page: `Block$Text` is
//! "the word or line of text that's recognized by Amazon Textract", so every `WORD` block
//! spells the characters the page DREW, character for character — whatever typeface drew them.
//!
//! What a serif face asks of the reading, which a grotesque does not, is that the strokes a
//! serif cut carries and a grotesque does not decide which letter the ink is: the bracketed
//! serifs at both terminals of a `C`, the bar and spur that all but close the aperture of a
//! `G`, the foot of a bare stem, the modulated strokes of a `S`. Those are the very strokes
//! that tell one round letter from another, so a page set in the face most printed documents
//! are set in — a statement, a contract, a form's body text — is read as the grotesque letter
//! each of its letters stands NEAREST unless the reading is matched against serif letterforms:
//! a `C` comes back as a `G`, a `G` as an `O`, and a client keying on a printed label never
//! matches it.
//!
//! The rows differ along what the rule generalises over: the size the page is set at, how many
//! words stand on a line, and which synchronous read path was asked — both derive their blocks
//! from one reading of the submitted pixels, so the characters of a page are the same characters
//! whichever one was asked.
//!
//! Every page here is rendered in the test from known text, so each assertion is a round trip
//! through real pixels rather than a comparison against a recorded answer.

use image::{GrayImage, ImageFormat, Luma};
use serde_json::{json, Value};

use crate::document_extraction::{blocks_of, call, harness};
use crate::raster_documents::{raster_document, texts_of};
use crate::typefaces::{dark_on_light, outline_page};

/// The lines the rule is asserted over: words set with the letterforms a serif cut draws with a
/// stroke a grotesque does not — a `C`, a `G`, an `S`, a `Q`, a `Z`, a `K`, a `B` and a bare
/// stem.
const LINES: &[&str] = &["COPPER SIGNAL", "LEDGER BRICK", "QUARTZ GRANITE"];

/// Read `LINES` set in the serif face at `size` through `operation` and assert the `WORD`
/// blocks spell the words the page was drawn with.
async fn a_serif_page_reads_as_drawn(operation: &str, case: &str, face: &'static [u8], size: f32) {
    let router = harness();
    let page = outline_page(LINES, face, size, dark_on_light());
    let mut request = json!({ "Document": raster_document(&page, ImageFormat::Png) });
    if operation == "AnalyzeDocument" {
        request["FeatureTypes"] = json!(["TABLES", "FORMS"]);
    }
    let (status, body) = call(&router, operation, &request).await;
    assert_eq!(
        status, 200,
        "case {case}: a legible page in a format Textract reads must be read, got {status} with \
         {body}"
    );
    let blocks = blocks_of(&body);
    let drawn: Vec<String> = LINES
        .iter()
        .flat_map(|line| line.split_whitespace())
        .map(ToString::to_string)
        .collect();
    let read = texts_of(&blocks, "WORD");
    assert_eq!(
        read, drawn,
        "case {case}: every WORD block must spell the word the page drew, in the order it was \
         drawn"
    );
    // And the lines those words stand on: a page of three lines of ink is three LINE blocks,
    // each spelling its own words.
    let lines = texts_of(&blocks, "LINE");
    let drawn_lines: Vec<String> = LINES
        .iter()
        .map(|line| line.split_whitespace().collect::<Vec<&str>>().join(" "))
        .collect();
    assert_eq!(
        lines, drawn_lines,
        "case {case}: every LINE block must spell the line the page drew"
    );
}

/// RULE, through `DetectDocumentText`: a serif page at the size a document's body text is set
/// at reads as the words it was drawn with.
#[tokio::test]
async fn detect_document_text_reads_a_serif_page_as_drawn() {
    a_serif_page_reads_as_drawn(
        "DetectDocumentText",
        "the serif face at 26 pixels",
        dejavu::serif::regular(),
        26.0,
    )
    .await;
}

/// The same through `AnalyzeDocument`, at the size a HEADING is set at: the two synchronous
/// read paths derive their blocks from one reading of the submitted pixels.
#[tokio::test]
async fn analyze_document_reads_a_serif_page_as_drawn() {
    a_serif_page_reads_as_drawn(
        "AnalyzeDocument",
        "the serif face at 40 pixels",
        dejavu::serif::regular(),
        40.0,
    )
    .await;
}

/// The same for a page set at the size a form's BODY TEXT is set at, which is the smallest a
/// document sets its own words at: the strokes a serif cut carries are a pixel or two there, and
/// they are still the strokes that say which letter the ink is.
#[tokio::test]
async fn detect_document_text_reads_a_small_serif_page_as_drawn() {
    a_serif_page_reads_as_drawn(
        "DetectDocumentText",
        "the serif face at 20 pixels",
        dejavu::serif::regular(),
        20.0,
    )
    .await;
}

/// The tokens of a RULED GRID set in the serif face, each reachable as a `CHILD` `WORD` of the
/// `CELL` at its own 1-based `(RowIndex, ColumnIndex)` and of no other cell.
///
/// `Block$RowIndex` is "the row in which a table cell is located. The first row position is 1"
/// and `Block$ColumnIndex` the same for its column, and a `CELL` holds its text through the
/// `CHILD` `WORD` blocks drawn inside it — so a client rebuilds the table by those two indices,
/// and a token read as something the page never drew leaves the cell it was printed in empty.
#[tokio::test]
async fn analyze_document_maps_a_serif_grid_to_the_cells_its_tokens_were_printed_in() {
    let router = harness();
    let tokens: [[&str; 3]; 3] = [
        ["APPLE", "BRICK", "CEDAR"],
        ["DELTA", "EMBER", "FLINT"],
        ["GRANT", "HAVEN", "IVORY"],
    ];
    let page = ruled_grid(&tokens, dejavu::serif::regular(), 26.0);
    let (status, body) = call(
        &router,
        "AnalyzeDocument",
        &json!({
            "Document": raster_document(&page, ImageFormat::Png),
            "FeatureTypes": ["TABLES"],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "a ruled grid in a format Textract reads must be read, got {status} with {body}"
    );
    let blocks = blocks_of(&body);
    // Every cell of the answer, by the position it reports, with the words read inside it.
    let read_in = |row: usize, column: usize| -> Vec<String> {
        blocks
            .iter()
            .filter(|block| {
                block.get("BlockType").and_then(Value::as_str) == Some("CELL")
                    && block.get("RowIndex").and_then(Value::as_u64) == Some(row as u64)
                    && block.get("ColumnIndex").and_then(Value::as_u64) == Some(column as u64)
            })
            .flat_map(|cell| {
                cell.get("Relationships")
                    .and_then(Value::as_array)
                    .map(|all| {
                        all.iter()
                            .filter(|it| it.get("Type").and_then(Value::as_str) == Some("CHILD"))
                            .filter_map(|it| it.get("Ids").and_then(Value::as_array))
                            .flatten()
                            .filter_map(Value::as_str)
                            .filter_map(|id| {
                                blocks
                                    .iter()
                                    .find(|block| {
                                        block.get("Id").and_then(Value::as_str) == Some(id)
                                    })
                                    .and_then(|word| word.get("Text"))
                                    .and_then(Value::as_str)
                                    .map(ToString::to_string)
                            })
                            .collect::<Vec<String>>()
                    })
                    .unwrap_or_default()
            })
            .collect()
    };
    for (row, line) in tokens.iter().enumerate() {
        for (column, token) in line.iter().enumerate() {
            let read = read_in(row + 1, column + 1);
            assert_eq!(
                read,
                vec![(*token).to_string()],
                "the token {token:?} printed at row {} column {} must be a CHILD WORD of the \
                 CELL at that position and of no other",
                row + 1,
                column + 1
            );
        }
    }
}

/// Draw `tokens` as a ruled grid, one token centred in each cell, set in `face` at `size`
/// pixels.
///
/// The tokens are drawn by `crate::typefaces::outline_page`, the renderer this suite already
/// reads its plain pages from — one page per token, pasted into the middle of its own cell — and
/// what this adds is the GRID: the rules a ruled table draws its cell borders with, which are
/// page structure rather than text.
fn ruled_grid(tokens: &[[&str; 3]; 3], face: &'static [u8], size: f32) -> GrayImage {
    let paper = dark_on_light();
    let (cell_width, cell_height) = ((size * 9.0) as usize, (size * 2.5) as usize);
    let margin = 30usize;
    let width = margin * 2 + cell_width * 3;
    let height = margin * 2 + cell_height * 3;
    let mut page = GrayImage::from_pixel(width as u32, height as u32, Luma([paper.background]));
    let rule = ((size / 14.0).round() as usize).max(1);
    for row in 0..=3 {
        for thick in 0..rule {
            let y = margin + row * cell_height + thick;
            for x in margin..=(margin + cell_width * 3) {
                page.put_pixel(x as u32, y as u32, Luma([paper.ink]));
            }
        }
    }
    for column in 0..=3 {
        for thick in 0..rule {
            let x = margin + column * cell_width + thick;
            for y in margin..=(margin + cell_height * 3) {
                page.put_pixel(x as u32, y as u32, Luma([paper.ink]));
            }
        }
    }
    for (row, line) in tokens.iter().enumerate() {
        for (column, token) in line.iter().enumerate() {
            let drawn = outline_page(&[token], face, size, paper);
            // Centred in its own cell: the token's own page, pasted so that its middle sits on
            // the middle of the cell, with the darker of the two levels kept wherever the two
            // overlap so that neither the rules nor the ground rub the ink out.
            let left = margin + column * cell_width + cell_width / 2 - drawn.width() as usize / 2;
            let top = margin + row * cell_height + cell_height / 2 - drawn.height() as usize / 2;
            for y in 0..drawn.height() as usize {
                for x in 0..drawn.width() as usize {
                    let (at_x, at_y) = ((left + x) as u32, (top + y) as u32);
                    if at_x >= page.width() || at_y >= page.height() {
                        continue;
                    }
                    let held = page.get_pixel(at_x, at_y).0[0];
                    let ink = drawn.get_pixel(x as u32, y as u32).0[0];
                    page.put_pixel(at_x, at_y, Luma([held.min(ink)]));
                }
            }
        }
    }
    page
}
