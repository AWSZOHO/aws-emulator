// SPDX-License-Identifier: CC0-1.0

//! Reading a page whose letters are a STEM AND ONE STROKE MORE, drawn SMALL and ENLARGED, off the
//! recogniser itself.
//!
//! The rule is the module's own: the characters reported are the characters drawn. What this suite
//! adds to the others' rows is the letter a face draws as a stem AND ONE STROKE MORE — the crossbar
//! of a `t` — on a page drawn at the raster a screen or a small scan sets one and enlarged to be
//! legible. At that raster the crossbar is one pixel tall and reaches a pixel or so either side of
//! the stem, and the enlargement spreads it into a ramp whose ends fall under the floor that tells
//! ink from ground: what is left is a stem carrying a sliver, which every measure taken over the
//! recogniser's grids puts nearer a BARE stem — a capital i, a small l, a figure one, a bar — than
//! the character the page drew, since the blur that lets a stroke landing half a cell off its
//! template's still meet it spreads that sliver over the cells beside it. A mark read as a bare
//! stem inside a word is then read as the letter its ink is nearest ([`super::settle_stems`]),
//! which is the bare stem again, so the drawn letter is unrecoverable from the response.
//!
//! The rows differ along what the rule generalises over: the face the page is set in (the
//! proportional face the recogniser holds cuts of, and a sans-serif it holds none of), the size it
//! was drawn at before it was enlarged, and the characters the lines are set with. What ONE such
//! mark's ink is measured to carry is [`super::glyphs::crossbarred_stems`]' assertion, and the same
//! rule over the service's own wire is `tests/all/crossbarred_stems.rs`.

use super::test_pages::{characters, enlarged_outline_sheet};
use super::*;

/// How many times larger the pages below are made: enough that a page drawn a dozen pixels to the
/// line is legible, which is why a caller enlarges one at all.
const LARGER: u32 = 6;

/// The lines the rows are set from: a labelled field whose value holds a crossbarred stem between
/// two letters of its own word, and a date beside it.
const LINES: &[&str] = &["Name: John Smith", "Date: 01/02/2024"];

/// Draw [`LINES`] with the outline face `face` at `size` pixels on a sheet sized for a PAGE, and
/// enlarge it `larger` times with the Lanczos resampling an image editor, a viewer or a browser
/// enlarges a page with.
fn page(face: &[u8], size: f32, larger: u32) -> Vec<u8> {
    let width = (size * 1.4 * LINES.iter().map(|line| line.chars().count()).max().unwrap_or(0) as f32)
        .ceil() as usize
        + 40;
    let pitch = (size * 1.6).ceil() as usize;
    enlarged_outline_sheet(
        LINES,
        face,
        size,
        (width, pitch),
        larger,
        image::imageops::FilterType::Lanczos3,
    )
}

/// Read [`LINES`] set in `face` at `size`, enlarged `larger` times, and assert the characters
/// reported are the characters drawn.
fn the_lines_read_as_drawn(name: &str, face: &'static [u8], size: f32, larger: u32) {
    let case = format!("{LINES:?} in {name} at {size} pixels, enlarged {larger} times");
    let read = read_raster(&page(face, size, larger), ImageFormat::Png)
        .unwrap_or_else(|error| panic!("case {case}: the page must be read, got {error:?}"));
    let lines: Vec<&str> = read.text.lines().collect();
    assert_eq!(
        lines.len(),
        LINES.len(),
        "case {case}: a page of {} lines of ink is read as that many lines, got {:?}",
        LINES.len(),
        read.text
    );
    for (at, (drawn, read)) in LINES.iter().zip(lines.iter()).enumerate() {
        assert_eq!(
            characters(read),
            characters(drawn),
            "case {case}: line {at} was drawn {drawn:?}, got {read:?}"
        );
    }
}

/// RULE: a page of such letters drawn small in the reference face and ENLARGED reads as the
/// characters it was drawn with.
#[test]
fn an_enlarged_page_of_crossbarred_stems_reads_as_drawn() {
    the_lines_read_as_drawn("the reference face", ttf_noto_sans::REGULAR, 12.0, LARGER);
}

/// The same a size up, where the crossbar is a pixel or so more of the raster it was drawn at.
#[test]
fn an_enlarged_page_of_crossbarred_stems_reads_as_drawn_a_size_up() {
    the_lines_read_as_drawn("the reference face", ttf_noto_sans::REGULAR, 16.0, LARGER);
}

/// The same page submitted AS IT WAS DRAWN, in a face the recogniser holds NO template of — which
/// is what a document rendered by any other renderer is set in, and where nothing spreads the
/// crossbar at all: there is no more of it than the pixel the rasteriser gave it.
#[test]
fn a_small_page_of_crossbarred_stems_of_another_face_reads_as_drawn() {
    the_lines_read_as_drawn("another sans-serif", dejavu::sans::regular(), 13.0, 1);
}
