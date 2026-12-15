// SPDX-License-Identifier: CC0-1.0

//! The SERVER a container's PYTHON program is: the program that bound a port, and what it
//! answers a request to the task's own address on that port with.
//!
//! # The rule this module implements
//!
//! A container of an image whose program is a language runtime is given its work as that
//! runtime's own invocation over a program ([`super::super::container_python`]), and the
//! documented way to serve anything of one's own is to write a program that BINDS A PORT and
//! answers requests on it. So a container whose Python program binds a port is a container that
//! LISTENS: "tasks that use the `awsvpc` network mode are associated with an elastic network
//! interface" (`LoadBalancer$targetGroupArn`), so the server is reached at the address the task
//! holds, on the port the program bound — the same records a server of the catalog beside it is
//! published in ([`super::ContainerServing`]) — and whether a packet from somewhere else
//! ARRIVES there is decided by the security groups on that interface alone
//! ([`super::super::task_reachability`]).
//!
//! The program is the container's main process, so a program that is serving HOLDS the
//! container ([`super::super::container_shell`] waits on it), exactly as a foreground web
//! server does — which is what keeps such a task `RUNNING` rather than ending the moment its
//! command returned.
//!
//! # What answers, and why that is real
//!
//! The program ITSELF. A program that serves does not return — it sits in its own accept loop
//! for the life of the process — so there is no run to hold open and no thread of this process
//! waiting in one. What stands instead is the program's own text and environment: each request
//! RUNS it again over the container's filesystem AS IT STANDS at that instant, stops it at the
//! same accept loop ([`::service_common::posix_shell_session::SERVING_LAYER_MODULE`], the one
//! copy this workspace has of that layer), and the request is then handed to the server it
//! started THROUGH THAT SERVER'S OWN accept path. So the status, the media type and the bytes a
//! client reads back are the ones that program's own handler produced, a handler that reads a
//! file of the container answers out of what the container holds now, and what the handler
//! WRITES stays written.
//!
//! WHO asked is the client's own address: the source the request arrived from is what the
//! handler reads off its connection (`BaseHTTPRequestHandler.client_address`), so a server
//! written to log the source of each request logs the address of the workload that really
//! reached it — and the lines it writes while answering are delivered to the container's own
//! log driver, because the container wrote them while it was running.
//!
//! # Bounds
//!
//! One request runs one guest program, under the bounds every guest program of a container is
//! held to ([`super::super::container_python`]): the places this process runs interpreters in,
//! the host time one run may take, its step budget, its memory and its answer ceiling. A
//! request that finds no place runs nothing, which is a request the container answered nothing
//! for rather than one this emulator invented an answer to. The run is taken OFF the
//! asynchronous worker that is serving the request
//! ([`::service_common::posix_shell_session::answered_off_the_runtime`]), so every other task of
//! this emulator keeps being served while a handler computes. Nothing here opens a socket,
//! starts a process or reaches a host path.

use std::collections::BTreeMap;
use std::sync::Arc;

use ::service_common::served_http_addresses::{AddressAnswer, ServesHttp};

use super::super::container_filesystem::ContainerFilesystem;
use super::super::container_python::{
    self, ContainerGuestPython, GuestConsoleLines, GuestPythonOutcome, GuestPythonProgram,
    ServedAnswer, ServedRequest,
};
use super::ContainerServing;

/// A PYTHON program of one container that is SERVING: everything a request has to run it again
/// with.
///
/// Held by the session performing the container's program, which keeps it for as long as the
/// container runs, and shared with every port the program bound: the program, its arguments and
/// its environment are the same for each of them.
#[derive(Debug)]
pub struct ServedPythonProgram {
    /// The name the interpreter was invoked under, which the program reads as its own.
    interpreter: String,
    /// The program itself, in the form the container's vector carried it.
    program: GuestPythonProgram,
    /// The variables the session the server was started in held, which is the environment the
    /// program runs with.
    environment: BTreeMap<String, String>,
    /// The container's own filesystem — the LIVE tree, not a reading of it taken when the
    /// server started: a request runs the program over the files the container holds now, and
    /// what its handler writes stays.
    filesystem: ContainerFilesystem,
    /// The seams the program reaches the rest of this emulator through: its task role's AWS
    /// seam, the network its own requests travel on, and the container's own programs.
    seam: ContainerGuestPython,
    /// How much of THIS host's own time one request's run may take.
    host_ceiling: ::std::time::Duration,
    /// The answers this server has already produced, with the REQUEST each answered and the
    /// state of the container it was computed out of ([`Answered`]).
    ///
    /// A client polling a server asks it the same question over and over — seconds apart, for as
    /// long as it is probing — and a load balancer health-checking one does the same. The same
    /// program over the same filesystem for the same request computes the same answer, so the one
    /// it already computed IS the answer, and the program is run again as soon as anything it
    /// reads has moved. That is what keeps a container whose workload is a program of its own as
    /// cheap to ask as one serving a directory.
    answered: ::std::sync::Mutex<Vec<Answered>>,
}

