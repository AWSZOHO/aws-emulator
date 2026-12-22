// SPDX-License-Identifier: CC0-1.0

//! SERVER-SIDE SCRIPTING on a cache: the `SCRIPT` and `EVAL` / `EVALSHA` family, the node's
//! own cache of loaded scripts, and the Lua interpreter a script's body RUNS in.
//!
//! What a client gets back from `EVAL` is whatever its OWN Lua returned, so that Lua is
//! EXECUTED — by the interpreter embedded in this process (`mlua`, the engine's own language
//! version) — rather than read by hand. `SCRIPT LOAD` answers the SHA-1 of the body it was
//! handed and keeps that body under that digest ([`ScriptCache`]), which is what `EVALSHA`
//! then names, and what `SCRIPT EXISTS` reports.
//!
//! The body runs ATOMICALLY against the node's keyspace: the run takes the keyspace's lock
//! ONCE and holds it until the script returns, so every `redis.call` a script makes lands
//! between the same two instants no other session can see into — which is the guarantee
//! server-side scripting exists for.
//!
//! The digest is the digest OF THE BODY, so the same source always has the same name on every
//! node and a client that loaded a script can address it by a digest it computed itself. The
//! cache is the NODE's: this engine does not propagate a loaded script to another node, so a
//! client that wants a script on every node loads it on every node, and `EVALSHA` of a digest
//! this node does not hold is the engine's own `NOSCRIPT`.
//!
//! # What a script can reach
//!
//! A FRESH interpreter per run, so nothing of one run is reachable from the next. It is built
//! with the LANGUAGE libraries alone — `string`, `table` and `math` — which leaves every
//! host-reaching library of the language UNREGISTERED: there is no `io`, no `os`, no
//! `package`/`require`, no `debug` and no `coroutine`, so no file, process, environment
//! variable, host library, host clock or thread is reachable from a script under any name. The
//! body itself runs in an ENVIRONMENT of this module's own ([`SCRIPT_ENVIRONMENT`]) rather
//! than in the interpreter's globals, so the base functions that would reach a host file
//! (`dofile`, `loadfile`), compile fresh code outside that environment (`load`,
//! `loadstring`), write to the host's output (`print`) or hand the body the real globals
//! (`_G`, `getfenv`, `setfenv`) are not names the body has at all.
//! What a script reaches beside the language is ONE table, `redis` (also published as
//! `server`, the name this engine's newer releases use): `call` and `pcall`, which run a
//! command of this node's own catalog against this node's keyspace, `error_reply` /
//! `status_reply`, which build the two reply shapes, and `sha1hex`. The `string` library it
//! reaches is the library with its four PATTERN functions GUARDED
//! ([`guarded_string_library`]), which is the only shape of that library a body can reach: the
//! metatable every string carries is pointed at the same table.
//!
//! Every command a script calls is judged exactly as the same command sent on the connection
//! is: the catalog's own arity, the user's access string (commands and keys), the read-only
//! replica, and the shard a partitioned cache's keys belong to. A body submitted through the
//! READ-ONLY form of its command (`EVAL_RO` / `EVALSHA_RO`) has writing withdrawn from it on
//! top of that, so a write it calls is refused whatever the node itself allows. The engine's
//! own `noscript` commands — the connection's own (`AUTH`, `HELLO`, `QUIT`, `RESET`), the
//! transaction block's (`MULTI`, `EXEC`, `DISCARD`) and the scripting family itself — are
//! refused with the engine's own refusal for a command a script may not call
//! ([`NOT_FROM_A_SCRIPT`]). The commands this node answers out of the SESSION's own state
//! rather than out of the keyspace — `SELECT`, `CLIENT`, `COMMAND`, `CONFIG`, `CLUSTER`,
//! `INFO`, `SLOWLOG` — are ones the engine does let a body call and this emulator does not
//! serve to one ([`NOT_SERVED_TO_A_SCRIPT`]): a run holds the keyspace and not the connection
//! they are answered from, so each says so rather than being answered out of state the run
//! does not have.
//!
//! # What bounds it
//!
//! Every bound lives in host code the running script cannot reach:
//!
//! * a WALL CLOCK ([`RUN_WALL_CLOCK`]) and a STEP budget ([`RUN_HOOK_CHECKS`] asks of the
//!   interpreter's own debug hook, one per [`HOOK_INSTRUCTIONS`] instructions), so a script
//!   that never returns and one that loops without allocating are each stopped — and the clock
//!   is read by a WATCH outside the interpreter as well ([`watch_the_clock`]), so a run the
//!   interpreter has not asked about since is still noticed at the instant its clock runs out;
//! * a MEMORY ceiling ([`RUN_MEMORY_BYTES`]), the interpreter's own, so an allocation past it
//!   ends the run inside the interpreter;
//! * a bound on what the PATTERN functions of the string library may cost — per call
//!   ([`MAX_PATTERN_SUBJECT_BYTES`], [`MAX_PATTERN_ATTEMPTS`]) and over the whole run
//!   ([`MAX_RUN_PATTERN_ATTEMPTS`]) — checked on the way in, and no such call is made at all
//!   once a bound has latched: those calls are the one place work happens inside a single call
//!   of the interpreter's C library, where a hook cannot land, so a pattern written to
//!   backtrack is refused rather than run;
//! * a cap on how many commands one run may call ([`MAX_COMMANDS_PER_RUN`]) and on what one
//!   run may ANSWER with — its elements ([`MAX_REPLY_ELEMENTS`]), its bytes
//!   ([`super::keyspace::MAX_REPLY_BYTES`]) and its nesting ([`MAX_REPLY_DEPTH`]), the last of
//!   which is also what makes a table that holds itself an answer rather than a recursion;
//! * a CONCURRENCY permit ([`MAX_CONCURRENT_RUNS`]) and a CALLER WAIT ceiling
//!   ([`CALLER_WAIT_CEILING`]) held outside the interpreter, so however many sessions run
//!   scripts at once, what the interpreters hold is bounded and each session is answered even
//!   where a stretch of interpreter-internal work outlasts the run's own clock. A run a session
//!   gave up waiting for hands its permit back at once and stays COUNTED ([`live_runs`]) until
//!   its own thread ends, so an abandoned run cannot be replaced by another one.
//!
//! Which bound was breached is LATCHED in host state ([`Bounds`]) rather than read back out of
//! the interpreter, so a script that catches the error the hook raises in it cannot make the
//! run report a result: once the latch is set, every further step and every further command is
//! refused, the two names a body can catch an error with re-raise rather than hand it back
//! ([`PROTECTED_CALLS`]), and the run's answer is the stop.
//!
//! The lock the run holds throughout is ONE CACHE's own keyspace — no state of this service's
//! control plane and nothing shared across caches is held across a run — and what bounds how
//! long that lock is held is the step budget above, which counts work rather than time.
//!
//! The run happens on a THREAD OF ITS OWN ([`evaluate`]), never on the task serving the
//! session, and no store lock of this service is held across it.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use ::mlua::{HookTriggers, Lua, LuaOptions, StdLib, Value as LuaValue, Variadic, VmState};
use ::sha1::{Digest, Sha1};

use super::access_control::AccessRules;
use super::keyspace::{Keyspace, Limits, MAX_REPLY_BYTES};
use super::resp_frame::Reply;
use super::slot_routing::{self, ShardRouting};
use super::{commands, SharedKeyspace};

/// How many characters a script's digest is: the hexadecimal form of a SHA-1, which is what
/// `SCRIPT LOAD` answers and what `EVALSHA` names a script by.
pub const DIGEST_CHARACTERS: usize = 40;

/// How many scripts ONE node's cache keeps.
///
/// A cache of this emulator serves every cache of every account out of one process, so what
/// the bodies of loaded scripts may hold is bounded: past this many, the script loaded
/// longest ago is dropped, and an `EVALSHA` naming it is answered the engine's own `NOSCRIPT`
/// — which is exactly the answer a client's script-cache handling already reloads on.
const MAX_CACHED_SCRIPTS: usize = 256;

/// How many bytes of script bodies one node's cache keeps, bounding the SIZE as
/// [`MAX_CACHED_SCRIPTS`] bounds the count.
const MAX_CACHE_BYTES: usize = 4 * 1024 * 1024;

/// How long one run may take before the interpreter's own hook stops it.
///
/// A bound of this EMULATOR's own: the script runs in this process, so a body with no exit
/// would otherwise hold a thread for ever. It is the BACKSTOP rather than the bound a run is
/// normally held to — [`RUN_HOOK_CHECKS`] is, because that one counts WORK and so stops a
/// body after the same amount of it however loaded the host is — so it is set far past the
/// time that much work takes: a run must never be stopped merely because this process was
/// busy elsewhere.
const RUN_WALL_CLOCK: Duration = Duration::from_secs(15);

/// How long the SESSION waits for a run at most, which is longer than the run's own clock by
/// the margin it takes the interpreter to reach the next hook.
///
/// A ceiling of the HOST's, held outside the interpreter: a run can only be stopped at a hook,
/// so a stretch of interpreter-internal work can outlast the run's own clock. This is what
/// answers the client anyway. It is deliberately LONGER than [`RUN_WALL_CLOCK`]: the run's own
/// clock is what ends a run, and this is only what stops a session waiting for one that is
/// already past it — so a session that gives up is giving up on a run whose stop has been
/// latched for a while rather than on one that is still within its budget.
const CALLER_WAIT_CEILING: Duration = Duration::from_secs(30);

/// How many instructions the interpreter runs between two asks of its debug hook.
const HOOK_INSTRUCTIONS: u32 = 10_000;

/// How many of those asks one run may spend — the STEP bound beside the wall-clock one, and
/// the one that does not depend on how fast the host is: a script that diverges is stopped
/// after the same amount of WORK on every machine.
///
/// It is the budget a body that does not end is stopped by, so it is set past the work a body
/// that DOES end does: a script a client sizes to the engine's own speed — a loop over its
/// keys, a batch of writes — runs to its answer, and only one with no end reaches the budget.
const RUN_HOOK_CHECKS: u64 = 50_000;

/// The memory one run's interpreter may hold.
const RUN_MEMORY_BYTES: usize = 8 * 1024 * 1024;

/// How many commands one run may call.
const MAX_COMMANDS_PER_RUN: usize = 100_000;

/// How deep a reply one run may answer with, which is also what makes a table that holds
/// itself an ANSWER rather than a recursion through this process's stack.
const MAX_REPLY_DEPTH: usize = 16;

/// How many elements one run may answer with, counted over the whole reply.
const MAX_REPLY_ELEMENTS: usize = 100_000;

/// How many scripts this emulator runs AT ONCE, over every cache of this process: each run
/// holds an interpreter on a thread of its own, so this is what bounds what those runs hold
/// however many sessions arrive together.
const MAX_CONCURRENT_RUNS: usize = 16;

/// How long a session waits for one of those run slots before the run is refused as one that
/// did not happen.
const RUN_PERMIT_WAIT: Duration = Duration::from_secs(20);

/// The stack the thread one run happens on is given: room for the interpreter's own C frames,
/// and well past what the language's own recursion ceiling can reach.
const RUN_STACK_BYTES: usize = 8 * 1024 * 1024;

/// The name that thread carries, so a host looking at this process sees what it is.
const RUN_THREAD_NAME: &str = "elasticache-script";

/// The name the thread that watches one run's clock carries.
const WATCH_THREAD_NAME: &str = "elasticache-script-clock";

/// How often that watch reads the run's clock.
const WATCH_INTERVAL: Duration = Duration::from_millis(50);

