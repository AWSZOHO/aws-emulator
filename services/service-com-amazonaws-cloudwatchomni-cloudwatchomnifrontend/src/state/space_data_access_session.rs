// SPDX-License-Identifier: CC0-1.0

//! WHAT the temporary credentials `GetSpaceDataAccess` returns ARE: a session of the
//! space's own data access role, CAPPED by a session policy over the requested actions.
//!
//! "Returns temporary credentials for working with data in a space, limited to the actions
//! you request" (`GetSpaceDataAccess`), and the role those credentials work with the data as
//! is the one the space was created with ("the IAM role that grants access to the data in
//! the space", `CreateSpaceInput$dataAccessRoleArn`). So what the holder may then do is what
//! THAT role's policies allow — "the temporary security credentials … have the permissions
//! of the role" (`sts:AssumeRole`) — narrowed to the actions the request asked for, which is
//! what makes them data-access credentials rather than the role itself.
//!
//! The narrowing is a SESSION POLICY, the one mechanism AWS caps a vended session's
//! permissions with: "the resulting session's permissions are the intersection of the role's
//! identity-based policies and the session policies" (`AssumeRoleRequest$Policy`). It is
//! recorded on the session the token service holds, through the shared role-session mint
//! ([`sts_store::mint_role_session`]), because the service that MINTS a session is not the
//! service that serves the calls made with it: a later request signed with these credentials
//! is resolved as a session of the space's data access role wherever it lands, and
//! `sts:GetCallerIdentity` under them answers that session's assumed-role ARN.
//!
//! Minting a bare credential instead would hand out a session that speaks for nobody, which
//! every service serves as the ambient account identity: account-wide authority, the
//! opposite of a credential scoped to one space's data.
//!
//! LOCK ORDER: this reaches the token service's and IAM's stores, so it is called with THIS
//! service's own store guard given up.

use ::std::time::SystemTime;

use ::emulator_server::CredentialStore;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;

/// What one issue is asked for: the role the credentials are a session of, the scope that
/// caps them, how long they last and the name of the session itself.
#[derive(Debug, Clone)]
pub struct SpaceDataAccessPlan {
    /// The `dataAccessRoleArn` of the space the credentials are issued for.
    pub role_arn: String,
    /// The policy document the requested actions render as
    /// ([`super::data_access_scope_policy`]), which caps what the role's own policies allow.
    pub scope_policy: String,
    /// The lifetime the issue settled on, in seconds.
    pub duration_seconds: i32,
    /// The name of the session, which its own ARN carries. Minted per call
    /// ([`mint_data_access_session_name`]), because each call returns credentials of its
    /// own.
    pub session_name: String,
}

/// One issued session: the credential material to report, and the identity it speaks for.
#[derive(Debug, Clone)]
pub struct VendedSpaceDataAccess {
    pub access_key_id: String,
    pub secret_access_key: String,
    pub session_token: String,
    /// `arn:aws:sts::<account>:assumed-role/<role name>/<session name>` — the ARN
    /// `sts:GetCallerIdentity` reports for these very credentials.
    pub session_arn: String,
}

/// A fresh name for the session one `GetSpaceDataAccess` issues credentials for.
///
/// Each call returns a credential set of its own, so each carries a session name of its own:
/// the ARN `sts:GetCallerIdentity` reports for one call's credentials names no other call's.
/// Minted from the same source as this service's resource ids, so two names are distinct
/// whatever the clock reports.
pub fn mint_data_access_session_name() -> String {
    format!("{DATA_ACCESS_SESSION_NAME_PREFIX}{}", super::mint_alert_id())
}

/// What a data-access session's name opens with, so the ARN of one names the call it belongs
/// to.
const DATA_ACCESS_SESSION_NAME_PREFIX: &str = "omni-space-data-access-";

/// Mint the session `plan` describes, and record it everywhere a request signed with it is
/// resolved from.
///
/// `None` when no session of that role can be recorded at all — a `role_arn` that is not an
/// IAM role ARN, an engine carrying no token-service store, or a bounded session registry
/// with no room left. The caller then issues NOTHING: a credential this emulator cannot
/// scope to the space's role is a credential that would act as the whole account.
///
/// Generic only in its FRAME: the engine is narrowed to the one concrete engine this
/// emulator's stores live in before anything is minted, so the body below is compiled once for
/// the whole workspace rather than once per engine type a caller names.
pub fn vend<Eng: Send + Sync + 'static>(
    engine: &Eng,
    credential_store: &CredentialStore,
    now: SystemTime,
    plan: &SpaceDataAccessPlan,
) -> Option<VendedSpaceDataAccess> {
    let engine = (engine as &dyn ::std::any::Any).downcast_ref::<::engine::InMemoryEngine>()?;
    vend_in(engine, credential_store, now, plan)
}

