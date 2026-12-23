// SPDX-License-Identifier: CC0-1.0

//! The same rule as [`super::serif_pages`] at the ENDS of the range a document's text is set
//! at: the smallest size a form's body text is set at, and the size a poster sets a word in.
//!
//! What a serif cut's own strokes do at those two ends is what this pins: at the small end the
//! rasteriser all but closes the aperture of a `G` and runs a bracketed serif into the stem it
//! belongs to, and at the large end every one of those strokes stands several pixels wide, so a
//! reading that leans on either end alone is a reading of one raster rather than of the face.
//!
//! TODO: this file belongs at `src/state/ocr/serif_pages_at_every_size.rs`, which is the module
//! it is declared as; it is reached through a `#[path]` override only because the tooling that
//! added it could create a file but not rename one. Rename it and drop the override on the next
//! touch of this module.

use super::serif_pages::{reads_as_drawn, WORDS};

/// RULE: the same page reads as the characters drawn at either end of the range a document's own
/// text is set at.
#[test]
fn a_serif_page_reads_as_drawn_at_either_end_of_the_range() {
    reads_as_drawn(
        "the size a form's body text is set at",
        WORDS,
        dejavu::serif::regular(),
        16.0,
        false,
    );
    reads_as_drawn(
        "the size a poster sets a word at",
        WORDS,
        dejavu::serif::regular(),
        60.0,
        false,
    );
}
