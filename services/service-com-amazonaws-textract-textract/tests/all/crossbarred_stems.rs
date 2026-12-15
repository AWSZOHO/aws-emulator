// SPDX-License-Identifier: CC0-1.0

//! Reading a page whose letters are a STEM AND ONE STROKE MORE, end to end through the operation
//! the form-reading client calls.
//!
//! The rule under test, over a table of pages rather than one recorded page: `Block$Text` is "the
//! word or line of text that's recognized by Amazon Textract", so for a legible raster page
//! drawing ASCII words every `WORD` block's Text carries exactly the characters drawn — and a
//! character a face draws as a stem AND ONE STROKE MORE, the crossbar of a `t`, is that character
//! and not the bare stem its ink is nearly all of, however short the page's own rendering left
//! that one stroke.
//!
//! Why a page of SMALL text: at the rasters a document's own text is set at, the crossbar of a `t`
//! is one pixel tall and reaches a pixel or so either side of the stem, and a rendering takes part
//! of either end of it away. That ink covers a fraction of the frame the recogniser compares its
//! grids on, so the measure that names a mark cannot see it, and a mark read as a bare stem inside
//! a word is then read as the letter its ink is nearest — the bare stem again. A client reading the
//! `Name` field of a form gets a name the document does not state, and nothing in the response
//! signals it: the WORD `Confidence` does not mark the mark as doubtful and the LINE text is
//! assembled from the same reading.
//!
//! The rows differ along what the rule generalises over: the face the page is set in (the
//! proportional face the recogniser holds cuts of, and a sans-serif it holds none of, which is what
//! any other renderer sets a page in) and the size it is set at. Every page is rendered here from
//! known text, so each assertion is a round trip through real pixels. What the ink of ONE such mark
//! is measured to carry is the unit assertion of `src/state/ocr/glyphs/crossbarred_stems.rs`.

use image::ImageFormat;
use serde_json::json;

use crate::document_extraction::{blocks_of, call, harness};
use crate::raster_documents::{raster_document, texts_of};
use crate::typefaces::{dark_on_light, outline_page};

/// The lines every page here is drawn from: a labelled field whose value holds a crossbarred stem
/// between two letters of its own word, which is the page a form-reading client submits.
///
/// The field and nothing else: what the figures of a page come back as is
/// `crate::typefaces`' assertion and `crate::zzz_corpus_probe`'s, and a page that drew them here
/// would assert that rule over again.
const LINES: &[&str] = &["Name: John Smith"];

/// One row of the table: the face the page is set in and the size it is set at.
struct Page {
    name: &'static str,
    face: &'static [u8],
    size: f32,
}

/// The rows: both families of proportional face, at the sizes a page of small text is set at.
fn pages() -> Vec<Page> {
    vec![
        Page {
            name: "the reference face",
            face: ttf_noto_sans::REGULAR,
            size: 12.0,
        },
        Page {
            name: "the reference face",
            face: ttf_noto_sans::REGULAR,
            size: 16.0,
        },
        Page {
            name: "another sans-serif",
            face: dejavu::sans::regular(),
            size: 13.0,
        },
        Page {
            name: "another sans-serif",
            face: dejavu::sans::regular(),
            size: 18.0,
        },
    ]
}

/// The word of [`LINES`] that carries the crossbarred stem: the VALUE of the field, which is what
/// the client follows the key's relationship to read.
const VALUE: &str = "Smith";

/// RULE, through `AnalyzeDocument` with `FeatureTypes=[FORMS]` — the call a form-reading client
/// makes: the `WORD` blocks of a page of small text spell the words that were drawn, so the value
/// of the field spells its crossbarred stem rather than the bare stem its ink is nearly all of.
#[tokio::test]
async fn the_words_of_a_small_page_read_for_forms_spell_what_was_drawn() {
    let router = harness();
    for page in pages() {
        let case = format!("{LINES:?} in {} at {} pixels", page.name, page.size);
        let drawn = outline_page(LINES, page.face, page.size, dark_on_light());
        let (status, body) = call(
            &router,
            "AnalyzeDocument",
            &json!({
                "Document": raster_document(&drawn, ImageFormat::Png),
                "FeatureTypes": ["FORMS"],
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case}: a page in a format Textract reads must be read, got {status} with {body}"
        );
        let words = texts_of(&blocks_of(&body), "WORD");
        assert!(
            words.iter().any(|word| word == VALUE),
            "case {case}: the page draws {VALUE:?} with no whitespace in it, so one WORD block \
             must spell it; got {words:?}"
        );
    }
}
