// SPDX-License-Identifier: CC0-1.0

//! WHOSE step a bounded drain takes, when more work is owed than one drain performs.
//!
//! # The rule
//!
//! Every cross-service drain in this crate is bounded — [`super::MAX_TASK_STEPS_PER_CALL`]
//! steps of the Amazon ECS task plane, [`super::MAX_DISPATCH_STEPS_PER_CALL`] of the service
//! job plane — because each step is a request into this same process, so how many ONE call
//! makes has to be fixed rather than decided by how many jobs the store happens to hold. What
//! a drain leaves behind keeps the clock pump awake and is picked up by the next one
//! ([`super::job_clock`]).
//!
//! That bound only holds the COST of one drain. It must not decide WHICH jobs are served: a
//! store holding more live jobs than one drain's bound owes work to every one of them, and a
//! walk that always starts at the same end serves the same jobs every time — so a job whose id
//! sorts behind a bound's worth of other live jobs would be left owing its step for as long as
//! those jobs keep being replaced, which is a job that never runs and never ends.
//!
//! So a walk CONTINUES WHERE THE LAST ONE STOPPED: the candidates are visited in id order from
//! just after the id the previous walk stopped at, wrapping once, so every job owed a step is
//! reached within as many drains as its number divided by the bound — whatever its id is, and
//! however many jobs are live beside it. The order inside one walk is still the ids', so which
//! steps one drain takes follows from the store and never from how a map happened to be
//! iterated.

/// Where one bounded drain's walk STOPPED, so the next walk continues from there.
///
/// One of these per bounded drain of a store
/// ([`super::ComAmazonawsBatchAwsbatchv20160810State`] holds one for each): this store's own
/// bookkeeping about whose turn it is, not a modelled member, so nothing a caller reads is
/// decided by it.
#[derive(Debug, Default, Clone)]
pub struct DrainTurn {
    /// The id the last walk stopped at — the last candidate it examined, whether or not that
    /// candidate owed a step — and `None` before any walk has been made.
    stopped_at: Option<String>,
}

impl DrainTurn {
    /// `candidates` in the order THIS walk visits them: id order, begun just after the id the
    /// last walk stopped at and wrapped once, so the jobs a bounded walk could not reach last
    /// time are the ones it reaches first now.
    pub fn in_turn(&self, mut candidates: Vec<String>) -> Vec<String> {
        candidates.sort();
        let Some(stopped_at) = self.stopped_at.as_deref() else {
            return candidates;
        };
        // Everything at or before the id the last walk stopped at has had its turn, so this one
        // begins at the first candidate after it — and an id the store no longer holds leaves
        // the walk beginning at whatever took its place in the order.
        let start = candidates.partition_point(|id| id.as_str() <= stopped_at);
        candidates.rotate_left(start);
        candidates
    }

    /// Record that a walk stopped at `id`, so the next one begins after it.
    pub fn stopped_at(&mut self, id: &str) {
        self.stopped_at = Some(id.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a bounded walk continues where the last one stopped, so every candidate is reached
    /// within the walks its number divided by the bound takes — whatever its id.
    #[test]
    fn every_candidate_is_reached_within_the_walks_its_number_takes() {
        /// One row: how many candidates are owed a step, and how many steps one walk performs.
        struct Row {
            case: &'static str,
            candidates: usize,
            bound: usize,
        }
        // The rows differ along what the rule generalises over: how the work compares with one
        // walk's bound — far past it, exactly at it, one past it, under it (where one walk
        // serves everything), and a bound of one, which serves a single candidate per walk.
        const ROWS: &[Row] = &[
            Row {
                case: "four times the bound of candidates",
                candidates: 32,
                bound: 8,
            },
            Row {
                case: "exactly one bound of candidates",
                candidates: 8,
                bound: 8,
            },
            Row {
                case: "one candidate past the bound",
                candidates: 9,
                bound: 8,
            },
            Row {
                case: "fewer candidates than one walk performs",
                candidates: 3,
                bound: 8,
            },
            Row {
                case: "a bound of one, which serves one candidate per walk",
                candidates: 5,
                bound: 1,
            },
        ];
        for row in ROWS {
            let ids: Vec<String> = (0..row.candidates)
                .map(|index| format!("job-{index:04}"))
                .collect();
            let mut turn = DrainTurn::default();
            let mut served: Vec<String> = Vec::new();
            let walks = row.candidates.div_ceil(row.bound);
            for _ in 0..walks {
                let taken: Vec<String> = turn
                    .in_turn(ids.clone())
                    .into_iter()
                    .take(row.bound)
                    .collect();
                if let Some(last) = taken.last() {
                    turn.stopped_at(last);
                }
                served.extend(taken);
            }
            for id in &ids {
                assert!(
                    served.contains(id),
                    "case {:?}: {id} must be served within {walks} walk(s) of {} step(s), got \
                     {served:?}",
                    row.case,
                    row.bound
                );
            }
        }
    }

    /// RULE: one walk visits its candidates in ID ORDER, so what one drain takes follows from
    /// the store rather than from how a map was iterated.
    #[test]
    fn one_walk_visits_its_candidates_in_id_order() {
        let ids = vec![
            "job-c".to_string(),
            "job-a".to_string(),
            "job-b".to_string(),
        ];
        let turn = DrainTurn::default();
        let walking = turn.in_turn(ids);
        assert_eq!(
            walking,
            vec!["job-a".to_string(), "job-b".to_string(), "job-c".to_string()],
            "case a first walk: expected the candidates in id order, got {walking:?}"
        );
    }

    /// RULE: a walk begins just after the id the last one stopped at, and wraps once — so the
    /// candidate after the stopping point comes first and the ones already served come last.
    #[test]
    fn a_walk_begins_after_the_id_the_last_one_stopped_at() {
        /// One row: where the last walk stopped, and the order the next walk must visit.
        struct Row {
            case: &'static str,
            stopped_at: &'static str,
            wanted: &'static [&'static str],
        }
        const ROWS: &[Row] = &[
            Row {
                case: "stopped at the first id",
                stopped_at: "job-a",
                wanted: &["job-b", "job-c", "job-a"],
            },
            Row {
                case: "stopped at the last id, so the walk starts over",
                stopped_at: "job-c",
                wanted: &["job-a", "job-b", "job-c"],
            },
            Row {
                // A candidate that has since gone: the walk begins at whatever took its place
                // in the order, so nothing is skipped and nothing is served twice.
                case: "stopped at an id the store no longer holds",
                stopped_at: "job-b0",
                wanted: &["job-c", "job-a", "job-b"],
            },
        ];
        for row in ROWS {
            let ids = vec![
                "job-a".to_string(),
                "job-b".to_string(),
                "job-c".to_string(),
            ];
            let mut turn = DrainTurn::default();
            turn.stopped_at(row.stopped_at);
            let walking = turn.in_turn(ids);
            let wanted: Vec<String> = row.wanted.iter().map(|id| (*id).to_string()).collect();
            assert_eq!(
                walking, wanted,
                "case {:?}: expected the walk to continue after {:?}, got {walking:?}",
                row.case, row.stopped_at
            );
        }
    }
}
