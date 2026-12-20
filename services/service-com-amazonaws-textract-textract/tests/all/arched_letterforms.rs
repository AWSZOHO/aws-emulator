// SPDX-License-Identifier: CC0-1.0

//! Reading a page whose letters are a STEM AND AN ARCH, end to end through the operation a
//! form-reading client calls.
//!
//! The rule under test, over a table of pages rather than one recorded page: `Block$Text` is
//! "the word or line of text that's recognized by Amazon Textract", so for a legible raster
//! page drawing ASCII words every `WORD` block's Text carries exactly the characters drawn —
//! and a letter a face draws as a stem carrying an ARCH over to the next stem is that letter,
//! not the narrower letterforms its stems and shoulders are shaped like.
//!
//! Why such a page is where that goes wrong: the arch of an `n`, an `m` or an `h` is the one
//! place a letter's own ink NARROWS to a single thin stroke — the shoulder runs over ground the
//! letter leaves open down to its baseline — so the column a division of that letter would
//! cross carries less ink than any other column of it, and the pieces such a division leaves
//! are letterforms of their own: the first stem with its shoulder is an `r`, the stems after it
//! an `n`. A reading that charges a division only for the ink the column carries takes that
//! division, and the page comes back with an `m` reported as `rn` — characters it never drew —
//! and, where the division falls at the end of a word, a word boundary it never set.
//!
//! The rows differ along what the rule generalises over: the face the page is set in (the
//! proportional face the recogniser holds cuts of, and a sans-serif it holds none of, which is
//! what any other renderer sets a page in), the size it is set at, and which arched letters the
//! words are built from — a single arch, the double arch of an `m`, an arch standing against
//! the crossbarred stem after it, and arches beside the round letters they share a shoulder
//! with. Every page is rendered here from known text, so each assertion is a round trip through
//! real pixels.
//!
//! What the FIGURES of a page come back as is `crate::typefaces`' assertion and
//! `crate::figures_inside_a_number`'s, so a word of figures is not asserted here a second time;
//! what this suite pins is the letters.

use image::ImageFormat;
use serde_json::json;

use crate::document_extraction::{blocks_of, call, harness};
use crate::raster_documents::{raster_document, texts_of};
use crate::typefaces::{dark_on_light, outline_page};

/// The pages the rule is asserted over.
///
/// The labelled field of a form, whose label carries the double arch of an `m` and whose first
/// word sets a single arch against the crossbarred stem after it; and a line of words built of
/// nothing but arches and the round letters they share a shoulder with.
const PAGES: &[&[&str]] = &[&["Account Number: 48213"], &["Minimum Humming"]];

/// One row of the table: the face the pages are set in and the size they are set at.
struct Row {
    name: &'static str,
    face: &'static [u8],
    size: f32,
}

/// The rows: both families of proportional face, at the sizes a document's own text is set at.
fn rows() -> Vec<Row> {
    vec![
        Row {
            name: "the reference face",
            face: ttf_noto_sans::REGULAR,
            size: 12.0,
        },
        Row {
            name: "the reference face",
            face: ttf_noto_sans::REGULAR,
            size: 14.0,
        },
        Row {
            name: "another sans-serif",
            face: dejavu::sans::regular(),
            size: 12.0,
        },
        Row {
            name: "another sans-serif",
            face: dejavu::sans::regular(),
            size: 13.0,
        },
    ]
}

/// RULE, through `AnalyzeDocument` with `FeatureTypes=[FORMS]` — the call a form-reading
/// client makes: every `WORD` block of a page of arched letters spells the word that was
/// drawn, so an arched letter is reported as itself rather than as the narrower letterforms
/// its stems and shoulders are shaped like.
#[tokio::test]
async fn the_words_of_a_page_of_arched_letters_spell_what_was_drawn() {
    let router = harness();
    for row in rows() {
        for lines in PAGES {
            let case = format!("{lines:?} in {} at {} pixels", row.name, row.size);
            let drawn: Vec<&str> = lines
                .iter()
                .flat_map(|line| line.split_whitespace())
                .collect();
            let drawing = outline_page(lines, row.face, row.size, dark_on_light());
            let (status, body) = call(
                &router,
                "AnalyzeDocument",
                &json!({
                    "Document": raster_document(&drawing, ImageFormat::Png),
                    "FeatureTypes": ["FORMS"],
                }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case}: a page in a format Textract reads must be read, got {status} \
                 with {body}"
            );
            let words = texts_of(&blocks_of(&body), "WORD");
            assert_eq!(
                words.len(),
                drawn.len(),
                "case {case}: the page sets the {} words {drawn:?} with whitespace between \
                 them and nowhere else, so it reports that many WORD blocks, got {words:?}",
                drawn.len()
            );
            for (at, (drawn, read)) in drawn.iter().zip(words.iter()).enumerate() {
                // A word of FIGURES belongs to the suites named in this module's docs: what
                // this one asserts is the letters, and a row that drew figures draws them to
                // set the letters beside them as a form's own line sets them.
                if drawn.chars().any(|ch| ch.is_ascii_digit()) {
                    continue;
                }
                assert_eq!(
                    read, drawn,
                    "case {case}: word {at} was drawn {drawn:?}, so it is reported as those \
                     characters; got {read:?} in {words:?}"
                );
            }
        }
    }
}
