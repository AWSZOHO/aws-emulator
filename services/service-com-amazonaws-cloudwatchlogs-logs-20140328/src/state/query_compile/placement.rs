// SPDX-License-Identifier: CC0-1.0

//! WHERE a command may stand in a CloudWatch Logs Insights QL pipeline, and how many times.
//!
//! A pipeline is an ORDER: each command reads the records the one before it produced, so a
//! command whose input the commands before it cannot have produced — and a command standing
//! where the grammar lets no further command follow — is a stage the compiler cannot build.
//! Such a query PARSES (every word is a command word, and each has the operand its own command
//! takes), so what is wrong is the SEQUENCE, which is judged here against the commands the
//! pipeline has read so far.
//!
//! The rules, each stated over the commands rather than over one query:
//!
//! * a command that removes the repeats of a value (`dedup`) decides which records are kept, so
//!   it is the last thing a pipeline does other than bounding how many rows it returns;
//! * ordering the records (`sort`) and bounding how many are kept (`limit`) also decide
//!   something about the RECORDS, and an aggregation after either folds those records into rows
//!   of its own — so each stands after the LAST aggregation of the pipeline and not before it;
//! * a command that compares the stage's clusters with the previous period's (`diff`) reads
//!   CLUSTERS, which only the clustering command produces, so it stands after one;
//! * how many aggregations one query may fold is bounded, and a pipeline writing one past that
//!   bound is not a query the service compiles.
//!
//! WHAT BOUNDS IT: one pass over the commands a query string already compiled to, which is at
//! most one command per stage of a query the model constrains to `@length(0..10000)`.

use super::QueryCompileFailure;

/// Why the command `command` may not stand where this stage writes it, as the failure the query
/// is refused with — `None` for a stage standing where the pipeline admits it, which is every
/// stage of a query that compiles.
///
/// `earlier` is the command of each stage the compiler has already read, in order, and `clause`
/// is the span of the stage being read: the command word through the last character of what it
/// acts on, which is the text a failure about the command itself points at.
pub(super) fn out_of_place(
    command: &str,
    earlier: &[String],
    clause: (usize, usize),
) -> Option<QueryCompileFailure> {
    // Deduplicating the records decides which of them are kept, and every command the query
    // syntax writes after it but the row bound would read or fold those records again: a
    // deduplication is the last thing a pipeline does, other than bounding how many rows it
    // returns. The refusal names the command written after it, which is this stage's own.
    if command != super::LIMIT && earlier.iter().any(|read| read == DEDUP) {
        return Some(failure(&dedup_before_message(command), clause));
    }
    // A comparison with the previous period compares the CLUSTERS of the two periods, so the
    // clusters have to be in hand: only the clustering command produces them.
    if command == super::DIFF && !earlier.iter().any(|read| read == super::PATTERN) {
        return Some(failure(DIFF_AFTER_PATTERN_MESSAGE, clause));
    }
    if command == super::STATS {
        let folded = earlier.iter().filter(|read| *read == super::STATS).count();
        if folded >= MAX_AGGREGATIONS {
            return Some(failure(&too_many_aggregations_message(), clause));
        }
        // Ordering the records and bounding how many are kept both decide something about the
        // RECORDS; an aggregation after either folds those records into rows of its own, so what
        // it decided is lost. Each stands after the LAST aggregation of the pipeline.
        if earlier
            .iter()
            .any(|read| read == SORT || read == super::LIMIT)
        {
            return Some(failure(SORT_AFTER_STATS_MESSAGE, clause));
        }
    }
    None
}

/// The command that keeps the FIRST record carrying each distinct combination of the fields it
/// names, lowercased the way a command is matched.
const DEDUP: &str = "dedup";

/// The command that orders the records by the fields it names.
const SORT: &str = "sort";

