// SPDX-License-Identifier: CC0-1.0

//! What a container of a container service deployment WROTE: the lines its launch
//! command produces, and the reading of the filter pattern a log read selects
//! among them with.
//!
//! A container service deployment declares, per container, the `command` the
//! container runs and the `environment` it runs with. What a client observes of a
//! deployment is not only that it reached `ACTIVE`: it is what the containers it
//! launched wrote, which `GetContainerLog` reports as one log event per line. A
//! deployment whose command writes a line and a service that reports an empty log
//! for it disagree about the same deployment.
//!
//! The command is CALLER-SUPPLIED text, and it is READ rather than RUN: nothing
//! here starts a process. There is no `std::process::Command`, no `tokio::process`
//! and no shell binary on this path — the text is parsed by the POSIX grammar the
//! one bounded, session-local shell session of this workspace carries
//! ([`::service_common::posix_shell_session`], the same session the Amazon Batch
//! and Amazon SageMaker container runs are read by), and what is PERFORMED over
//! that parse tree is an ALLOWLIST: the fixed catalog of session-local utilities
//! that session implements itself ([`BUILT_IN_COMMANDS`], [`VOLUME_COMMANDS`]),
//! over an in-memory tree of its own. Every other command name, every command FORM
//! and every expansion outside that catalog fails closed, so a command naming a
//! program nothing in the catalog provides writes nothing and reaches nothing. The
//! session opens no host file, resolves no host `PATH`, dials no socket and reads
//! no host environment variable: the variables it starts with are the ones this
//! deployment declared.
//!
//! The catalog, named here because it is what the containment rests on: the
//! session's built-in utilities (`echo`, `cat`, `true`, `false`, `:`, `exit`,
//! `export`, `unset`, `set`, `shift`, `break`, `continue`, `return`, `seq`,
//! `expr`), the file utilities a session working over a tree provides (`printf`,
//! `mkdir`, `touch`, `rm`, `cp`, `mv`, `sync`, `tee`, `ls`, `test`, `[`, `sh`,
//! `bash`, `.`, `source`, `sleep`, `mktemp`, `basename`, `dirname`) and the text
//! filters it performs. Each of the file utilities acts on the session's OWN
//! in-memory tree — a path is a key of that tree and no host path resolves — and
//! none of the catalog opens a socket, starts a process or reads a host
//! environment variable. That is pinned from the container's own side by
//! `tests/all/container_service_log.rs`'s
//! `nothing_of_the_host_is_reachable_from_a_containers_command`, which drives a
//! host file read, a host environment variable, a host program by path, a network
//! fetch and a write to a host path through a deployment and asserts the log
//! carries nothing of the host.
//!
//! Every bound on that reading is the emulator's and lives here or in the session's
//! own configuration ([`session_config`]): how many commands one reading may
//! perform and how much one line may expand to ([`Bounds`]), how many BYTES its
//! values may hold before it is stopped ([`MAX_COMMAND_SESSION_MEMORY_BYTES`]), how
//! many lines and bytes per line are kept ([`MAX_CONTAINER_LOG_LINES`],
//! [`MAX_CONTAINER_LOG_LINE_BYTES`]), how many of those lines ONE page of a log
//! read reports ([`MAX_CONTAINER_LOG_EVENTS_PER_PAGE`]), how many bytes one
//! deployment may leave in the store ([`MAX_DEPLOYMENT_LOG_BYTES`]), how many
//! command words and
//! environment entries are read at all ([`MAX_COMMAND_WORDS`],
//! [`MAX_COMMAND_WORD_BYTES`], [`MAX_COMMAND_ENVIRONMENT_ENTRIES`]) and how long a
//! whole deployment's reading may take before the caller is told it could not be
//! read ([`MAX_DEPLOYMENT_READING_TIME`]). This emulator starts no container image,
//! so a line is reported only where the command's own text produces one.

use super::*;

use ::service_common::posix_shell_session::{
    Bounds, OutputLimits, SessionConfig, ShellSession, BUILT_IN_COMMANDS, VOLUME_COMMANDS,
};

