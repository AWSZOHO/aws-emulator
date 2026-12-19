// SPDX-License-Identifier: CC0-1.0

//! The CREDENTIAL a pipe's stages make their calls with: a SESSION of the pipe's own
//! execution role.
//!
//! "The ARN of the role that allows the pipe to send data to the target" (`Pipe$RoleArn`) is
//! the identity EventBridge Pipes does a pipe's work as, and a role is never acted as
//! directly: a service that takes one on makes its calls with the temporary credentials of a
//! SESSION of it. So the call a stage makes is a call made BY that session, and the service
//! serving it resolves that session as its caller — which is what lets a resource policy on
//! the target admit one pipe's role and withhold another's, and what a message a delivery
//! sent records about who sent it (Amazon SQS reports the caller's own principal id under the
//! `SenderId` system attribute, `<role id>:<session name>` for an assumed-role session).
//!
//! Where that credential comes from:
//!
//! * the role is resolved against the IAM store of the SAME shared engine, which is where the
//!   account's roles live, so the session speaks for the very record `iam:CreateRole` wrote;
//! * the session is minted by the TOKEN SERVICE's own mint
//!   ([`sts_store::mint_role_session`]), so a call signed with it is resolved as that session
//!   wherever a temporary credential's principal is read, and the credential is one this
//!   emulator's own request verifier accepts. Nothing here constructs an access key id, a
//!   secret or a session token;
//! * its identity is the assumed-role session an assume vends —
//!   `arn:<partition>:sts::<account>:assumed-role/<role name>/<session name>` — under a
//!   session named for the PIPE it was opened for ([`session_name`]), as this emulator names
//!   every session it opens for work it does as a role;
//! * it is held for the pipe's role rather than minted per call, as a service holding
//!   credentials for the work it does as a role does: one session per pipe and role, re-minted
//!   by the next lifecycle call once the clock has brought it near enough to its expiry that a
//!   delivery could outlast it ([`REFRESH_MARGIN`]). The one it replaces is given up in the
//!   credential store, so a request presenting it no longer verifies, and in the token
//!   service's registry, so it names no identity either.
//!
//! Minting needs the emulator's credential store, which only a call SERVING A REQUEST reaches:
//! the lifecycle calls that leave a pipe polling mint it ([`open_for_pipe`], through
//! [`super::data_plane::drive_pipe`]) and the poller — a loop the clock runs rather than a
//! request — calls with the session that is held ([`held_for_pipe`]), exactly as every other
//! holder of a role session in this tree does.
//!
//! Where nothing can be SHOWN about the role — this emulator's IAM holds no record of it (an
//! execution role is routinely provisioned apart from the client that creates the pipe, which
//! is why a pipe naming one is still brought up), the account holds another role behind that
//! ARN now, there is no token service to mint a session with, or no session is held yet — the
//! calls are signed with the credential the framework hands this emulator's handlers, which is
//! what every other in-process call between two of its services presents. Refusing a delivery
//! because no session could be opened would withhold one AWS makes.
//!
//! The credential never reaches a caller: it is held by this crate, put on the `Authorization`
//! and session-token headers of the calls the stages make, and is in no response, log or
//! metric of this service.

use ::std::collections::BTreeMap;
use ::std::time::{Duration, SystemTime};

use ::emulator_server::CredentialStore;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;

use super::execution_role::IamState;

/// How long a minted session lasts.
///
/// `sts:AssumeRole` documents 3600 seconds as the default duration of a role session
/// ("`DurationSeconds` … Default: 3600 seconds"), and a session is never minted for longer
/// than the role itself admits (`Role$MaxSessionDuration`), so a role configured for a shorter
/// maximum gets a shorter session.
const SESSION_SECONDS: i32 = 3600;

/// The range `Role$MaxSessionDuration` may carry: "the maximum session duration (in seconds)
/// that you want to set for the specified role … Minimum value of 3600. Maximum value of
/// 43200" (`UpdateRole`'s own documentation of the member). A stored value outside it is not a
/// maximum AWS could have recorded, so it caps nothing here and the default duration stands.
const MAX_SESSION_DURATION_RANGE: ::std::ops::RangeInclusive<i32> = 3600..=43_200;

/// How much of a held session's life has to be left for a lifecycle call to keep it rather
/// than mint another.
///
/// A pipe's stages keep calling for as long as the pipe runs, so what makes a credential
/// unusable is the CLOCK: a session with less than this left is replaced while this service is
/// serving a request and can reach the credential store, rather than lapsing mid-delivery.
const REFRESH_MARGIN: Duration = Duration::from_secs(300);

/// The prefix the session name of a pipe's stages carries, naming the service that opened the
/// session.
const SESSION_NAME_PREFIX: &str = "Pipes-";

/// Longest role session name, in characters: `sts:AssumeRole`'s `RoleSessionName` is bounded
/// at 64, so a name assembled from a pipe name — which may be 64 characters on its own
/// (`PipeName`'s own `@length`) — is clipped to what the session can carry.
const MAX_SESSION_NAME_CHARS: usize = 64;