/// The text a query whose deduplication is followed by anything but a row bound is refused
/// with, after the prefix every compile failure of this service opens with
/// ([`super::COMPILE_ERROR_PREFIX`]): the rule it broke, naming the command written after the
/// deduplication — the one variable part, taken from the query itself.
fn dedup_before_message(command: &str) -> String {
    format!("Dedup cannot be used before {command}")
}

/// The same for a comparison with the previous period that no clustering stands before.
const DIFF_AFTER_PATTERN_MESSAGE: &str =
    "Diff compilation Failed : Diff operation has to be used after Pattern";

/// The same for an ordering or a row bound standing before the last aggregation of the
/// pipeline. Fixed text — it names neither command nor anything else of the query.
const SORT_AFTER_STATS_MESSAGE: &str = "sort or limit must be used after last stats command";

/// How many aggregations one query may fold.
///
/// Source: the CloudWatch Logs Insights query syntax `StartQuery` refers to, which bounds how
/// many `stats` commands one query may write; a pipeline writing one past the bound is refused
/// (recorded: the eleventh is).
const MAX_AGGREGATIONS: usize = 10;

/// The text a query writing one aggregation too many is refused with: the rule it broke, with
/// the bound it broke stated as the number the rule holds the query to.
fn too_many_aggregations_message() -> String {
    format!("Maximum {MAX_AGGREGATIONS} stats commands are allowed")
}

/// One of those rules, as the failure the query is refused with.
///
/// Such a query PARSES — the command word is a legal command word and carries the operand its
/// command takes — so the diagnostic is the COMPILE FAILURE of that command rather than a symbol
/// the parser stopped on, which is the form this service states a compile failure in: what
/// failed to compile, then the rule it broke. The location is the clause at fault, the stage
/// whose command may not stand there.
fn failure(rule: &str, clause: (usize, usize)) -> QueryCompileFailure {
    let (start_char_offset, end_char_offset) = clause;
    QueryCompileFailure {
        message: rule.to_string(),
        refusal: Some(format!("{}{rule}", super::COMPILE_ERROR_PREFIX)),
        start_char_offset,
        end_char_offset,
    }
}

#[cfg(test)]
mod tests {
    use super::out_of_place;

    /// The command of each stage of a pipeline, as the compiler records them.
    fn commands(read: &[&str]) -> Vec<String> {
        read.iter().map(|command| (*command).to_string()).collect()
    }

    /// RULE: a command stands where the commands before it leave it something to read, and
    /// nowhere else.
    #[test]
    fn a_command_is_refused_where_the_pipeline_admits_none() {
        // (case, the commands already read, the command being read, whether it is refused)
        let cases: [(&str, &[&str], &str, bool); 14] = [
            ("a deduplication followed by a row bound", &["dedup"], "limit", false),
            ("a deduplication followed by a projection", &["dedup"], "fields", true),
            ("a deduplication followed by an ordering", &["dedup"], "sort", true),
            (
                "a deduplication standing before an aggregation",
                &["dedup"],
                "stats",
                true,
            ),
            (
                "a deduplication reached through a row bound, then an aggregation",
                &["dedup", "limit"],
                "stats",
                true,
            ),
            ("a comparison after a clustering", &["pattern"], "diff", false),
            (
                "a comparison after a clustering and a projection",
                &["pattern", "fields"],
                "diff",
                false,
            ),
            ("a comparison with no clustering before it", &["fields"], "diff", true),
            ("the tenth aggregation", &["stats"; 9], "stats", false),
            ("the eleventh aggregation", &["stats"; 10], "stats", true),
            ("an aggregation after an ordering", &["stats", "sort"], "stats", true),
            (
                "an ordering after the last aggregation",
                &["stats", "sort"],
                "limit",
                false,
            ),
            ("an aggregation after a row bound", &["limit"], "stats", true),
            ("an aggregation with no ordering before it", &["fields"], "stats", false),
        ];
        for (case, earlier, command, refused) in cases {
            let answered = out_of_place(command, &commands(earlier), (0, 1));
            assert_eq!(
                answered.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {answered:?}"
            );
        }
    }
}
