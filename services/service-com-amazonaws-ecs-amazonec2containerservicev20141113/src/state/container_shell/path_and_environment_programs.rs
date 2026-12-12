// SPDX-License-Identifier: CC0-1.0

//! The programs that answer out of the WORDS they were handed and the ENVIRONMENT this session
//! publishes: `basename` and `dirname`, which write one part of a path, and `env`, which writes
//! that environment or hands a utility a changed one.
//!
//! # The rule these programs are here under
//!
//! A container's `command` is the argument vector its image runs, and the image carries a
//! userland: a task definition's command is routinely a one-liner over it. So every utility whose
//! whole effect is inside the container's own session — the words it was given, its streams, its
//! status and the variables this session holds — is a utility this session performs, and the
//! status such a program ends with is the container's own (`Container$exitCode`, "the exit code
//! returned from the container"). These three are the remaining utilities of that kind that
//! answer out of a session's own text:
//!
//! * `basename` writes "the non-directory portion of a pathname" and `dirname` "the directory
//!   portion of pathname" — pure readings of the operand, so the whole of them is the workspace's
//!   one reading of that pair ([`::service_common::posix_shell_pathnames`]), shared with every
//!   other session performing caller-supplied shell text;
//! * `env` "set[s] the environment for command invocation": with no utility operand it "write[s]
//!   the current environment to standard output" — which for this session is the variables it
//!   holds, the container's environment ([`ContainerShell`]'s own field) — and with one it runs
//!   that utility with the environment its operands asked for and nothing of this session's own
//!   environment left changed afterwards.
//!
//! Split out of [`super`] so the walk, the word expansion and these programs each stay one file's
//! worth of one concern; every bound they are held to is the session's own and is stated there.
//!
//! An invocation naming an option or a form these do not perform writes nothing and is a command
//! this session did not run ([`ContainerShell::declined`]), which is the fail-closed default the
//! session's catalog keeps.

use super::*;

/// The two utilities that write one COMPONENT of a path, as the names a command line invokes them
/// by: the shared reading of the pair names them ([`::service_common::posix_shell_pathnames`]).
pub(super) const PATHNAME_COMMANDS: &[&str] =
    ::service_common::posix_shell_pathnames::PATHNAME_COMMANDS;

/// The utility that publishes the ENVIRONMENT a utility is invoked with: "env — set the
/// environment for command invocation".
pub(super) const ENVIRONMENT_COMMAND: &str = "env";

/// The options of [`ENVIRONMENT_COMMAND`] that start from an EMPTY environment: "-i, invoke
/// utility with exactly the environment specified by the arguments", whose `-` spelling the
/// utility documents beside it.
const IGNORE_ENVIRONMENT_OPTIONS: [&str; 3] = ["-i", "-", "--ignore-environment"];

/// Its option that REMOVES one name from that environment: "-u name, remove the variable name
/// from the environment", written as a separate operand.
const UNSET_OPTION: &str = "-u";

/// The same option written with its value attached, which is the long spelling of it.
const UNSET_OPTION_PREFIX: &str = "--unset=";

/// Its long spelling with the name as the operand after it.
const UNSET_LONG_OPTION: &str = "--unset";

/// The word that ends the options of an invocation, after which every word is an operand.
const END_OF_OPTIONS: &str = "--";

/// How many `env`s of ONE command this session states the environment of. THIS NUMBER IS THE
/// EMULATOR'S, under the rule every other bound of this session is set by
/// ([`MAX_COMMAND_NESTING`]): each `env` in front of a utility is another set of names this
/// session holds the previous values of while that utility runs, so without a ceiling one command
/// line of a caller's would decide how much of them it holds at once. A command line naming more
/// is one this session did not run, which is far past anything a program is written with: the
/// utility's own purpose is to state the environment of the utility AFTER it, so a second `env` is
/// already a program's own doing.
const MAX_ENVIRONMENT_STAGES: usize = 16;

