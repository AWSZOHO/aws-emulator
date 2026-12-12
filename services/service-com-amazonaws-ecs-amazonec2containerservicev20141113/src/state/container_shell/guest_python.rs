// SPDX-License-Identifier: CC0-1.0

//! The PYTHON PROGRAM an invocation of the interpreter names, RUN in this session.
//!
//! What the program IS and what runs it live beside this ([`super::super::container_python`]):
//! the invocation read off the container's vector, the one contained Python engine this
//! workspace embeds, the bounds a run is held to and the seams it reaches this emulator
//! through. What is HERE is the SESSION's half of it, which is everything about the container
//! the engine is not told:
//!
//! * the ENVIRONMENT and the DIRECTORY the program runs with, which are the ones every other
//!   command of this session runs with — so a variable an earlier line of a shell program
//!   exported is what the program's `os.environ` answers, and a relative path resolves where
//!   the session stands;
//! * the FILES it is handed and the ones it LEAVES, which are the container's own
//!   ([`super::super::container_filesystem`]): the tree is read before the program starts and
//!   what the program wrote, changed or removed is written back through that same filesystem,
//!   so a file a `cat >` of the line before it wrote is the file the program opens and a file
//!   the program wrote is the one the command after it reads;
//! * the two CONSOLE streams, delivered THROUGH THIS SESSION as the program writes them: each
//!   write goes through the very writes every other command's output goes through, so the lines
//!   of a program that is still running are in the container's log stream as it writes them,
//!   and a redirection the command carried applies to them exactly as it does to a utility's
//!   output;
//! * what the container then REPORTS: the status the program exited with is the status the
//!   command answers, and a run this emulator never started or gave up on claims nothing about
//!   the container at all (see [`super::ContainerShell::run`]).
//!
//! The run happens OFF this executor, on a thread of its own, so a program that computes holds
//! no worker of this runtime; this session awaits its end and the lines it writes together, so
//! neither waits for the other.

use super::*;

/// How many writes of a running program this session holds between deliveries.
///
/// THIS NUMBER IS THE EMULATOR'S: the run writes from its own thread while this session
/// delivers, so this is the queue between them. A program that writes faster than the log
/// driver takes its lines WAITS at this bound rather than growing this process — which is what
/// a process writing to a pipe nobody is reading does.
const MAX_HELD_CONSOLE_WRITES: usize = 256;

/// One write the program made: which of its two streams it was written on, and the text.
type ConsoleWrite = (bool, String);

/// The console of one guest program, as this session takes its writes.
///
/// Handed to the engine, which calls it on the RUN's own thread inside the write the program
/// made; what it does is hand the text to this session over the queue above and nothing else.
struct SessionConsole {
    /// Where the writes go, taken by the session performing the command.
    writes: ::tokio::sync::mpsc::Sender<ConsoleWrite>,
}

impl container_python::GuestConsoleLines for SessionConsole {
    fn wrote(&self, errors: bool, text: &str) {
        // The run's own thread is not one of this runtime's workers, so it may WAIT for room in
        // the queue: a program that writes faster than its lines are delivered is slowed down
        // exactly as one writing into a full pipe is, and nothing is dropped. A queue whose
        // reader is gone — the session has stopped delivering — takes nothing more, and the
        // program goes on.
        let _ = self.writes.blocking_send((errors, text.to_string()));
    }
}