/// How much of THIS host's own time ONE request's run may take.
///
/// THIS NUMBER IS THE EMULATOR'S: a request is answered as it arrives and the caller waiting for
/// it is holding a connection, so a handler that computes without end is given far less of this
/// host than the container's own long-lived program is ([`container_python::GUEST_HOST_CEILING`],
/// which still clamps it). A run stopped here answered nothing, which is what the caller reports.
const SERVED_REQUEST_HOST_WAIT: ::std::time::Duration = ::std::time::Duration::from_secs(20);

/// How many answers one serving program keeps. THIS NUMBER IS THE EMULATOR'S: each holds one
/// response of the program, so this is what bounds what a server that is asked many different
/// questions holds — past it the oldest is forgotten and that question is computed again.
const MAX_REMEMBERED_ANSWERS: usize = 16;

/// One answer [`ServedPythonProgram`] produced, and what it was the answer TO.
#[derive(Debug)]
struct Answered {
    /// The request the program was asked.
    request: ServedRequest,
    /// What the container held when it answered, as a digest of the files the run was handed —
    /// so any write to the container between two requests is a new state and the program runs
    /// again.
    container: u64,
    /// What it answered.
    answer: ServedAnswer,
}

/// The digest of what the container holds, which is what tells one state of its filesystem from
/// another.
fn digest_of(files: &BTreeMap<String, String>) -> u64 {
    use ::std::hash::{Hash as _, Hasher as _};

    let mut hasher = ::std::collections::hash_map::DefaultHasher::new();
    files.hash(&mut hasher);
    hasher.finish()
}

impl ServedPythonProgram {
    /// The serving program of a container whose session invoked `interpreter` over `program`
    /// with `environment`, over `filesystem`, reaching this emulator through `seam`.
    #[must_use]
    pub fn new(
        interpreter: String,
        program: GuestPythonProgram,
        environment: BTreeMap<String, String>,
        filesystem: ContainerFilesystem,
        seam: ContainerGuestPython,
        host_ceiling: ::std::time::Duration,
    ) -> Self {
        Self {
            interpreter,
            program,
            environment,
            filesystem,
            seam,
            host_ceiling,
            answered: ::std::sync::Mutex::new(Vec::new()),
        }
    }

    /// The answer this program already produced for `request` out of a container holding
    /// `container`, and `None` where it has produced none — which is a request the program is run
    /// again for.
    fn remembered(&self, request: &ServedRequest, container: u64) -> Option<ServedAnswer> {
        self.answered
            .lock()
            .unwrap_or_else(::std::sync::PoisonError::into_inner)
            .iter()
            .find(|answered| &answered.request == request && answered.container == container)
            .map(|answered| answered.answer.clone())
    }

    /// Keep `answer` as what this program answers `request` out of a container holding
    /// `container`, forgetting the oldest once [`MAX_REMEMBERED_ANSWERS`] are held.
    fn remember(&self, request: &ServedRequest, container: u64, answer: &ServedAnswer) {
        let mut held = self
            .answered
            .lock()
            .unwrap_or_else(::std::sync::PoisonError::into_inner);
        if held.len() >= MAX_REMEMBERED_ANSWERS {
            held.remove(0);
        }
        held.push(Answered {
            request: request.clone(),
            container,
            answer: answer.clone(),
        });
    }

