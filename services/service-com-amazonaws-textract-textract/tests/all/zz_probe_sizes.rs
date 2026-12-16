// SPDX-License-Identifier: CC0-1.0

//! The `FORMS` halves of a labelled NUMBER, end to end.
//!
//! `Block$EntityTypes` tells a `KEY_VALUE_SET` block's halves apart ("use the EntityType field
//! to determine if a KEY_VALUE_SET object is a KEY Block object or a VALUE Block object") and
//! `Block$Text` is "the word or line of text that's recognized by Amazon Textract", so the
//! VALUE half of a labelled field carries the characters the page drew for that value. A form
//! consumer walks `KEY_VALUE_SET` -> `EntityTypes` -> `Relationships` to pair a key with its
//! value, so a character settled inside the value's number has to be settled on the words those
//! relationships name as well — the halves are cut out of the SAME reading of the page as the
//! `LINE` and `WORD` blocks (`crate::figures_inside_a_number` pins that reading itself).
//!
//! The rows differ along the face the page is set in and the kind of number the field carries.
//!
//! TODO: this suite belongs at `tests/all/forms_halves_of_a_labelled_number.rs`; it is here
//! under this name only because the tooling that added it could create a file but not rename
//! one. Rename it on the next touch of this suite.

use image::ImageFormat;
use serde_json::{json, Value};

use crate::block_geometry::children;
use crate::document_extraction::{block_text, blocks_of, call, harness, of_type};
use crate::raster_documents::raster_document;
use crate::typefaces::{dark_on_light, outline_page};

/// The words of the `WORD` blocks `block` names as its children, joined as the page sets them.
fn child_words(blocks: &[Value], block: &Value) -> String {
    children(blocks, block)
        .iter()
        .map(|word| block_text(word))
        .collect::<Vec<&str>>()
        .join(" ")
}

/// The one `KEY_VALUE_SET` block of `blocks` whose `EntityTypes` hold `entity`.
fn half<'a>(case: &str, blocks: &'a [Value], entity: &str) -> &'a Value {
    let halves: Vec<&Value> = of_type(blocks, "KEY_VALUE_SET")
        .into_iter()
        .filter(|block| {
            block
                .get("EntityTypes")
                .and_then(Value::as_array)
                .is_some_and(|types| types.iter().any(|it| it.as_str() == Some(entity)))
        })
        .collect();
    assert_eq!(
        halves.len(),
        1,
        "case {case:?}: one labelled line is one {entity} half, got {} of them in {blocks:?}",
        halves.len()
    );
    halves[0]
}

/// RULE: the VALUE half of a labelled number spells the number the page drew, and the KEY half
/// its label — on the words the halves' own CHILD relationships name as well as in their text.
#[tokio::test]
async fn the_value_half_of_a_labelled_number_spells_the_number_drawn() {
    for (case, face, size, label, value) in [
        (
            "an amount in the reference face",
            ttf_noto_sans::REGULAR,
            26.0f32,
            "Amount:",
            "1250.50",
        ),
        (
            "a reference in another sans-serif",
            dejavu::sans::regular(),
            28.0,
            "Account Number:",
            "48213",
        ),
    ] {
        let router = harness();
        let line = format!("{label} {value}");
        let page = outline_page(&[line.as_str()], face, size, dark_on_light());
        let (status, body) = call(
            &router,
            "AnalyzeDocument",
            &json!({
                "Document": raster_document(&page, ImageFormat::Png),
                "FeatureTypes": ["FORMS"],
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a legible page must be read, got {status} with {body}"
        );
        let blocks = blocks_of(&body);
        let key = half(case, &blocks, "KEY");
        let value_half = half(case, &blocks, "VALUE");
        assert_eq!(
            child_words(&blocks, value_half),
            value,
            "case {case:?}: the VALUE half spells the number drawn, got {}",
            block_text(value_half)
        );
        assert_eq!(
            child_words(&blocks, key),
            label,
            "case {case:?}: the KEY half spells the label drawn, got {}",
            block_text(key)
        );
    }
}
