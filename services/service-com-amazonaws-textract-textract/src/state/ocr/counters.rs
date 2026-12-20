// SPDX-License-Identifier: CC0-1.0

//! The COUNTERS of a run of ink: the ground a character's own strokes close around, which is
//! what tells the inside of one character from the place two of them divide
//! ([`Ink::cut_candidates`]).

use super::*;

impl Ink {
    /// Which columns of `run` cross a COUNTER its own ink encloses: ground inside the run's
    /// box that no path of ground reaches the edge of that box by.
    ///
    /// Indexed from `run.x0`. A character's counter — the bowl of a `D`, the ring of an `O`,
    /// either of a `B` — is ground its own strokes close around, so a column that crosses one
    /// runs down the INSIDE of that character ([`Ink::cut_candidates`]). Two characters set
    /// tight leave no such ground where they meet: their facing sides close nothing between
    /// them, since the ground above and below the place their strokes touch runs clear out of
    /// the line. What they leave where their sides come close WITHOUT touching is a crescent of
    /// enclosed ground narrower than any counter a stroke closes around, which is why ground
    /// narrower than [`MIN_COUNTER_WIDTH`] is none.
    pub(super) fn counters_in(&self, run: &GlyphBox, band: &InkLine, line: glyphs::Line) -> Vec<bool> {
        let least = (MIN_COUNTER_WIDTH * line.cap).round().max(1.0) as usize;
        let mut counters: Vec<bool> = vec![false; run.width()];
        for (at, wide, deep) in self.counter_patches(run, band) {
            // A counter stands no wider than it is tall, because a face closes one inside ONE
            // character's own letterform: its height is the letterform's, less the strokes above
            // and below it, while its width is less than that again — no face sets a character
            // wider than its line is tall. The ground two characters set tight enclose between
            // their FACING SIDES reaches into both of them and so stands wider than that, which
            // is what tells the pocket between two letters from the counter of one.
            if wide < least || wide > deep {
                continue;
            }
            // The columns INSIDE it: the ground's own outermost columns stand against the strokes
            // that close it, which are the sides the character ends at — a cut there divides the
            // character from what stands beside it rather than running down its inside.
            let inside = at.saturating_sub(run.x0) + 1..(at + wide).saturating_sub(run.x0 + 1);
            for column in inside {
                if let Some(counter) = counters.get_mut(column) {
                    *counter = true;
                }
            }
        }
        counters
    }

    /// Every connected patch of ground the ink of `run` ENCLOSES, as the column it starts at,
    /// how many columns it spans and how many rows it reaches.
    ///
    /// The ink that encloses is the ink of a STROKE ([`COUNTER_STROKE`]) rather than every pixel
    /// a mark is segmented through: a counter is ground a character's own strokes close around,
    /// while the ground two characters leave between their facing sides is closed by the halo
    /// their rendering spread between them — a hair of ink that is no stroke of either — so
    /// measuring the enclosure at the floor a mark is segmented through would read the pocket
    /// between two letters set tight as a counter of one letter.
    ///
    /// A run covering more of the page than [`MAX_REGION_PIXELS`] carries no patch this looks
    /// for: that is more than the characters of one line of text ever do, and the bound is the
    /// one [`Ink::regions_in`] walks the same ink under. Such a run is left to its narrowings,
    /// which is the reading it had before any of this.
    fn counter_patches(&self, run: &GlyphBox, band: &InkLine) -> Vec<(usize, usize, usize)> {
        let bottom = band.bottom.min(self.height.saturating_sub(1));
        let top = band.top.min(bottom);
        let (wide, deep) = (run.width(), bottom + 1 - top);
        if wide.saturating_mul(deep) > MAX_REGION_PIXELS {
            return Vec::new();
        }
        let mut ground: Vec<bool> = vec![false; wide * deep];
        for (at, filled) in ground.iter_mut().enumerate() {
            let (x, y) = (run.x0 + at % wide, top + at / wide);
            *filled = self.strength(x, y) < COUNTER_STROKE;
        }
        // The ground that reaches the edge of the box, walked from every edge pixel of it: what
        // is left of the ground when this is taken out is the ground the ink encloses.
        let mut open: Vec<bool> = vec![false; wide * deep];
        let mut walk: Vec<usize> = Vec::new();
        for at in 0..wide * deep {
            let (column, row) = (at % wide, at / wide);
            let edge = column == 0 || row == 0 || column + 1 == wide || row + 1 == deep;
            if edge && ground[at] && !open[at] {
                open[at] = true;
                walk.push(at);
            }
        }
        let reach = |walk: &mut Vec<usize>, taken: &mut Vec<bool>, patch: &mut Vec<usize>| {
            while let Some(at) = walk.pop() {
                patch.push(at);
                let (column, row) = (at % wide, at / wide);
                let mut step = |next: usize| {
                    if ground[next] && !taken[next] {
                        taken[next] = true;
                        walk.push(next);
                    }
                };
                if column > 0 {
                    step(at - 1);
                }
                if column + 1 < wide {
                    step(at + 1);
                }
                if row > 0 {
                    step(at - wide);
                }
                if row + 1 < deep {
                    step(at + wide);
                }
            }
        };
        let mut outside: Vec<usize> = Vec::new();
        reach(&mut walk, &mut open, &mut outside);
        // What is left: the enclosed ground, walked patch by patch.
        let mut taken = open;
        let mut patches: Vec<(usize, usize, usize)> = Vec::new();
        for start in 0..wide * deep {
            if !ground[start] || taken[start] {
                continue;
            }
            taken[start] = true;
            let mut patch: Vec<usize> = Vec::new();
            walk.push(start);
            reach(&mut walk, &mut taken, &mut patch);
            let (from, to) = patch.iter().map(|at| at % wide).fold(
                (wide, 0usize),
                |(from, to), column| (from.min(column), to.max(column)),
            );
            let (first, last) = patch.iter().map(|at| at / wide).fold(
                (deep, 0usize),
                |(first, last), row| (first.min(row), last.max(row)),
            );
            if from <= to && first <= last {
                patches.push((run.x0 + from, to + 1 - from, last + 1 - first));
            }
        }
        patches
    }
}