use crate::ops::types::ContainerServiceLogEvent;

/// How many lines of ONE container's output the store keeps.
///
/// Emulator bound, not an AWS quota: the lines come from a caller-supplied
/// command, so how many of them one deployment may leave in the store is decided
/// here. "Container logs are retained for a certain amount of time" (the modelled
/// `GetContainerLog` documentation) is the only retention Lightsail publishes.
pub const MAX_CONTAINER_LOG_LINES: usize = 50;

/// How many bytes ONE kept line may carry. A longer line is truncated rather than
/// dropped, so what the container wrote is still reported.
pub const MAX_CONTAINER_LOG_LINE_BYTES: usize = 1024;

/// How many bytes of output ONE deployment's containers may leave in the store,
/// across all of them.
///
/// The ceiling that bounds the STORE rather than one command: a deployment
/// declares up to `MAX_CONTAINERS_PER_DEPLOYMENT` containers, a service keeps up
/// to `MAX_DEPLOYMENTS_PER_SERVICE` deployments and an account holds up to
/// `MAX_CONTAINER_SERVICES` services, so without it the lines of caller-supplied
/// commands would be the largest thing this store holds. A container whose lines
/// would take the deployment past it keeps the lines that fit and no more.
pub const MAX_DEPLOYMENT_LOG_BYTES: usize = 32 * 1024;

/// How many words a container's `command` may carry, and how long one of them may
/// be, before this emulator performs none of it.
///
/// Emulator bounds on caller-supplied input, the same reading the sibling
/// container services apply: the words are the caller's, so their number and
/// their size are bounded here rather than by the request.
const MAX_COMMAND_WORDS: usize = 64;
/// See [`MAX_COMMAND_WORDS`].
const MAX_COMMAND_WORD_BYTES: usize = 4 * 1024;

/// How many environment variables of a container the session is given, so a
/// deployment cannot seed a session past the bound its own catalog carries.
const MAX_COMMAND_ENVIRONMENT_ENTRIES: usize = 256;

/// How many BYTES the values of one container's program may hold while it is read.
///
/// The memory the environment the program runs in gives it: a program whose values
/// would take it past this much is STOPPED where it stands, so what it had written
/// by then is the whole of its output. A container's power states far more memory
/// than that ([`ContainerPowerSpec`]), but what is read here is one launch command
/// over a bounded session rather than the image the power sizes, so the figure is
/// this emulator's own — above any launch command a deployment really carries and
/// far below what the host would notice. It bounds what the session holds WHILE it
/// reads, which the output limits above cannot: those bound only what is kept.
const MAX_COMMAND_SESSION_MEMORY_BYTES: usize = 1024 * 1024;

/// How long the reading of ONE deployment's launch commands may take before the
/// caller is told it could not be read
/// ([`requested_deployment_output_off_worker`]).
///
/// A wall-clock ceiling on top of the step and memory bounds above, so no request
/// waits on this work for longer than the emulator allows however the caller's own
/// words are shaped. It is far above what reading a launch command costs (the
/// suites of this crate read theirs in milliseconds) and far below any wait a
/// client would notice as a hang.
pub const MAX_DEPLOYMENT_READING_TIME: ::std::time::Duration =
    ::std::time::Duration::from_secs(5);

/// The command name the session would be given for `command`, when that name is
/// one the session's ALLOWLISTED catalog performs — and `None` for a vector naming
/// a program it provides none for, which is a program nothing reads and nothing
/// starts.
///
/// A container's command names its program by path (`/bin/sh`) and the catalog
/// names a utility by the name `PATH` resolution would find it under, so the final
/// path component is the command name. No host `PATH` is consulted and no file of
/// that name is looked for: the catalog is the session's own closed set — its
/// built-in utilities and the file utilities a session working over an in-memory
/// tree provides (which is how `sh -c` is read).
fn performable_program(command: &[String]) -> Option<&str> {
    let executable = command.first()?;
    let name = executable.rsplit('/').next().unwrap_or(executable);
    let performed = BUILT_IN_COMMANDS.contains(&name) || VOLUME_COMMANDS.contains(&name);
    performed.then_some(name)
}

