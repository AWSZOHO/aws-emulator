// SPDX-License-Identifier: CC0-1.0

//! Whether the principal that signed a request to a workspace's Prometheus API may perform
//! that endpoint's action on that workspace.
//!
//! THE RULE: every request this service's data plane serves is decided, after the router has
//! authenticated it and BEFORE the endpoint runs, against the identity-based policies in force
//! on the signing principal together with the resource-based policy the addressed workspace
//! carries (`PutResourcePolicy` — "Creates or updates a resource-based policy for an Amazon
//! Managed Service for Prometheus workspace"). IAM's own order decides it: an explicit `Deny`
//! in either kind of document refuses the request whatever any grant says, an `Allow` in
//! either grants it, and a request no readable statement allows falls to IAM's default deny
//! and is refused HTTP 403 `AccessDeniedException` — the common error this service's model
//! binds to every operation — with NOTHING of the endpoint run: no sample is stored and no
//! query is evaluated.
//!
//! The pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for, read from the SAME
//!    record `sts:GetCallerIdentity` answers from ([`sts_store::resolve_caller`]) for a session
//!    credential, else the IAM user that owns a long-term key, else the account's own
//!    published credential, so the principal a refusal blames is the one the caller reads
//!    back for the credentials it signed with;
//! 2. **what that principal may do** — the identity-based documents the IAM store holds for
//!    it and the permissions boundary that caps them, read through the IAM service's OWN
//!    accessors (`principal_policies`, `permissions_boundary_document`), so a document
//!    `iam:PutRolePolicy` wrote takes effect on the next request and deleting it lifts it
//!    again;
//! 3. **what the WORKSPACE allows** — the document `PutResourcePolicy` stored on the
//!    addressed workspace ([`InForce::of`]), so a replacement document is in force for every
//!    later request and a delete lifts the grant;
//! 4. **the decision** — [`::service_common::iam_authorization`], the tree's ONE evaluation of
//!    policy documents against `(action, resource)`, so this plane and every other gate handed
//!    the same documents answer alike.
//!
//! Only the store LOOKUPS live here; neither the decision nor the readings of a principal ARN
//! do. That is the split every other gate in this tree makes, and the lookups stay in this
//! crate because hoisting them into `service-common` would make every service that depends on
//! that crate link the IAM and STS service crates.
//!
//! ## What a request is judged against
//!
//! The ACTION is the one this endpoint's requests are published under in this service's own
//! action namespace ([`crate::service::prometheus_plane::ApiEndpoint::action`]), which is also
//! the namespace a request to it is signed for.
//!
//! The RESOURCE is the addressed workspace's ARN, the only ARN this namespace publishes for a
//! workspace, so a statement scoped to one workspace covers that workspace alone. A workspace
//! this Region does not hold is decided against the ARN this Region would hold it under: there
//! is nothing to read it from, and the caller learns nothing from the verdict about whether
//! the workspace exists, since the decision is taken before the endpoint resolves it.
//!
//! ## The callers this gate does not bound
//!
//! * **The account's own published credential.** A request whose access key id neither STS nor
//!   IAM holds a record for resolves to [`sts_store::ambient_identity`], which is not a
//!   principal the IAM store holds policies for — the position AWS account root credentials
//!   are in. Such a request is allowed, and an explicit `Deny` naming the account still
//!   refuses it.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed policy
//!   belongs to AWS rather than to the account, so the IAM store holds no document for it;
//!   refusing on a grant this emulator cannot see would deny access AWS permits. An explicit
//!   `Deny` in a document that CAN be read still refuses, and a permissions boundary the store
//!   DOES hold still caps the grant.
//!
//! An expired session credential speaks for nobody: it carries no document, so every action it
//! asks for falls to the default deny, and the refusal names that state rather than the key it
//! presented, which this module never quotes back.

use ::std::time::SystemTime;

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};
use ::smithy_server_runtime::OperationContext;

use crate::state::{
    ComAmazonawsAmpAmazonprometheusserviceState as AmpState, POLICY_STATUS_ACTIVE,
    POLICY_STATUS_UPDATING,
};

/// What a refusal names as the principal of a request whose session credential has already
/// expired: that credential speaks for nobody, and the key it presented is not quoted back.
const EXPIRED_CREDENTIAL_PRINCIPAL: &str = "an expired session credential";

/// One refused request: the sentence it is refused with. The status and the error's wire name
/// belong to the envelope the plane answers in, which composes them once.
#[derive(Debug, Clone)]
pub(super) struct Denial {
    /// What the caller is told: who was refused, which action, on which resource, and which of
    /// IAM's rules withheld the grant.
    pub(super) message: String,
}

/// What ONE request's authorization decision is made from, read under this service's own store
/// guard and decided with none held.
#[derive(Debug, Clone)]
pub(super) struct InForce {
    /// The resource the decision is about: the addressed workspace's ARN.
    resource: String,
    /// The resource-based policy document in force on that workspace, when it carries one.
    document: Option<String>,
}

