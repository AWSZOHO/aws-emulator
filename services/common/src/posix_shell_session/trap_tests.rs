// SPDX-License-Identifier: CC0-1.0

//! The tests of what a program STATES it does when a condition arises
//! ([`ShellSession::run_trap`]).

use std::collections::BTreeMap;

use super::{OutputLimits, SessionConfig, ShellSession, Statuses};

/// A session that keeps its output, with the default statuses and bounds.
fn session() -> ShellSession {
    ShellSession::new(
        BTreeMap::new(),
        SessionConfig {
            output: Some(OutputLimits {
                lines: 16,
                line_bytes: 256,
            }),
            ..SessionConfig::default()
        },
    )
}

/// RULE: `trap` is a command this shell PERFORMS — a program that sets one goes on rather than
/// ending on a command that could not be run, which under `set -e` is what ends it on its first
/// line — and the condition it names is read: a name this shell knows is accepted whichever way
/// it is spelled, and a word that names no condition at all is the utility's own usage failure.
///
/// The rows differ along what the rule generalises over: how the condition is spelled (its own
/// name, with the prefix both spellings carry, in either case, by number), how many conditions
/// one invocation names, and a word that is no condition.
#[test]
fn a_program_states_what_it_does_on_the_conditions_this_shell_knows() {
    let statuses = Statuses::default();
    // (case, the line, the status it answers)
    let rows: &[(&str, &str, i32)] = &[
        ("the end of the program", "trap 'echo over' EXIT", statuses.success),
        ("the same by its number", "trap 'echo over' 0", statuses.success),
        ("a signal by its own name", "trap 'echo ended' TERM", statuses.success),
        (
            "the same with the prefix a signal name carries",
            "trap 'echo ended' SIGTERM",
            statuses.success,
        ),
        (
            "the same in the other case",
            "trap 'echo ended' sigterm",
            statuses.success,
        ),
        ("a signal by its number", "trap 'echo ended' 15", statuses.success),
        (
            "several conditions at once",
            "trap 'echo ended' INT TERM EXIT",
            statuses.success,
        ),
        (
            "a condition put back to its default",
            "trap - TERM",
            statuses.success,
        ),
        ("a word that names no condition", "trap 'echo ended' NOPE", statuses.failure),
        ("a number past every condition", "trap 'echo ended' 500", statuses.failure),
        ("an invocation naming no condition", "trap 'echo ended'", statuses.failure),
    ];
    for (case, line, expected) in rows {
        let mut held = session();
        let status = held.run(line);
        assert_eq!(
            status, *expected,
            "case {case:?}: expected status {expected}, got {status} with {:?}",
            held.errors()
        );
    }
}

/// RULE: the action set on the program's own END is PERFORMED when the program ends — "when the
/// shell exits … the action shall be executed" — whether it ran to its last line or exited, and
/// once only; an action set on a signal is RECORDED and never run, nothing in this process
/// sending one; and `trap` with no operands writes the actions the program has set.
///
/// The rows differ along what the rule generalises over: how the program ended, which condition
/// the action was set on, and whether the action was put back to its default before the end.
#[test]
fn the_action_set_on_the_programs_own_end_is_performed_when_it_ends() {
    // (case, the program, the lines it writes)
    let rows: &[(&str, &str, &[&str])] = &[
        (
            "a program that ran to its last line",
            "trap 'echo over' EXIT\necho working\n",
            &["working", "over"],
        ),
        (
            "one that exited",
            "trap 'echo over' EXIT\necho working\nexit 0\necho never\n",
            &["working", "over"],
        ),
        (
            "one whose action was set by number",
            "trap 'echo over' 0\necho working\n",
            &["working", "over"],
        ),
        (
            "one that put the action back to its default",
            "trap 'echo over' EXIT\ntrap - EXIT\necho working\n",
            &["working"],
        ),
        (
            "one whose action is set on a signal nothing sends",
            "trap 'echo ended' TERM\necho working\n",
            &["working"],
        ),
        (
            "one that sets no action at all",
            "echo working\n",
            &["working"],
        ),
    ];
    for (case, program, expected) in rows {
        let mut held = session();
        held.run_to_its_end(program);
        let written = held.output().to_vec();
        assert_eq!(
            written, *expected,
            "case {case:?}: expected {expected:?}, got {written:?} with {:?}",
            held.errors()
        );
    }

    // `trap` with no operands writes what the program has set, in the form a shell writes one
    // in — which is a form the shell reads back.
    let mut held = session();
    held.run_to_its_end("trap 'echo ended' TERM\ntrap\n");
    let written = held.output().join("\n");
    assert!(
        written.contains("trap -- 'echo ended' TERM"),
        "case \"the actions a program has set\": expected the action written, got {written:?}"
    );
}

/// RULE: the `EXIT` condition belongs to the PROGRAM and not to a line of one. A caller that
/// drives a standing session line by line is performing ONE program, so an action set in one
/// line is performed at neither the end of that line nor the end of any later one — it stays set
/// until the program itself ends, which is what the whole-program entry performs it at.
#[test]
fn the_exit_action_of_a_session_driven_line_by_line_waits_for_the_programs_own_end() {
    let mut held = session();
    held.run("trap 'echo over' EXIT");
    assert!(
        held.output().is_empty(),
        "case \"the line that set the action\": expected nothing written, got {:?}",
        held.output()
    );
    held.run("echo working");
    assert_eq!(
        held.output().to_vec(),
        vec!["working".to_string()],
        "case \"a later line of the same program\": expected the line's own output alone, got \
         {:?}",
        held.output()
    );
    // The action is still SET, which is what `trap` reports, so the program that goes on setting
    // and reading it reads its own action rather than one a line already spent.
    held.run("trap");
    assert!(
        held.output().join("\n").contains("trap -- 'echo over' EXIT"),
        "case \"the action a line-driven program holds\": expected it still set, got {:?}",
        held.output()
    );
}
