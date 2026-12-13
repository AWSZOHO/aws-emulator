// SPDX-License-Identifier: CC0-1.0

//! The application a deployed bundle runs as a PROGRAM: the command the platform starts, the
//! server that program starts for itself, and what that server answers a request with.
//!
//! An Elastic Beanstalk platform of the current generation starts the application with the
//! command the source bundle's `Procfile` gives its `web` process, where the bundle carries
//! one ([`super::procfile`]) — "the command that starts your application", in place of the
//! platform's own default command. For a Python platform that command is a run of the
//! interpreter over a file of the deployment (`python3 -u server.py`), and such a program
//! starts a SERVER of its own rather than handing a WSGI callable to the platform's server
//! ([`super::python_application`]).
//!
//! Both of its observable outputs are the program's own. It is RUN by the contained Python
//! interpreter this workspace embeds, as `__main__`, exactly as the command runs it — which is
//! what writes the program's start-up output (the instance's `/var/log/web.stdout.log`) — and
//! the request the environment's address received is handed to the server that program started,
//! through that server's OWN accept path (`finish_request`), so the bytes the client reads are
//! the bytes the program's request handler wrote. Nothing is synthesised: a program that starts
//! no server, or whose own code raises, answers nothing and leaves the plane reporting an
//! address with nothing behind it.
//!
//! # What the platform supplies under the program
//!
//! A program that serves HTTP binds a listening socket and waits on it. There is no listening
//! socket here — the connection the client opened is the emulator's own
//! ([`super::environment_plane_endpoint`]) — so the serving layer under the program is the
//! platform's: the bind and the listen reach no operating system, and the call that would run
//! the accept loop for the life of the process is where the program is stopped and its server
//! kept ([`SERVE_SOURCE`]). Everything above that layer is the standard library's own HTTP
//! server and the program's own handler, run as written.
//!
//! The bounds and the containment are [`super::python_application`]'s: one run of a deployed
//! application spends the same budget whichever command started it.

use super::*;

use ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::package::PackageModule;

/// The file names a command runs a Python program with: the interpreter, under any of the
/// names a platform's own start command spells it (`python`, `python3`, `python3.11`).
const PYTHON_INTERPRETER: &str = "python";

/// The option a run of the interpreter names a MODULE to run as a program with, rather than a
/// file: `python3 -m http.server`.
const MODULE_OPTION: &str = "-m";

/// The file a package is run as a program from, which is what `-m <package>` runs.
const PACKAGE_MAIN: &str = "__main__.py";

/// The module this emulator hands the interpreter to run a program and serve one request with,
/// and the function in it the engine calls.
pub(super) const SERVE_MODULE: &str = "__eb_platform_server";
/// See [`SERVE_MODULE`].
const SERVE_FUNCTION: &str = "serve";

/// What the Python platform starts when its start command runs a PROGRAM: the file of the
/// deployment that command runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PythonProgram {
    /// The file as the deployment carries it (`server.py`, `app/main.py`).
    pub file: String,
}

/// The Python program `command` runs out of `bundle`, or `None` when it runs none: a command
/// that is no run of the interpreter, and one naming a file or module the deployment does not
/// carry.
///
/// The command is read the way a shell hands it to the interpreter: the interpreter itself,
/// then its own options, then the file it runs — or the module `-m` names, which is that
/// module's own file of the deployment, or the `__main__` of the package it names.
#[must_use]
pub fn python_program(bundle: &ApplicationBundle, command: &str) -> Option<PythonProgram> {
    let mut tokens = command.split_whitespace();
    if !runs_the_interpreter(tokens.next()?) {
        return None;
    }
    while let Some(token) = tokens.next() {
        if token == MODULE_OPTION {
            return module_program(bundle, tokens.next()?);
        }
        // An option of the interpreter itself (`-u`), which names no program.
        if token.starts_with('-') {
            continue;
        }
        let file = token.trim_start_matches("./");
        return (file.ends_with(PYTHON_SUFFIX) && bundle.files.contains_key(file))
            .then(|| PythonProgram {
                file: file.to_string(),
            });
    }
    None
}

/// Whether `token` runs the Python interpreter: the command's own file name, whatever
/// directory it was named under — the interpreter's name, and otherwise its name followed by
/// the release it is the interpreter of (`python3`, `python3.11`), which is how a platform's
/// own start command spells it.
fn runs_the_interpreter(token: &str) -> bool {
    let name = token.rsplit('/').next().unwrap_or(token);
    let Some(release) = name.strip_prefix(PYTHON_INTERPRETER) else {
        return false;
    };
    release
        .chars()
        .all(|character| character.is_ascii_digit() || character == '.')
}