/// What ONE `env` of a command line asks of the environment, in the order it asks it: the whole
/// environment dropped, then the names removed, then the values assigned.
#[derive(Debug, Default, PartialEq, Eq)]
struct EnvironmentAsked {
    /// Whether the environment the utility is invoked with is only what this invocation states
    /// ([`IGNORE_ENVIRONMENT_OPTIONS`]).
    ignore_existing: bool,
    /// The names this invocation removes from it ([`UNSET_OPTION`]).
    removed: Vec<String>,
    /// The `name=value` operands it sets in it.
    assignments: Vec<(String, String)>,
}

/// What one `env` invocation asks for and the words AFTER it — the utility it invokes and that
/// utility's own arguments, which are empty for an invocation that names none.
///
/// `None` is an invocation this session does not perform: an option outside the ones above, and a
/// `-u` naming nothing. The operands are read in the order the utility reads them: its options
/// first, then the `name=value` assignments, then the utility and its arguments — so a `name=value`
/// written after the utility's name is one of THAT utility's arguments, as it is for the utility
/// itself.
fn environment_asked(arguments: &[String]) -> Option<(EnvironmentAsked, &[String])> {
    let mut asked = EnvironmentAsked::default();
    let mut index = 0;
    while let Some(word) = arguments.get(index).map(String::as_str) {
        if IGNORE_ENVIRONMENT_OPTIONS.contains(&word) {
            asked.ignore_existing = true;
            index += 1;
            continue;
        }
        if word == UNSET_OPTION || word == UNSET_LONG_OPTION {
            asked.removed.push(arguments.get(index + 1)?.clone());
            index += 2;
            continue;
        }
        if let Some(name) = word.strip_prefix(UNSET_OPTION_PREFIX) {
            asked.removed.push(name.to_string());
            index += 1;
            continue;
        }
        if word == END_OF_OPTIONS {
            index += 1;
            break;
        }
        if word.starts_with('-') {
            // An option this session does not perform: the invocation is one it did not run,
            // rather than one performed without what the option asked for.
            return None;
        }
        break;
    }
    while let Some(word) = arguments.get(index).map(String::as_str) {
        // "name=value": an operand assigning a value, and an operand with no name assigns
        // nothing, so it is where the utility's own name begins.
        let Some((name, value)) = word.split_once('=') else {
            break;
        };
        if name.is_empty() {
            break;
        }
        asked.assignments.push((name.to_string(), value.to_string()));
        index += 1;
    }
    Some((asked, &arguments[index..]))
}

impl ContainerShell {
    /// Perform `basename` or `dirname` ([`PATHNAME_COMMANDS`]): the one line it writes about the
    /// path it was handed.
    ///
    /// What that line is is the workspace's one reading of the pair
    /// ([`::service_common::posix_shell_pathnames::written`]), so a program that names the file
    /// part of a path reads the same answer whichever session performs it. Nothing of the
    /// container's filesystem is read for either: both answer out of the operand's own text.
    /// An invocation naming NO path at all is that utility's own usage failure — it ran and
    /// refused the words, so it is not a command this session could not run.
    pub(super) async fn run_pathname_program(
        &mut self,
        name: &str,
        arguments: &[String],
        redirections: &Redirections,
    ) -> i32 {
        let Some(written) = ::service_common::posix_shell_pathnames::written(name, arguments)
        else {
            self.write_stderr(&format!("{name}: missing operand\n"), redirections)
                .await;
            return EXIT_FAILURE;
        };
        if self
            .write_stdout(&format!("{written}\n"), redirections)
            .await
        {
            EXIT_SUCCESS
        } else {
            EXIT_FAILURE
        }
    }

