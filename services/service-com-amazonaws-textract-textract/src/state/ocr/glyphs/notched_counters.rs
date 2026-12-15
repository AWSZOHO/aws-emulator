// SPDX-License-Identifier: CC0-1.0

//! Which ground a mark's strokes ENCLOSE, as [`super::shape_of`] counts it: ground open to the
//! edge of the mark through a NOTCH against ground the character is really drawn open.
//!
//! The rule under test, over a table of inks laid out here rather than off a page: a page's own
//! rendering takes strokes away from the characters it draws, so the stroke that closes a counter
//! comes out of a small raster with a row of nothing in it and the counter behind it opens onto
//! the ground around the mark. A gap that narrow is a stroke the rendering dropped and not an
//! opening of the character, so the ground behind it is still a counter — while the mouth of a
//! `C`, the top of a `U` and the foot of an `A` are openings as wide as the ground behind them
//! and are no counters at all. The counts are what the comparison charges a character for the ink
//! a mark carries that it is not drawn with ([`super::Shape::gained_over`]) and for the ink it is
//! drawn with and the mark has not ([`super::Shape::lost_against`]), so a counter lost to a
//! dropped row reads a mark drawn around two counters as the character drawn around one.
//!
//! The rows differ along what the rule generalises over: how wide the gap is against the mark's
//! own size, and the side of the mark it falls on. That the same ink counts alike at every SIZE it
//! is drawn at is [`super::counted_at_every_size`]'s own assertion, over these same inks.

use super::*;

/// The side of the square the inks below are laid out on, in cells, and the cells the ring itself
/// stands on: 10 of 16, so a gap of one or two of them is the row or two a rendering drops out of a
/// stroke while a gap of a third of the side is the mouth a character is drawn with.
const CELLS: usize = 16;

/// One ink laid out by hand, at `scale` pixels to a cell: a ring of ink around one counter, with
/// `gap` cells of one side left out at the middle, as a rendering that drew that stroke thinner
/// than one pixel of its raster leaves it — and the RECTANGLE that ink stands in, which is the
/// mark's own box, as a mark of a page is handed to the counting.
///
/// A ring is the simplest ink there is that encloses a counter, and the stroke left with the gap
/// is the one a two-counter letterform closes its counters against.
///
/// `pub(super)`: [`super::counted_at_every_size`] asserts its own rule over these same inks rather
/// than laying out a second set of them.
pub(super) fn ring(
    scale: usize,
    gap: usize,
    side: Side,
) -> (impl Fn(isize, isize) -> f32, (usize, usize)) {
    let ink = move |x: isize, y: isize| -> f32 {
        if x < 0 || y < 0 {
            return 0.0;
        }
        let (column, row) = (x as usize / scale, y as usize / scale);
        if column >= CELLS || row >= CELLS {
            return 0.0;
        }
        let inside = (3..=12).contains(&column) && (3..=12).contains(&row);
        if !inside {
            return 0.0;
        }
        let on_the_ring = column <= 4 || column >= 11 || row <= 4 || row >= 11;
        if !on_the_ring {
            return 0.0;
        }
        // The gap: `gap` cells of one side of the ring, centred on its middle.
        let from = 8 - gap / 2;
        let along = (from..from + gap).contains(&row);
        let dropped = match side {
            Side::Right => column >= 11 && along,
            Side::Left => column <= 4 && along,
            Side::Top => row <= 4 && (from..from + gap).contains(&column),
        };
        if dropped {
            0.0
        } else {
            1.0
        }
    };
    // The ring's own extent: cells 3 through 12 of the square, which is the box the mark of a page
    // carrying this ink would be measured in.
    (ink, (3 * scale, 13 * scale - 1))
}

/// Which side of the ring the gap falls on.
///
/// `pub(super)`: see [`ring`].
#[derive(Clone, Copy, Debug)]
pub(super) enum Side {
    Left,
    Right,
    Top,
}

/// Ground open to the edge of a mark through a gap narrower than a stroke is ground the mark's
/// strokes enclose; ground open as wide as itself is an opening the character is drawn with.
#[test]
fn ground_open_through_a_notch_is_still_a_counter() {
    // (what the case is, how many cells of the side the rendering dropped, which side, how many
    //  counters the ink encloses)
    //
    // The ring stands 10 cells of [`CELLS`] on a side.
    let cases: [(&str, usize, Side, usize); 7] = [
        ("a closed ring", 0, Side::Right, 1),
        ("a ring a dropped row left a gap in", 1, Side::Right, 1),
        ("the same gap on its other side", 1, Side::Left, 1),
        ("the same gap across its top", 1, Side::Top, 1),
        // An opening the character is really drawn with: the mouth of a `C`, the top of a `U` —
        // which reaches a fifth of the mark's side even where a face draws it at the smallest
        // raster it is cut at, one pixel of a letter five pixels tall.
        ("a ring drawn open a fifth of its side", 2, Side::Right, 0),
        ("a ring drawn open a third of its side", 4, Side::Right, 0),
        ("a ring drawn open across its top", 6, Side::Top, 0),
    ];
    // The ink is laid out at the size a page of ordinary text draws a character at.
    let scale = 3usize;
    for (case, gap, side, counters) in cases {
        let (ink, (from, to)) = ring(scale, gap, side);
        let shape = shape_of(&ink, (from, to, from, to));
        assert_eq!(
            shape.holes, counters,
            "case {case:?}, {gap} cells dropped from its {side:?}: the ground the ink encloses is \
             {counters}, counted as {}",
            shape.holes
        );
        assert_eq!(
            shape.firm_holes, counters,
            "case {case:?}: the ring is drawn with a solid stroke, so every counter it encloses is \
             its own, counted as {} of {}",
            shape.firm_holes, shape.holes
        );
    }
}