/// The program `-m <module>` runs: the module's own file of the deployment, and otherwise the
/// `__main__` of the package that name stands for.
fn module_program(bundle: &ApplicationBundle, module: &str) -> Option<PythonProgram> {
    let directory = module.replace('.', "/");
    [
        format!("{directory}{PYTHON_SUFFIX}"),
        format!("{directory}/{PACKAGE_MAIN}"),
    ]
    .into_iter()
    .find(|file| bundle.files.contains_key(file))
    .map(|file| PythonProgram { file })
}

/// What the platform hands the interpreter for ONE run of a deployed
/// application: the modules it supplies, the entry point in them the engine
/// calls, and the document that run carries.
///
/// Built per request and handed to the PROCESS the environment's instance runs
/// ([`super::application_process::served_by_the_process`]), which is where the
/// run happens.
#[derive(Debug, Clone)]
pub struct PlatformRun {
    /// The modules the interpreter is handed: the platform's own serving layer
    /// and the deployment's own files.
    pub supplied: Vec<PackageModule>,
    /// The entry point in them the engine calls.
    pub handler: String,
    /// What this run carries, as the JSON document the serving layer reads.
    pub event: String,
}

/// RUN the deployed program: what the platform hands the interpreter to execute
/// `source` as `__main__` — the way the start command runs it — and hand
/// `request`, where the run carries one, to the server it started.
///
/// The program is run on the FIRST run of a process and the server it started is
/// kept for every later one ([`SERVE_SOURCE`]), which is what makes an
/// instance's process serve request after request.
#[must_use]
pub fn python_program_run(
    program: &PythonProgram,
    source: &str,
    modules: &[PackageModule],
    provisioning: &::serde_json::Value,
    request: Option<&GuestRequest>,
) -> PlatformRun {
    let mut supplied = vec![
        PackageModule {
            path: format!("{SERVE_MODULE}{PYTHON_SUFFIX}"),
            source: SERVE_SOURCE.to_string(),
        },
        // ... and under it the ONE serving layer this workspace puts beneath a program that
        // binds a port, which the module above imports
        // ([`::service_common::posix_shell_session::SERVING_LAYER_MODULE`]).
        PackageModule {
            path: ::service_common::posix_shell_session::SERVING_LAYER_MODULE_PATH.to_string(),
            source: ::service_common::posix_shell_session::SERVING_LAYER_MODULE.to_string(),
        },
        super::instance_provisioning::provisioning_module(),
    ];
    supplied.extend_from_slice(modules);
    let event = ::serde_json::json!({
        "program": { "path": program.file, "source": source },
        "provisioning": provisioning,
        "request": request.map(request_document),
    })
    .to_string();
    PlatformRun {
        supplied,
        handler: format!("{SERVE_MODULE}.{SERVE_FUNCTION}"),
        event,
    }
}

/// The module this emulator hands the interpreter: the serving layer a program that starts a
/// server of its own runs on, and nothing else.
///
/// It applies what the deployment's own configuration declares on the instance, runs the
/// program as `__main__` and KEEPS the server that program started, then hands one request to
/// that server through the server's own accept path — so the request is parsed, the handler is
/// called and the response is written by the standard library's own HTTP server and the
/// program's own code. What comes back is the bytes that server wrote, read as the status, the
/// headers and the body the client is answered with.
///
/// The program runs ONCE per process: the module state below is the process's, so the first
/// run of a process starts the application and every later one reaches the server it started —
/// which is what makes an in-memory counter, a cache or a boot identity the application minted
/// survive from one request to the next.
const SERVE_SOURCE: &str = r#"
"""Running the program an Elastic Beanstalk platform starts, and serving requests with it."""

import io
import sys

import __eb_instance

# The ONE serving layer this workspace puts under a program that binds a port and answers
# requests on it (`service_common::posix_shell_session::SERVING_LAYER_MODULE`): the bind that
# reaches no operating system, the accept loop the program is stopped at, the connection one
# request is handed to the server on, and the response that server wrote read back as a client
# reads it. The platform supplies it beside this module.
import _served_program

# Everything else this module needs it imports where it uses it: the modules of the standard
# library the serving layer is built on are imported while the run SERVES, rather than while
# the interpreter is still standing up, so a slow host spends them against the run's own span.

# The directory a deployment's files are under, which is what a frame of the program names.
_TASK_ROOT = "/var/task"


# The PROCESS this module is the serving layer of: whether the program has been started at all.
# Module state, so it is the same from one request to the next for as long as the process stands
# — exactly what makes the application's own in-memory state outlive the request that wrote it,
# and the server the program started is kept beside it by the layer above.
_STARTED = {}


def _start(event):
    """Start the process: apply the deployment's configuration, then run the program.

    Performed ONCE per process, whatever the program then does: a program that raised is not
    run again by every later request, exactly as a process that died is not re-run by the
    request that arrives next.
    """
    _served_program.install()
    program = event["program"]
    filename = _TASK_ROOT + "/" + program["path"]
    scope = {
        "__name__": "__main__",
        "__file__": filename,
        "__doc__": None,
        "__package__": None,
        "__spec__": None,
        "__loader__": None,
    }
    try:
        __eb_instance.provisioned(event.get("provisioning"))
        exec(compile(program["source"], filename, "exec"), scope)
    except _served_program.Serving:
        pass
    finally:
        _STARTED["started"] = True


