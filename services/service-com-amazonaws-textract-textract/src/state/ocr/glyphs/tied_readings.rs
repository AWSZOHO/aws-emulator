// SPDX-License-Identifier: CC0-1.0

//! Which of two characters the blurred grids left TIED a mark is read as, as [`super::settled`]
//! settles it.
//!
//! The rule under test, over a table of pairs and of inks rather than one of either: where the ink
//! as each character is really drawn separates two characters the grids left TIED, that is the
//! reading; and where it does not, the reading is the one standing ahead on the measure the naming
//! is SCORED by, so long as the ink as drawn does not put it behind. The order the narrowing
//! happened to hold the two in settles nothing either way: the shortlist is ranked on a coarse
//! measure of the grids as they stand, so letting its order decide names one character for another
//! over the place a step that is NOT the measure the answer is scored by happened to give it —
//! which is how a mark drawn around two counters comes back as the character drawn around one.
//!
//! The inks the rule is asserted over are the bank's own cuts, searched for the ones that really
//! do leave the pair within a hair on both of the measures the ink is asked for: a mark that
//! stands between two characters that way is what a page set in a face the bank holds no cut of
//! leaves, and the point of the row is that NEITHER measure of the ink decides it.
//!
//! The rows differ along what the rule generalises over: which pair of characters is tied, which
//! of the two the grids put ahead, and which ink of the bank leaves them tied — letters, figures
//! and marks of punctuation alike, at every raster and weight the bank cuts them at.

use super::*;

/// The pairs the rule is asserted over: characters a face cuts from one letterform and a stroke,
/// which is what the blurred grids leave tied — the waist of a `B` against the bowl of a `D`, the
/// spine of an `8` against the ring of a `0`, the bar of a `G` against the mouth of a `C`, the leg
/// of an `R` against the bowl of a `P`.
const PAIRS: [(char, char); 4] = [('B', 'D'), ('8', '0'), ('G', 'C'), ('R', 'P')];

/// How well the character the grids put AHEAD agreed with the mark.
const AHEAD: f32 = 0.90;

/// And how well the one they put BEHIND did: inside [`super::TIED`] of it, which is what the
/// narrowing leaves tied.
const BEHIND: f32 = AHEAD - TIED / 2.0;

/// How many inks of the bank one pair is asserted over: enough that the row is not one ink's
/// coincidence, and bounded, since every ink of the bank is measured against the whole bank.
const INKS: usize = 4;

/// The character `ch`, scored at `score`, as the naming holds a candidate.
fn candidate(ch: char, score: f32) -> Candidate {
    let held = bank()
        .iter()
        .position(|glyph| glyph.ch == ch)
        .unwrap_or_else(|| panic!("the bank holds {ch:?}"));
    Candidate {
        ch,
        held,
        score,
        face: bank()[held].faces.first().map(|cut| cut.face),
        only_class: false,
    }
}

/// RULE: where the ink as each character is drawn leaves a tied pair undecided, the reading is the
/// character the grids put ahead — whichever order the narrowing held the two in.
#[test]
fn a_tied_reading_is_the_character_the_grids_put_ahead() {
    for (one, other) in PAIRS {
        for (ahead, behind) in [(one, other), (other, one)] {
            let (ahead, behind) = (candidate(ahead, AHEAD), candidate(behind, BEHIND));
            // The inks of the bank that leave this pair tied on the ink as each character is
            // really drawn — within a hair of each other and not separated by the stroke the two
            // are drawn apart by — with the character the grids put ahead no further from that ink
            // than the other.
            let undecided = bank()
                .iter()
                .flat_map(|glyph| glyph.faces.iter().map(move |cut| (glyph.ch, cut)))
                .filter(|(_, cut)| {
                    let sharp_of = |candidate: &Candidate| {
                        sharp_against(&cut.ink, &bank()[candidate.held], 0.0)
                    };
                    told_apart(&cut.ink, &behind, &ahead).is_none()
                        && sharp_of(&ahead) >= sharp_of(&behind)
                        && sharp_of(&ahead) - sharp_of(&behind) <= ALIKE_SHARP
                })
                .take(INKS);
            let mut rows = 0usize;
            for (drawn, cut) in undecided {
                let case = format!(
                    "the cut of {drawn:?} in face {}, with {:?} ahead of {:?} on the grids",
                    cut.face, ahead.ch, behind.ch
                );
                let forward = settled(&cut.ink, &[ahead, behind], None)
                    .unwrap_or_else(|| panic!("case {case}: a candidate is settled on"));
                let backward = settled(&cut.ink, &[behind, ahead], None)
                    .unwrap_or_else(|| panic!("case {case}: a candidate is settled on"));
                assert_eq!(
                    forward.ch, ahead.ch,
                    "case {case}: the ink as each character is drawn separates the two neither by \
                     the stroke they are drawn apart by nor by a hair of agreement, so the reading \
                     is the character the grids put ahead, got {:?}",
                    forward.ch
                );
                assert_eq!(
                    backward.ch, ahead.ch,
                    "case {case}: and the same held the other way about, so that the order the \
                     narrowing happened to hold the two in settles nothing, got {:?}",
                    backward.ch
                );
                rows += 1;
            }
            assert!(
                rows > 0,
                "the bank must hold ink that leaves {:?} and {:?} undecided by the ink as each of \
                 them is drawn, or there is nothing for the grids to have settled",
                ahead.ch,
                behind.ch
            );
        }
    }
}