/// The longest subject one call of a PATTERN function of the language's string library may
/// scan, and the longest pattern it may be given.
///
/// Those calls are the one place where work happens inside a single call of the interpreter's
/// own C library, which is not where the step hook can land, so what one of them may cost is
/// bounded on the way IN instead ([`pattern_work_bounded`]): the subject and the pattern are
/// held to these, and the attempts the pattern's own quantifiers can cost over that subject to
/// [`MAX_PATTERN_ATTEMPTS`]. Everything else a script can reach either returns to the
/// interpreter — where the hook stops it — or allocates, where the memory ceiling does.
const MAX_PATTERN_SUBJECT_BYTES: usize = 64 * 1024;

/// See [`MAX_PATTERN_SUBJECT_BYTES`].
const MAX_PATTERN_BYTES: usize = 512;

/// How many match attempts one call of a pattern function may cost, as the subject's length
/// raised to the number of ways the pattern can backtrack over it: the bound that makes a
/// pattern written to backtrack cost a known amount of work rather than an open-ended amount.
const MAX_PATTERN_ATTEMPTS: u64 = 100_000_000;

/// How many match attempts ONE RUN may spend over all its pattern calls together.
///
/// The per-call ceiling above bounds one call; this bounds a STREAM of them, each inside that
/// ceiling, so the work a body can do inside the interpreter's C library — where the step hook
/// cannot land — is bounded over the whole run and not only per call.
const MAX_RUN_PATTERN_ATTEMPTS: u64 = 5 * MAX_PATTERN_ATTEMPTS;

/// The functions of the language's string library whose work is bounded by the LENGTH of what
/// they are given: each is linear in its input, or allocates and so meets the memory ceiling.
///
/// The library's PATTERN functions are not among them — they are wrapped instead
/// ([`MAX_PATTERN_SUBJECT_BYTES`]) — and every one of them is named in [`PATTERN_FUNCTIONS`],
/// so the table a script reaches holds the whole library with those four guarded.
const STRING_FUNCTIONS: &[&str] = &[
    "byte", "char", "format", "len", "lower", "rep", "reverse", "sub", "upper",
];

/// The PATTERN functions of that library: the four whose cost depends on the pattern they are
/// given rather than only on the length of their input.
const PATTERN_FUNCTIONS: &[&str] = &["find", "match", "gmatch", "gsub"];

/// The name the interpreter reports a run's own chunk under, which is what the engine calls
/// the body of a submitted script in the errors it raises about it.
const SCRIPT_CHUNK_NAME: &str = "@user_script";

/// What a run a BOUND of this module stopped is answered with. An emulator bound rather than
/// one of the engine's, so it says what happened: the script was stopped, and nothing it had
/// not already written was written.
const STOPPED: &str =
    "ERR the script was stopped: it reached the time, the work or the memory one script may \
     take on this cache";

/// What a run that called more commands than one script may is answered with.
const CALLED_TOO_MUCH: &str =
    "ERR the script was stopped: it called more commands than one script may call on this \
     cache";

/// What a session is answered when the HOST could not run the body to an answer at all: a
/// thread for it could not be started, or the run was still going when the host stopped
/// waiting for it. Nothing was learned about the body, which is a different answer from the
/// script having been stopped by a bound.
const NOT_RUN: &str = "ERR this cache could not run the script to an answer";

/// What a session is answered when every run slot of this process is taken: the engine's own
/// code for "busy running a script", with what really happened.
const BUSY: &str = "BUSY this cache is already running as many scripts at once as it may";

/// How many scripts ONE node is running right now, shared by every session on it — the
/// engine's own count of "scripts in execution" on the node a session is connected to, which
/// is what `SCRIPT KILL` is answered out of. A run on ANOTHER cache of this process is another
/// node's run and is counted on that node, so an idle node is idle whatever else this process
/// is running.
pub type SharedRunCount = Arc<::std::sync::atomic::AtomicUsize>;

/// A node that is running nothing: the count one cache's socket starts with.
pub fn run_count() -> SharedRunCount {
    Arc::new(::std::sync::atomic::AtomicUsize::new(0))
}

/// The run slots [`MAX_CONCURRENT_RUNS`] declares, over every cache of this process.
///
/// Held as an `Arc` so a permit is OWNED by the run it bounds rather than by the task awaiting
/// it: a run a session gave up on keeps its slot until its thread really ends.
fn script_runs() -> &'static Arc<::tokio::sync::Semaphore> {
    static RUNS: ::std::sync::OnceLock<Arc<::tokio::sync::Semaphore>> =
        ::std::sync::OnceLock::new();
    RUNS.get_or_init(|| Arc::new(::tokio::sync::Semaphore::new(MAX_CONCURRENT_RUNS)))
}

/// The digest of `source`: the SHA-1 of the script's bytes, in the lowercase hexadecimal the
/// engine answers it in.
pub fn digest(source: &[u8]) -> String {
    let mut hash = Sha1::new();
    hash.update(source);
    ::hex::encode(hash.finalize())
}

/// Whether `named` has the SHAPE of a digest: the [`DIGEST_CHARACTERS`] hexadecimal
/// characters a SHA-1 is written as, in either case.
fn is_digest(named: &str) -> bool {
    named.len() == DIGEST_CHARACTERS && named.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// One node's cache of loaded scripts: what `SCRIPT LOAD` put there, what `EVALSHA` runs and
/// what `SCRIPT FLUSH` empties.
#[derive(Debug, Default)]
pub struct ScriptCache {
    /// Every body this node holds, under its own digest.
    bodies: BTreeMap<String, Vec<u8>>,
    /// The digests in the order they were loaded, which is the order the cache drops them in
    /// when it is at its bound.
    loaded: VecDeque<String>,
    /// The bytes those bodies hold, kept as they are written.
    bytes: usize,
}

impl ScriptCache {
    /// Hold `source` under its digest, and answer that digest.
    ///
    /// Loading a script this node already holds changes nothing and answers the same digest:
    /// the name of a script is its content, so loading it twice is one script.
    pub fn load(&mut self, source: &[u8]) -> String {
        let sha = digest(source);
        if self.bodies.contains_key(&sha) {
            return sha;
        }
        self.bytes = self.bytes.saturating_add(source.len());
        self.bodies.insert(sha.clone(), source.to_vec());
        self.loaded.push_back(sha.clone());
        // At the bound, the script loaded longest ago goes — never the one just loaded, so a
        // body larger than the whole cache's byte bound still leaves this node holding it.
        while self.loaded.len() > 1
            && (self.bodies.len() > MAX_CACHED_SCRIPTS || self.bytes > MAX_CACHE_BYTES)
        {
            let Some(oldest) = self.loaded.pop_front() else {
                break;
            };
            if let Some(dropped) = self.bodies.remove(&oldest) {
                self.bytes = self.bytes.saturating_sub(dropped.len());
            }
        }
        sha
    }

    /// The body held under `sha`, for the `EVALSHA` that names it — `None` for a digest this
    /// node does not hold, and for a token that is not a digest at all.
    pub fn body(&self, sha: &str) -> Option<&[u8]> {
        if !is_digest(sha) {
            return None;
        }
        self.bodies
            .get(&sha.to_ascii_lowercase())
            .map(Vec::as_slice)
    }

    /// Whether this node holds the script `sha` names, which is what `SCRIPT EXISTS` reports.
    pub fn holds(&self, sha: &str) -> bool {
        self.body(sha).is_some()
    }

    /// Forget every script: `SCRIPT FLUSH`.
    pub fn flush(&mut self) {
        self.bodies.clear();
        self.loaded.clear();
        self.bytes = 0;
    }

    /// How many scripts this node holds.
    pub fn len(&self) -> usize {
        self.bodies.len()
    }

    /// Whether this node holds no script at all.
    pub fn is_empty(&self) -> bool {
        self.bodies.is_empty()
    }
}

/// The NODE a script's commands are judged and run against: everything a session would judge
/// the same command by, read off the store before the run and handed to it.
#[derive(Debug, Clone)]
pub struct ScriptNode {
    /// The keyspace the run reads and writes, whose lock the run holds throughout.
    pub keyspace: SharedKeyspace,
    /// What that keyspace may grow to and how it makes room.
    pub limits: Limits,
    /// The user the session acts as, for the refusals that name it.
    pub user_name: String,
    /// What that user may run and reach.
    pub rules: AccessRules,
    /// Whether a session on this node may write.
    pub writable: bool,
    /// Whether this RUN may write at all, whatever the node allows: a body submitted through
    /// the read-only form of its command (`EVAL_RO` / `EVALSHA_RO`) may only read, so a write
    /// it calls is refused with the engine's own answer for a write from a read-only script.
    pub read_only: bool,
    /// Whether the cache is partitioned.
    pub cluster_enabled: bool,
    /// The slots the shard this node belongs to serves.
    pub serving_slots: Option<(u16, u16)>,
    /// The whole partition, for the `-MOVED` that names the owner of a slot.
    pub cluster_slots: Vec<ShardRouting>,
    /// How many scripts THIS node is running, counted for as long as each run lasts: a run
    /// started here adds to it and ends by taking itself off it, which is how a session on
    /// this node knows whether anything is in execution ([`SharedRunCount`]).
    pub running: SharedRunCount,
}

/// What one run came to: the reply the client is answered with, and whether the body
/// COMPILED — which is what decides whether the node caches the script it was handed.
#[derive(Debug, Clone)]
pub struct ScriptOutcome {
    pub reply: Reply,
    pub compiled: bool,
}

/// Run `source` over `node`, with `keys` as its `KEYS` and `argv` as its `ARGV`.
///
/// The run happens on a THREAD OF ITS OWN, holding a run slot, and never on the task serving
/// the session: the session is answered whatever that run produced — or that nothing was run,
/// where the host could not run it to an answer at all.
pub async fn evaluate(
    source: Vec<u8>,
    keys: Vec<Vec<u8>>,
    argv: Vec<Vec<u8>>,
    node: ScriptNode,
) -> ScriptOutcome {
    let Some(permit) = run_slot().await else {
        return ScriptOutcome {
            reply: Reply::Error(BUSY.to_string()),
            compiled: false,
        };
    };
    let counted = Arc::clone(&node.running);
    on_a_thread_of_its_own(permit, Some(counted), move || {
        run_script(&source, &keys, &argv, &node)
    })
    .await
        .unwrap_or_else(|| ScriptOutcome {
            reply: Reply::Error(NOT_RUN.to_string()),
            compiled: false,
        })
}

/// Whether `source` COMPILES, and the engine's own compile error when it does not: what
/// `SCRIPT LOAD` answers before a body is held under its digest, since a body that does not
/// compile is not a script.
pub async fn compiles(source: Vec<u8>) -> Result<(), String> {
    let Some(permit) = run_slot().await else {
        return Err(BUSY.to_string());
    };
    // A compile check RUNS nothing of the body, so it is no script in execution on the node:
    // only the process's own bound counts it.
    on_a_thread_of_its_own(permit, None, move || compile_check(&source))
        .await
        .unwrap_or_else(|| Err(NOT_RUN.to_string()))
}

/// Do `work` on a thread of this module's own and answer what it produced — or `None` where no
/// thread could be started for it or the host stopped waiting for one
/// ([`CALLER_WAIT_CEILING`]).
///
/// A thread of its OWN rather than one of the runtime's: an interpreter running a caller's
/// code must not sit on a thread the rest of this process is served from, and what the run
/// may hold is bounded by the slots rather than by what else happens to be running.
///
/// A run the wait gives up on is ABANDONED, not forgotten: `permit` goes back to the pool as
/// soon as this session stops waiting for it, and the run stays COUNTED
/// ([`live_runs`]) for as long as its own thread lasts, so the interpreters this process holds
/// are bounded whatever a session does — and a session asking for a slot while that many runs
/// are still alive is refused rather than queued behind them.
async fn on_a_thread_of_its_own<T: Send + 'static>(
    permit: ::tokio::sync::OwnedSemaphorePermit,
    node_runs: Option<SharedRunCount>,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (answering, answered) = ::tokio::sync::oneshot::channel();
    live_runs().fetch_add(1, Ordering::Relaxed);
    if let Some(runs) = node_runs.as_ref() {
        runs.fetch_add(1, Ordering::Relaxed);
    }
    let counted = node_runs.clone();
    let spawned = ::std::thread::Builder::new()
        .name(RUN_THREAD_NAME.to_string())
        .stack_size(RUN_STACK_BYTES)
        .spawn(move || {
            // Counted until THIS thread ends, on every path out of it.
            let _live = LiveRun(counted);
            let _ = answering.send(work());
        });
    if spawned.is_err() {
        live_runs().fetch_sub(1, Ordering::Relaxed);
        if let Some(runs) = node_runs.as_ref() {
            runs.fetch_sub(1, Ordering::Relaxed);
        }
        return None;
    }
    let produced = ::tokio::time::timeout(CALLER_WAIT_CEILING, answered).await;
    // The slot returns to the pool here, whether the run answered or was abandoned; what keeps
    // an abandoned run from being replaced by another is the live count above.
    drop(permit);
    match produced {
        Ok(Ok(produced)) => Some(produced),
        Ok(Err(_)) | Err(_) => None,
    }
}