def serve(event, context):
    """Serve one request with the process the platform started, starting it if it is not up."""
    if not _STARTED.get("started"):
        _start(event)
    server = _served_program.first_server()
    request = event.get("request")
    if server is None or request is None:
        # A run with no request to serve, and a program that started no server at all: what
        # the program wrote while running is its output, and there is nothing else to report.
        return {}
    # What the program writes from here on it writes while SERVING this request, so the
    # platform's server captures it apart from the output of starting the program: it is the
    # output that one request produced, and it is attributable to it.
    served = io.StringIO()
    writing, failing = sys.stdout, sys.stderr
    sys.stdout = sys.stderr = served
    try:
        answered = _served_program.answer(server, request) or {}
    except BaseException:
        # The program wrote this before it raised, and a run that answered nothing reports no
        # request's output: it belongs in the run's own log instead of being lost.
        writing.write(served.getvalue())
        raise
    finally:
        sys.stdout, sys.stderr = writing, failing
    if answered:
        answered["log"] = served.getvalue()
    return answered
"#;

#[cfg(test)]
mod tests {
    use super::*;

    /// A bundle carrying `files`, read the way a source bundle is.
    fn bundle(files: &[(&str, &[u8])]) -> ApplicationBundle {
        ApplicationBundle {
            files: files
                .iter()
                .map(|(path, bytes)| ((*path).to_string(), bytes.to_vec()))
                .collect(),
        }
    }

    /// One start command and the program it runs: a row of
    /// [`the_program_is_the_file_the_command_runs`].
    struct ProgramRow {
        case: &'static str,
        /// The files the bundle carries.
        files: &'static [(&'static str, &'static [u8])],
        /// The command the platform starts the application with.
        command: &'static str,
        /// The file of the deployment that command runs.
        file: Option<&'static str>,
    }

    /// RULE: the program a start command runs is the file of the deployment the interpreter is
    /// handed — past the interpreter's own options, or the module `-m` names — and a command
    /// that runs no interpreter, or names a file the deployment does not carry, runs none.
    #[test]
    fn the_program_is_the_file_the_command_runs() {
        const SERVER: (&str, &[u8]) = ("server.py", b"print('up')\n");
        let cases: &[ProgramRow] = &[
            ProgramRow {
                case: "the interpreter over a file of the deployment",
                files: &[SERVER],
                command: "python3 server.py",
                file: Some("server.py"),
            },
            ProgramRow {
                case: "an option of the interpreter before the file",
                files: &[SERVER],
                command: "python3 -u server.py",
                file: Some("server.py"),
            },
            ProgramRow {
                case: "the interpreter under a versioned name, with a path of its own",
                files: &[SERVER],
                command: "/usr/bin/python3.11 -u -B ./server.py",
                file: Some("server.py"),
            },
            ProgramRow {
                case: "a file inside a directory of the deployment",
                files: &[("app/main.py", b"print('up')\n")],
                command: "python app/main.py",
                file: Some("app/main.py"),
            },
            ProgramRow {
                case: "a module run as a program",
                files: &[("app/serve.py", b"print('up')\n")],
                command: "python3 -m app.serve",
                file: Some("app/serve.py"),
            },
            ProgramRow {
                case: "a package run as a program",
                files: &[("app/__main__.py", b"print('up')\n")],
                command: "python3 -m app",
                file: Some("app/__main__.py"),
            },
            ProgramRow {
                case: "arguments of the program itself, after the file it runs",
                files: &[SERVER],
                command: "python3 server.py --port 8000",
                file: Some("server.py"),
            },
            ProgramRow {
                case: "a file the deployment does not carry",
                files: &[SERVER],
                command: "python3 absent.py",
                file: None,
            },
            ProgramRow {
                case: "a module the deployment does not carry",
                files: &[SERVER],
                command: "python3 -m absent",
                file: None,
            },
            ProgramRow {
                case: "a file that climbs out of the deployment",
                files: &[SERVER],
                command: "python3 ../server.py",
                file: None,
            },
            ProgramRow {
                case: "a command that runs no interpreter at all",
                files: &[SERVER],
                command: "gunicorn --bind :8000 server:application",
                file: None,
            },
            ProgramRow {
                case: "a command whose name only starts like the interpreter's",
                files: &[SERVER],
                command: "pythonic-tool server.py",
                file: None,
            },
            ProgramRow {
                case: "a command naming the interpreter and nothing else",
                files: &[SERVER],
                command: "python3 -u",
                file: None,
            },
        ];
        for row in cases {
            let case = row.case;
            let actual = python_program(&bundle(row.files), row.command);
            let expected = row.file.map(|file| PythonProgram {
                file: file.to_string(),
            });
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
