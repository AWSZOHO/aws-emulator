// SPDX-License-Identifier: CC0-1.0

//! How a COMMAND LINE hands a program to a shell: the shells that read one, and the option the
//! program text follows.
//!
//! # The rule this module implements
//!
//! A command line is an argument vector, not shell text: `["sh", "-c", "<program>"]` names the
//! shell and hands it a program, while `["cp", "-r", "a", "b"]` names a utility and its
//! arguments. Telling the two apart is one reading, and POSIX states it: `sh -c
//! command_string` "read[s] commands from the `command_string` operand", so the word after that
//! option is the program and the words after IT are the program's own positional parameters.
//!
//! The option may be GROUPED with the other short options of the same word. `sh` takes its
//! options "as described in the Base Definitions volume, Section 12.2, Utility Syntax
//! Guidelines", under which "one or more options without option-arguments, followed by at most
//! one option that takes an option-argument, should be accepted when grouped behind one '-'
//! delimiter" — so `sh -ec <program>` is the two options `-e` and `-c` over the same program
//! `sh -e -c <program>` names, which is the spelling a one-shot probe (a script that must stop
//! at its first failing step) is routinely written with.
//!
//! # Why it is shared
//!
//! Two services read a caller's command line this way, for two different purposes, and the
//! grammar they read it with is the same: Amazon ECS resolves the program a container's
//! `command` runs
//! (`::service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::container_shell`),
//! and Amazon EMR reads the command a `command-runner.jar` step submitted
//! (`::service_com_amazonaws_emr_elasticmapreduce::state::step_command_status`). A correction to
//! the reading — another option that takes an option-argument, another shell — belongs in one
//! place, so neither service can drift from the other.

/// The option a shell reads its PROGRAM TEXT from: `sh -c command_string` (POSIX, `sh`).
pub const PROGRAM_OPTION: &str = "-c";

/// The LETTER that option is, which is what a GROUPED option word carries it as.
const PROGRAM_OPTION_LETTER: char = 'c';

/// The shells a command line hands a program to, by the name it names one under.
///
/// A vector whose first word names one of these with [`PROGRAM_OPTION`] carries a shell program
/// in the word after it; a vector naming anything else names the utility it names. Naming one of
/// these starts nothing of the host: no shell is ever looked up or invoked.
pub const SHELL_COMMAND_NAMES: [&str; 4] = ["sh", "bash", "dash", "ash"];

/// Whether `word` of a shell invocation names the program option: a [`PROGRAM_OPTION`] on its
/// own, or that option GROUPED with the other short options of the same word (`-ec`, `-euc`).
///
/// A long option (`--posix`) is no group of short ones, and neither is a lone `-` or a word that
/// is no option at all.
#[must_use]
pub fn names_the_program_option(word: &str) -> bool {
    let Some(letters) = word.strip_prefix('-') else {
        return false;
    };
    if letters.is_empty() || letters.starts_with('-') {
        return false;
    }
    letters.contains(PROGRAM_OPTION_LETTER)
}

#[cfg(test)]
mod tests {
    use super::{names_the_program_option, PROGRAM_OPTION};

    /// RULE: the program option is read from an option word whether it stands alone or is
    /// grouped with the other short options of that word, and nothing else is read as it.
    ///
    /// The rows span what the rule generalises over: the option alone, the option grouped behind
    /// one, two and three others, the option in the middle of a group, the other short options a
    /// script sets with no program option among them, a long option spelling the same letters, a
    /// lone `-`, the end-of-options word, and words that are no options at all.
    #[test]
    fn the_program_option_is_read_grouped_or_alone() {
        // (case, the word, whether it names the program option)
        let rows: &[(&str, &str, bool)] = &[
            ("the option alone", PROGRAM_OPTION, true),
            ("grouped behind one other option", "-ec", true),
            ("grouped behind two", "-euc", true),
            ("grouped behind three", "-euxc", true),
            ("grouped before another", "-ce", true),
            ("other short options with no program option", "-eu", false),
            ("one other short option", "-e", false),
            ("a long option naming the same letters", "--ec", false),
            ("a long option of its own", "--posix", false),
            ("a lone dash, which is an operand", "-", false),
            ("the end-of-options word", "--", false),
            ("a word that is no option", "echo", false),
            ("an empty word", "", false),
        ];
        for (case, word, expected) in rows {
            let answered = names_the_program_option(word);
            assert_eq!(
                answered, *expected,
                "case {case:?}: expected {word:?} to name the program option: {expected}, got \
                 {answered}"
            );
        }
    }
}