/// The bounds, output limits and memory ceiling one container's command is read
/// under.
fn session_config() -> SessionConfig {
    SessionConfig {
        output: Some(OutputLimits {
            lines: MAX_CONTAINER_LOG_LINES,
            line_bytes: MAX_CONTAINER_LOG_LINE_BYTES,
        }),
        // How many commands one reading may perform (latched) and how much one line
        // may expand to: the step budget that ends a loop with no end of its own.
        bounds: Bounds::default(),
        // The ceiling the reading is STOPPED for going past, so what a
        // caller-supplied command may hold while it is read is bounded and not only
        // what it writes.
        memory: Some(MAX_COMMAND_SESSION_MEMORY_BYTES),
        ..SessionConfig::default()
    }
}

/// The lines the container `container` writes on STANDARD OUTPUT when a deployment
/// launches it.
///
/// Its `command` is "the launch command for the container" and its `environment`
/// is "the environment variables of the container", so the lines are what that
/// command, performed with those variables, writes — which is what makes the log
/// of a deployment the DEPLOYMENT's rather than a constant: the same image with a
/// different command or a different environment writes different lines.
///
/// Empty for a container that declares no command (the image's own entrypoint,
/// which this emulator starts nothing of), for a command whose program the
/// session's allowlist provides none for, and for a command past this emulator's
/// own ceilings ([`MAX_COMMAND_WORDS`], [`MAX_COMMAND_WORD_BYTES`]) — nothing of it
/// was read, so it wrote nothing. What the command writes on standard ERROR is not
/// a log event here: only the lines above are reported.
///
/// Pure computation over the caller's own words, bounded by [`session_config`]: no
/// process is started, no host file is opened and no network is reached.
#[must_use]
pub fn container_output(container: &Container) -> Vec<String> {
    let command = container.command.clone().unwrap_or_default();
    if command.is_empty()
        || command.len() > MAX_COMMAND_WORDS
        || command
            .iter()
            .any(|word| word.len() > MAX_COMMAND_WORD_BYTES)
    {
        return Vec::new();
    }
    let Some(name) = performable_program(&command) else {
        return Vec::new();
    };
    let mut words: Vec<&str> = vec![name];
    words.extend(command.iter().skip(1).map(String::as_str));
    let line = ::shell_words::join(words);
    let variables: BTreeMap<String, String> = container
        .environment
        .clone()
        .unwrap_or_default()
        .into_iter()
        .take(MAX_COMMAND_ENVIRONMENT_ENTRIES)
        .collect();
    // The container has storage of its own — the writable layer of its image — so
    // the session performs the file utilities over its own tree, which is also
    // what makes `sh -c` a program it can run.
    let mut session = ShellSession::new(variables, session_config()).with_file_utilities();
    session.run(&line);
    session.take_output()
}

/// The lines every container of `containers` writes, keyed by container name.
///
/// What a DEPLOYMENT produced: the launch of its containers is one event, so the
/// output of all of them is read once, when the deployment is described, rather
/// than re-performed on every log read — a read reports what the container wrote
/// and never performs anything. The whole set is bounded by
/// [`MAX_DEPLOYMENT_LOG_BYTES`]: the containers are walked in their stored order
/// and one whose lines would take the deployment past it keeps the lines that fit.
#[must_use]
pub fn deployment_output(containers: &BTreeMap<String, Container>) -> BTreeMap<String, Vec<String>> {
    let mut held = 0usize;
    containers
        .iter()
        .map(|(name, container)| {
            let mut kept = Vec::new();
            for line in container_output(container) {
                let next = held.saturating_add(line.len());
                if next > MAX_DEPLOYMENT_LOG_BYTES {
                    break;
                }
                held = next;
                kept.push(line);
            }
            (name.clone(), kept)
        })
        .collect()
}