impl ContainerShell {
    /// RUN the Python program `program` names and answer the status the command carrying it
    /// answers.
    ///
    /// The program is EXECUTED on the one contained Python engine this workspace embeds
    /// ([`super::super::container_python`]), with this container's own environment, filesystem,
    /// task-role seam and programs. What it writes is delivered as it writes it, what it left is
    /// written back into the container's filesystem, and the status it exited with is what the
    /// command answers.
    ///
    /// A run this emulator never STARTED — a session whose container provides no interpreter at
    /// all, and one for which no interpreter of this process was free — is a command this
    /// session could not run ([`Self::declined`]), so nothing is claimed about the container. A
    /// run one of this emulator's own bounds stopped is ABANDONED: the lines it had already
    /// written stay delivered, because the container really wrote them, and no exit status is
    /// claimed for a program that never exited.
    pub(super) fn run_guest_python<'a>(
        &'a mut self,
        interpreter: &'a str,
        program: &'a container_python::GuestPythonProgram,
        redirections: &'a Redirections,
    ) -> ShellFuture<'a, i32> {
        Box::pin(async move {
            let Some(seam) = self.guest_python.clone() else {
                return self.declined();
            };
            // The one form whose PROGRAM is standard input has to be given that text; every
            // other form is given it as the program's own `sys.stdin`, which is what a
            // pipeline stage or a here-document in front of the interpreter carries.
            let standard_input = if program.reads_standard_input() {
                match self.read_standard_input(interpreter, redirections).await {
                    Ok(held) => Some(held),
                    Err(status) => return status,
                }
            } else {
                self.standard_input(redirections)
            };
            // The files the container holds right now, which the run's own tree is seeded with.
            let files = self.container_files();
            let environment = self.variables.clone();
            let working_directory = self.filesystem.working_in().to_string();
            let interpreter_named = interpreter.to_string();
            let program_run = program.clone();
            // What is left of the container run's own lifetime, which is the most of this host
            // the program may take however much one guest program may
            // ([`container_python::GUEST_HOST_CEILING`]): a run outlives neither.
            let host_ceiling = container_python::GUEST_HOST_CEILING
                .min(self.deadline.saturating_duration_since(Instant::now()));
            let (writes, mut written) = ::tokio::sync::mpsc::channel(MAX_HELD_CONSOLE_WRITES);
            let console: Arc<dyn container_python::GuestConsoleLines> =
                Arc::new(SessionConsole { writes });
            // The time up to here is time this program spent EXECUTING; what the run itself
            // spends is accounted for when it ends ([`Self::account_for_execution`]).
            self.account_for_execution();
            let mut run = ::tokio::task::spawn_blocking(move || {
                container_python::perform_guest_python(
                    &container_python::GuestPythonRun {
                        interpreter: &interpreter_named,
                        program: &program_run,
                        environment: &environment,
                        working_directory: &working_directory,
                        standard_input: standard_input.as_deref(),
                        files: &files,
                        host_ceiling,
                    },
                    &seam,
                    &console,
                )
            });
            // The run's writes and its END are awaited TOGETHER: a line the program wrote is
            // delivered while the program is still running, and the run is never left waiting
            // on a queue this session has stopped reading.
            let mut queue_open = true;
            let outcome = loop {
                ::tokio::select! {
                    write = written.recv(), if queue_open => match write {
                        Some((errors, text)) => {
                            self.deliver_console(errors, &text, redirections).await;
                        }
                        // Every sender is gone, which happens when the run's thread has ended:
                        // what is left is the outcome itself.
                        None => queue_open = false,
                    },
                    joined = &mut run => break joined,
                }
            };
            // Whatever the run wrote between its last delivery and its end: the queue holds it,
            // and the container wrote it, so it is delivered before the command answers. What is
            // ALREADY in the queue is what the run produced — the run has answered, so nothing
            // more is waited for here, and the queue is closed as this session lets it go.
            while let Ok((errors, text)) = written.try_recv() {
                self.deliver_console(errors, &text, redirections).await;
            }
            // The span the run took is time the container's program spent EXECUTING.
            self.account_for_execution();
            // A thread this emulator could not finish the run on claims nothing about the
            // container, exactly as a program it holds no engine for does.
            let Ok(outcome) = outcome else {
                return self.declined();
            };
            match outcome {
                container_python::GuestPythonOutcome::Ended {
                    status,
                    wrote,
                    removed,
                } => {
                    self.keep_what_the_program_left(&wrote, &removed);
                    status
                }
                // Nothing of the program ran: no interpreter of this process was free, or no
                // thread could be given to it.
                container_python::GuestPythonOutcome::NotStarted => self.declined(),
                // The program asked for something the environment it runs in does not PROVIDE
                // — a port to LISTEN on — and ended on it, so the status it ended with is this
                // emulator's limit rather than the container's own outcome: nothing is claimed
                // about the container, exactly as a command this session cannot perform claims
                // nothing ([`Self::declined`]). What it had already written stays delivered.
                container_python::GuestPythonOutcome::NeededTheUnprovided => self.declined(),
                // The program STARTED and a bound of this emulator stopped it, so it never
                // exited: the run is abandoned and the container reports no status
                // ([`Self::run`], whose detail says a bound ended the run).
                container_python::GuestPythonOutcome::GivenUp => {
                    self.abandoned = true;
                    EXIT_FAILURE
                }
            }
        })
    }

    /// The files the container's filesystem holds, by ABSOLUTE path — what the run's own tree is
    /// seeded with, so a file the commands around the program wrote is the file it opens.
    ///
    /// Walked from the root rather than from the directory the session stands in, because a
    /// program reads the container's whole filesystem by path; bounded by what one server of the
    /// same container reads out of that same tree ([`container_servers::MAX_SERVED_FILES`],
    /// [`container_servers::MAX_SERVED_DIRECTORIES`], [`container_servers::MAX_SERVED_DEPTH`]) —
    /// the layer holds no more than that anyway
    /// ([`super::super::container_filesystem::CONTAINER_LAYER_LIMITS`]), so no tree a program
    /// writes makes this walk unbounded.
    fn container_files(&self) -> BTreeMap<String, String> {
        let mut held: BTreeMap<String, String> = BTreeMap::new();
        let mut directories: Vec<(String, usize)> = vec![(FILESYSTEM_ROOT.to_string(), 0)];
        let mut walked: usize = 0;
        while let Some((directory, depth)) = directories.pop() {
            walked = walked.saturating_add(1);
            if walked > container_servers::MAX_SERVED_DIRECTORIES {
                return held;
            }
            for name in self.filesystem.entry_names(&directory) {
                if held.len() >= container_servers::MAX_SERVED_FILES {
                    return held;
                }
                let path = format!("{}/{name}", directory.trim_end_matches('/'));
                if self.filesystem.is_directory(&path) {
                    if depth < container_servers::MAX_SERVED_DEPTH
                        && directories.len() < container_servers::MAX_SERVED_DIRECTORIES
                    {
                        directories.push((path, depth.saturating_add(1)));
                    }
                    continue;
                }
                if let Ok(contents) = self.filesystem.read(&path) {
                    held.insert(path, contents);
                }
            }
        }
        held
    }

    /// Deliver ONE write a guest program made, on the stream it was written on — through this
    /// session's own writes, so a capture, a redirection and the container's own output budget
    /// apply to it exactly as they do to a utility's output.
    async fn deliver_console(&mut self, errors: bool, text: &str, redirections: &Redirections) {
        if errors {
            self.write_stderr(text, redirections).await;
        } else {
            self.write_stdout(text, redirections).await;
        }
    }

    /// Write back what the program LEFT: the files it wrote or changed, and the paths it
    /// removed, through the container's OWN filesystem — so every bound and every refusal that
    /// filesystem holds (a read-only mount, a layer at its ceiling) answers for them exactly as
    /// it does for a `cat >` of the session.
    ///
    /// A write that filesystem refuses simply did not happen, which is what a program writing
    /// onto a read-only mount in a container finds.
    fn keep_what_the_program_left(&mut self, wrote: &[(String, String)], removed: &[String]) {
        for (path, contents) in wrote {
            let _ = self.filesystem.write(path, contents, false);
        }
        for path in removed {
            let _ = self.filesystem.remove_file(path);
        }
    }
}