/// The name of the role SESSION the stages of the pipe `pipe_name` call under.
///
/// Named for the service that opened it and the pipe it was opened for, so the principal a
/// refusal of one of those calls blames — and the sender a delivered message records — says
/// which pipe made the call.
#[must_use]
pub fn session_name(pipe_name: &str) -> String {
    let name = format!("{SESSION_NAME_PREFIX}{pipe_name}");
    name.chars().take(MAX_SESSION_NAME_CHARS).collect()
}

/// The credential one pipe's stages sign their calls with, and the session it speaks for.
///
/// Its `Debug` form carries no secret: the id names the credential, which is what the session
/// is held and given up by.
#[derive(Clone)]
pub struct RoleSession {
    /// The access key id a call presents, which is what the serving side resolves the session
    /// by.
    pub access_key_id: String,
    /// The secret a call is signed with, and the session token it presents beside it.
    pub secret_access_key: String,
    pub session_token: String,
}

impl ::std::fmt::Debug for RoleSession {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("RoleSession")
            .field("access_key_id", &self.access_key_id)
            .finish_non_exhaustive()
    }
}

/// The sessions this emulator holds for the execution roles of its pipes, keyed by the role
/// and the pipe whose stages call under it.
///
/// Engine-scoped rather than a field of this service's own store, so holding one takes the
/// token service's lock and this small one and never this service's state guard. Bounded by
/// the store's own pipe count ([`super::MAX_PIPES`]) times the roles they have carried, and
/// every entry the clock has expired is given up on the next mint.
///
/// LOCK ORDER: the pipe's record is read and released FIRST, then the IAM record of the role,
/// then this store is taken, and the mint then takes the token service's registry, the
/// credential store and the IAM store it records the session in — the order [`open_for_pipe`]
/// takes them in, and the only order anything may.
#[derive(Debug, Default)]
pub struct PipeRoleSessions {
    /// One held session per (role ARN, pipe) pair, with what it was minted for and when it
    /// stops being valid.
    held: BTreeMap<(String, String), Held>,
}

/// One held session: what a call is signed with, which principal it speaks for and when it
/// stops being valid.
#[derive(Debug, Clone)]
struct Held {
    session: RoleSession,
    /// The unique id the account's IAM held the role under when this session was minted.
    /// "Deleting a role … will immediately invalidate any existing temporary credentials
    /// issued for that role", and a role created again under the same name is another
    /// principal, so a session is used only while the account still holds THAT role at the
    /// ARN.
    role_id: String,
    /// The instant the token service minted it to last until.
    expires_at: SystemTime,
}

/// The sessions store in the SAME shared engine, or `None` where the engine carries none.
#[must_use]
pub fn sessions_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<PipeRoleSessions>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<PipeRoleSessions>)
}

/// Open the session the stages of the pipe `pipe_name` call under while it runs as `role_arn`,
/// keeping the one that is held while it has a whole delivery's worth of life left.
///
/// Called by the lifecycle calls that leave a pipe polling, which are serving a request and so
/// reach the credential store the mint records the credential in. `None` wherever nothing can
/// be shown about the role (see the module docs), which leaves the stages signing with this
/// emulator's own credential.
pub fn open_for_pipe<Eng: Send + Sync + 'static>(
    engine: &Eng,
    store: &CredentialStore,
    role_arn: &str,
    pipe_name: &str,
    now: SystemTime,
) -> Option<RoleSession> {
    if role_arn.is_empty() {
        return None;
    }
    let role = held_role(engine, role_arn)?;
    let sessions = sessions_state(engine)?;
    let mut sessions = sessions.lock();
    // A session the clock has already expired is held by nobody: it is given up here, so a
    // credential no pipe presents stays in neither store for the life of the process.
    let expired: Vec<(String, String)> = sessions
        .held
        .iter()
        .filter(|(_, held)| held.expires_at <= now)
        .map(|(key, _)| key.clone())
        .collect();
    for stale in expired {
        if let Some(held) = sessions.held.remove(&stale) {
            forget(engine, store, &held.session.access_key_id);
        }
    }
    let key = (role.arn.clone(), pipe_name.to_string());
    // A held session is kept only while it has a whole delivery's worth of life left AND the
    // account still holds the very role it was minted for.
    let still_good = sessions
        .held
        .get(&key)
        .filter(|held| held.expires_at > now + REFRESH_MARGIN && held.role_id == role.id);
    if let Some(held) = still_good {
        return Some(held.session.clone());
    }
    let minted = mint(engine, store, &role, pipe_name, now)?;
    let session = minted.session.clone();
    // The session this one replaces is forgotten where it was held, so a credential no stage
    // presents any more stops being valid.
    if let Some(replaced) = sessions.held.insert(key, minted) {
        forget(engine, store, &replaced.session.access_key_id);
    }
    Some(session)
}

