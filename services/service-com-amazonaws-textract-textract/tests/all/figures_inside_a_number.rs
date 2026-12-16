// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of the rule that every character of a word a page sets as a NUMBER is
//! reported as the figure it was drawn as.
//!
//! `Block$Text` is "the word or line of text that's recognized by Amazon Textract", so the
//! characters a `WORD` block carries are the characters the page drew. What makes a number
//! hard is that a face cuts its figures and its letters from ONE set of letterforms — the stem
//! of its `1` against the stem of its `I` and its `l`, the spine of its `5` against its `S`,
//! the ring of its `0` against its `O`, the counters of its `8` against its `B` — and the
//! detail that tells two of those apart (a flag, a terminal, a bowl a hair narrower) is a
//! fraction of a stroke at the raster a document is really set at. Which CLASS such a mark
//! belongs to is therefore the one question its own ink cannot answer, and the word it stands
//! in answers it: inside a word set from figures, the letterform the ink named is read as that
//! letterform's FIGURE — which is how a reader tells a nought from a round capital inside an
//! amount, a date or a reference at all.
//!
//! The rows of the table differ along what the rule generalises over: the face the page is set
//! in (the sans-serif the recogniser holds cuts of, and another sans-serif it holds none of),
//! the size it is set at, the kind of number drawn (an amount with a point, a date with
//! solidi, a plain reference, a figure-only total), which characters of the number share a
//! letterform with a letter, where in the number they stand, and the synchronous read path the
//! page is read through.
//!
//! Two rows are CONTROLS, and they are the other half of the rule: a token that sets LETTERS
//! against figures — a part number, a model, a grade — is read as it was drawn, because a word
//! holding a letter the face cuts no figure from is no number, and the class of its marks stays
//! the ink's to say.
//!
//! Every page here is DRAWN in this suite from known text, so each assertion is a round trip
//! through real pixels rather than a comparison with a recorded answer.

use image::ImageFormat;
use serde_json::{json, Value};

use crate::document_extraction::{blocks_of, call, harness};
use crate::raster_documents::{raster_document, texts_of};
use crate::typefaces::{dark_on_light, outline_page};

/// One row of the table: the lines drawn, how they are set, and the path they are read
/// through.
struct Case {
    name: &'static str,
    lines: &'static [&'static str],
    /// The outline face the page is set in.
    face: &'static [u8],
    /// The pixel size its characters are set at.
    size: f32,
    operation: &'static str,
    /// The `FeatureTypes` of an `AnalyzeDocument` row; empty for text detection.
    features: &'static [&'static str],
}

impl Case {
    /// A page of `lines` set in the reference face at `size`, read through text detection.
    const fn drawn(name: &'static str, lines: &'static [&'static str], size: f32) -> Self {
        Self {
            name,
            lines,
            face: ttf_noto_sans::REGULAR,
            size,
            operation: "DetectDocumentText",
            features: &[],
        }
    }
}

fn cases() -> Vec<Case> {
    vec![
        // An amount: a stem against the letter stems, and a nought against a round capital,
        // inside one word.
        Case::drawn("an amount of figures and a point", &["Total Due 1250.00"], 20.0),
        // A date: the figures stand either side of the solidus a date is written with.
        Case::drawn("a date written with solidi", &["Date 01/02/2023"], 24.0),
        // A reference of figures alone, in a labelled field.
        Case::drawn("a labelled reference of figures", &["Account Number: 48213"], 26.0),
        // The counters of an eight against the bowls of a capital b, and a nought beside them.
        Case::drawn("a reference of eights and noughts", &["Invoice 100058"], 22.0),
        // The same rule at a size where a stroke is a pixel or two, which is where the detail
        // that tells a figure from its letter is lost.
        Case::drawn("an amount set small", &["Amount 5015.50"], 14.0),
        // The crux: ANOTHER sans-serif, which is what a page rendered by any other renderer is
        // set in, so the cut that would have told the class apart is not the bank's own.
        Case {
            face: dejavu::sans::regular(),
            ..Case::drawn("an amount in another sans-serif", &["Total Due 1250.00"], 20.0)
        },
        Case {
            face: dejavu::sans::regular(),
            ..Case::drawn(
                "a reference in another sans-serif, set large",
                &["Account Number: 48213"],
                48.0,
            )
        },
        Case {
            face: dejavu::sans::regular(),
            ..Case::drawn("a date in another sans-serif", &["Date 01/02/2023"], 28.0)
        },
        // The analysis path assembles its blocks from the same reading, so a number is the same
        // number whichever synchronous path was asked.
        Case {
            operation: "AnalyzeDocument",
            features: &["FORMS"],
            ..Case::drawn("a labelled amount read through analysis", &["Amount: 1250.50"], 26.0)
        },
        // CONTROL: a token that sets letters the face cuts a figure from against figures. The
        // word holds a letter of no figure's letterform, so it is no number and every mark of
        // it is read as the ink named it.
        Case::drawn("a model and a grade of letters and figures", &["Model B2B G20"], 26.0),
        Case::drawn("a part number of letters and figures", &["Part SO2 ID8"], 26.0),
        // CONTROL, the bound of the cell rule: a token of TWO figures around one letter the
        // face cuts a figure from. Two figures are no number — a grade, a size or a model is
        // written that way as often — so the ink's own reading of the letter between them
        // stands, and the word comes back as it was drawn.
        Case::drawn(
            "tokens of two figures around one letter",
            &["Grade 2B2", "Size 1O1", "Class 5S5"],
            30.0,
        ),
    ]
}

/// The words `lines` were drawn with, in reading order.
fn drawn_words(lines: &[&str]) -> Vec<String> {
    lines
        .iter()
        .flat_map(|line| line.split_whitespace())
        .map(ToString::to_string)
        .collect()
}

/// Read one row's page and hand back its blocks.
async fn blocks_of_case(case: &Case) -> Vec<Value> {
    let router = harness();
    let page = outline_page(case.lines, case.face, case.size, dark_on_light());
    let mut request = json!({ "Document": raster_document(&page, ImageFormat::Png) });
    if !case.features.is_empty() {
        request["FeatureTypes"] = json!(case.features);
    }
    let (status, body) = call(&router, case.operation, &request).await;
    assert_eq!(
        status, 200,
        "case {:?}: a legible page must be read, got {status} with {body}",
        case.name
    );
    blocks_of(&body)
}

/// RULE: every `WORD` block of a page spells the characters that word was drawn with, so a
/// mark of a NUMBER whose letterform the face cuts a letter from as well comes back as the
/// figure — and a mark of a word that is no number comes back as the ink named it.
#[tokio::test]
async fn every_figure_of_a_number_is_reported_as_the_figure_drawn() {
    for case in cases() {
        let blocks = blocks_of_case(&case).await;
        let read = texts_of(&blocks, "WORD");
        let drawn = drawn_words(case.lines);
        assert_eq!(
            read, drawn,
            "case {:?}: the page draws the words {drawn:?}, so those are the WORD blocks it \
             reports, got {read:?}",
            case.name
        );
        let lines = texts_of(&blocks, "LINE");
        let drawn_lines: Vec<String> = case.lines.iter().map(|line| (*line).to_string()).collect();
        assert_eq!(
            lines, drawn_lines,
            "case {:?}: the LINE blocks spell the lines drawn, so a character settled inside a \
             word is settled in the line's own text too, got {lines:?}",
            case.name
        );
    }
}
