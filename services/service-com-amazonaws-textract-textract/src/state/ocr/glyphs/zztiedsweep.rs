// SPDX-License-Identifier: CC0-1.0

//! What a mark's ink is made of, counted at every SIZE the same letterform is drawn at: the counts
//! [`super::shape_of`] takes off the pixels of a page.
//!
//! The rule under test, over a table of inks rather than one: the strokes a mark's ink falls into
//! and the counters they enclose are properties of the LETTERFORM and not of the raster it was
//! drawn on, so one letterform drawn small, drawn large and drawn as large as a page counts alike
//! — including the gap a rendering leaves where it drew a stroke thinner than one pixel of its
//! raster, which is a notch of the mark at every size of it ([`super::EDGE_NOTCH`]). The counts are
//! what the comparison charges a character for the ink a mark carries that it is not drawn with and
//! for the ink it is drawn with and the mark has not, so a count that drifted with the size would
//! read one page's text as another page's characters.
//!
//! What makes that worth asserting is that the counting is BOUNDED: a mark as large as a page is
//! counted at one pixel in every few of it ([`super::MAX_MARK_SAMPLES`]), so the ink a large mark
//! is counted over is a sample of it rather than the whole.
//!
//! The rows differ along what the rule generalises over: the size the ink is drawn at, the gap its
//! rendering left in the stroke that closes its counter, and which side of the mark that gap falls
//! on.
//!
//! TODO: this file belongs at `src/state/ocr/glyphs/counted_at_every_size.rs`, which is the module
//! it is declared as; it is reached through a `#[path]` override only because the tooling that
//! added it could create a file but not rename one. Rename it and drop the override on the next
//! touch of this module.

use super::notched_counters::{ring, Side};
use super::*;

/// The sizes one cell of the laid-out ink is drawn at, in pixels: a page of small text, a page of
/// ordinary text, and one drawn so large that the counting samples it rather than reading every
/// pixel of it.
const SIZES: [usize; 4] = [1, 3, 9, 24];

/// RULE: one letterform counts alike at every size it is drawn at.
#[test]
fn the_same_ink_counts_alike_at_every_size() {
    // (what the case is, how many cells of the side the rendering dropped, which side)
    let cases: [(&str, usize, Side); 5] = [
        ("a closed ring", 0, Side::Right),
        ("a ring a dropped row left a gap in", 1, Side::Right),
        ("the same gap on its other side", 1, Side::Left),
        ("the same gap across its top", 1, Side::Top),
        ("a ring drawn open a third of its side", 4, Side::Right),
    ];
    for (case, gap, side) in cases {
        let counted: Vec<(usize, usize, usize)> = SIZES
            .iter()
            .map(|scale| {
                let (ink, (from, to)) = ring(*scale, gap, side);
                let shape = shape_of(&ink, (from, to, from, to));
                (shape.strokes, shape.holes, shape.firm_holes)
            })
            .collect();
        let smallest = counted[0];
        for (scale, counts) in SIZES.iter().zip(counted.iter()) {
            assert_eq!(
                *counts, smallest,
                "case {case:?} with {gap} cells dropped from its {side:?}: the strokes and \
                 counters of one letterform are the same at every size it is drawn at, counted as \
                 {counts:?} at {scale} pixels a cell against {smallest:?} at {} pixels a cell",
                SIZES[0]
            );
        }
    }
}