    /// Run the program again for `request` and answer what its own server answered, beside the
    /// lines it wrote while answering.
    ///
    /// `None` is a request the container answered NOTHING for: a run this process had no place
    /// or no thread for, one a bound of this emulator stopped, and a request the program's own
    /// handler wrote no response to.
    fn answered(&self, request: &ServedRequest) -> Option<(ServedAnswer, Vec<(bool, String)>)> {
        let console = Arc::new(KeptConsole::default());
        let lines: Arc<dyn GuestConsoleLines> = console.clone();
        let files = container_python::guest_files(&self.filesystem);
        let container = digest_of(&files);
        // The same program over the same filesystem for the same request computes the same
        // answer, so an answer already produced for it IS the answer and nothing is run again.
        if let Some(answer) = self.remembered(request, container) {
            return Some((answer, Vec::new()));
        }
        let outcome = container_python::perform_guest_python(
            &container_python::GuestPythonRun {
                interpreter: &self.interpreter,
                program: &self.program,
                environment: &self.environment,
                // A server answers out of the container's own tree, served at its root, so the
                // paths a handler opens are the paths the container's own commands name.
                working_directory: FILESYSTEM_ROOT,
                standard_input: None,
                files: &files,
                host_ceiling: self.host_ceiling.min(SERVED_REQUEST_HOST_WAIT),
                request: Some(request),
            },
            &self.seam,
            &lines,
        );
        let GuestPythonOutcome::Serving {
            answered,
            wrote,
            removed,
            ..
        } = outcome
        else {
            // The program this request ran did not reach its accept loop at all, so no server of
            // it was asked anything: the container answered nothing for this request.
            return None;
        };
        // What the handler LEFT in the container stays written, through the container's own
        // filesystem — so every bound and every refusal that filesystem holds answers for it
        // exactly as it does for a write of the container's own program.
        for (path, contents) in &wrote {
            let _ = {
                use ::service_common::posix_shell_files::ShellFiles as _;
                self.filesystem.clone().write(path, contents, false)
            };
        }
        for path in &removed {
            let _ = {
                use ::service_common::posix_shell_files::ShellFiles as _;
                self.filesystem.clone().remove_file(path)
            };
        }
        answered.map(|answer| {
            self.remember(request, container, &answer);
            (answer, console.take())
        })
    }
}

/// The ROOT of the container's filesystem, which is where a server's run is performed.
const FILESYSTEM_ROOT: &str = "/";

/// The console of one request's run, which KEEPS what the handler wrote so the caller can
/// deliver it to the container's log driver.
#[derive(Debug, Default)]
struct KeptConsole(::std::sync::Mutex<Vec<(bool, String)>>);

impl GuestConsoleLines for KeptConsole {
    fn wrote(&self, errors: bool, text: &str) {
        self.0
            .lock()
            .unwrap_or_else(::std::sync::PoisonError::into_inner)
            .push((errors, text.to_string()));
    }
}

impl KeptConsole {
    /// What was written, taken.
    fn take(&self) -> Vec<(bool, String)> {
        ::std::mem::take(
            &mut *self
                .0
                .lock()
                .unwrap_or_else(::std::sync::PoisonError::into_inner),
        )
    }
}

/// One server a container's Python program is listening with: the program itself, the PORT this
/// server was published at, where the bytes it moves are accounted for, and the log driver what
/// it writes while answering is delivered to.
#[derive(Debug)]
pub struct ContainerPythonServer {
    /// The program answering here, shared with the session that started it.
    program: Arc<ServedPythonProgram>,
    /// The port this server is reached at, which is the one of the program's servers a request
    /// arriving here is handed to.
    port: i32,
    /// Where the bytes it receives and answers with are accounted for
    /// ([`super::super::container_consumption`]).
    accounting: Arc<super::super::container_consumption::ContainerConsumption>,
    /// The container's own output, which is where what the program writes while ANSWERING a
    /// request is delivered — the log driver its definition configured.
    output: Arc<super::super::ContainerOutput>,
}

impl ServesHttp for ContainerPythonServer {
    /// What this server answers a request whose SOURCE the caller could not name: the same
    /// document, computed by the same handler, with the client address the program reads
    /// defaulting to the loopback inside the task.
    ///
    /// WHETHER a request arrives at all is not this server's decision and is not taken here: the
    /// security groups on the task's own interface decide it, read against the source where the
    /// connection is opened ([`super::super::task_server_plane`]) and where a container's own
    /// client sends one ([`super::super::container_http_client`]). What reaches this server has
    /// already been admitted there, so a caller that names no source — a service of this
    /// emulator that forwards to the task rather than a workload reaching it — is answered as the
    /// program answers anything else.
    fn serve(&self, method: &str, path: &str) -> Option<AddressAnswer> {
        self.serve_from(method, path, None)
    }

