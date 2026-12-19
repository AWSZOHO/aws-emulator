// SPDX-License-Identifier: CC0-1.0

//! The HTTP CLIENT an external extension addresses the Extensions API with: the one program of
//! the execution environment the deployment's own files do not hold.
//!
//! An extension talks to the environment it runs in over HTTP, at the address
//! `AWS_LAMBDA_RUNTIME_API` names — it registers there, takes its lifecycle events there and
//! reports its own failures there — and the documented way a program that is a shell script
//! does that is the transfer client every sandbox ships. So that client is provided to the
//! extension's session as a program of the ENVIRONMENT
//! ([`::service_common::posix_shell_session::EnvironmentPrograms`]): nothing opens a socket and
//! nothing reaches a host, each request being answered inside this process by the very
//! interface a handler's own request to that address reaches
//! ([`super::super::runtime_api`]) — and, for the event pump, by the environment's own events
//! ([`super::Pump`]), which is the one path of that interface a request WAITS on.
//!
//! The command line is read by the workspace's ONE reading of that client's option grammar
//! ([`::service_common::instance_metadata_service::Invocation::read_for`]), the same one every
//! other guest of this emulator reads a transfer with, so one command line states one request
//! whatever answers it. What the client writes — the document, the response's own headers, the
//! format it was asked for afterwards — is rendered by that module's own renderings for the
//! same reason.
//!
//! An address that is NOT the environment's own interface is one nothing in the sandbox
//! answers: an extension that dials it is told the connection could not be made, exactly as a
//! handler dialling an address this emulator serves nothing at is
//! ([`super::super::guest_http`]). Nothing is answered for a request nothing served.

use ::std::time::SystemTime;

use ::service_common::instance_metadata_service::{
    lines_of, pieces_of, response_header_lines, written_out, HttpClient, Invocation,
    TransferOutcome,
};
use ::service_common::posix_shell_session::{
    EnvironmentPrograms, ProgramFiles, ProgramInvocation, ProgramOutcome, ProgramStreams,
};

use super::super::guest_http::Answered;
use super::super::runtime_api::{self, Reached, Requested, Sandbox};
use super::EVENT_POLL_CEILING;

/// The destination the client writes a document to when the invocation names `-` as the file,
/// which is the client's own output.
const STANDARD_OUTPUT_OPERAND: &str = "-";

/// The media type a JSON document is served as, which every answer of that interface carries.
const JSON_MEDIA_TYPE: &str = "application/json";

/// The HTTP client of the execution environment one extension program runs in.
#[derive(Debug)]
pub(super) struct ExtensionsApiClient {
    /// The state of the execution environment: the registrations made in it and the lifecycle
    /// events it publishes, which every request of the Extensions API is read against.
    sandbox: Sandbox,
}

/// What ONE request of this client came to.
#[derive(Debug)]
enum Served {
    /// An interface of the sandbox ANSWERED it, with this answer.
    Answered(Answered),
    /// It reached an interface of the sandbox and nothing answered it inside its own span: a
    /// long poll for an event the environment published none of, and a path the interface holds
    /// and never answers.
    Unanswered,
    /// No interface of the sandbox serves that address at all.
    Unserved,
}

impl ExtensionsApiClient {
    /// The client of a program running in the environment `sandbox` is of.
    pub(super) fn new(sandbox: Sandbox) -> Self {
        Self { sandbox }
    }

    /// What the environment answers `request`.
    fn answered(&self, request: &Invocation) -> Served {
        let body = request.data.clone().unwrap_or_default();
        let asked = Requested {
            method: &request.method,
            url: &request.url,
            headers: &request.headers,
            body: body.as_bytes(),
            sandbox: Some(&self.sandbox),
        };
        match runtime_api::answered(&asked) {
            Reached::Answered(answer) => Served::Answered(answer),
            // The one path of that interface a request WAITS on: the poll for the environment's
            // next lifecycle event, answered from the environment's own events. This program is
            // performed on a thread of its own, so the wait is taken on that thread.
            Reached::AwaitingEvent(identifier) => self.next_event(&identifier),
            Reached::NeverAnswered => Served::Unanswered,
            Reached::Elsewhere => Served::Unserved,
        }
    }

    /// What the EVENT PUMP answers this program's poll with: the next event of the environment
    /// it has not taken, waiting for one.
    fn next_event(&self, identifier: &str) -> Served {
        let event = self
            .sandbox
            .events()
            .and_then(|events| events.awaited_event(identifier, EVENT_POLL_CEILING));
        match event {
            Some(event) => Served::Answered(Answered {
                status: 200,
                headers: vec![("Content-Type".to_string(), JSON_MEDIA_TYPE.to_string())],
                body: event.into_bytes(),
            }),
            // The environment published no further event inside the poll's own span, which is
            // what a long poll that ran out is.
            None => Served::Unanswered,
        }
    }