/// The lines every container the deployment `request` describes writes, keyed by
/// container name ([`deployment_output`]).
///
/// Read from the REQUEST, so the one piece of caller-supplied text this service
/// reads is read before the store is reached: the critical section a deployment is
/// written under holds none of it. The containers are read out of the request
/// exactly as [`super::deployment_from_request`] reads them, so the two cannot
/// disagree about which containers a deployment has.
#[must_use]
pub fn requested_deployment_output(
    request: &ContainerServiceDeploymentRequest,
) -> BTreeMap<String, Vec<String>> {
    let containers: BTreeMap<String, Container> = request
        .containers
        .clone()
        .unwrap_or_default()
        .into_iter()
        .take(MAX_CONTAINERS_PER_DEPLOYMENT)
        .collect();
    deployment_output(&containers)
}

/// [`requested_deployment_output`] off the request worker, under a wall-clock
/// ceiling.
///
/// Reading a caller's own words is synchronous, CPU-bound work bounded by the
/// session's step and memory budgets, so it goes to the blocking pool and the
/// worker serving the request is released while it happens — the same handoff the
/// sibling container services make for this shared session. The wait itself is
/// capped at [`MAX_DEPLOYMENT_READING_TIME`], so no request is held on this work
/// for longer than the emulator allows however the caller's words are shaped.
///
/// `None` is a fault of this process rather than of the request — the reading did
/// not finish, or did not finish in time — so the caller is told so (its handler
/// answers the modelled server fault) rather than being handed a deployment whose
/// containers report writing nothing.
pub async fn requested_deployment_output_off_worker(
    request: &ContainerServiceDeploymentRequest,
) -> Option<BTreeMap<String, Vec<String>>> {
    let request = request.clone();
    let reading = ::tokio::task::spawn_blocking(move || requested_deployment_output(&request));
    ::tokio::time::timeout(MAX_DEPLOYMENT_READING_TIME, reading)
        .await
        .ok()?
        .ok()
}

/// ONE term of a filter pattern, as that member's own documentation spells the
/// forms a pattern is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FilterTerm<'a> {
    /// A bare term: "to return log events that contain the ERROR term, specify a
    /// filter pattern of `ERROR`", and a pattern naming two of them returns the
    /// events that contain BOTH.
    Required(&'a str),
    /// A term written with a leading `-`: "to exclude log events that contain the
    /// ERROR term, and return all other log events, specify a filter pattern of
    /// `-ERROR`".
    Excluded(&'a str),
    /// A term written with a leading `?`: "to return log events that contain the
    /// ERROR or the Exception term, specify a filter pattern of `?ERROR
    /// ?Exception`".
    Optional(&'a str),
}

/// `pattern` as the terms it is made of, in the order it names them.
///
/// A term is read by its leading character, taken with `strip_prefix` so a term
/// whose first character is a multi-byte one is a term like any other: the pattern
/// is caller-supplied text, and splitting it at a byte index would not be a
/// character boundary for one.
fn filter_terms(pattern: &str) -> Vec<FilterTerm<'_>> {
    pattern
        .split_whitespace()
        .map(|term| {
            if let Some(rest) = term.strip_prefix('-').filter(|rest| !rest.is_empty()) {
                return FilterTerm::Excluded(rest);
            }
            if let Some(rest) = term.strip_prefix('?').filter(|rest| !rest.is_empty()) {
                return FilterTerm::Optional(rest);
            }
            FilterTerm::Required(term)
        })
        .collect()
}

/// Whether the log event carrying `message` is one `pattern` selects.
///
/// `filterPattern` is "the pattern to use to filter the returned log events to a
/// specific TERM", and the forms its own documentation publishes are the ones
/// [`FilterTerm`] names: a bare term the event must contain, a `-` term it must
/// not, and `?` terms of which it must contain at least one. "To return all log
/// events, specify a filter pattern of `""`" — a pattern naming no term at all
/// selects every event.
///
/// A term is matched as plain text, not as a regular expression: the member
/// selects "to a specific term", and the published examples are terms.
#[must_use]
pub fn log_event_matches_filter(message: &str, pattern: &str) -> bool {
    let terms = filter_terms(pattern);
    let mut any_optional = false;
    let mut optional_held = false;
    for term in &terms {
        match term {
            FilterTerm::Required(term) => {
                if !message.contains(term) {
                    return false;
                }
            }
            FilterTerm::Excluded(term) => {
                if message.contains(term) {
                    return false;
                }
            }
            FilterTerm::Optional(term) => {
                any_optional = true;
                optional_held |= message.contains(term);
            }
        }
    }
    !any_optional || optional_held
}

/// The log event `message` makes, written at `created_at_ms`.
#[must_use]
pub fn container_log_event(created_at_ms: i64, message: &str) -> ContainerServiceLogEvent {
    ContainerServiceLogEvent {
        created_at: Some(timestamp(created_at_ms)),
        message: Some(message.to_string()),
    }
}

/// How many log events ONE page of a container's log reports.
///
/// Emulator bound, not a published one: the modelled `GetContainerLog`
/// documentation states that a read may be paginated ("If your results are
/// paginated, the response will return a next page token") without naming how
/// many events a page carries, so the figure is chosen here. It is half of
/// [`MAX_CONTAINER_LOG_LINES`], so a container that wrote the most lines one
/// deployment may leave in the store is served in more than one page.
pub const MAX_CONTAINER_LOG_EVENTS_PER_PAGE: usize = MAX_CONTAINER_LOG_LINES / 2;

/// WHERE in a container's log a page of it starts: the event a `pageToken` names.
///
/// A container's log is the lines its deployments' containers wrote, ordered by
/// the deployment that wrote them (oldest version first) and then by the line's
/// place in that container's output — so a position NAMES a line of a deployment
/// rather than carrying an index into one answer. A deployment the store has since
/// dropped, lines a filter pattern selects differently and a deployment that
/// activated after the token was issued therefore cannot make a walk skip or
/// repeat a line: a later deployment carries a higher version, so its lines sort
/// after every position a token can already name.
///
/// Rendered as the deployment's version, a `/` and that line's place — the token
/// is a value a caller only ever hands back, so the rendering is this store's own
/// and is parsed back by [`Self::parse`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ContainerLogPageToken {
    /// The version of the deployment whose container wrote the line
    /// ([`StoredDeployment::version`]).
    pub deployment_version: i32,
    /// The line's place in that container's output, counted from zero.
    pub line: usize,
}