/// [`vend`]'s body, over the one concrete engine (see its note).
fn vend_in(
    engine: &::engine::InMemoryEngine,
    credential_store: &CredentialStore,
    now: SystemTime,
    plan: &SpaceDataAccessPlan,
) -> Option<VendedSpaceDataAccess> {
    let role = sts_store::parse_role_arn(&plan.role_arn)?;
    // The role's own id when the account's IAM holds the role, and the id STS derives from
    // the ARN otherwise: a space may name a role provisioned out of band.
    let iam_role_id = iam_role_id(engine, &plan.role_arn);
    let role_id = iam_role_id
        .clone()
        .unwrap_or_else(|| sts_store::role_id(&plan.role_arn));
    let session_arn = sts_store::sts_arn(
        &role.account,
        &format!("assumed-role/{}/{}", role.name, plan.session_name),
    );
    let identity = sts_store::Identity {
        user_id: format!("{role_id}:{}", plan.session_name),
        account: role.account,
        arn: session_arn.clone(),
    };
    let registry = sts_store::service_state(engine)?;
    let minted = sts_store::mint_role_session(
        engine,
        credential_store,
        &registry,
        now,
        sts_store::NewSession {
            // "limited to the actions you request": the cap is the whole point of the issue.
            policies: sts_store::SessionPolicies {
                inline: Some(plan.scope_policy.clone()),
                managed_arns: Vec::new(),
                // The credentials stand for the space's data access role, so they keep that
                // role's permissions and the inline cap above narrows them: an empty scope
                // would withhold nothing rather than grant nothing, which is what this flag
                // tells apart ([`sts_store::SessionPolicies::none_means_no_permissions`]).
                none_means_no_permissions: false,
                ..sts_store::SessionPolicies::default()
            },
            role_arn: Some(plan.role_arn.clone()),
            // The id the account's IAM holds the role under, as this mint read it: the
            // session speaks for THAT principal, so deleting the role — or creating one again
            // under the same name, which is a new id behind the same ARN — takes this session
            // with it. `None` for a role the account's IAM holds no record of, which names no
            // principal of the account that could be taken away
            // (`sts_store::Session::role_id`).
            role_id: iam_role_id,
            ..sts_store::NewSession::new(
                identity,
                sts_store::SessionKind::AssumedRole,
                plan.duration_seconds,
            )
        },
    )
    .ok()?;
    Some(VendedSpaceDataAccess {
        access_key_id: minted.credentials.access_key_id,
        secret_access_key: minted.credentials.secret_access_key,
        session_token: minted.credentials.session_token,
        session_arn,
    })
}

/// Give up a session this module issued, and the credential material with it — for a set the
/// clock has made spent, for a space that has been deleted, and for an issue this service
/// decided, after minting, that it cannot honour.
///
/// The session is discarded through the registry that holds it, so nothing is left behind
/// that a later request could be resolved against; a credential store that no longer holds
/// the material is already in the state this asks for.
pub fn forget<Eng: Send + Sync + 'static>(
    engine: &Eng,
    credential_store: &CredentialStore,
    access_key_id: &str,
) {
    match (engine as &dyn ::std::any::Any).downcast_ref::<::engine::InMemoryEngine>() {
        Some(engine) => forget_in(engine, credential_store, access_key_id),
        None => {
            let _ = credential_store.delete(access_key_id);
        }
    }
}

/// [`forget`]'s body, over the one concrete engine (see [`vend`]'s note).
fn forget_in(
    engine: &::engine::InMemoryEngine,
    credential_store: &CredentialStore,
    access_key_id: &str,
) {
    match sts_store::service_state(engine) {
        Some(registry) => registry.lock().discard(access_key_id, credential_store),
        None => {
            let _ = credential_store.delete(access_key_id);
        }
    }
}

/// The id the account's IAM holds for the role `role_arn`, and `None` when that store holds
/// no such role.
fn iam_role_id(engine: &::engine::InMemoryEngine, role_arn: &str) -> Option<String> {
    sts_store::iam_state(engine).and_then(|iam| {
        let store = iam.lock();
        store
            .roles
            .values()
            .find(|role| role.arn == role_arn)
            .map(|role| role.role_id.clone())
    })
}