    /// Perform one invocation of this client and answer what it wrote on each of its streams.
    fn transfer(&self, request: &Invocation, files: &mut dyn ProgramFiles) -> ProgramStreams {
        let answer = match self.answered(request) {
            Served::Answered(answer) => answer,
            // A request that was never answered inside its own span and one addressed where the
            // sandbox serves nothing are two different failures of a transfer, and this client
            // states each in its own: the transfer that ran out of time, and the connection that
            // could not be made.
            unserved => {
                let (status, said) = match unserved {
                    Served::Answered(_) | Served::Unanswered => (
                        HttpClient::Transfer.timed_out(),
                        format!("Operation timed out while waiting for {}", request.url),
                    ),
                    Served::Unserved => (
                        HttpClient::Transfer.could_not_connect(),
                        format!("Failed to connect to {}", request.url),
                    ),
                };
                let mut streams = ProgramStreams {
                    status,
                    output: Vec::new(),
                    errors: Vec::new(),
                };
                if !request.silent {
                    streams
                        .errors
                        .push(HttpClient::Transfer.diagnostic(status, &said));
                }
                if let Some(format) = request.write_out.as_deref() {
                    streams
                        .output
                        .extend(pieces_of(&written_out(format, &TransferOutcome::default())));
                }
                return streams;
            }
        };
        let document = String::from_utf8_lossy(&answer.body).to_string();
        let outcome = TransferOutcome {
            status: Some(answer.status),
            size: answer.body.len(),
            content_type: content_type(&answer),
        };
        let mut streams = ProgramStreams {
            // "-f, --fail — Fail silently (no output at all) on server errors": only an
            // invocation that ASKED reports an error response as its own failure; every other
            // one answers success, the status being the server's to state.
            status: if request.fail && answer.status >= 400 {
                HttpClient::Transfer.http_returned_error()
            } else {
                0
            },
            output: Vec::new(),
            errors: Vec::new(),
        };
        // The response's own HEADERS, where the invocation asked for them: before the document
        // on the client's output, or in the file it named instead. The block states the facts
        // of the response ([`response_header_lines`]) and the fields the answer itself carried
        // beside them — the identifier a register call is answered with among them, which is
        // what an extension reads its own identifier off.
        let headers = header_block(&answer, outcome.content_type.as_deref());
        if let Some(path) = request.dump_header.as_deref() {
            if path == STANDARD_OUTPUT_OPERAND {
                streams.output.extend(lines_of(&headers));
            } else if !files.write(path, &headers) {
                streams.status = HttpClient::Transfer.write_error();
            }
        }
        if request.writes_response_headers() {
            streams.output.extend(lines_of(&headers));
        }
        // The DOCUMENT itself: saved at the path the invocation named, or written on the
        // client's own output.
        match request.output.as_deref() {
            Some(path) if path != STANDARD_OUTPUT_OPERAND => {
                if !files.write(path, &document) {
                    streams.status = HttpClient::Transfer.write_error();
                }
            }
            _ => streams.output.extend(pieces_of(&document)),
        }
        if let Some(format) = request.write_out.as_deref() {
            streams
                .output
                .extend(pieces_of(&written_out(format, &outcome)));
        }
        streams
    }
}

impl EnvironmentPrograms for ExtensionsApiClient {
    fn run(
        &self,
        _name: &str,
        _arguments: &[String],
        _files: &mut dyn ProgramFiles,
    ) -> Option<ProgramOutcome> {
        // Every invocation of this program is answered by the form that carries both of its
        // streams, which is what a transfer writes on.
        None
    }

    fn run_invocation(
        &self,
        invocation: &ProgramInvocation<'_>,
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramStreams> {
        let client = HttpClient::invoked(invocation.name)?;
        let request = Invocation::read_for(client, invocation.arguments)?;
        Some(self.transfer(&request, files))
    }

    fn provides(&self, name: &str) -> bool {
        HttpClient::invoked(name).is_some()
    }

    fn writes_trailing_newline(&self, name: &str, arguments: &[String]) -> bool {
        // A transfer whose document goes to the client's own output writes the BYTES that came
        // back, so nothing is added after the last of them.
        if HttpClient::invoked(name).is_none() {
            return true;
        }
        !Invocation::read_for(HttpClient::Transfer, arguments)
            .is_some_and(|request| request.output.is_none())
    }
}

/// The HEADER BLOCK the client writes for one answer: the facts of the response itself
/// ([`response_header_lines`] — the status, the instant, the media type and the length) and the
/// fields the answer CARRIED beside them, closed by the empty line that ends a header block.
///
/// The fields matter because one of them IS the answer: a register call is answered with the
/// identifier the environment minted (`Lambda-Extension-Identifier`), and the documented way an
/// extension that is a shell script reads it is out of the block it asked the client to save
/// ("-D, --dump-header"). The media type is already stated among the facts, so it is not stated
/// twice.
fn header_block(answer: &Answered, content_type: Option<&str>) -> String {
    let mut lines = response_header_lines(
        answer.status,
        content_type,
        answer.body.len(),
        SystemTime::now(),
    );
    // The empty line closes the block, so the answer's own fields go BEFORE it.
    let closing = lines.pop().unwrap_or_default();
    for (name, value) in &answer.headers {
        if name.eq_ignore_ascii_case("content-type") {
            continue;
        }
        lines.push(format!("{name}: {value}"));
    }
    lines.push(closing);
    lines.iter().map(|line| format!("{line}\n")).collect()
}

/// The media type one answer carries, where it names one.
fn content_type(answer: &Answered) -> Option<String> {
    answer
        .headers
        .iter()
        .find(|(name, _value)| name.eq_ignore_ascii_case("content-type"))
        .map(|(_name, value)| value.clone())
}
