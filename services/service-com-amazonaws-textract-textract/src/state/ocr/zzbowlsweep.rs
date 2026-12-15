// SPDX-License-Identifier: CC0-1.0

//! Reading a page set SMALL and enlarged with NO SMOOTHING, off the recogniser itself.
//!
//! A page captured from a screen, a thumbnail or a low-resolution scan is enlarged before it is
//! submitted, and a viewer that enlarges one by repeating its pixels — nearest-neighbour
//! resampling, which is what an image viewer, a screenshot tool or a browser with smoothing off
//! does — hands this service a page whose every stroke is a BLOCK of the enlargement's own size.
//! Nothing of the face's own anti-aliasing is reconstructed: a stroke the rasteriser drew as a row
//! of half-covered pixels at the small raster arrives as a row of half-covered blocks, and the
//! stroke that closes a counter is left with a gap in it wherever the rasteriser dropped it.
//!
//! The rule here is the module's own: the characters reported are the characters drawn, whatever
//! the page was drawn at and however it was enlarged. What this suite adds to
//! [`super::upscaled`]'s, which enlarges its pages with a reconstructing filter, is the
//! unsmoothed enlargement — where a mark is blocks of ink rather than ramps, and the counters of a
//! two-counter letterform are open to the ground around the mark wherever a block of the stroke
//! that closes them is missing.
//!
//! The rows differ along what the rule generalises over: the face the page is set in (the
//! proportional face the recogniser holds cuts of, and a sans-serif it holds none of, which is
//! what any other renderer sets a page in), the raster it was set at, and the characters drawn —
//! words of the two-counter letterforms a dropped block turns into another character, and of the
//! one-counter characters they are read as.
//!
//! TODO: this file belongs at `src/state/ocr/enlarged_without_smoothing.rs`, which is the module
//! it is declared as; it is reached through a `#[path]` override only because the tooling that
//! added it could create a file but not rename one. Rename it and drop the override on the next
//! touch of this module.

use super::test_pages::{characters, enlarged_outline_sheet};
use super::*;

/// How many times larger the pages below are made: enough that a page drawn a dozen pixels to the
/// line is legible, which is why a caller enlarges one at all.
const LARGER: u32 = 9;

/// The words the rule is asserted over: letterforms drawn around two counters (`B`, `8`), around
/// one (`A`, `D`, `G`, `R`), and around none (`C`, `E`, `H`, `I`), so a reading that takes a
/// dropped block for an opening of the character shows up as the character drawn around one
/// counter fewer.
const WORDS: [&str; 2] = ["BIRCH", "BADGE8"];

/// Draw `line` with the outline face `face` at `size` pixels, as a renderer sets a page of small
/// text, and enlarge it [`LARGER`] times by REPEATING its pixels.
///
/// The drawing is [`enlarged_outline_sheet`]'s, with the enlargement's filter set to the
/// nearest-neighbour resampling this suite is about: a sheet sized for a PAGE rather than for the
/// text it carries, which is how a caller's own renderer hands one over.
fn page(line: &str, face: &[u8], size: f32) -> Vec<u8> {
    // A sheet wide enough for the line at that size, with its text standing in one corner of it.
    let width = (size * 1.4 * line.chars().count() as f32).ceil() as usize + 40;
    let pitch = (size * 1.6).ceil() as usize;
    enlarged_outline_sheet(
        &[line],
        face,
        size,
        (width, pitch),
        LARGER,
        image::imageops::FilterType::Nearest,
    )
}

/// Read every word of [`WORDS`] set in `face` at each of `sizes`, enlarged without smoothing, and
/// assert the characters reported are the characters drawn.
fn every_word_reads_as_drawn(name: &str, face: &'static [u8], sizes: &[f32]) {
    for size in sizes {
        for word in WORDS {
            let case =
                format!("{word:?} in {name} at {size} pixels, enlarged {LARGER} times unsmoothed");
            let read = read_raster(&page(word, face, *size), ImageFormat::Png)
                .unwrap_or_else(|error| panic!("case {case}: the page must be read, got {error:?}"));
            assert_eq!(
                characters(&read.text),
                *word,
                "case {case}: the characters drawn must be the characters read, got {:?}",
                read.text
            );
        }
    }
}

/// RULE: a page set small in the reference face and enlarged by repeating its pixels reads as the
/// characters it was drawn with.
#[test]
fn an_unsmoothed_enlargement_reads_the_characters_drawn() {
    every_word_reads_as_drawn("the reference face", ttf_noto_sans::REGULAR, &[12.0, 13.0]);
}

/// The same for a page set in a face the recogniser holds NO template of, which is what a document
/// rendered by any other renderer is set in.
#[test]
fn an_unsmoothed_enlargement_of_another_face_reads_the_characters_drawn() {
    every_word_reads_as_drawn("another sans-serif", dejavu::sans::regular(), &[12.0, 13.0]);
}