impl ContainerLogPageToken {
    /// The position of the line AFTER the one at this position — where a page
    /// that reported it stops, and so where the next one starts.
    ///
    /// Saturating, so the position past the last line a deployment could hold is
    /// still a position rather than an overflow.
    #[must_use]
    pub fn after(self) -> Self {
        Self {
            deployment_version: self.deployment_version,
            line: self.line.saturating_add(1),
        }
    }

    /// `token` as this store issues one, or `None` when it is not one at all —
    /// which the caller turns into a refusal rather than quietly reporting the
    /// log from its start.
    ///
    /// TOTAL on every input: the value is split on the one separator and both
    /// parts are parsed, so an arbitrary caller-supplied string answers `None`
    /// instead of panicking.
    #[must_use]
    pub fn parse(token: &str) -> Option<Self> {
        let (version, line) = token.split_once('/')?;
        Some(Self {
            deployment_version: version.parse().ok()?,
            line: line.parse().ok()?,
        })
    }
}

impl std::fmt::Display for ContainerLogPageToken {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}/{}", self.deployment_version, self.line)
    }
}

/// One page of a container's log: the events it reported, and where the page
/// after it starts.
///
/// `next_page_token` is present exactly when the page REPORTED an event, and it
/// names the position after the last of them: a container keeps running after the
/// line it has written so far, so a caller that has read what the log holds now
/// still needs the token that picks up whatever is written next. A page that
/// reported no event displays nothing to continue from — "a next page token is
/// not returned if there are no more results to display" — so it reports none.
#[derive(Debug, Clone)]
pub struct ContainerLogPage {
    /// The events of the page, oldest first.
    pub events: Vec<ContainerServiceLogEvent>,
    /// `nextPageToken`: where the events after this page start.
    pub next_page_token: Option<ContainerLogPageToken>,
}