    /// Perform `env` ([`ENVIRONMENT_COMMAND`]): "set the environment for command invocation".
    ///
    /// The environment this session holds is the container's own
    /// ([`ContainerShell`]'s variables), so what the invocation asks of it is applied to those
    /// variables and put back when the utility has run — "the utility is invoked with the
    /// environment", so the change is that invocation's and not the session's. With NO utility
    /// operand the utility "write[s] the resulting environment to standard output, one
    /// name=value pair per line", which is that same environment with the invocation's own
    /// changes applied.
    ///
    /// Leading `env`s are peeled rather than entered again, the way [`Self::run_built_in`] peels
    /// an `exec`: the words come out of the command's own vector, so following them by recursion
    /// would cost a level of this session's stack per word a caller wrote.
    ///
    /// An invocation this session does not perform ([`environment_asked`]), and one whose
    /// assignments this session will not hold, is a command that did not run
    /// ([`Self::declined`]).
    pub(super) fn run_environment<'a>(
        &'a mut self,
        arguments: &'a [String],
        redirections: &'a Redirections,
    ) -> ShellFuture<'a, i32> {
        Box::pin(async move {
            let mut asked: Vec<EnvironmentAsked> = Vec::new();
            let mut words: &[String] = arguments;
            let invoked: &[String] = loop {
                let Some((stage, rest)) = environment_asked(words) else {
                    return self.declined();
                };
                asked.push(stage);
                match rest.split_first() {
                    // An `env` invoking `env` states the environment of one invocation between
                    // them, so the stages are applied in the order they were written — up to the
                    // number of them this session holds at once ([`MAX_ENVIRONMENT_STAGES`]),
                    // past which the command line is one it did not run.
                    Some((name, after)) if name == ENVIRONMENT_COMMAND => {
                        if asked.len() >= MAX_ENVIRONMENT_STAGES {
                            return self.declined();
                        }
                        words = after;
                    }
                    _ => break rest,
                }
            };
            // What each name touched goes back to once the utility has run: the value this
            // session held for it, and `None` for a name it held nothing under.
            let mut held: Vec<(String, Option<String>)> = Vec::new();
            for stage in &asked {
                if stage.ignore_existing {
                    for name in self.variables.keys().cloned().collect::<Vec<String>>() {
                        held.push((name.clone(), self.variables.get(&name).cloned()));
                        self.unset_variable(&name);
                    }
                }
                for name in &stage.removed {
                    held.push((name.clone(), self.variables.get(name).cloned()));
                    self.unset_variable(name);
                }
                for (name, value) in &stage.assignments {
                    held.push((name.clone(), self.variables.get(name).cloned()));
                    if !self.set_variable(name.clone(), value.clone()) {
                        self.restore_environment(held);
                        return self.declined();
                    }
                }
            }
            let status = match invoked.split_first() {
                Some((name, rest)) => {
                    let name = name.clone();
                    let rest = rest.to_vec();
                    self.run_named_command(&name, &rest, redirections, true).await
                }
                None => {
                    // "write the resulting environment to standard output": the environment as
                    // this session now holds it, a name and its value per line.
                    let written: String = self
                        .variables
                        .iter()
                        .map(|(name, value)| format!("{name}={value}\n"))
                        .collect();
                    if self.write_stdout(&written, redirections).await {
                        EXIT_SUCCESS
                    } else {
                        EXIT_FAILURE
                    }
                }
            };
            self.restore_environment(held);
            status
        })
    }

    /// Put the names one `env` invocation changed back to what this session held for them: the
    /// environment of the invocation was that utility's, so the session's own is unchanged by it.
    ///
    /// The names are put back in the REVERSE of the order they were taken, so a name one stage
    /// removed and a later one assigned goes back to the value held before either.
    fn restore_environment(&mut self, held: Vec<(String, Option<String>)>) {
        for (name, value) in held.into_iter().rev() {
            match value {
                Some(value) => {
                    // The value was held here before this invocation, so putting it back is
                    // inside every bound the session holds it under.
                    let _ = self.set_variable(name, value);
                }
                None => self.unset_variable(&name),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{environment_asked, EnvironmentAsked};

    /// One assignment as the pair it reads to, written out so each case below stays one line.
    fn pair(name: &str, value: &str) -> (String, String) {
        (name.to_string(), value.to_string())
    }

    /// RULE: `env [-i] [-u name]… [name=value]… [utility [argument…]]` is read in that order —
    /// the options, then the assignments, then the utility and its own arguments, a `name=value`
    /// after the utility's name among them.
    #[test]
    fn an_invocation_reads_its_options_then_its_assignments_then_its_utility() {
        // (case, the invocation's words, what it asks of the environment, the utility it invokes)
        let cases: Vec<(&str, Vec<&str>, EnvironmentAsked, Vec<&str>)> = vec![
            (
                "no word at all, which writes the environment",
                vec![],
                EnvironmentAsked::default(),
                vec![],
            ),
            (
                "one assignment and a utility",
                vec!["GREETING=hello", "printf", "%s", "x"],
                EnvironmentAsked {
                    assignments: vec![pair("GREETING", "hello")],
                    ..EnvironmentAsked::default()
                },
                vec!["printf", "%s", "x"],
            ),
            (
                "an empty value, which is a name holding nothing",
                vec!["EMPTY=", "true"],
                EnvironmentAsked {
                    assignments: vec![pair("EMPTY", "")],
                    ..EnvironmentAsked::default()
                },
                vec!["true"],
            ),
            (
                "a value carrying the separator itself",
                vec!["PAIR=a=b"],
                EnvironmentAsked {
                    assignments: vec![pair("PAIR", "a=b")],
                    ..EnvironmentAsked::default()
                },
                vec![],
            ),
            (
                "the environment dropped first",
                vec!["-i", "ONLY=this"],
                EnvironmentAsked {
                    ignore_existing: true,
                    assignments: vec![pair("ONLY", "this")],
                    ..EnvironmentAsked::default()
                },
                vec![],
            ),
            (
                "the `-` spelling of the same option",
                vec!["-"],
                EnvironmentAsked {
                    ignore_existing: true,
                    ..EnvironmentAsked::default()
                },
                vec![],
            ),
            (
                "two names removed, one spelling each",
                vec!["-u", "FIRST", "--unset=SECOND", "true"],
                EnvironmentAsked {
                    removed: vec!["FIRST".to_string(), "SECOND".to_string()],
                    ..EnvironmentAsked::default()
                },
                vec!["true"],
            ),
            (
                "an assignment written after the utility, which is its own argument",
                vec!["printf", "A=1"],
                EnvironmentAsked::default(),
                vec!["printf", "A=1"],
            ),
            (
                "the end of the options, after which a word starting with a dash is the utility",
                vec!["--", "-strange-utility"],
                EnvironmentAsked::default(),
                vec!["-strange-utility"],
            ),
        ];
        for (case, words, expected, utility) in cases {
            let words: Vec<String> = words.into_iter().map(str::to_string).collect();
            let read = environment_asked(&words);
            let Some((asked, invoked)) = read else {
                panic!("case {case:?}: expected {words:?} to be an invocation this reads, got none");
            };
            assert_eq!(
                asked, expected,
                "case {case:?}: expected {words:?} to ask {expected:?}, got {asked:?}"
            );
            let invoked: Vec<&str> = invoked.iter().map(String::as_str).collect();
            assert_eq!(
                invoked, utility,
                "case {case:?}: expected {words:?} to invoke {utility:?}, got {invoked:?}"
            );
        }
    }

    /// RULE: an invocation naming an option this session does not perform, or a `-u` naming
    /// nothing, is one it reads nothing of — which makes it a command that did not run.
    #[test]
    fn an_invocation_outside_what_is_performed_is_read_as_none() {
        for (case, words) in [
            ("an option outside the ones performed", vec!["-0", "true"]),
            ("a long option outside them", vec!["--chdir=/tmp", "true"]),
            ("a `-u` naming nothing", vec!["-u"]),
            ("a long `--unset` naming nothing", vec!["--unset"]),
        ] {
            let words: Vec<String> = words.into_iter().map(str::to_string).collect();
            let read = environment_asked(&words);
            assert!(
                read.is_none(),
                "case {case:?}: expected {words:?} to be an invocation this reads nothing of, \
                 got {read:?}"
            );
        }
    }
}