/// The session the stages of the pipe `pipe_name` sign their calls with RIGHT NOW, for the
/// role `role_arn` the pipe's record carries at this instant.
///
/// A pure read — it mints nothing and gives nothing up — because it is what the POLLER asks,
/// and a loop the clock runs reaches no credential store. `None` where no good session is
/// held: the pipe's stages then call with the credential the framework hands this emulator's
/// handlers (see the module docs).
#[must_use]
pub fn held_for_pipe(
    sessions: &::engine::ServiceState<PipeRoleSessions>,
    iam: Option<&::engine::ServiceState<IamState>>,
    role_arn: &str,
    pipe_name: &str,
    now: SystemTime,
) -> Option<RoleSession> {
    // The id the account holds the role under NOW, read before this store is taken: a session
    // of a role that has since been taken away — or created again under the same name, which
    // is another principal behind one ARN — is not one the pipe may call with.
    let role_id = iam?
        .lock()
        .roles
        .values()
        .find(|role| role.arn == role_arn)
        .map(|role| role.role_id.clone())?;
    let key = (role_arn.to_string(), pipe_name.to_string());
    let held = sessions.lock();
    held.held
        .get(&key)
        .filter(|held| held.expires_at > now && held.role_id == role_id)
        .map(|held| held.session.clone())
}

/// What the IAM store holds about one execution role, as a session of it is minted from.
struct ResolvedRole {
    /// The role's ARN, exactly as IAM holds it — the spelling a policy names it by, and the
    /// one the session's own ARN is shaped from.
    arn: String,
    /// Its unique id, which the session's own principal id is built from — the id
    /// `iam:GetRole` reports.
    id: String,
    /// The account whose IAM holds it, read off its ARN.
    account: String,
    /// "The maximum session duration (in seconds) that you want to set for the specified role"
    /// (`Role$MaxSessionDuration`), which caps the session minted here.
    max_session_duration: i32,
}

/// The role `role_arn` names, when the IAM store of this engine holds one under it.
///
/// `None` when nothing is known about the role: no IAM store on this engine, a value that
/// names no IAM role, or a name this account's IAM holds no role under.
fn held_role<Eng: Send + Sync + 'static>(engine: &Eng, role_arn: &str) -> Option<ResolvedRole> {
    let parsed = ::service_common::arn::parse(role_arn)?;
    let iam = super::execution_role::iam_state(engine)?;
    let held = iam.lock();
    let role = held.roles.values().find(|role| role.arn == role_arn)?;
    Some(ResolvedRole {
        arn: role.arn.clone(),
        id: role.role_id.clone(),
        account: parsed.account.to_string(),
        max_session_duration: role
            .max_session_duration
            .filter(|duration| MAX_SESSION_DURATION_RANGE.contains(duration))
            .unwrap_or(SESSION_SECONDS),
    })
}

/// Mint one session of `role` for the pipe `pipe_name`, through the token service's own mint.
fn mint<Eng: Send + Sync + 'static>(
    engine: &Eng,
    store: &CredentialStore,
    role: &ResolvedRole,
    pipe_name: &str,
    now: SystemTime,
) -> Option<Held> {
    let registry = sts_store::service_state(engine)?;
    let session_name = session_name(pipe_name);
    let identity = sts_store::Identity {
        // What `sts:GetCallerIdentity` reports for the credential under `UserId`, and what a
        // service serving one of these calls records about the caller: the role's own unique
        // id, a colon and the name the session was opened under.
        user_id: format!("{}:{session_name}", role.id),
        account: role.account.clone(),
        arn: ::service_common::iam_role::assumed_role_session_arn(&role.arn, &session_name),
    };
    let minted = sts_store::mint_role_session(
        engine,
        store,
        &registry,
        now,
        sts_store::NewSession {
            role_arn: Some(role.arn.clone()),
            // The id the account's IAM holds the role under, as this mint read it: the
            // session speaks for THAT principal, so deleting the role — or creating one again
            // under the same name, which is a new id behind the same ARN — takes this session
            // with it (`sts_store::Session::role_id`).
            role_id: Some(role.id.clone()),
            ..sts_store::NewSession::new(
                identity,
                sts_store::SessionKind::AssumedRole,
                SESSION_SECONDS.min(role.max_session_duration),
            )
        },
    )
    .ok()?;
    Some(Held {
        session: RoleSession {
            access_key_id: minted.credentials.access_key_id,
            secret_access_key: minted.credentials.secret_access_key,
            session_token: minted.credentials.session_token,
        },
        role_id: role.id.clone(),
        expires_at: minted.session.expires_at,
    })
}

/// Forget a session this module minted, in both stores that held it: the credential store (so
/// a request presenting it no longer verifies) and the token service's own registry (so it
/// names no identity either).
fn forget<Eng: Send + Sync + 'static>(engine: &Eng, store: &CredentialStore, access_key_id: &str) {
    sts_store::forget_audited_session(engine, access_key_id);
    match sts_store::service_state(engine) {
        Some(registry) => registry.lock().discard(access_key_id, store),
        None => {
            let _ = store.delete(access_key_id);
        }
    }
}