/// One of this process's run slots, or `None` when every one of them stays taken for as long
/// as a session waits for one ([`RUN_PERMIT_WAIT`]), or when that many runs are still ALIVE —
/// a run a session gave up on still holds its interpreter until its thread ends.
async fn run_slot() -> Option<::tokio::sync::OwnedSemaphorePermit> {
    let permit = ::tokio::time::timeout(
        RUN_PERMIT_WAIT,
        Arc::clone(script_runs()).acquire_owned(),
    )
    .await
    .ok()?
    .ok()?;
    if live_runs().load(Ordering::Relaxed) >= MAX_CONCURRENT_RUNS {
        return None;
    }
    Some(permit)
}

/// How many runs of this process are ALIVE: started and not yet ended, counting the ones a
/// session gave up waiting for.
///
/// This is the bound on what the INTERPRETERS of this process hold, which is why it spans
/// every cache of it. What one node is running is counted on that node instead
/// ([`SharedRunCount`]), because that is the question a session asks of the node it is on.
fn live_runs() -> &'static ::std::sync::atomic::AtomicUsize {
    static LIVE: ::std::sync::atomic::AtomicUsize = ::std::sync::atomic::AtomicUsize::new(0);
    &LIVE
}

/// One live run, counted for as long as its thread lasts: the count is released on EVERY path
/// out of that thread, so a run that was abandoned stops counting when it really ends. It
/// carries the count of the NODE the run is on, where the run is counted for the same span.
struct LiveRun(Option<SharedRunCount>);

impl Drop for LiveRun {
    fn drop(&mut self) {
        live_runs().fetch_sub(1, Ordering::Relaxed);
        if let Some(runs) = self.0.as_ref() {
            runs.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

/// Whether `source` compiles, in an interpreter of its own that runs none of it.
fn compile_check(source: &[u8]) -> Result<(), String> {
    let bounds = Arc::new(Bounds::started());
    let lua = interpreter(&bounds).map_err(|error| format!("ERR {}", lua_message(&error)))?;
    // Compiled into an environment that holds nothing: what is asked here is whether the body
    // is a script at all, and nothing of it runs.
    let environment = lua
        .create_table()
        .map_err(|error| format!("ERR {}", lua_message(&error)))?;
    compile(&lua, source, &environment).map(|_compiled| ())
}

/// What one run is held to, latched where the running script cannot reach it.
#[derive(Debug)]
struct Bounds {
    /// When the run's own clock runs out.
    deadline: Instant,
    /// How many asks of the interpreter's hook are left.
    checks: AtomicU64,
    /// How many match attempts of the string library's pattern functions are left to this run
    /// ([`MAX_RUN_PATTERN_ATTEMPTS`]).
    pattern_attempts: AtomicU64,
    /// Whether a bound has been breached: once set, every further step and every further
    /// command of this run is refused, whatever the script does with the error it is given.
    stopped: AtomicBool,
    /// Whether the run has ENDED, which is what lets the watch of its clock stop watching.
    ended: AtomicBool,
}

impl Bounds {
    fn started() -> Self {
        Self::of(RUN_HOOK_CHECKS, RUN_WALL_CLOCK)
    }

    /// Bounds of `checks` hook asks over `clock` — what [`Bounds::started`] builds from this
    /// module's own budgets, and what a test holds a run to a SMALL budget with.
    fn of(checks: u64, clock: Duration) -> Self {
        Self {
            deadline: Instant::now().checked_add(clock).unwrap_or_else(Instant::now),
            checks: AtomicU64::new(checks),
            pattern_attempts: AtomicU64::new(MAX_RUN_PATTERN_ATTEMPTS),
            stopped: AtomicBool::new(false),
            ended: AtomicBool::new(false),
        }
    }

    /// Spend `attempts` of this run's pattern budget: `false` once the budget is gone, which
    /// also LATCHES the stop, because the work the body asked for is work this run may no
    /// longer do.
    fn spend_pattern(&self, attempts: u64) -> bool {
        if self.stopped() {
            return false;
        }
        let left = self.pattern_attempts.load(Ordering::Relaxed);
        if attempts > left {
            self.stop();
            return false;
        }
        self.pattern_attempts
            .store(left.saturating_sub(attempts), Ordering::Relaxed);
        true
    }

    /// Spend one ask of the hook: `false` once a bound has been breached, which also LATCHES
    /// the stop.
    fn spend(&self) -> bool {
        if self.stopped() {
            return false;
        }
        let left = self.checks.load(Ordering::Relaxed);
        if left == 0 || Instant::now() >= self.deadline {
            self.stop();
            return false;
        }
        self.checks.store(left.saturating_sub(1), Ordering::Relaxed);
        true
    }

    /// Latch the stop — from the hook, or from the WATCH of the run's clock, which reads that
    /// clock without asking the interpreter anything.
    fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
    }

    fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }

    /// Mark the run as ended, so the watch of its clock stops watching.
    fn ended(&self) {
        self.ended.store(true, Ordering::Relaxed);
    }

    fn has_ended(&self) -> bool {
        self.ended.load(Ordering::Relaxed)
    }
}

/// Watch `bounds`'s clock from OUTSIDE the interpreter, and latch the stop when it runs out.
///
/// The hook is where a stop lands, but it is not where the clock is read from alone: a run the
/// interpreter is slow to ask about would otherwise keep its budget until its next ask. This
/// watch reads the same clock on a thread of its own, so the stop is latched at the instant it
/// is due — every further step and every further command the run makes is then refused, and
/// every command it has already made is one it really made. It stops watching as soon as the
/// run ends, so nothing of it outlives the run by more than [`WATCH_INTERVAL`].
fn watch_the_clock(bounds: &Arc<Bounds>) {
    let watched = Arc::clone(bounds);
    let _started = ::std::thread::Builder::new()
        .name(WATCH_THREAD_NAME.to_string())
        .spawn(move || {
            while !watched.has_ended() {
                if Instant::now() >= watched.deadline {
                    watched.stop();
                    return;
                }
                ::std::thread::sleep(WATCH_INTERVAL);
            }
        });
}

/// The interpreter one run happens in: the language libraries alone, a memory ceiling, and the
/// debug hook that spends `bounds`.
fn interpreter(bounds: &Arc<Bounds>) -> ::mlua::Result<Lua> {
    // `string`, `table` and `math` are the language; every library that reaches the host —
    // `io`, `os`, `package`, `debug`, `coroutine` — is left UNREGISTERED, so it exists under
    // no name a script can write.
    let lua = Lua::new_with(
        StdLib::STRING | StdLib::TABLE | StdLib::MATH,
        LuaOptions::default(),
    )?;
    lua.set_memory_limit(RUN_MEMORY_BYTES)?;
    let spending = Arc::clone(bounds);
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(HOOK_INSTRUCTIONS),
        move |_lua, _debug| {
            if spending.spend() {
                Ok(VmState::Continue)
            } else {
                Err(::mlua::Error::runtime(STOPPED))
            }
        },
    )?;
    Ok(lua)
}

/// The NAMES a script's body sees, beside the ones this module puts in its environment
/// itself: the language's own libraries, and the base functions a script works with.
///
/// Nothing else of the interpreter's own globals is in that environment, which is what makes
/// the names a script must not reach unreachable rather than merely hidden: the base library's
/// `dofile` and `loadfile` open a HOST FILE, `load` / `loadstring` compile bytes the body can
/// then run outside this environment, `print` writes to the host's own output, and
/// `getfenv` / `setfenv` / `_G` would hand the body the interpreter's real globals. None of
/// them is here, so the body's environment holds no reference to any of them and no library
/// that could be asked for one is registered.
const SCRIPT_ENVIRONMENT: &[&str] = &[
    // The language's libraries, bar the STRING one, which is rebuilt with its pattern
    // functions guarded ([`guarded_string_library`]).
    "table",
    "math",
    // The base functions a script works with. The two that CATCH an error are not here: each
    // is wrapped instead ([`PROTECTED_CALLS`]).
    "assert",
    "error",
    "ipairs",
    "next",
    "pairs",
    "rawequal",
    "rawget",
    "rawset",
    "select",
    "setmetatable",
    "getmetatable",
    "tonumber",
    "tostring",
    "type",
    "unpack",
];

/// The two names a body can CATCH an error with.
///
/// Each is wrapped for one reason: the stop a bound latches is raised INTO the body, and a body
/// that caught it and carried on would hold the cache's keyspace for as long as it liked. The
/// wrapper re-raises once the stop is latched, so neither name can swallow it — whichever of
/// them the body wrote, and however deeply it nested them.
const PROTECTED_CALLS: &[&str] = &["pcall", "xpcall"];

/// `source` as the function one run calls, in the environment `environment` — or the engine's
/// own compile error for a body that is not a script.
///
/// Compiled as TEXT and only as text: a PRECOMPILED chunk is the interpreter's own bytecode,
/// which it does not verify, so bytes a client sends are read as source or not at all.
fn compile(
    lua: &Lua,
    source: &[u8],
    environment: &::mlua::Table,
) -> Result<::mlua::Function, String> {
    lua.load(source)
        .set_name(SCRIPT_CHUNK_NAME)
        .set_mode(::mlua::ChunkMode::Text)
        .set_environment(environment.clone())
        .into_function()
        .map_err(|error| {
            format!(
                "ERR Error compiling script (new function): {}",
                lua_message(&error)
            )
        })
}