impl InForce {
    /// What this service's records say about a request addressing `workspace_id` in `region`.
    ///
    /// A pure READ of this service's store: it materialises nothing and writes nothing, so
    /// asking changes nothing a later caller sees.
    ///
    /// The document is taken from the workspace the Region holds, and only while the policy on
    /// it is in force: `PutResourcePolicy` answers a fresh policy `CREATING` ("Resource-based
    /// Policy is being created. Update/Deletion is disallowed until Resource-based Policy is
    /// ACTIVE and Workspace is ACTIVE"), so a policy that has not reached `ACTIVE` is not yet a
    /// grant, and one `DELETING` is on its way out. A Region that holds no such workspace holds
    /// no document either, and the decision rests on the caller's own policies.
    pub(super) fn of(store: &AmpState, region: &str, workspace_id: &str) -> Self {
        let held = store.region(region).workspaces.get(workspace_id);
        Self {
            resource: held.map_or_else(
                || crate::state::workspace_arn(region, workspace_id),
                |workspace| workspace.arn.clone(),
            ),
            document: held
                .and_then(|workspace| workspace.policy.as_ref())
                .filter(|policy| {
                    policy.status_code == POLICY_STATUS_ACTIVE
                        || policy.status_code == POLICY_STATUS_UPDATING
                })
                .map(|policy| policy.policy_document.clone()),
        }
    }
}

/// Whether this request may perform `action` on the workspace it addressed, deciding `Ok(())`
/// for one the documents in force permit and the refusal otherwise.
///
/// Call it with NO guard of this service's store held: the IAM and STS stores are read under
/// their own locks. Call it BEFORE the endpoint runs, so a refused request stores nothing and
/// evaluates nothing.
///
/// Resolving the caller goes through STS's own `resolve_caller`, which first materialises the
/// session expiries the clock has already made due; that write was owed at the same instant
/// whether or not anybody called, which is why a reporting endpoint of this plane may take this
/// decision too.
pub(super) fn decided<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    action: &str,
    in_force: &InForce,
) -> Result<(), Denial> {
    let resource = in_force.resource.as_str();
    let caller = caller(engine, ctx);
    let refusal = |reason: &str| {
        Err(Denial {
            message: iam::not_authorized_by_identity_policy(&caller.arn, action, resource, reason),
        })
    };
    // The principal spellings travel with the request because that is what a resource-based
    // statement's `Principal` element is matched against; an identity-based document states no
    // such element, so for those the decision rests on the action and the resource. The
    // caller's OWN spellings are what a GRANT is decided under, because a statement naming the
    // account delegates to that account's own policies rather than granting.
    let granting = iam::Request::new(action, resource, &caller.principals);
    // Every spelling, the account's included: a statement that DENIES the account denies each
    // of its principals.
    let mut named = caller.principals.clone();
    named.extend(iam::account_principals(&caller.arn));
    let denying = iam::Request::new(action, resource, &named);

    // An explicit `Deny` in the workspace's own policy refuses whatever any grant says — the
    // caller's identity-based `Allow` for this action among them, and the account's own
    // credential, which the rest of this gate does not bound.
    if in_force
        .document
        .as_deref()
        .is_some_and(|document| iam::resource_decision(document, &denying) == Decision::Denied)
    {
        return refusal(iam::RESOURCE_POLICY_EXPLICIT_DENY);
    }
    let identity_said = iam::identity_decision(&caller.documents, &granting);
    // Taken before any grant is read, so an explicit `Deny` in a document that CAN be read
    // refuses the request whatever else the principal carries — including a grant this emulator
    // cannot read, which only lifts the DEFAULT deny of a request no readable statement allows
    // (see the module docs).
    if identity_said == Decision::Denied {
        return refusal(iam::IDENTITY_POLICY_EXPLICIT_DENY);
    }
    // A grant in the workspace's policy names this principal directly, and "a permissions
    // boundary does not limit the permissions granted to the entity by a resource-based policy
    // that names it as a principal" (IAM, permissions boundaries): such a grant stands on its
    // own, so a principal holding no identity-based policy at all is served.
    if in_force
        .document
        .as_deref()
        .is_some_and(|document| iam::resource_decision(document, &granting) == Decision::Allowed)
    {
        return Ok(());
    }
    if !(iam::is_allowed(identity_said, Decision::NotStated) || caller.identity_is_unbounded()) {
        return refusal(&iam::no_identity_policy_allows(action));
    }
    // "A permissions boundary sets the maximum permissions that an identity-based policy can
    // grant" (IAM, permissions boundaries): a grant the boundary does not also allow is not a
    // permission the principal has. The account's own credential carries none.
    if let Some(boundary) = &caller.boundary {
        let reason = match iam::identity_decision(::std::slice::from_ref(boundary), &granting) {
            Decision::Allowed => return Ok(()),
            // An explicit deny is a fact about the boundary document, so the refusal names it;
            // a boundary that merely states nothing withheld the grant the identity-based
            // policies gave.
            Decision::Denied => iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY.to_string(),
            Decision::NotStated => iam::no_permissions_boundary_allows(action),
        };
        return refusal(&reason);
    }
    Ok(())
}

