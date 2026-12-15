// SPDX-License-Identifier: CC0-1.0

//! Reading a page whose own rendering DROPPED one row of the stroke that closes a counter, end to
//! end through [`super::read_raster`].
//!
//! The rule under test, over a table of pages rather than one recorded page: what a mark's ink is
//! made of is evidence about which character the page drew, and a page's own rendering takes
//! strokes AWAY from the characters it draws — at the size a document is set at, a stroke thinner
//! than one pixel of its raster comes out with a row of nothing in it. Where the stroke left with
//! that gap is the one a letterform closes its counters against — the side of a `B` opposite its
//! stem, the side of an `8` — the counter behind it opens onto the ground around the mark, and
//! reading that gap as an opening the character is drawn with names the mark the character drawn
//! around one counter FEWER: a `B` comes back as a `D`, an `8` as a `0`. So the characters
//! reported are the characters drawn, whatever row of that stroke the rendering dropped.
//!
//! This is the mirror of [`super::merged_strokes`], where a rendering ADDS ink between two strokes
//! and closes ground that is no counter of the character at all: both ask that the counters
//! counted are the ones the character is drawn around rather than the ones its rendering left,
//! and the counting itself is [`super::glyphs::counted_ink`]'s and
//! [`super::glyphs::notched_counters`]' own assertion.
//!
//! The rows differ along what the rule generalises over: the face the page is set in and the
//! raster it is cut at, the characters drawn, where in the mark the dropped row falls, and
//! whether a row was dropped at all.

use embedded_graphics::mono_font::{ascii, MonoFont};

use super::test_pages::{characters, pixel_raster};
use super::*;

/// The words the rule is asserted over: the two-counter letterforms, which are the characters a
/// dropped row of a closing stroke turns into the character drawn around one counter fewer.
const WORDS: [&str; 2] = ["BB88BB", "8BB8"];

/// Where in a mark's own height the rendering dropped the row, as a share of it: the waist of a
/// two-counter letterform, where the stroke that closes its counters stands, and a row either side
/// of it. `None` is the page as the face drew it, with nothing dropped at all.
const DROPPED: [(&str, Option<f32>); 4] = [
    ("nothing dropped", None),
    ("just above its waist", Some(0.42)),
    ("at its waist", Some(0.5)),
    ("just below its waist", Some(0.58)),
];

/// The faces the pages are set in: the rasters a page of small text is drawn at
/// (`embedded_graphics::mono_font::ascii`, the source of the list).
const FACES: [(&str, &MonoFont<'static>); 2] =
    [("6x13", &ascii::FONT_6X13), ("9x15", &ascii::FONT_9X15)];

/// Drop one row of the ink of the stroke standing OPPOSITE the stem of every mark of `page`, `at`
/// of the way down it, as a rendering that drew that stroke thinner than one pixel of its raster
/// leaves it.
///
/// The stroke standing there and no more: the run of ink that row carries inwards from the mark's
/// own edge, up to a quarter of the mark's width, which is that stroke however many pixels of the
/// raster the face sets it in — never the bar a letterform draws across its whole width.
fn drop_a_row(page: &mut GrayImage, at: f32) {
    let ink = Ink::within(page, None);
    let bands = ink.text_lines().expect("a page of ink carries a line of it");
    let ground = 255u8;
    let inked = |page: &GrayImage, across: usize, down: usize| -> bool {
        across < page.width() as usize
            && down < page.height() as usize
            && page.get_pixel(across as u32, down as u32).0[0] < 128
    };
    for band in bands {
        for glyph in band.glyphs {
            let (wide, high) = (glyph.x1 + 1 - glyph.x0, glyph.y1 + 1 - glyph.y0);
            let down = glyph.y0 + (at * high as f32) as usize;
            let mut across = glyph.x1;
            for _ in 0..(wide / 4).max(1) {
                if !inked(page, across, down) {
                    break;
                }
                page.put_pixel(across as u32, down as u32, image::Luma([ground]));
                if across == glyph.x0 {
                    break;
                }
                across -= 1;
            }
        }
    }
}

/// RULE: a two-counter letterform whose closing stroke the page's own rendering left a row short
/// still reads as the character it was drawn as.
#[test]
fn a_letterform_whose_closing_stroke_lost_a_row_reads_as_that_character() {
    for (name, face) in FACES {
        for (dropped, at) in DROPPED {
            for drawn in WORDS {
                let case =
                    format!("{drawn:?} set in {name}, one row of its closing stroke {dropped}");
                let mut page = pixel_raster(&[drawn], face);
                if let Some(at) = at {
                    drop_a_row(&mut page, at);
                }
                let mut bytes = Cursor::new(Vec::new());
                page.write_to(&mut bytes, ImageFormat::Png)
                    .expect("a grey page encodes as a PNG");
                let read = read_raster(&bytes.into_inner(), ImageFormat::Png)
                    .unwrap_or_else(|error| {
                        panic!("case {case}: the page must be read, got {error:?}")
                    });
                assert_eq!(
                    characters(&read.text),
                    drawn,
                    "case {case}: the characters read are the characters drawn, got {:?}",
                    read.text
                );
            }
        }
    }
}
