// SPDX-License-Identifier: CC0-1.0

//! What the ink of the bank's own cuts carries BESIDE ITS STEM: the measure [`super::profile_of`]
//! takes, over every face the bank holds.
//!
//! The rule under test: a stroke a face draws BESIDE a stem, clear of either end of it — the
//! crossbar of a `t` or an `f` — is a stroke of the letterform, while whatever a face sets at the
//! very END of a stem — the serif of a capital i, the foot of a small l, the flag of a figure one,
//! the shoulder of an `r` — is the end of the stem. That is what lets a mark carrying a stroke
//! along its stem be read as the character that draws one ([`super::drawing_the_marks_spur`]) while
//! a bare stem is left to the face and to the word it stands in ([`super::StemSet`]): if the serif
//! of a capital i answered as a crossbar, the correction would read every serifed stem as a `t`.
//!
//! The cases are the bank's own faces — four families at a few dozen rasters and weights between
//! them, from a letter five pixels tall to one rasterised at forty-eight — so they span the family,
//! the raster, the weight and the letterform.
//!
//! TODO: this file belongs at `src/state/ocr/glyphs/strokes_beside_a_stem.rs`, which is the module
//! it is declared as; it is reached through a `#[path]` override only because the tooling that
//! added it could create a file but not rename one. Rename it and drop the override on the next
//! touch of this module.

use super::*;

/// The characters a face draws as a stem AND ONE STROKE MORE, with that stroke standing clear of
/// either end of the stem: the crossbar of a `t` and of an `f`.
///
/// Source: the letterforms this module's own docs name, over the bank's cuts of them. The shoulder
/// of an `r` is no part of it: a face sets it at the very TOP of that letter's stem, which is an
/// end of the stem and not a stroke along it.
const CARRY_A_STROKE: &[char] = &['t', 'f'];

/// The characters a face may draw as NOTHING BUT A STEM, whatever it sets at the end of it: the
/// capital i, the small l and the bar, which a face gives a serif or a foot and no more.
///
/// The figure one is left out: a face may draw its flag as a stroke reaching a good way DOWN the
/// stem rather than standing at the top of it, which is a stroke along the stem and no end of one.
const CARRY_NONE: &[char] = &['I', 'l', '|'];

/// Every cut of `ch` the bank holds whose ink is STEM INK at all ([`Mark::is_stem_ink`]): the cuts
/// this measure is about, since what ink of another shape carries beside its own median row is the
/// letterform itself.
fn stem_cuts(ch: char) -> Vec<&'static Cut> {
    bank()
        .iter()
        .filter(|glyph| glyph.ch == ch)
        .flat_map(|glyph| glyph.faces.iter())
        .filter(|cut| cut.ink.is_stem_ink())
        .collect()
}

/// RULE: no cut of a character a face draws as a BARE STEM carries a stroke along that stem — a
/// serif, a foot or the row a rasteriser rounds out at either end of a one-pixel stem is the end of
/// the stem, at every raster the bank holds the character at.
#[test]
fn a_bare_stem_carries_no_stroke_along_it() {
    for ch in CARRY_NONE {
        let cuts = stem_cuts(*ch);
        assert!(
            !cuts.is_empty(),
            "case {ch:?}: the bank must hold cuts of it whose ink is a stem"
        );
        for cut in cuts {
            assert!(
                !cut.ink.carries_a_spur(),
                "case {ch:?} as face {} cuts it: a face draws it as a bare stem, so nothing beside \
                 that stem is a stroke of its own; its upright is {:.2} and its bands are {:?}",
                cut.face,
                cut.ink.profile.upright,
                cut.ink.profile.bands,
            );
        }
    }
}

/// RULE: a character a face draws as a stem AND ONE STROKE MORE is cut, at the rasters a document's
/// own text is set at, with that stroke standing clear of either end of the stem — so a mark
/// carrying one has a character of the bank to be read as.
///
/// Not EVERY cut of them: at the smallest rasters a face is cut at, a crossbar is one pixel either
/// side of a one-pixel stem, which is the very row a rasteriser rounds out at the end of a bare
/// stem, and nothing about such ink tells the two apart. What the reading needs is that the
/// character is cut with its stroke where a page of ordinary text draws it, which is what this
/// asserts: a good part of the cuts of each of them, the ones a document is set in included.
#[test]
fn a_stem_and_one_stroke_more_is_cut_with_that_stroke() {
    for ch in CARRY_A_STROKE {
        let cuts = stem_cuts(*ch);
        assert!(
            !cuts.is_empty(),
            "case {ch:?}: the bank must hold cuts of it whose ink is a stem and one stroke more"
        );
        let carried: Vec<usize> = cuts
            .iter()
            .filter(|cut| cut.ink.carries_a_spur())
            .map(|cut| cut.face)
            .collect();
        assert!(
            carried.len() * 2 > cuts.len(),
            "case {ch:?}: a face draws it as a stem and one stroke more, so most of the {} cuts of \
             it whose ink is a stem must carry that stroke beside the stem; only {} do ({carried:?})",
            cuts.len(),
            carried.len(),
        );
    }
}