    /// What this server answers: the response the program's OWN handler ended for this request,
    /// run over the container's filesystem as it stands now.
    ///
    /// What the program WROTE while answering is delivered to the container's log driver, as
    /// everything else that program writes is; the bytes of the request and of the answer are
    /// counted into the container's run ([`super::super::container_consumption`]), which is the
    /// traffic its network series then reports.
    fn serve_from(&self, method: &str, path: &str, from: Option<&str>) -> Option<AddressAnswer> {
        self.accounting
            .record_network_received(method.len().saturating_add(path.len()));
        let request = ServedRequest {
            method: method.to_string(),
            path: path.to_string(),
            port: self.port,
            from: from.map(str::to_string),
        };
        let program = Arc::clone(&self.program);
        // Running the program WAITS for its own thread, so the worker serving this request is
        // handed back to the scheduler while it does.
        let (answer, written) = ::service_common::posix_shell_session::answered_off_the_runtime(
            move || program.answered(&request),
        )?;
        self.deliver(written);
        self.accounting.record_network_sent(answer.body.len());
        Some(AddressAnswer {
            status: answer.status,
            content_type: answer.content_type,
            body: answer.body,
        })
    }

    /// Whether the documents this server answers out of are ones this emulator HOLDS: they are
    /// the program's own output. What answered was computed by RUNNING the container's own code
    /// over the state that code holds, so a reader that judges the container by the status it
    /// answered with — a load balancer's health check against its success criterion — is reading
    /// a verdict the container really produced.
    fn holds_what_it_serves(&self) -> bool {
        true
    }
}

impl ContainerPythonServer {
    /// Deliver what one request's run wrote to the container's log driver, line by line, on the
    /// stream the program wrote each on.
    ///
    /// The delivery is the driver's own call to the log service, which is asynchronous, so it is
    /// handed to the runtime serving this request rather than waited for here: a request is
    /// answered as it arrives and takes none of its caller's time back. A request answered
    /// outside any runtime delivers nothing — there is nothing to hand the call to.
    fn deliver(&self, written: Vec<(bool, String)>) {
        let lines: Vec<(String, super::super::ContainerStream)> = written
            .iter()
            .flat_map(|(errors, text)| {
                let stream = if *errors {
                    super::super::ContainerStream::StandardError
                } else {
                    super::super::ContainerStream::StandardOutput
                };
                text.lines()
                    .map(move |line| (line.to_string(), stream))
                    .collect::<Vec<_>>()
            })
            .collect();
        if lines.is_empty() {
            return;
        }
        let Ok(runtime) = ::tokio::runtime::Handle::try_current() else {
            return;
        };
        let output = Arc::clone(&self.output);
        runtime.spawn(async move {
            for (line, stream) in lines {
                output.write_line(&line, stream).await;
            }
        });
    }
}

/// Publish `program` as the server of the container `serving` belongs to, on each of the `ports`
/// it reported binding: it is reachable at the address the task is reached at, on the port each
/// of those is published under ([`ContainerServing::published`]), until the handles answered are
/// dropped, which is the program stopping.
///
/// A container whose task this emulator holds no address for is reached by nothing, so it has
/// no `serving` and nothing is published for it — the program still serves, exactly as a server
/// inside a task nothing can address does.
#[must_use]
pub fn published_python_server(
    serving: &ContainerServing,
    program: &Arc<ServedPythonProgram>,
    output: &Arc<super::super::ContainerOutput>,
    ports: &[i32],
) -> Vec<super::super::task_server_plane::ListeningAt> {
    ports
        .iter()
        .map(|port| {
            serving.publish(
                *port,
                Arc::new(ContainerPythonServer {
                    program: Arc::clone(program),
                    port: *port,
                    accounting: Arc::clone(&serving.accounting),
                    output: Arc::clone(output),
                }),
            )
        })
        .collect()
}