/// The STRING library a script's body reaches: the library's own functions, with its four
/// PATTERN functions wrapped so what one call of them can cost is bounded before it is made.
///
/// A pattern function does its work inside ONE call of the interpreter's C library, which is
/// not a place the step hook can land, so a pattern written to backtrack would otherwise run
/// for as long as it takes. What bounds it is the way in, against the run's `bounds`:
///
/// * a call made after a bound has been LATCHED does not happen at all, so the stop the watch
///   of the run's clock sets is in force at the next such call rather than only at the next
///   hook;
/// * the subject and the pattern are held to [`MAX_PATTERN_SUBJECT_BYTES`] /
///   [`MAX_PATTERN_BYTES`], with the subject measured as the library would COERCE it (a number
///   is matched against its own string form) and anything whose length cannot be measured
///   counted as the longest subject allowed, so the bound fails closed;
/// * what the pattern's own quantifiers can cost over that subject is held to
///   [`MAX_PATTERN_ATTEMPTS`] for ONE call ([`pattern_attempts`]), and the cost of every call
///   of the run is debited from one budget ([`MAX_RUN_PATTERN_ATTEMPTS`]), so neither one call
///   nor a stream of them can spend more of this process than the run was given.
///
/// The table is also what every string's own metatable points at, so `("…"):find(…)` reaches
/// the guarded function and not the library's own.
fn guarded_string_library(lua: &Lua, bounds: &Arc<Bounds>) -> ::mlua::Result<::mlua::Table> {
    let library: ::mlua::Table = lua.globals().raw_get("string")?;
    let guarded = lua.create_table()?;
    for name in STRING_FUNCTIONS {
        let held: LuaValue = library.raw_get(*name)?;
        if !held.is_nil() {
            guarded.raw_set(*name, held)?;
        }
    }
    for name in PATTERN_FUNCTIONS {
        let matching: ::mlua::Function = library.raw_get(*name)?;
        let called = *name;
        let spending = Arc::clone(bounds);
        guarded.raw_set(
            *name,
            lua.create_function(move |_lua, arguments: Variadic<LuaValue>| {
                if spending.stopped() {
                    return Err(::mlua::Error::external(ScriptRefusal(STOPPED.to_string())));
                }
                let subject = subject_bytes(arguments.first());
                let pattern = match arguments.get(1) {
                    Some(LuaValue::String(pattern)) => pattern.as_bytes().to_vec(),
                    _other => Vec::new(),
                };
                if subject > MAX_PATTERN_SUBJECT_BYTES || pattern.len() > MAX_PATTERN_BYTES {
                    return Err(::mlua::Error::external(ScriptRefusal(format!(
                        "ERR string.{called} was given more than this cache matches in one \
                         call: at most {MAX_PATTERN_SUBJECT_BYTES} bytes of subject and \
                         {MAX_PATTERN_BYTES} bytes of pattern"
                    ))));
                }
                let Some(attempts) = pattern_attempts(subject, &pattern) else {
                    return Err(::mlua::Error::external(ScriptRefusal(format!(
                        "ERR string.{called} was given a pattern that would cost more than \
                         this cache spends on one match"
                    ))));
                };
                // Debited from the RUN's own budget, which is what bounds a stream of calls
                // each inside its per-call ceiling; spending past it latches the stop.
                if !spending.spend_pattern(attempts) {
                    return Err(::mlua::Error::external(ScriptRefusal(STOPPED.to_string())));
                }
                matching.call::<::mlua::MultiValue>(::mlua::MultiValue::from_iter(arguments))
            })?,
        )?;
    }
    // Every string carries the library's own metatable, whose `__index` is what `(…):find()`
    // resolves through, so it is pointed at the guarded table as well — otherwise the guard
    // would hold only for the calls written as `string.find(…)`.
    lua.load("local guarded = ... getmetatable('').__index = guarded")
        .set_name("@string_library")
        .set_mode(::mlua::ChunkMode::Text)
        .call::<()>(&guarded)?;
    Ok(guarded)
}

/// How many bytes the library would SCAN for the subject `argument`: the bytes of a string, the
/// bytes of the string form a number is coerced to — the library takes either — and, for
/// anything whose length cannot be measured, the longest subject one call may scan, so an
/// argument shape this does not know fails CLOSED rather than passing the bound unmeasured.
fn subject_bytes(argument: Option<&LuaValue>) -> usize {
    match argument {
        Some(LuaValue::String(subject)) => subject.as_bytes().len(),
        Some(LuaValue::Integer(number)) => number.to_string().len(),
        Some(LuaValue::Number(number)) => format!("{number}").len(),
        _other => MAX_PATTERN_SUBJECT_BYTES,
    }
}

/// What one call of a pattern function over a subject of `subject` bytes with the pattern
/// `pattern` costs, in match attempts — or `None` when that is past what ONE call may spend
/// ([`MAX_PATTERN_ATTEMPTS`]).
///
/// What a pattern costs is the positions the matcher tries it at — every position of the
/// subject, or one for a pattern anchored at its start — times what it can BACKTRACK over at
/// each, which is the subject's length raised to the number of quantifiers the pattern carries
/// (`*`, `+`, `-`, `?`). The count is deliberately generous about what a quantifier is: a
/// character the pattern escapes is stepped over, and anything else that could be one is
/// counted as one, so the bound is never weaker than the pattern really is.
fn pattern_attempts(subject: usize, pattern: &[u8]) -> Option<u64> {
    let mut quantifiers = 0u32;
    let mut index = 0usize;
    while let Some(byte) = pattern.get(index) {
        match byte {
            // `%x` is one escaped character, never a quantifier.
            b'%' => index = index.saturating_add(2),
            b'*' | b'+' | b'-' | b'?' => {
                quantifiers = quantifiers.saturating_add(1);
                index = index.saturating_add(1);
            }
            _other => index = index.saturating_add(1),
        }
    }
    // An anchored pattern is tried at one position only; every other is tried at each.
    let anchored = pattern.first() == Some(&b'^');
    let exponent = quantifiers
        .saturating_add(u32::from(!anchored))
        .max(1);
    let mut attempts = 1u64;
    let length = u64::try_from(subject.max(1)).unwrap_or(u64::MAX);
    for _ in 0..exponent {
        attempts = attempts.saturating_mul(length);
        if attempts > MAX_PATTERN_ATTEMPTS {
            return None;
        }
    }
    Some(attempts)
}

/// What one run's body came to, inside the interpreter.
enum Answered {
    /// The body returned, and this is the reply its value converts to.
    Returned(Reply),
    /// The body is not a script at all: the engine's own compile error.
    NotAScript(String),
    /// What the body returned is past what one reply may carry.
    TooLarge,
}

/// Run `source` to its answer, synchronously, on the thread this is called on.
///
/// The keyspace's lock is taken ONCE, before the body runs, and held until it returns: that is
/// what makes the whole script one atomic step over the node's data.
fn run_script(
    source: &[u8],
    keys: &[Vec<u8>],
    argv: &[Vec<u8>],
    node: &ScriptNode,
) -> ScriptOutcome {
    run_bounded(source, keys, argv, node, &Arc::new(Bounds::started()))
}

/// [`run_script`], held to `bounds`: the seam a test holds a run to a small budget through,
/// since what a bound DOES is the same whatever its size.
fn run_bounded(
    source: &[u8],
    keys: &[Vec<u8>],
    argv: &[Vec<u8>],
    node: &ScriptNode,
    bounds: &Arc<Bounds>,
) -> ScriptOutcome {
    let lua = match interpreter(bounds) {
        Ok(lua) => lua,
        Err(error) => {
            return ScriptOutcome {
                reply: Reply::Error(format!("ERR {}", lua_message(&error))),
                compiled: false,
            }
        }
    };
    // The WATCH of this run's clock, outside the interpreter: it latches the stop at the
    // instant the clock runs out whether or not the interpreter has asked its hook since.
    watch_the_clock(bounds);
    let held = RefCell::new(super::lock_keyspace(&node.keyspace));
    let called = Cell::new(0usize);
    let answered = lua.scope(|scope| {
        // `redis.call` RAISES what a refused command answered, so a script that does not
        // handle it ends with that refusal as its own answer; `redis.pcall` hands the same
        // refusal back as the table the engine's conversion makes of an error.
        let raising = scope.create_function(|lua, arguments: Variadic<LuaValue>| {
            match called_command(&arguments, node, &held, &called, bounds) {
                Reply::Error(message) => Err(::mlua::Error::external(ScriptRefusal(message))),
                reply => lua_value(lua, reply, 0),
            }
        })?;
        let handing = scope.create_function(|lua, arguments: Variadic<LuaValue>| {
            let reply = called_command(&arguments, node, &held, &called, bounds);
            lua_value(lua, reply, 0)
        })?;
        let redis = lua.create_table()?;
        redis.raw_set("call", raising)?;
        redis.raw_set("pcall", handing)?;
        redis.raw_set(
            "error_reply",
            lua.create_function(|lua, message: ::mlua::String| {
                lua_value(lua, Reply::Error(message.to_string_lossy()), 0)
            })?,
        )?;
        redis.raw_set(
            "status_reply",
            lua.create_function(|lua, status: ::mlua::String| {
                lua_value(lua, Reply::Status(status.to_string_lossy()), 0)
            })?,
        )?;
        redis.raw_set(
            "sha1hex",
            lua.create_function(|_lua, value: ::mlua::String| Ok(digest(&value.as_bytes())))?,
        )?;
        // The ENVIRONMENT the body runs in: the language ([`SCRIPT_ENVIRONMENT`]), this run's
        // own keys and arguments, and the one table a script reaches beside the language,
        // under both names this engine publishes it as.
        let environment = lua.create_table()?;
        let globals = lua.globals();
        for name in SCRIPT_ENVIRONMENT {
            let held: LuaValue = globals.raw_get(*name)?;
            if !held.is_nil() {
                environment.raw_set(*name, held)?;
            }
        }
        environment.raw_set("KEYS", lua_arguments(&lua, keys)?)?;
        environment.raw_set("ARGV", lua_arguments(&lua, argv)?)?;
        // The two names a body can catch an error with, each wrapped so the stop a bound
        // latched cannot be swallowed ([`PROTECTED_CALLS`]).
        for name in PROTECTED_CALLS {
            let catching: ::mlua::Function = globals.raw_get(*name)?;
            environment.raw_set(
                *name,
                scope.create_function(move |_lua, arguments: Variadic<LuaValue>| {
                    let answered = catching
                        .call::<::mlua::MultiValue>(::mlua::MultiValue::from_iter(arguments));
                    if bounds.stopped() {
                        return Err(::mlua::Error::external(ScriptRefusal(
                            STOPPED.to_string(),
                        )));
                    }
                    answered
                })?,
            )?;
        }
        // The string library with its pattern functions guarded, which is also what every
        // string's own metatable is pointed at ([`guarded_string_library`]).
        environment.raw_set("string", guarded_string_library(&lua, bounds)?)?;
        environment.raw_set("redis", &redis)?;
        environment.raw_set("server", &redis)?;
        let body = match compile(&lua, source, &environment) {
            Ok(body) => body,
            Err(message) => return Ok(Answered::NotAScript(message)),
        };
        let returned: LuaValue = body.call(())?;
        Ok(match reply_of(&returned, 0, &mut ReplyBudget::fresh()) {
            Ok(reply) => Answered::Returned(reply),
            Err(TooLarge) => Answered::TooLarge,
        })
    });
    // The run has ended, whatever it came to: the watch of its clock stops watching.
    bounds.ended();
    match answered {
        Ok(Answered::Returned(reply)) => ScriptOutcome {
            reply,
            compiled: true,
        },
        // The answer is larger than one reply may carry, so the reply is the engine's own
        // refusal rather than a truncation of what the script returned.
        Ok(Answered::TooLarge) => ScriptOutcome {
            reply: commands::reply_too_large(),
            compiled: true,
        },
        Ok(Answered::NotAScript(message)) => ScriptOutcome {
            reply: Reply::Error(message),
            compiled: false,
        },
        Err(error) => ScriptOutcome {
            reply: Reply::Error(run_error(&error, bounds)),
            compiled: true,
        },
    }
}

/// What a run that ended in `error` is answered with.
///
/// A bound that was breached is LATCHED, so it is read from the latch rather than from the
/// error the script may have caught and re-raised; a command that was refused is answered with
/// that refusal exactly, which is what a client branching on an error code reads; and anything
/// else is the language's own error about the body.
fn run_error(error: &::mlua::Error, bounds: &Bounds) -> String {
    if bounds.stopped() {
        return STOPPED.to_string();
    }
    if let Some(refused) = refusal_message(error) {
        return refused;
    }
    format!("ERR {}", lua_message(error))
}