/// The principal a request speaks for, and everything the decision is made from.
#[derive(Debug, Clone, Default)]
struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
    arn: String,
    /// Every spelling of the principal a resource-based statement may name: the session ARN STS
    /// reports, and the ARN of the IAM role behind an assumed-role session.
    principals: Vec<String>,
    /// The identity-based policy documents in force on the principal.
    documents: Vec<String>,
    /// The permissions boundary in force on the principal, when it carries one whose document
    /// this emulator holds.
    boundary: Option<String>,
    /// Set when this request presents the account's own published credential, which holds no
    /// IAM policies (see the module docs).
    account_credential: bool,
    /// Set when the principal has a policy attached whose document the IAM store does not hold
    /// — an AWS-managed policy (see the module docs).
    unreadable_attachment: bool,
}

impl Caller {
    /// Whether nothing the identity-based decision found can refuse this caller once no
    /// readable document DENIES the action: the account's own credential, which holds no IAM
    /// policies, or a principal carrying a grant this emulator cannot read.
    fn identity_is_unbounded(&self) -> bool {
        self.account_credential || self.unreadable_attachment
    }

    /// Read what the IAM identity `identity_arn` names may do, through the IAM service's OWN
    /// accessors: the documents in force on it, whether it carries an attachment whose document
    /// this emulator cannot read, and the permissions boundary that caps it.
    fn read_policies_of(
        &mut self,
        store: &iam_store::ComAmazonawsIamAwsidentitymanagementv20100508State,
        identity_arn: &str,
    ) {
        if let Some(policies) = store.principal_policies(identity_arn) {
            self.documents = policies.documents;
            // An attachment the collection resolved no document for is an entry of AWS's own
            // catalog this emulator does not carry: a grant it cannot read.
            self.unreadable_attachment = !policies.uncarried.is_empty();
        }
        self.boundary = store.permissions_boundary_document(identity_arn);
    }
}

/// The principal this request speaks for, with the identity-based policies in force on it.
fn caller<Eng: Send + Sync + 'static>(engine: &Eng, ctx: &OperationContext<'_>) -> Caller {
    let access_key_id = ::service_common::request_access_key_id(ctx.parts());
    let identity = match sts_store::service_state(engine) {
        Some(sts) => sts_store::resolve_caller(
            &mut sts.lock(),
            &access_key_id,
            SystemTime::now(),
            ctx.credential_store(),
        ),
        // No STS store on this engine: the only identity a request can present is the account's
        // own published credential, which holds no identity policy.
        None => Ok(sts_store::ambient_identity()),
    };
    // An expired session credential speaks for nobody: it carries no document and no principal
    // spelling, so every action it asks for falls to the default deny — and the refusal names
    // the credential's STATE rather than the key id that was presented, which this module never
    // quotes back.
    let identity = match identity {
        Ok(identity) => identity,
        Err(_expired) => {
            return Caller {
                arn: EXPIRED_CREDENTIAL_PRINCIPAL.to_string(),
                ..Caller::default()
            }
        }
    };
    let mut caller = Caller {
        account_credential: identity.arn == sts_store::ambient_identity().arn,
        principals: vec![identity.arn.clone()],
        arn: identity.arn,
        ..Caller::default()
    };
    let Some(iam) = iam_store::service_state(engine) else {
        return caller;
    };
    let store = iam.lock();
    // A LONG-TERM access key: STS's store holds SESSIONS, so its answer for a key it never
    // minted is the account's ambient identity — but IAM's store maps an access key id to the
    // user that owns it (the map `iam:GetUser` resolves a caller through), so a request signed
    // with one speaks for THAT user and is judged on the user's policies.
    if caller.account_credential {
        if let Some(user) = store
            .access_keys
            .get(&access_key_id)
            .and_then(|record| store.users.get(&record.user_key))
        {
            caller.account_credential = false;
            caller.arn = user.arn.clone();
            caller.principals = vec![user.arn.clone()];
        }
    }
    // Which IAM identity the principal's policies are held under is read through the tree's
    // shared readings of a principal ARN.
    if let Some(role_name) = ::service_common::iam_role::assumed_role_session_role_name(&caller.arn)
    {
        // An assumed-role session's permissions are the ROLE's, and the role is addressed by the
        // ARN the account holds it under — which carries its PATH, where the session ARN does
        // not.
        if let Some(role_arn) = store
            .roles
            .get(&iam_store::name_key(role_name))
            .map(|held| held.arn.clone())
        {
            caller.read_policies_of(&store, &role_arn);
            // A statement's `Principal` element names a ROLE by that same ARN, and such a
            // statement covers every session of the role ("the principals in the policy include
            // the role"), so the session is named by both spellings and both travel with the
            // request — which is what a resource-based grant is matched against.
            if !caller.principals.contains(&role_arn) {
                caller.principals.push(role_arn);
            }
        }
    } else if ::service_common::iam_role::user_name(&caller.arn).is_some() {
        // An IAM user's permissions are its own, under the ARN it was resolved by.
        let user_arn = caller.arn.clone();
        caller.read_policies_of(&store, &user_arn);
    }
    caller
}