/// The ROOT of the container's filesystem, which is the tree a guest program is handed.
const FILESYSTEM_ROOT: &str = "/";

#[cfg(test)]
mod tests {
    use super::*;

    use ::std::time::Duration;

    use super::super::container_filesystem::ContainerFilesystem;
    use super::super::container_logs::CollectedOutput;
    use super::super::container_runtime::ContainerSignals;

    /// How long one session of these cases is given, which is well above what running a short
    /// program takes and is never reached by a program that ends.
    const SESSION_LIFETIME: Duration = Duration::from_secs(120);

    /// One row: the vector the container runs, the lines its session must deliver and what the
    /// container's run must come to.
    #[derive(Debug)]
    struct SessionCase {
        case: &'static str,
        argv: Vec<String>,
        lines: Vec<String>,
        outcome: ContainerOutcome,
    }

    /// RULE: a container whose vector invokes the Python interpreter over a program has that
    /// program RUN by its session — its output delivered through the session's own writes and
    /// the status it exited with reported as the container's — and a vector naming the
    /// interpreter with NO program runs nothing, which claims nothing about the container.
    ///
    /// The rows span the forms the vector carries the program in, the shell program that runs
    /// one as a step of its own (so the file the step before it wrote is the file the program
    /// opens), the statuses a program ends with, and the invocation that names no program at
    /// all.
    #[tokio::test]
    async fn a_session_runs_the_python_program_its_vector_names() {
        let words = |given: &[&str]| -> Vec<String> {
            given.iter().map(|word| (*word).to_string()).collect()
        };
        let cases = vec![
            SessionCase {
                case: "the source on the command line",
                argv: words(&["python3", "-c", "print('written')"]),
                lines: words(&["written"]),
                outcome: ContainerOutcome::Exited(0),
            },
            SessionCase {
                case: "a program that exits with a status of its own",
                argv: words(&["python3", "-c", "import sys\nsys.exit(7)"]),
                lines: Vec::new(),
                outcome: ContainerOutcome::Exited(7),
            },
            SessionCase {
                case: "a shell program whose step before it wrote the script",
                argv: words(&[
                    "/bin/sh",
                    "-c",
                    "printf 'print(\"from the script\")\\n' > /app/guest.py; \
                     python3 /app/guest.py",
                ]),
                lines: words(&["from the script"]),
                outcome: ContainerOutcome::Exited(0),
            },
            SessionCase {
                case: "a program the interpreter reads on standard input",
                argv: words(&[
                    "/bin/sh",
                    "-c",
                    "printf 'print(\"from the stream\")\\n' | python3 -",
                ]),
                lines: words(&["from the stream"]),
                outcome: ContainerOutcome::Exited(0),
            },
            SessionCase {
                case: "the interpreter with no program to run at all",
                argv: words(&["python3"]),
                lines: Vec::new(),
                // Nothing was performed, so nothing is claimed about the container.
                outcome: ContainerOutcome::Abandoned,
            },
            SessionCase {
                // The shape a container that SERVES takes: a program that binds a port and
                // serves it. A port to LISTEN on is what the one contained interpreter this
                // workspace embeds does not provide, so the program ends on that rather than on
                // anything it computed — and nothing is claimed about a container whose real
                // program would still be serving.
                case: "a program that asks for a port to listen on, which it is not given",
                argv: words(&[
                    "python3",
                    "-c",
                    "import http.server, socketserver\n\
                     print('binding')\n\
                     socketserver.TCPServer(('', 8080), \
                     http.server.SimpleHTTPRequestHandler).serve_forever()",
                ]),
                // What it wrote before it asked is delivered: the container really wrote it.
                lines: words(&["binding"]),
                outcome: ContainerOutcome::Abandoned,
            },
        ];
        for row in cases {
            let collected = Arc::new(CollectedOutput::default());
            let mut shell = ContainerShell::new(
                BTreeMap::new(),
                Arc::new(ContainerOutput::collecting(Arc::clone(&collected))),
                Arc::new(ContainerSignals::new()),
                Instant::now() + SESSION_LIFETIME,
                ContainerFilesystem::new(Some("/app"), Vec::new()),
                None,
            )
            .with_guest_python(container_python::ContainerGuestPython::default());
            let program = ContainerProgram::resolve(None, Some(&row.argv)).unwrap_or_else(|| {
                panic!("case {:?}: expected the vector to name a program", row.case)
            });
            let outcome = ::tokio::time::timeout(Duration::from_secs(45), shell.run(&program))
                .await
                .unwrap_or_else(|_| {
                    panic!("case {:?}: the run did not finish in time", row.case)
                });
            assert_eq!(
                outcome, row.outcome,
                "case {:?}: expected the run to come to {:?}, got {outcome:?} ({:?})",
                row.case,
                row.outcome,
                shell.run_detail()
            );
            let delivered = collected.take();
            assert!(
                delivered.starts_with(&row.lines),
                "case {:?}: expected the container to write {:?}, got {delivered:?}",
                row.case,
                row.lines
            );
        }
    }
}