/// The refusal a `redis.call` raised, where the error carries one: the reply the command was
/// refused with, as the engine propagates it to the client.
fn refusal_message(error: &::mlua::Error) -> Option<String> {
    match error {
        ::mlua::Error::ExternalError(cause) => cause
            .downcast_ref::<ScriptRefusal>()
            .map(|refusal| refusal.0.clone()),
        ::mlua::Error::CallbackError { cause, .. } => refusal_message(cause),
        ::mlua::Error::WithContext { cause, .. } => refusal_message(cause),
        _other => None,
    }
}

/// The ONE line of a language error that says what went wrong, without the traceback the
/// interpreter appends to it: an error reply is one line.
fn lua_message(error: &::mlua::Error) -> String {
    let rendered = error.to_string();
    rendered
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .to_string()
}

/// A command a script called and this node refused, carried out of the interpreter so the
/// client is answered that refusal rather than a language error about it.
#[derive(Debug)]
struct ScriptRefusal(String);

impl ::std::fmt::Display for ScriptRefusal {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl ::std::error::Error for ScriptRefusal {}

/// The `KEYS` / `ARGV` table a run is handed: the bytes the request carried, one per element,
/// in the order it carried them.
fn lua_arguments(lua: &Lua, arguments: &[Vec<u8>]) -> ::mlua::Result<::mlua::Table> {
    let table = lua.create_table()?;
    for (position, argument) in arguments.iter().enumerate() {
        table.raw_set(position.saturating_add(1), lua.create_string(argument)?)?;
    }
    Ok(table)
}

/// Run ONE command a script called against the node, under the same judgement the session
/// gives a command sent on the connection.
fn called_command(
    arguments: &[LuaValue],
    node: &ScriptNode,
    held: &RefCell<::std::sync::MutexGuard<'_, Keyspace>>,
    called: &Cell<usize>,
    bounds: &Bounds,
) -> Reply {
    if bounds.stopped() {
        return Reply::Error(STOPPED.to_string());
    }
    let spent = called.get().saturating_add(1);
    called.set(spent);
    if spent > MAX_COMMANDS_PER_RUN {
        return Reply::Error(CALLED_TOO_MUCH.to_string());
    }
    let command = match command_arguments(arguments) {
        Ok(command) => command,
        Err(refusal) => return refusal,
    };
    let name = String::from_utf8_lossy(&command[0]).to_ascii_lowercase();
    let Some(spec) = commands::spec(&name) else {
        return Reply::Error("ERR Unknown Redis command called from script".to_string());
    };
    if NOT_FROM_A_SCRIPT.contains(&spec.name) {
        return Reply::Error("ERR This Redis command is not allowed from script".to_string());
    }
    if NOT_SERVED_TO_A_SCRIPT.contains(&spec.name) {
        return Reply::Error(format!(
            "ERR this cache answers '{}' out of the session's own state, which a script does \
             not have",
            spec.name
        ));
    }
    if !commands::arity_satisfied(spec, &command) {
        return Reply::Error(
            "ERR Wrong number of args calling Redis command from script".to_string(),
        );
    }
    if !node.rules.allows_command(spec.name, spec.categories) {
        return Reply::Error(format!(
            "NOPERM User {} has no permissions to run the '{}' command",
            node.user_name, spec.name
        ));
    }
    let keys = commands::command_keys(spec, &command);
    if let Some(refused) = keys
        .iter()
        .find(|key| !node.rules.allows_key(key, spec.write))
    {
        return Reply::Error(format!(
            "NOPERM User {} has no permissions to access one of the keys used as arguments: \
             {refused}",
            node.user_name
        ));
    }
    if spec.write && node.read_only {
        return Reply::Error(
            "ERR Write commands are not allowed from read-only scripts.".to_string(),
        );
    }
    if spec.write && !node.writable {
        return Reply::Error(
            "READONLY You can't write against a read only replica.".to_string(),
        );
    }
    if node.cluster_enabled {
        if let Some(refusal) =
            slot_routing::slot_refusal(&keys, node.serving_slots, &node.cluster_slots)
        {
            return refusal.reply();
        }
    }
    let now = SystemTime::now();
    let mut keyspace = held.borrow_mut();
    keyspace.count_command();
    match spec.name {
        // The two commands of the connection's surface that are answered out of the request
        // alone, so a script reaches them as a client does.
        "ping" => match command.len() {
            1 => Reply::Status("PONG".to_string()),
            _more => Reply::Bulk(command[1].clone()),
        },
        "echo" => Reply::Bulk(command[1].clone()),
        _keyspace => commands::execute(spec, &command, &mut keyspace, &node.limits, now),
    }
}

/// The commands of the engine's own `noscript` set: the ones a body may not call because they
/// drive the CONNECTION or the transaction block rather than the keyspace, and the scripting
/// family itself.
const NOT_FROM_A_SCRIPT: &[&str] = &[
    "auth", "hello", "quit", "reset", "multi", "exec", "discard", "eval", "evalsha",
    "eval_ro", "evalsha_ro", "script",
];

/// The commands this node answers out of the SESSION's own state rather than out of the
/// keyspace — the connection's own and the server's introspection.
///
/// The engine lets a body call these; this emulator does not SERVE them to one, because a run
/// holds the keyspace and not the connection a session answers them from, so each is refused
/// as what it is: a command this cache does not answer to a script, named in the refusal, and
/// never a success made up out of state the run does not have.
const NOT_SERVED_TO_A_SCRIPT: &[&str] = &[
    "select", "client", "command", "config", "cluster", "info", "slowlog",
];

/// The arguments a `redis.call` was given, as the bytes of a command — or the engine's own
/// refusal of a call that named no command or passed something that is not an argument.
fn command_arguments(arguments: &[LuaValue]) -> Result<Vec<Vec<u8>>, Reply> {
    if arguments.is_empty() {
        return Err(Reply::Error(
            "ERR Please specify at least one argument for this redis lib call".to_string(),
        ));
    }
    let mut command = Vec::with_capacity(arguments.len());
    for argument in arguments {
        match argument {
            LuaValue::String(text) => command.push(text.as_bytes().to_vec()),
            LuaValue::Integer(number) => command.push(number.to_string().into_bytes()),
            // A NUMBER is passed as the engine passes it: rendered so the value round-trips,
            // which is why the engine renders the double itself rather than letting the
            // language coerce it — nothing of the value is lost, and a command's argument is
            // a string on the wire, so a fraction travels as the digits it is. A number whose
            // value is whole carries no decimal point, exactly as the engine renders one.
            LuaValue::Number(number) => command.push(format!("{number}").into_bytes()),
            _other => {
                return Err(Reply::Error(
                    "ERR Lua redis lib command arguments must be strings or integers"
                        .to_string(),
                ))
            }
        }
    }
    Ok(command)
}

/// What is left of what one run may ANSWER with: its elements and its bytes.
#[derive(Debug)]
struct ReplyBudget {
    elements: usize,
    bytes: usize,
}

impl ReplyBudget {
    fn fresh() -> Self {
        Self {
            elements: MAX_REPLY_ELEMENTS,
            bytes: MAX_REPLY_BYTES,
        }
    }

