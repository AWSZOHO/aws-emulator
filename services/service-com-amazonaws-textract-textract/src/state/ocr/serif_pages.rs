// SPDX-License-Identifier: CC0-1.0

//! Reading a page set in a SERIF face, off the recogniser itself.
//!
//! THE RULE UNDER TEST: `Block$Text` is "the word or line of text that's recognized by Amazon
//! Textract", so the characters reported are the characters the page DREW — whatever typeface
//! drew them. A serif face is no cut of a grotesque: its `C` and `S` carry bracketed serifs
//! where a grotesque cuts a bare terminal, the bar and spur of its `G` all but close the
//! aperture a grotesque leaves wide open, its `I` stands on a foot, and its strokes are
//! modulated. Those are the very strokes that tell one round letter from another, so a page set
//! in a serif face and matched against grotesque letterforms alone is read as the grotesque
//! letter each of its letters stands NEAREST — a `C` read as a `G`, a `G` as an `O` — and the
//! words of a document set in the face most printed documents are set in come back spelling
//! something the page never drew.
//!
//! The rows differ along what the rule generalises over: the size the page is set at, from the
//! size a form's body text is set at to the size a heading is; the WEIGHT of the cut; how many
//! words stand on a line; and whether the page's strokes kept their anti-aliased edge or arrived
//! as bare ink and ground. Every page is rendered here from known text, so each assertion is a
//! round trip through real pixels.
//!
//! The words are set with the letterforms a serif cut draws differently from a grotesque — a
//! `C`, a `G`, an `S`, a `Q`, a `Z`, a `K`, a `B`, a bare stem — and the same rule over the
//! service's own wire is `tests/all/serif_typeface.rs`.

use super::test_pages::{characters, outline_text_page};
use super::*;

/// The words the rule is asserted over: a run of capitals each, standing around the letterforms
/// a serif face cuts with a stroke a grotesque does not draw.
pub(super) const WORDS: &[&str] = &["COPPER", "SIGNAL", "LEDGER", "BRICK", "QUARTZ", "GRANITE"];

/// The same page with every stroke's anti-aliased edge taken off it: a pixel is ink or it is
/// ground, which is what a bilevel render hands over.
fn bare_ink(page: &image::GrayImage) -> image::GrayImage {
    let mut bare = page.clone();
    for pixel in bare.pixels_mut() {
        pixel.0[0] = if pixel.0[0] < 128 { 0 } else { 255 };
    }
    bare
}

/// What a page reads as, one line per line of ink, with the whitespace the separation reports
/// normalised to one space.
fn read_as(page: &image::GrayImage, case: &str) -> Vec<String> {
    read_pixels(page)
        .unwrap_or_else(|error| panic!("case {case}: the page must be read, got {error:?}"))
        .text
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<&str>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect()
}

/// Assert the page `lines` drawn in `face` at `size` reads as the lines it was drawn with.
pub(super) fn reads_as_drawn(case: &str, lines: &[&str], face: &[u8], size: f32, bilevel: bool) {
    let page = outline_text_page(lines, face, size);
    let page = if bilevel { bare_ink(&page) } else { page };
    let read = read_as(&page, case);
    let drawn: Vec<String> = lines
        .iter()
        .map(|line| line.split_whitespace().collect::<Vec<&str>>().join(" "))
        .collect();
    assert_eq!(
        read, drawn,
        "case {case}: the characters drawn must be the characters read, got {read:?}"
    );
    // And the characters of the page, with the separation's own whitespace left out: a word
    // the reading spelled with a letter the page never drew fails here whatever the separation
    // made of the gaps.
    assert_eq!(
        characters(&read.join("")),
        characters(&drawn.join("")),
        "case {case}: every character of the page must be read as drawn"
    );
}

/// RULE: a page set in the serif face at the size a document's body text is set at reads as the
/// words it was drawn with, one word to a line and several.
#[test]
fn a_serif_page_reads_as_the_characters_drawn() {
    reads_as_drawn(
        "one word a line at 20 pixels",
        WORDS,
        dejavu::serif::regular(),
        20.0,
        false,
    );
    reads_as_drawn(
        "three words a line at 32 pixels",
        &["COPPER SIGNAL LEDGER", "BRICK QUARTZ GRANITE"],
        dejavu::serif::regular(),
        32.0,
        false,
    );
}

/// The same at the size a HEADING is set at, and in the BOLD cut: the serifs a face carries are
/// its own strokes at any size and any weight — the bank holds the family's regular cut alone
/// ([`super::glyphs`]), so a page set in its bold one is read against those same letterforms.
#[test]
fn a_serif_page_reads_as_drawn_at_every_size_and_weight() {
    reads_as_drawn(
        "one word a line at 48 pixels",
        WORDS,
        dejavu::serif::regular(),
        48.0,
        false,
    );
    reads_as_drawn(
        "the bold cut at 26 pixels",
        WORDS,
        dejavu::serif::bold(),
        26.0,
        false,
    );
}

/// The same for a page whose strokes arrived as BARE INK: a bilevel render carries no
/// anti-aliased edge for the comparison to lean on, and the letterforms are still the
/// letterforms the page drew.
#[test]
fn a_serif_page_of_bare_ink_reads_as_the_characters_drawn() {
    reads_as_drawn(
        "bare ink at 26 pixels",
        WORDS,
        dejavu::serif::regular(),
        26.0,
        true,
    );
}