    /// Spend one element of `bytes` bytes, or answer that the reply is past what one may
    /// carry.
    fn spend(&mut self, bytes: usize) -> Result<(), TooLarge> {
        if self.elements == 0 || bytes > self.bytes {
            return Err(TooLarge);
        }
        self.elements = self.elements.saturating_sub(1);
        self.bytes = self.bytes.saturating_sub(bytes);
        Ok(())
    }
}

/// The answer a run returned is past what one reply may carry.
#[derive(Debug)]
struct TooLarge;

/// The reply a value a script RETURNED is answered as, by the engine's own conversion: a
/// number is an integer, a string a bulk string, `false` the null reply and `true` the integer
/// one; a table carrying `err` is an error and one carrying `ok` a status; and any other table
/// is an array, read from its first element until the first one it does not hold.
fn reply_of(
    value: &LuaValue,
    depth: usize,
    budget: &mut ReplyBudget,
) -> Result<Reply, TooLarge> {
    match value {
        LuaValue::Nil => {
            budget.spend(0)?;
            Ok(Reply::Nil)
        }
        LuaValue::Boolean(held) => {
            budget.spend(0)?;
            Ok(if *held { Reply::Integer(1) } else { Reply::Nil })
        }
        LuaValue::Integer(number) => {
            budget.spend(0)?;
            Ok(Reply::Integer(*number))
        }
        LuaValue::Number(number) => {
            budget.spend(0)?;
            Ok(Reply::Integer(number.trunc() as i64))
        }
        LuaValue::String(text) => {
            let bytes = text.as_bytes().to_vec();
            budget.spend(bytes.len())?;
            Ok(Reply::Bulk(bytes))
        }
        LuaValue::Table(table) => {
            if let Ok(LuaValue::String(message)) = table.raw_get::<LuaValue>("err") {
                let message = message.to_string_lossy();
                budget.spend(message.len())?;
                return Ok(Reply::Error(message));
            }
            if let Ok(LuaValue::String(status)) = table.raw_get::<LuaValue>("ok") {
                let status = status.to_string_lossy();
                budget.spend(status.len())?;
                return Ok(Reply::Status(status));
            }
            budget.spend(0)?;
            // Past the nesting one reply may carry, a table is answered as nothing rather
            // than walked further: a table may hold itself, and the answer is finite.
            if depth >= MAX_REPLY_DEPTH {
                return Ok(Reply::Array(Vec::new()));
            }
            let mut elements = Vec::new();
            for position in 1usize.. {
                let Ok(element) = table.raw_get::<LuaValue>(position) else {
                    break;
                };
                if element.is_nil() {
                    break;
                }
                elements.push(reply_of(&element, depth.saturating_add(1), budget)?);
            }
            Ok(Reply::Array(elements))
        }
        // A value the protocol carries nothing for — a function, a thread, a light userdata —
        // is the null reply, as the engine's own conversion answers it.
        _other => {
            budget.spend(0)?;
            Ok(Reply::Nil)
        }
    }
}

/// The value a `redis.call` hands a script, by the engine's own conversion of a reply: an
/// integer is a number, a bulk string a string, a null reply `false`, a status reply a table
/// carrying `ok`, an error a table carrying `err`, and an array a table of the same.
fn lua_value(lua: &Lua, reply: Reply, depth: usize) -> ::mlua::Result<LuaValue> {
    if depth >= MAX_REPLY_DEPTH {
        return Ok(LuaValue::Boolean(false));
    }
    Ok(match reply {
        Reply::Nil | Reply::NilArray => LuaValue::Boolean(false),
        Reply::Integer(number) => LuaValue::Integer(
            ::mlua::Integer::try_from(number).unwrap_or(::mlua::Integer::MAX),
        ),
        Reply::Bulk(bytes) => LuaValue::String(lua.create_string(&bytes)?),
        Reply::Status(status) => {
            let table = lua.create_table()?;
            table.raw_set("ok", lua.create_string(&status)?)?;
            LuaValue::Table(table)
        }
        Reply::Error(message) => {
            let table = lua.create_table()?;
            table.raw_set("err", lua.create_string(&message)?)?;
            LuaValue::Table(table)
        }
        Reply::Array(elements) => {
            let table = lua.create_table()?;
            for (position, element) in elements.into_iter().enumerate() {
                table.raw_set(
                    position.saturating_add(1),
                    lua_value(lua, element, depth.saturating_add(1))?,
                )?;
            }
            LuaValue::Table(table)
        }
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::thread;

    use super::*;

    /// The node a test's run goes against: one empty keyspace, a user that may do everything,
    /// writable, and not partitioned — so what a row asserts is the script's own doing.
    fn node(keyspace: &SharedKeyspace) -> ScriptNode {
        ScriptNode {
            keyspace: Arc::clone(keyspace),
            limits: Limits::default(),
            user_name: "default".to_string(),
            rules: AccessRules::unrestricted(),
            writable: true,
            read_only: false,
            cluster_enabled: false,
            serving_slots: None,
            cluster_slots: Vec::new(),
            running: run_count(),
        }
    }

    /// An empty keyspace for one row.
    fn keyspace() -> SharedKeyspace {
        Arc::new(Mutex::new(Keyspace::default()))
    }

    /// Run `source` over `node`, with `keys` and `argv` as the request carried them.
    fn ran(source: &str, keys: &[&str], argv: &[&str], node: &ScriptNode) -> Reply {
        let keys: Vec<Vec<u8>> = keys.iter().map(|key| key.as_bytes().to_vec()).collect();
        let argv: Vec<Vec<u8>> = argv.iter().map(|value| value.as_bytes().to_vec()).collect();
        run_script(source.as_bytes(), &keys, &argv, node).reply
    }

    /// One command sent on the connection, for reading back what a run left behind.
    fn sent(keyspace: &SharedKeyspace, arguments: &[&str]) -> Reply {
        let arguments: Vec<Vec<u8>> = arguments
            .iter()
            .map(|argument| argument.as_bytes().to_vec())
            .collect();
        let name = String::from_utf8_lossy(&arguments[0]).to_ascii_lowercase();
        let spec = commands::spec(&name).expect("the command under test is in the catalog");
        let mut held = super::super::lock_keyspace(keyspace);
        commands::execute(
            spec,
            &arguments,
            &mut held,
            &Limits::default(),
            SystemTime::now(),
        )
    }

    /// RULE: the value a script RETURNS is answered as the reply its own type converts to — a
    /// number as an integer, a string as a bulk string, `false` as the null reply and `true` as
    /// the integer one, a table carrying `err` as an error and one carrying `ok` as a status,
    /// and any other table as an array read until the first element it does not hold.
    ///
    /// The rows span every type a body can return, because the conversion is defined per type
    /// and not per script.
    #[test]
    fn every_value_a_script_returns_is_answered_as_the_reply_its_type_converts_to() {
        let keyspace = keyspace();
        let node = node(&keyspace);
        let rows: Vec<(&str, &str, Reply)> = vec![
            ("no value at all", "return nil", Reply::Nil),
            ("nothing returned", "local held = 1", Reply::Nil),
            ("an integer", "return 42", Reply::Integer(42)),
            ("a negative integer", "return -7", Reply::Integer(-7)),
            // A number is truncated to its integer part: the protocol carries no
            // floating-point reply.
            ("a fraction", "return 3.9", Reply::Integer(3)),
            ("a string", "return 'text'", Reply::Bulk(b"text".to_vec())),
            (
                "a string carrying a zero byte",
                "return 'a\\0b'",
                Reply::Bulk(vec![b'a', 0, b'b']),
            ),
            ("true", "return true", Reply::Integer(1)),
            ("false", "return false", Reply::Nil),
            (
                "an array",
                "return {1, 'two'}",
                Reply::Array(vec![Reply::Integer(1), Reply::Bulk(b"two".to_vec())]),
            ),
            (
                "an array holding an error table",
                "return {1, 'two', {err='boom'}}",
                Reply::Array(vec![
                    Reply::Integer(1),
                    Reply::Bulk(b"two".to_vec()),
                    Reply::Error("boom".to_string()),
                ]),
            ),
            (
                "an array with a hole in it",
                "return {1, nil, 3}",
                Reply::Array(vec![Reply::Integer(1)]),
            ),
            (
                "a nested array",
                "return {{1}, {'two'}}",
                Reply::Array(vec![
                    Reply::Array(vec![Reply::Integer(1)]),
                    Reply::Array(vec![Reply::Bulk(b"two".to_vec())]),
                ]),
            ),
            (
                "an error table",
                "return {err='nope'}",
                Reply::Error("nope".to_string()),
            ),
            (
                "an error the library builds",
                "return redis.error_reply('nope')",
                Reply::Error("nope".to_string()),
            ),
            (
                "a status table",
                "return {ok='DONE'}",
                Reply::Status("DONE".to_string()),
            ),
            (
                "a status the library builds",
                "return redis.status_reply('DONE')",
                Reply::Status("DONE".to_string()),
            ),
            (
                "the library's digest of a value",
                "return redis.sha1hex('')",
                // The published SHA-1 of the empty input (FIPS 180 test vector).
                Reply::Bulk(b"da39a3ee5e6b4b0d3255bfef95601890afd80709".to_vec()),
            ),
            (
                "the keys and the arguments the request carried",
                "return {#KEYS, KEYS[1], ARGV[1], ARGV[2]}",
                Reply::Array(vec![
                    Reply::Integer(1),
                    Reply::Bulk(b"first".to_vec()),
                    Reply::Bulk(b"one".to_vec()),
                    Reply::Bulk(b"two".to_vec()),
                ]),
            ),
            (
                "the table the engine publishes under its other name",
                "return server.status_reply('DONE')",
                Reply::Status("DONE".to_string()),
            ),
        ];
        for (case, source, expected) in rows {
            let answered = ran(source, &["first"], &["one", "two"], &node);
            assert_eq!(
                answered, expected,
                "case {case:?}: {source:?} must answer {expected:?}, got {answered:?}"
            );
        }
    }

    /// RULE: a script reaches the node's keyspace only through the commands it calls, and those
    /// commands do exactly what the same commands sent on the connection do — so what a script
    /// wrote is what a later read answers.
    #[test]
    fn a_script_reaches_the_keyspace_through_the_commands_it_calls() {
        let keyspace = keyspace();
        let node = node(&keyspace);
        let answered = ran(
            "redis.call('SET', KEYS[1], ARGV[1]) \
             redis.call('SET', KEYS[2], ARGV[2]) \
             return redis.call('GET', KEYS[1])",
            &["held:first", "held:second"],
            &["one", "two"],
            &node,
        );
        assert_eq!(
            answered,
            Reply::Bulk(b"one".to_vec()),
            "a script must read back what it wrote, got {answered:?}"
        );
        // Both writes are there afterwards, read the way a client on the connection reads
        // them.
        for (key, value) in [("held:first", "one"), ("held:second", "two")] {
            let read = sent(&keyspace, &["GET", key]);
            assert_eq!(
                read,
                Reply::Bulk(value.as_bytes().to_vec()),
                "case {key:?}: the write the script made must outlive the run, got {read:?}"
            );
        }
        // The reply types a call hands back, per reply type: an integer is a number, a missing
        // key is `false`, a status reply is a table carrying `ok`, and an array is a table.
        let rows: Vec<(&str, &str, Reply)> = vec![
            (
                "an integer reply",
                "return type(redis.call('STRLEN', KEYS[1]))",
                Reply::Bulk(b"number".to_vec()),
            ),
            (
                "the null reply",
                "return type(redis.call('GET', 'absent'))",
                Reply::Bulk(b"boolean".to_vec()),
            ),
            (
                "a status reply",
                "return redis.call('SET', 'other', 'x')['ok']",
                Reply::Bulk(b"OK".to_vec()),
            ),
            (
                "an array reply",
                "return #redis.call('MGET', KEYS[1], KEYS[2])",
                Reply::Integer(2),
            ),
        ];
        for (case, source, expected) in rows {
            let answered = ran(source, &["held:first", "held:second"], &[], &node);
            assert_eq!(
                answered, expected,
                "case {case:?}: {source:?} must answer {expected:?}, got {answered:?}"
            );
        }
        // A NUMBER a body passes as an argument travels as the digits of its own value, so
        // nothing of it is lost on the way into the command: the rows span a whole value, a
        // fraction, a negative fraction and one whose digits a float carries exactly.
        let numbers: Vec<(&str, &str, &str)> = vec![
            ("a whole value", "7", "7"),
            ("a fraction", "3.5", "3.5"),
            ("a negative fraction", "-0.25", "-0.25"),
            ("a value with several digits", "1024.125", "1024.125"),
        ];
        for (case, written, expected) in numbers {
            let answered = ran(
                &format!("redis.call('SET', KEYS[1], {written}) return redis.call('GET', KEYS[1])"),
                &["held:number"],
                &[],
                &node,
            );
            assert_eq!(
                answered,
                Reply::Bulk(expected.as_bytes().to_vec()),
                "case {case:?}: the argument {written} must reach the command as {expected:?}, \
                 got {answered:?}"
            );
            // And through a command that READS the value as a number, so the value itself is
            // what the keyspace holds rather than only its spelling.
            let scored = ran(
                &format!(
                    "redis.call('DEL', KEYS[1]) \
                     redis.call('ZADD', KEYS[1], {written}, 'member') \
                     return redis.call('ZSCORE', KEYS[1], 'member')"
                ),
                &["held:scores"],
                &[],
                &node,
            );
            assert_eq!(
                scored,
                Reply::Bulk(expected.as_bytes().to_vec()),
                "case {case:?}: the score {written} must be the score the keyspace holds, got \
                 {scored:?}"
            );
        }
    }

    /// RULE: a command a script calls is judged exactly as the same command sent on the
    /// connection is — the catalog's own membership and arity, the user's access string, the
    /// read-only replica — and a refusal ENDS the run with that refusal as the client's answer.
    ///
    /// The rows span the gates a command passes, each with the node or the user that makes it
    /// refuse.
    #[test]
    fn a_command_a_script_calls_is_refused_as_the_same_command_on_the_connection_is() {
        let keyspace = keyspace();
        let serving = node(&keyspace);
        let replica = ScriptNode {
            writable: false,
            ..node(&keyspace)
        };
        // A run submitted through the read-only form of its command, on a node that writes.
        let reading_only = ScriptNode {
            read_only: true,
            ..node(&keyspace)
        };
        // A user that may read the keys it names and nothing else.
        let reader = ScriptNode {
            user_name: "reader".to_string(),
            rules: AccessRules::parse("on ~held:* +@read"),
            ..node(&keyspace)
        };
        assert_eq!(
            sent(&keyspace, &["SET", "held:text", "not-a-number"]),
            Reply::ok(),
            "the value the wrong-type rows are asserted against must be stored"
        );
        let rows: Vec<(&str, &ScriptNode, &str, &str)> = vec![
            (
                "a verb the catalog does not carry",
                &serving,
                "return redis.call('NOSUCHCOMMAND')",
                "ERR Unknown Redis command called from script",
            ),
            (
                "a command this node answers out of the session",
                &serving,
                "return redis.call('INFO')",
                "ERR this cache answers 'info' out of the session's own state, which a script \
                 does not have",
            ),
            (
                "the scripting family itself",
                &serving,
                "return redis.call('EVAL', 'return 1', '0')",
                "ERR This Redis command is not allowed from script",
            ),
            (
                "a transaction block",
                &serving,
                "return redis.call('MULTI')",
                "ERR This Redis command is not allowed from script",
            ),
            (
                "too few arguments",
                &serving,
                "return redis.call('GET')",
                "ERR Wrong number of args calling Redis command from script",
            ),
            (
                "a call that names no command at all",
                &serving,
                "return redis.call()",
                "ERR Please specify at least one argument for this redis lib call",
            ),
            (
                "an argument that is not a string or a number",
                &serving,
                "return redis.call('GET', {})",
                "ERR Lua redis lib command arguments must be strings or integers",
            ),
            (
                "a key holding another data type",
                &serving,
                "return redis.call('INCR', 'held:text')",
                "ERR value is not an integer or out of range",
            ),
            (
                "a write on a read-only replica",
                &replica,
                "return redis.call('SET', 'held:other', 'x')",
                "READONLY You can't write against a read only replica.",
            ),
            (
                "a write from a run that may only read",
                &reading_only,
                "return redis.call('SET', 'held:other', 'x')",
                "ERR Write commands are not allowed from read-only scripts.",
            ),
            (
                "a command the user's access string denies",
                &reader,
                "return redis.call('SET', 'held:text', 'x')",
                "NOPERM User reader has no permissions to run the 'set' command",
            ),
            (
                "a key the user's access string does not reach",
                &reader,
                "return redis.call('GET', 'elsewhere')",
                "NOPERM User reader has no permissions to access one of the keys used as \
                 arguments: elsewhere",
            ),
        ];
        for (case, against, source, expected) in rows {
            let answered = ran(source, &[], &[], against);
            assert_eq!(
                answered,
                Reply::Error(expected.to_string()),
                "case {case:?}: {source:?} must be refused {expected:?}, got {answered:?}"
            );
        }
        // A read-only replica refuses the WRITE a script calls, not the script: a body that
        // only reads runs on it, and so does one submitted through the read-only form.
        for (case, against) in [
            ("a replica", &replica),
            ("a run that may only read", &reading_only),
        ] {
            let read = ran("return redis.call('GET', 'held:text')", &[], &[], against);
            assert_eq!(
                read,
                Reply::Bulk(b"not-a-number".to_vec()),
                "case {case:?}: a script that only reads must run, got {read:?}"
            );
        }
    }

    /// RULE: a refusal a script HANDLES is handed back to it as the table the engine's
    /// conversion makes of an error, so the run goes on and answers whatever the script decided
    /// — while the same call made with `redis.call` ends the run.
    #[test]
    fn a_refusal_a_script_handles_is_handed_back_rather_than_ending_the_run() {
        let keyspace = keyspace();
        let node = node(&keyspace);
        assert_eq!(
            sent(&keyspace, &["SET", "held:text", "not-a-number"]),
            Reply::ok(),
            "the value the rows are asserted against must be stored"
        );
        let handled = ran(
            "local answered = redis.pcall('INCR', 'held:text') \
             if answered['err'] then return 'caught: ' .. answered['err'] end \
             return 'nothing was refused'",
            &[],
            &[],
            &node,
        );
        assert_eq!(
            handled,
            Reply::Bulk(b"caught: ERR value is not an integer or out of range".to_vec()),
            "a handled refusal must be the table the script reads, got {handled:?}"
        );
        // And the run goes on: a write after the handled refusal lands.
        let went_on = ran(
            "redis.pcall('INCR', 'held:text') \
             return redis.call('SET', 'held:after', 'written')['ok']",
            &[],
            &[],
            &node,
        );
        assert_eq!(
            went_on,
            Reply::Bulk(b"OK".to_vec()),
            "the run must go on past a handled refusal, got {went_on:?}"
        );
        assert_eq!(
            sent(&keyspace, &["GET", "held:after"]),
            Reply::Bulk(b"written".to_vec()),
            "the write made after a handled refusal must be there"
        );
    }

    /// RULE: a script's body sees the language and this node's own library, and NOTHING of the
    /// host: no name that opens a file, starts a process, reads the environment, loads a
    /// library, writes to the host's output or hands back the interpreter's real globals is in
    /// the environment the body runs in.
    ///
    /// The names span the host-reaching surface of the language: its libraries, the base
    /// functions that read a host file or compile fresh code, and the two that would escape the
    /// environment.
    #[test]
    fn nothing_of_the_host_is_reachable_from_a_script() {
        let keyspace = keyspace();
        let node = node(&keyspace);
        let unreachable = [
            "os",
            "io",
            "package",
            "require",
            "module",
            "debug",
            "coroutine",
            "dofile",
            "loadfile",
            "load",
            "loadstring",
            "print",
            "collectgarbage",
            "newproxy",
            "setfenv",
            "getfenv",
            "_G",
        ];
        for name in unreachable {
            let answered = ran(&format!("return type({name})"), &[], &[], &node);
            assert_eq!(
                answered,
                Reply::Bulk(b"nil".to_vec()),
                "case {name:?}: nothing of the host may be reachable from a script, got \
                 {answered:?}"
            );
        }
        // What a script DOES reach: the language's own libraries and the one table this node
        // publishes.
        for (name, expected) in [
            ("string", "table"),
            ("table", "table"),
            ("math", "table"),
            ("redis", "table"),
            ("redis.call", "function"),
            ("pcall", "function"),
            ("tonumber", "function"),
        ] {
            let answered = ran(&format!("return type({name})"), &[], &[], &node);
            assert_eq!(
                answered,
                Reply::Bulk(expected.as_bytes().to_vec()),
                "case {name:?}: a script must reach the language, got {answered:?}"
            );
        }
    }

    /// RULE: a body is read as SOURCE and only as source. A precompiled chunk is the
    /// interpreter's own bytecode, which it does not verify, so bytes that are one are not a
    /// script this cache runs.
    #[test]
    fn a_precompiled_chunk_is_not_a_script() {
        let keyspace = keyspace();
        let node = node(&keyspace);
        // The signature a precompiled chunk of this interpreter begins with, as the language
        // defines it (`LUA_SIGNATURE`, ESC followed by "Lua"), and then bytes of a header.
        let mut chunk = b"\x1bLua".to_vec();
        chunk.extend_from_slice(&[0x51, 0x00, 0x01, 0x04, 0x08, 0x04, 0x08, 0x00]);
        let answered = run_script(&chunk, &[], &[], &node);
        let Reply::Error(message) = &answered.reply else {
            panic!("a precompiled chunk must not be run, got {answered:?}");
        };
        assert!(
            message.starts_with("ERR Error compiling script"),
            "a precompiled chunk must be refused as a body that is not a script, got \
             {message:?}"
        );
        assert!(
            !answered.compiled,
            "a body that was refused may not be held as a script"
        );
    }

    /// RULE: what one call of a PATTERN function of the string library may cost is bounded
    /// before the call is made — by the bytes it may scan, the bytes of pattern it may be given
    /// and the attempts the pattern's own quantifiers can cost over that subject — because that
    /// work happens inside one call of the interpreter's C library, where the step hook cannot
    /// land. An ordinary match is served; one past the bound is refused.
    ///
    /// The rows span what the bound generalises over: which of the four functions is called,
    /// how long the subject is, and how many ways the pattern can backtrack over it.
    #[test]
    fn what_one_pattern_call_may_cost_is_bounded() {
        let keyspace = keyspace();
        let node = node(&keyspace);
        // The ordinary matches a script makes, each served, through both the library and the
        // method form every string carries.
        let served: Vec<(&str, &str, Reply)> = vec![
            (
                "a plain find",
                "return string.find('cache:key:1', ':')",
                Reply::Integer(6),
            ),
            (
                "a capture",
                "return string.match('cache:key:1', '(%a+):')",
                Reply::Bulk(b"cache".to_vec()),
            ),
            (
                "a substitution",
                "return string.gsub('a-b-c', '-', ':')",
                Reply::Bulk(b"a:b:c".to_vec()),
            ),
            (
                "an iteration",
                "local held = 0 for part in string.gmatch('a,b,c', '[^,]+') do \
                 held = held + 1 end return held",
                Reply::Integer(3),
            ),
            (
                "the method form a string carries",
                "return ('cache:key'):find('key')",
                Reply::Integer(7),
            ),
            (
                "a quantifier over a short subject",
                "return ('aaaa'):match('a*')",
                Reply::Bulk(b"aaaa".to_vec()),
            ),
            (
                "a subject the library coerces to a string",
                "return string.find(1234.5, '4%.')",
                Reply::Integer(4),
            ),
        ];
        for (case, source, expected) in served {
            let answered = ran(source, &[], &[], &node);
            assert_eq!(
                answered, expected,
                "case {case:?}: {source:?} must be served {expected:?}, got {answered:?}"
            );
        }
        // And the refusals, per bound: a subject longer than one call may scan, a pattern
        // longer than one call may carry, a pattern whose quantifiers would cost more attempts
        // over its subject than one call may spend — through the method form too, so the guard
        // cannot be stepped around by writing the call differently — a subject the library
        // would COERCE to a string rather than one written as a string, and a stream of calls
        // each inside the per-call ceiling but past what the whole run may spend.
        let refused: Vec<(&str, String)> = vec![
            (
                "a subject past what one call may scan",
                format!(
                    "return string.find(string.rep('a', {}), 'b')",
                    MAX_PATTERN_SUBJECT_BYTES + 1
                ),
            ),
            (
                "a pattern past what one call may carry",
                format!(
                    "return string.find('a', string.rep('a', {}))",
                    MAX_PATTERN_BYTES + 1
                ),
            ),
            (
                "a pattern written to backtrack",
                "return string.find(string.rep('a', 4096), 'a*a*a*a*b')".to_string(),
            ),
            (
                "the same pattern through the method form",
                "return (string.rep('a', 4096)):find('a*a*a*a*b')".to_string(),
            ),
            (
                "a subject whose length the guard cannot measure",
                format!(
                    "return string.find({{}}, string.rep('a*', {}))",
                    // Enough quantifiers that no subject this cache scans could be matched
                    // against them, so a subject whose length had to be assumed is refused
                    // rather than run.
                    32
                ),
            ),
        ];
        for (case, source) in refused {
            let answered = ran(&source, &[], &[], &node);
            let Reply::Error(message) = &answered else {
                panic!("case {case:?}: {source:?} must be refused, got {answered:?}");
            };
            assert!(
                message.contains("this cache"),
                "case {case:?}: the refusal must say what this cache spends on matching, got \
                 {message:?}"
            );
        }
        // A pattern call made after a bound has LATCHED does not happen at all, so the stop a
        // watch of the run's clock sets is in force at the next call rather than only at the
        // next step the interpreter asks about.
        let stopped = Arc::new(Bounds::of(RUN_HOOK_CHECKS, RUN_WALL_CLOCK));
        stopped.stop();
        let after = run_bounded(
            b"return string.find('abc', 'b')",
            &[],
            &[],
            &node,
            &stopped,
        );
        assert_eq!(
            after.reply,
            Reply::Error(STOPPED.to_string()),
            "a pattern call made after the stop was latched must not happen, got {after:?}"
        );
        // A subject whose length cannot be measured counts as the longest one a call may
        // scan, so an argument shape the guard does not know fails CLOSED.
        assert_eq!(
            subject_bytes(None),
            MAX_PATTERN_SUBJECT_BYTES,
            "a subject whose length cannot be measured must count as the longest one"
        );
        // The RUN's own budget, over a stream of calls each inside the per-call ceiling: what
        // it bounds is their SUM, and spending past it latches the stop.
        let budget = Arc::new(Bounds::of(RUN_HOOK_CHECKS, RUN_WALL_CLOCK));
        let mut spent = 0u64;
        while budget.spend_pattern(MAX_PATTERN_ATTEMPTS) {
            spent = spent.saturating_add(MAX_PATTERN_ATTEMPTS);
        }
        assert!(
            spent <= MAX_RUN_PATTERN_ATTEMPTS && spent > 0,
            "a run may spend at most its whole pattern budget, got {spent}"
        );
        assert!(
            budget.stopped(),
            "spending past the run's pattern budget must latch the stop"
        );
        // The bound itself, over the shape of a pattern rather than over one example: a
        // pattern with no quantifier may scan the longest subject, and each further quantifier
        // shortens what it may be given.
        let rows: Vec<(&str, usize, &str, bool)> = vec![
            ("no quantifier over the longest subject", MAX_PATTERN_SUBJECT_BYTES, "abc", true),
            ("one quantifier over a short subject", 1_000, "a*b", true),
            ("one quantifier over a long subject", 60_000, "a*b", false),
            ("three quantifiers over a short subject", 1_000, "a*b*c*d", false),
            ("three quantifiers over a tiny subject", 64, "a*b*c*d", true),
            // An anchored pattern is tried at one position, so it may be given more.
            ("an anchored quantifier", 60_000, "^a*b", true),
            // An escaped character is not a quantifier.
            ("an escaped quantifier character", MAX_PATTERN_SUBJECT_BYTES, "%-%?", true),
        ];
        for (case, subject, pattern, expected) in rows {
            let bounded = pattern_attempts(subject, pattern.as_bytes()).is_some();
            assert_eq!(
                bounded, expected,
                "case {case:?}: a {subject}-byte subject with {pattern:?} must be \
                 {}, got {bounded}",
                if expected { "within the bound" } else { "past the bound" }
            );
        }
    }

    /// RULE: a body that does not end, one that allocates without end and one that recurses
    /// without end are each STOPPED by a bound of this module's own, and a run that was stopped
    /// is answered the stop however the body handles the error it is given — including a body
    /// whose every step happens inside a PROTECTED call, which is the one place a body could
    /// otherwise catch its own stop and carry on.
    ///
    /// The step bound is asserted at a SMALL budget ([`run_bounded`]), because what a bound
    /// does is the same whatever its size, and once at this module's own budget, so the budget
    /// a cache really runs under is pinned too.
    #[test]
    fn a_run_that_does_not_end_is_stopped() {
        let keyspace = keyspace();
        let node = node(&keyspace);
        /// A budget far below this module's own, so a row that never ends is stopped at once.
        fn small() -> Arc<Bounds> {
            Arc::new(Bounds::of(32, RUN_WALL_CLOCK))
        }
        // The bounds this module latches itself say so in their own words, whatever the body
        // does with the error the hook raises in it.
        let latched: Vec<(&str, &str)> = vec![
            ("a loop with no exit", "while true do end"),
            (
                "a loop that catches what it is stopped with",
                "while true do pcall(function() local held = 1 end) end",
            ),
            (
                "a loop with no exit INSIDE a protected call",
                "pcall(function() while true do end end) return 'went on'",
            ),
            (
                "a loop with no exit inside a protected call whose error is ignored",
                "local ran, reason = pcall(function() while true do end end) \
                 return 'went on'",
            ),
            (
                "a loop with no exit inside nested protected calls",
                "pcall(function() pcall(function() while true do end end) end) \
                 return 'went on'",
            ),
            (
                "a loop with no exit inside a protected call with a handler of its own",
                "xpcall(function() while true do end end, function(reason) return reason end) \
                 return 'went on'",
            ),
            (
                "a loop of calls with no exit",
                "while true do redis.call('SET', 'held:spin', 'x') end",
            ),
            (
                "a loop that keeps calling after it was stopped",
                "while true do pcall(function() redis.call('GET', 'held:spin') end) end",
            ),
        ];
        for (case, source) in latched {
            let answered =
                run_bounded(source.as_bytes(), &[], &[], &node, &small()).reply;
            assert_eq!(
                answered,
                Reply::Error(STOPPED.to_string()),
                "case {case:?}: a run a bound stopped must be answered the stop, got \
                 {answered:?}"
            );
        }
        // At this module's OWN budget, which is what a cache runs under.
        let spinning = ran("while true do end", &[], &[], &node);
        assert_eq!(
            spinning,
            Reply::Error(STOPPED.to_string()),
            "a loop with no exit must be stopped by this module's own budget, got {spinning:?}"
        );
        // The interpreter's own ceilings — the memory one run may hold, and the language's own
        // recursion ceiling — are its errors, and each ends the run.
        for (case, source) in [
            (
                "an allocation with no end",
                "local held = {} for position = 1, 1e9 do held[position] = \
                 string.rep('x', 4096) end return 1",
            ),
            (
                "a recursion with no end",
                "local function deeper() return 1 + deeper() end return deeper()",
            ),
        ] {
            let answered = ran(source, &[], &[], &node);
            let Reply::Error(message) = &answered else {
                panic!("case {case:?}: {source:?} must be stopped, got {answered:?}");
            };
            assert!(
                !message.is_empty(),
                "case {case:?}: the stop must say what happened, got {message:?}"
            );
        }
        // A run that calls more commands than one script may is stopped too, and says so in
        // its own words.
        let called = ran(
            "for position = 1, 1e9 do redis.call('SET', 'held:spin', 'x') end return 1",
            &[],
            &[],
            &node,
        );
        assert_eq!(
            called,
            Reply::Error(CALLED_TOO_MUCH.to_string()),
            "a run past the commands one script may call must say so, got {called:?}"
        );
    }

    /// RULE: a run's clock is read from OUTSIDE the interpreter as well, so a run the
    /// interpreter has not asked its hook about is still stopped at the instant its clock runs
    /// out — the latch is set by the watch, not by the run reaching another step.
    #[test]
    fn the_clock_of_a_run_is_watched_from_outside_the_interpreter() {
        // A budget of steps nothing will spend, over a clock that runs out: nothing of the
        // interpreter is running at all here, so only the watch can latch the stop.
        let bounds = Arc::new(Bounds::of(u64::MAX, Duration::from_millis(100)));
        watch_the_clock(&bounds);
        // Polled for the condition rather than waited on for a duration, with a deadline far
        // past the clock under test.
        let deadline = Instant::now()
            .checked_add(Duration::from_secs(30))
            .unwrap_or_else(Instant::now);
        while !bounds.stopped() && Instant::now() < deadline {
            std::thread::yield_now();
        }
        assert!(
            bounds.stopped(),
            "the watch of a run's clock must latch the stop when that clock runs out"
        );
        bounds.ended();
    }

    /// RULE: what one run may ANSWER with is bounded — its NESTING, so a table that holds
    /// itself is answered to the depth a reply may carry rather than walked for ever, and its
    /// SIZE, so a body cannot ask this process to hold a reply larger than one reply may carry.
    #[test]
    fn what_one_run_may_answer_with_is_bounded() {
        let keyspace = keyspace();
        let node = node(&keyspace);
        let itself = ran("local held = {} held[1] = held return held", &[], &[], &node);
        let mut depth = 0usize;
        let mut walked = &itself;
        while let Reply::Array(elements) = walked {
            match elements.first() {
                Some(element) => {
                    depth = depth.saturating_add(1);
                    walked = element;
                }
                None => break,
            }
        }
        assert_eq!(
            depth, MAX_REPLY_DEPTH,
            "a table that holds itself must be answered to the nesting a reply may carry, got \
             {depth} levels"
        );
        // A reply past what one reply may carry is the engine's own refusal rather than a
        // truncation of it: a table of more elements than one reply may hold.
        let past = ran(
            "local held = {} for position = 1, 200000 do held[position] = position end \
             return held",
            &[],
            &[],
            &node,
        );
        assert_eq!(
            past,
            commands::reply_too_large(),
            "an answer past what one reply may carry must be refused, got {past:?}"
        );
    }

    /// RULE: the whole body is ONE step over the node's keyspace: no session can see the
    /// keyspace between two commands of one run, so an observer reading it sees either none of
    /// a run's writes or all of them.
    #[test]
    fn a_script_is_one_atomic_step_over_the_keyspace() {
        /// How many keys the body under test writes, so a half-run script would be seen.
        const WRITTEN: usize = 64;
        let keyspace = keyspace();
        let node = node(&keyspace);
        let watched = Arc::clone(&keyspace);
        // An observer reading the keyspace as the run goes, as another session on the same
        // cache does: it polls for the condition it waits on rather than waiting for a
        // duration, and gives up only at a deadline far past any run.
        let observer = thread::spawn(move || {
            let deadline = Instant::now()
                .checked_add(Duration::from_secs(30))
                .unwrap_or_else(Instant::now);
            let mut readings = 0usize;
            let mut partial = 0usize;
            loop {
                if let Ok(mut held) = watched.try_lock() {
                    let now = SystemTime::now();
                    let written = (1..=WRITTEN)
                        .filter(|position| held.exists(&format!("atomic:{position}"), now))
                        .count();
                    readings = readings.saturating_add(1);
                    if written != 0 && written != WRITTEN {
                        partial = partial.saturating_add(1);
                    }
                    if written == WRITTEN {
                        return (readings, partial);
                    }
                }
                if Instant::now() >= deadline {
                    return (readings, partial);
                }
            }
        });
        let answered = ran(
            "for position = 1, 64 do redis.call('SET', 'atomic:' .. position, 'x') end \
             return redis.call('DBSIZE')",
            &[],
            &[],
            &node,
        );
        assert_eq!(
            answered,
            Reply::Integer(i64::try_from(WRITTEN).unwrap_or_default()),
            "the run must write every key it was asked to, got {answered:?}"
        );
        let (readings, partial) = observer.join().expect("the observer must finish");
        assert!(
            readings > 0,
            "the observer must have read the keyspace at least once"
        );
        assert_eq!(
            partial, 0,
            "no reading may see part of one run's writes, got {partial} of {readings} readings"
        );
    }

    /// RULE: a script's NAME is its content — the SHA-1 of the body — so the same body always
    /// has the same name, a node that holds it answers `EVALSHA` of that name, and one that
    /// does not hold it holds nothing under it; a flush leaves the node holding none.
    #[test]
    fn a_node_names_a_script_by_the_digest_of_its_body() {
        // The published SHA-1 test vectors (FIPS 180), so the digest is checked against the
        // standard's own values rather than against this code's own output.
        let vectors = [
            ("", "da39a3ee5e6b4b0d3255bfef95601890afd80709"),
            ("abc", "a9993e364706816aba3e25717850c26c9cd0d89d"),
        ];
        for (source, expected) in vectors {
            let named = digest(source.as_bytes());
            assert_eq!(
                named, expected,
                "case {source:?}: the digest must be the SHA-1 of the body, got {named:?}"
            );
        }
        let mut cache = ScriptCache::default();
        let body = b"return 1";
        let sha = cache.load(body);
        assert_eq!(
            sha,
            digest(body),
            "a loaded script must be named by its own digest, got {sha:?}"
        );
        assert_eq!(
            cache.body(&sha).map(<[u8]>::to_vec),
            Some(body.to_vec()),
            "the node must hold the body it was handed"
        );
        // The name is read as a name, whichever case a client writes it in; a token that is
        // not a digest at all names nothing.
        assert!(
            cache.holds(&sha.to_ascii_uppercase()),
            "a digest written in upper case must name the same script"
        );
        for named in ["", "not-a-digest", &"f".repeat(39), &"g".repeat(40)] {
            assert!(
                !cache.holds(named),
                "case {named:?}: a token that is not a digest may name no script"
            );
        }
        // Loading the same body twice is one script.
        assert_eq!(cache.load(body), sha, "the same body must have one name");
        assert_eq!(cache.len(), 1, "the same body must be held once");
        // The cache is held to its bound: past it, the script loaded longest ago is the one
        // the node no longer holds.
        let first = cache.load(b"return 'first'");
        for position in 0..MAX_CACHED_SCRIPTS {
            cache.load(format!("return 'script-{position}'").as_bytes());
        }
        assert!(
            cache.len() <= MAX_CACHED_SCRIPTS,
            "the cache must be held to its bound, got {} scripts",
            cache.len()
        );
        assert!(
            !cache.holds(&first),
            "the script loaded longest ago must be the one dropped at the bound"
        );
        cache.flush();
        assert!(
            cache.is_empty() && !cache.holds(&sha),
            "a flush must leave the node holding no script at all"
        );
    }
}
