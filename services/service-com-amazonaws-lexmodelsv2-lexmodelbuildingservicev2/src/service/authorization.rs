// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets a request to this control plane perform the action it asks for — the
//! authorization step taken in front of every operation, before it reads or writes anything.
//!
//! AWS decides authorization at the IAM layer, ahead of the service looking at what a handler
//! would do, so a caller that no policy allows the action to is told it is not authorized
//! rather than told anything about the resource it named, and the call changes nothing: no
//! bot is minted, no status moves, nothing is read back. Without that decision a resource
//! policy grants nothing, because nothing was ever denied.
//!
//! Three pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for: the session STS minted
//!    that key for (`sts_store::resolve_caller`, the same record `sts:GetCallerIdentity`
//!    answers from, so the principal a refusal blames is the one the caller reads back for
//!    the credentials it signed with), else the IAM user that owns the long-term key, else
//!    the account's own published credential;
//! 2. **what it may do** — the identity-based policy documents the IAM store holds for that
//!    principal and the permissions boundary that caps them, read through the IAM service's
//!    OWN accessors (`principal_policies`, `permissions_boundary_document`) so a document
//!    `iam:PutRolePolicy` wrote takes effect on the next request; and the RESOURCE-based
//!    policy this control plane holds for the resource addressed
//!    ([`crate::state::ResourcePolicy`]), which is what `CreateResourcePolicy`,
//!    `UpdateResourcePolicy` and the statement calls write;
//! 3. **the decision** — [`::service_common::iam_authorization`], the ONE shared evaluation
//!    of those documents against `(action, resource, principals)`, so this service and every
//!    other one handed the same documents answer alike: an explicit `Deny` wins, an `Allow`
//!    about the request in either the identity's documents or the resource's policy grants
//!    it, and with neither the request falls to IAM's default deny.
//!
//! Only the store LOOKUPS live here; neither the decision nor its sentence does. The IAM and
//! STS lookups stay in this crate because hoisting them into `service-common` would make
//! every service that depends on that crate link those two service crates.
//!
//! ## The action and the resource
//!
//! The action is `lex:<OperationName>` — this service's `arnNamespace`, which is also its
//! `sigv4Name` (`smithy_query(query="service_info")`) — read off the request's own resolved
//! identity rather than restated here, so one statement scoped to this service's actions
//! covers every operation of it and nothing outside it.
//!
//! An operation whose own work also performs OTHER actions of this service asks for each of
//! them BESIDE its own, and any one withheld refuses the call: deleting a bot or an alias of one
//! removes the resource policy attached to it, which is the work `lex:DeleteResourcePolicy` is
//! the permission for, and the automated chatbot designer writes the intents, slots and slot
//! types it proposes into the locale it was started for ([`ALSO_PERFORMED`]). All of them are
//! decided before the operation runs, so a caller allowed only some of them changes nothing.
//!
//! The resource is the one the REQUEST addresses ([`judged_resource`]): the ARN of the bot or
//! bot alias its URI names, in this control plane's own two ARN spellings
//! (`crate::state::policy_resource`), and [`ANY_RESOURCE`] for a request that addresses no
//! single resource of its own. Taking it from the request rather than from a stored record is
//! what keeps the decision independent of whether that resource exists, which is also what
//! keeps a refused call from telling an unauthorized caller whether it does.
//!
//! A request judged against [`ANY_RESOURCE`] — a create, a listing, a job addressed by an id
//! this control plane publishes no ARN for — is asked the weaker GRANT question
//! `iam_authorization` states for a gate that does not know the resource ARN: whether any
//! readable `Allow` covers the action at all. Refusing them on the resource element instead
//! would deny calls AWS permits. The DENY question is always decided against the resource, so
//! a `Deny` scoped to the ARN a request does carry still refuses it.
//!
//! ## The callers this gate does not bound
//!
//! * **The account's own published credential.** A request whose access key id neither STS
//!   nor IAM holds a record for resolves to the account's own identity, which is not a
//!   principal the IAM store holds policies for — the position AWS account root credentials
//!   are in. Such a request is allowed unless a readable document explicitly denies it.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed policy
//!   belongs to AWS rather than to this account, so the IAM store holds no document for it;
//!   refusing on a grant this emulator cannot see would deny access AWS permits. An explicit
//!   `Deny` in a document that CAN be read still refuses, and a permissions boundary the
//!   store DOES hold still caps the grant.
//! * **An engine carrying no STS or IAM store**, where no session and no role can exist.
//!
//! An expired session credential speaks for nobody: it carries no documents and no principal
//! spelling, so every action it asks for is refused. (A session the authenticating layer has
//! already refused never reaches a handler at all.)

use std::sync::Arc;
use std::time::SystemTime;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use ::aws_smithy_types::body::SdkBody;
use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

/// The resource IAM writes for a request that addresses no single resource of this service.
pub const ANY_RESOURCE: &str = "*";

/// The wire name of the refusal this gate answers with.
///
/// This model declares no access-denied shape of its own
/// (`smithy_query(query="shape",shape="AccessDeniedException")` finds none), so the refusal
/// is the AUTHORIZATION layer's rather than one of this service's modelled errors, and is
/// rendered here in the `restJson1` envelope this service's other pre-dispatch refusals are
/// rendered in.
const ACCESS_DENIED_EXCEPTION: &str = "AccessDeniedException";

/// The status this service's recorded authorization refusal carries.
const ACCESS_DENIED_STATUS: u16 = 400;

/// What a refusal names as the principal of a request whose session credential has already
/// expired: that credential speaks for nobody, and the key it presented is not quoted back.
const EXPIRED_CREDENTIAL_PRINCIPAL: &str = "an expired session credential";

/// The URI segment the aliases of a bot live under, which is what makes a request's resource
/// the ALIAS rather than the bot above it.
///
/// Source: this model's own routes (`smithy_query(query="digest")`) — every bot alias
/// operation is bound under `/bots/{botId}/botaliases…`.
const BOT_ALIASES_SEGMENT: &str = "botaliases";

/// The URI segments whose label IS an ARN: the resource-policy space and the tagging space,
/// whose `{resourceArn}` / `{resourceARN}` label carries the ARN of the resource the call is
/// about (`smithy_query(query="digest")`).
const ARN_LABEL_SEGMENTS: &[&str] = &[POLICY_SEGMENT, TAGS_SEGMENT];

/// The resource-policy space of [`ARN_LABEL_SEGMENTS`], whose ARN names a bot or an alias of
/// one — the resources a resource policy is attached to.
const POLICY_SEGMENT: &str = "policy";

/// The tagging space of [`ARN_LABEL_SEGMENTS`], whose ARN names any resource of this control
/// plane that carries tags.
const TAGS_SEGMENT: &str = "tags";

/// The URI segment the bots of this control plane live under, and so the space whose label is
/// a `botId` this service minted.
const BOTS_SEGMENT: &str = "bots";

/// One refused request: the sentence IAM states the refusal with, and nothing else — the
/// status and the error shape are this module's constants.
#[derive(Debug, Clone)]
pub struct Denial {
    /// What the caller is told: who was refused, which action, on which resource when the
    /// request addressed one, and which of IAM's rules refused it.
    pub message: String,
}

/// What a request's URI addresses, in the form the decision needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Addressed {
    /// An ARN the request itself carries, which is already the whole resource: the
    /// resource-policy and tagging spaces address their target that way.
    Arn(String),
    /// A resource of THIS control plane, in the ARN spelling its own operations mint for it.
    Resource(crate::state::PolicyResource),
    /// The request addresses no single resource of its own — a create, a listing, a job
    /// addressed by an id this control plane publishes no ARN for — so the action is judged
    /// against [`ANY_RESOURCE`], which is how IAM writes the resource of such a request.
    Any,
}

/// The resource this request is judged against: the ARN of the bot or bot alias its URI
/// addresses, else [`ANY_RESOURCE`].
///
/// The ARN is built in this control plane's own spellings — `bot/{botId}` and
/// `bot-alias/{botId}/{botAliasId}` — for the Region the request was signed for, so a policy
/// written about the ARN a client holds covers exactly the calls that address it. A request
/// whose URI label already IS an ARN (the policy and tagging spaces) is judged against that
/// ARN as the caller spelled it.
#[must_use]
pub fn judged_resource(ctx: &OperationContext<'_>, req: &RtRequest) -> String {
    match addressed(::service_common::request_path(req.uri())) {
        Addressed::Arn(arn) => arn,
        Addressed::Resource(resource) => ::emulator_server::emulator_arn(
            crate::state::LEX_ARN_VENDOR,
            &crate::state::request_region(ctx.parts()),
            &resource.policy_key(),
        ),
        Addressed::Any => ANY_RESOURCE.to_string(),
    }
}

/// What the URI `path` addresses.
///
/// The spaces this model's operations are bound to (`smithy_query(query="digest")`): `/bots…`
/// (a bot, its versions, its locales and everything defined in them, and its aliases),
/// `/policy/{resourceArn}…` and `/tags/{resourceARN}` (whose label IS the target's ARN), and
/// the job spaces `/exports`, `/imports`, `/testsets`, `/testexecutions`,
/// `/testsetdiscrepancy`, `/testsetgenerations`, `/builtins` and `/createuploadurl`, whose
/// labels are ids this control plane publishes no ARN spelling for and which therefore
/// address no resource a statement can be scoped to.
fn addressed(path: &str) -> Addressed {
    let segment = |index: usize| {
        ::service_common::nth_path_segment(path, index)
            .filter(|segment| !segment.is_empty())
            .map(::service_common::percent_decode_path_label)
    };
    let Some(space) = segment(0) else {
        return Addressed::Any;
    };
    // The spaces whose label is the ARN of the resource the call is about: it is already the
    // whole resource, and a label that is not an ARN of this service addresses none. Which
    // ARNs a space admits is the space's own: a POLICY is attached to a bot or an alias of
    // one, while a TAGGING call reaches every resource this service names by ARN.
    if ARN_LABEL_SEGMENTS.contains(&space.as_str()) {
        let names_a_resource = |arn: &str| match space.as_str() {
            TAGS_SEGMENT => crate::state::tagged_resource(arn).is_some(),
            _ => crate::state::policy_resource(arn).is_some(),
        };
        return match segment(1) {
            Some(arn) if names_a_resource(&arn) => Addressed::Arn(arn),
            _ => Addressed::Any,
        };
    }
    if space != BOTS_SEGMENT {
        return Addressed::Any;
    }
    // A bot is addressed by the id this service minted for it, so a request carrying none
    // addresses no bot: a create names the bot it will mint an id for only once that id
    // exists, and a listing names every bot of the account.
    let Some(bot_id) = segment(1) else {
        return Addressed::Any;
    };
    Addressed::Resource(match (segment(2).as_deref(), segment(3)) {
        (Some(BOT_ALIASES_SEGMENT), Some(bot_alias_id)) => crate::state::PolicyResource::BotAlias {
            bot_id,
            bot_alias_id,
        },
        // Everything else a bot's URI space holds — its versions, its locales and everything
        // defined in them, and the alias COLLECTION — is addressed under the bot itself,
        // which is the resource those calls name.
        _ => crate::state::PolicyResource::Bot { bot_id },
    })
}

/// Authorize this request, where `operation` is the operation's own name
/// ([`smithy_server_runtime::Operation::NAME`], which is also the routing key the model names
/// it by) and `resource` the ARN the request ADDRESSES ([`judged_resource`]).
///
/// `Ok(())` for a request IAM permits (and for every caller this gate does not bound, see the
/// module docs); the refusal otherwise. Taken BEFORE the operation runs, so a refused request
/// reads and writes nothing.
///
/// Resolving the caller goes through STS's own `resolve_caller`, which first materialises the
/// session expiries the clock has already made due; that write is owed at the same instant
/// whether or not anybody called, which is why a REPORTING operation of this service takes
/// this decision too.
pub fn authorize<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    operation: &str,
    resource: &str,
) -> Result<(), Denial> {
    let caller = caller(engine, ctx);
    let attached = attached_policy(engine, resource);
    let documents = iam::prepare_documents(&caller.documents);
    // EVERY action the call asks for, and any one withheld refuses it: an operation whose own
    // work also performs other actions of this service needs those as well
    // ([`ALSO_PERFORMED`]).
    for action in authorized_actions(ctx, operation) {
        decide(&caller, &documents, attached.as_deref(), &action, resource)?;
    }
    Ok(())
}

/// Every IAM action a call to `operation` asks for: the operation's own action, and the
/// actions of the further work that operation performs ([`ALSO_PERFORMED`]), in that order —
/// so a caller holding none of them is refused on the operation it named.
///
/// Each is `<this service's action namespace>:<OperationName>`, qualified off the request's own
/// resolved identity rather than restated here.
fn authorized_actions(ctx: &OperationContext<'_>, operation: &str) -> Vec<String> {
    let namespace = ctx.identity().signing_name();
    let mut actions = vec![iam::iam_action(namespace, operation)];
    actions.extend(
        ALSO_PERFORMED
            .iter()
            .filter(|(performed_by, _)| *performed_by == operation)
            .map(|(_, performed)| iam::iam_action(namespace, performed)),
    );
    actions
}

/// The operations of this control plane whose own work performs FURTHER actions of it, each
/// paired with the operation such an action belongs to.
///
/// Two kinds of further work, each a fact about what the operation does:
///
/// * a resource policy of this control plane is attached to a bot or to an alias of one
///   ([`crate::state::PolicyResource`]), and deleting such a resource removes the policy
///   attached to it — the work `DeleteResourcePolicy` is the action of — so a delete of one
///   performs that action too;
/// * the automated chatbot designer `StartBotRecommendation` drives proposes the INTENTS, SLOTS
///   and SLOT TYPES of the locale it is started for and writes them into that locale, so the
///   call performs the create and the delete of each of those three resources.
///
/// Authorization is not expressed in the Smithy model, so what belongs here is the recorded
/// behaviour of this service's operations.
const ALSO_PERFORMED: &[(&str, &str)] = &[
    ("DeleteBot", DELETE_RESOURCE_POLICY_OPERATION),
    ("DeleteBotAlias", DELETE_RESOURCE_POLICY_OPERATION),
    ("StartBotRecommendation", "CreateIntent"),
    ("StartBotRecommendation", "DeleteIntent"),
    ("StartBotRecommendation", "CreateSlot"),
    ("StartBotRecommendation", "DeleteSlot"),
    ("StartBotRecommendation", "CreateSlotType"),
    ("StartBotRecommendation", "DeleteSlotType"),
];

/// The operation whose action removing a resource policy asks for, as the model names it
/// (`smithy_query(query="digest")`).
const DELETE_RESOURCE_POLICY_OPERATION: &str = "DeleteResourcePolicy";

/// ONE action's decision, under IAM's own evaluation order: `Ok(())` where IAM permits
/// `action` on `resource` to this caller, the refusal otherwise.
///
/// `documents` are the caller's identity-based documents already prepared, and `attached` the
/// resource's own policy, both read once for the whole call — the decision below is what
/// differs per action.
fn decide(
    caller: &Caller,
    documents: &[iam::PreparedDocument],
    attached: Option<&str>,
    action: &str,
    resource: &str,
) -> Result<(), Denial> {
    // Every spelling of the caller, the account's own included: this is the comparison a DENY
    // is decided under, because a statement denying the account denies each of its principals.
    let mut named = caller.principals.clone();
    named.extend(caller.account_principals.iter().cloned());
    let denying = iam::Request::new(action, resource, &named);
    // The caller's own spellings only: this is the comparison a GRANT is decided under,
    // because naming the account delegates rather than grants.
    let granting = iam::Request::new(action, resource, &caller.principals);

    let identity_said = iam::identity_decision_prepared(documents, &granting);
    let refusal = |reason: &str| not_authorized(&caller.arn, action, resource, reason);
    // The decision is taken FIRST, so an explicit `Deny` in a document that CAN be read
    // refuses the request whatever else the principal carries — including a grant this
    // emulator cannot read, which only lifts the DEFAULT deny of a request no readable
    // statement allows (see the module docs).
    if identity_said == Decision::Denied {
        return Err(refusal(iam::IDENTITY_POLICY_EXPLICIT_DENY));
    }
    if attached
        .is_some_and(|document| iam::resource_decision(document, &denying) == Decision::Denied)
    {
        return Err(refusal(iam::RESOURCE_POLICY_EXPLICIT_DENY));
    }
    // A grant in the RESOURCE's own policy names this principal directly, and "a permissions
    // boundary does not limit the permissions granted to the entity by a resource-based
    // policy that names it as a principal": such a grant stands whatever the boundary says.
    if attached
        .is_some_and(|document| iam::resource_decision(document, &granting) == Decision::Allowed)
    {
        return Ok(());
    }
    let granted = iam::is_allowed(identity_said, Decision::NotStated)
        || may_allow(documents, action, resource)
        || caller.identity_is_unbounded();
    if !granted {
        return Err(refusal(&iam::no_identity_policy_allows(action)));
    }
    // "A permissions boundary sets the maximum permissions that an identity-based policy can
    // grant" (IAM, permissions boundaries): a grant the boundary does not also allow is not a
    // permission the principal has. The account's own credential carries none.
    if let Some(boundary) = &caller.boundary {
        let boundary = iam::prepare_documents(::std::slice::from_ref(boundary));
        let reason = match iam::identity_decision_prepared(&boundary, &granting) {
            Decision::Allowed => return Ok(()),
            // An explicit deny is a fact about the boundary document, so the refusal names
            // it; a boundary that merely states nothing withheld the grant the identity-based
            // policies gave.
            Decision::Denied => iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY.to_string(),
            Decision::NotStated => {
                if may_allow(&boundary, action, resource) {
                    return Ok(());
                }
                iam::no_permissions_boundary_allows(action)
            }
        };
        return Err(refusal(&reason));
    }
    Ok(())
}

/// The resource-based policy this control plane holds for `resource`, or `None` when the ARN
/// names no resource of it or that resource carries none.
///
/// Read through this service's OWN accessor, so a document the policy operations wrote takes
/// effect on the next request and deleting it lifts the grant again.
fn attached_policy<Eng: Send + Sync + 'static>(engine: &Eng, resource: &str) -> Option<String> {
    let addressed = crate::state::policy_resource(resource)?;
    let state = crate::state::service_state(engine)?;
    let policy = state.lock().resource_policy(&addressed).cloned()?;
    Some(policy.policy)
}

/// Whether `documents` could allow `action` at all, asked only for a request judged against
/// [`ANY_RESOURCE`] — one whose URI addresses no single resource of this service, and so may
/// still be about a resource a statement is scoped to (see the module docs).
///
/// A request that DOES name a resource is decided against that ARN alone, where the resource
/// element is what AWS matches it on.
fn may_allow(documents: &[iam::PreparedDocument], action: &str, resource: &str) -> bool {
    resource == ANY_RESOURCE && iam::identity_may_allow_action(documents, action)
}

/// The refusal IAM states an authorization failure with: who was refused, which action, on
/// which resource, and which of IAM's rules refused it — the one sentence every authorizing
/// service in this tree words it as. Every value in it comes from the request and from the
/// stored policies: the principal from the credential the request presented, the action from
/// the operation it named, the resource from the ARN it addressed.
///
/// A request that addresses no resource of this service is judged against [`ANY_RESOURCE`],
/// and the sentence states no resource clause for it: there is nothing to name.
fn not_authorized(principal: &str, action: &str, resource: &str, reason: &str) -> Denial {
    let message = if resource == ANY_RESOURCE {
        format!("User: {principal} is not authorized to perform: {action} {reason}")
    } else {
        iam::not_authorized_by_identity_policy(principal, action, resource, reason)
    };
    Denial { message }
}

/// The wire answer to a request this gate refused: `AccessDeniedException`, in the envelope
/// the framework renders every other pre-dispatch failure of this restJson1 service in — the
/// `__type` plus lowercase `message` body, and the `x-amzn-errortype` header restJson1
/// resolves an error shape from.
#[must_use]
pub fn refusal_response(denial: &Denial) -> RtResponse {
    let body = ::serde_json::json!({
        "__type": ACCESS_DENIED_EXCEPTION,
        "message": denial.message,
    });
    let mut response = RtResponse::new(
        StatusCode::try_from(ACCESS_DENIED_STATUS).expect("the status is a constant of this module"),
        SdkBody::from(body.to_string()),
    );
    response
        .headers_mut()
        .insert("x-amzn-errortype", ACCESS_DENIED_EXCEPTION);
    response
}

/// The principal a request speaks for, and everything the decision is made from.
#[derive(Debug, Clone, Default)]
struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
    arn: String,
    /// Every spelling of the principal: the session ARN STS reports, and the ARN of the IAM
    /// role behind an assumed-role session.
    principals: Vec<String>,
    /// The spellings of the ACCOUNT the principal belongs to, which a statement naming the
    /// account root names it by.
    account_principals: Vec<String>,
    /// The identity-based policy documents in force on the principal.
    documents: Vec<String>,
    /// The permissions boundary in force on the principal, when it carries one whose document
    /// this emulator holds.
    boundary: Option<String>,
    /// Set when this request presents the account's own published credential, which holds no
    /// IAM policies (see the module docs).
    account_credential: bool,
    /// Set when the principal has a policy attached whose document the IAM store does not
    /// hold — an AWS-managed policy (see the module docs).
    unreadable_attachment: bool,
}

impl Caller {
    /// Whether nothing the identity-based decision found can refuse this caller once no
    /// readable document DENIES the action: the account's own credential, which holds no IAM
    /// policies, or a principal carrying a grant this emulator cannot read.
    fn identity_is_unbounded(&self) -> bool {
        self.account_credential || self.unreadable_attachment
    }

    /// Read what the IAM identity `identity_arn` names may do, through the IAM service's own
    /// accessors: the documents in force on it, whether it carries an attachment whose
    /// document this emulator cannot read, and the permissions boundary that caps it.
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

/// The principal this request speaks for, with the policies in force on it.
fn caller<Eng: Send + Sync + 'static>(engine: &Eng, ctx: &OperationContext<'_>) -> Caller {
    let access_key_id = ::emulator_server::extract_akid(&ctx.parts().headers);
    let identity = match sts_store::service_state(engine) {
        Some(sts) => sts_store::resolve_caller(
            &mut sts.lock(),
            &access_key_id,
            SystemTime::now(),
            ctx.credential_store(),
        ),
        // No STS store on this engine: the only identity a request can present is the
        // account's own published credential.
        None => Ok(sts_store::ambient_identity()),
    };
    let identity = match identity {
        Ok(identity) => identity,
        // The session credential has expired, so it speaks for nobody: no documents, no
        // principal spelling, and every action it asks for falls to the default deny. The key
        // id it presented is NOT quoted back — this module echoes no value of the request —
        // and in the assembled emulator the layer that authenticates a request refuses an
        // expired credential before any handler runs.
        Err(_expired) => {
            return Caller {
                arn: EXPIRED_CREDENTIAL_PRINCIPAL.to_string(),
                ..Caller::default()
            };
        }
    };

    let mut caller = Caller {
        account_credential: identity.arn == sts_store::ambient_identity().arn,
        principals: vec![identity.arn.clone()],
        account_principals: iam::account_principals(&identity.arn),
        arn: identity.arn,
        ..Caller::default()
    };
    let Some(iam) = iam_store::service_state(engine) else {
        return caller;
    };
    let store = iam.lock();
    // A LONG-TERM access key: STS's store holds SESSIONS, so its answer for a key it never
    // minted is the account's ambient identity — but IAM's store maps an access key id to the
    // user that owns it (`access_keys`, the map IAM's own `GetUser` resolves a caller
    // through), so a request signed with one speaks for THAT user and is judged on the user's
    // policies rather than served as the account. A key the IAM store does not hold either
    // really is the account's own published credential.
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
    if let Some(role_name) = ::service_common::iam_role::assumed_role_session_role_name(&caller.arn)
    {
        // An assumed-role session's permissions are the ROLE's, and the role is addressed by
        // the ARN the account holds it under — which carries its PATH, where the session ARN
        // does not. That ARN is also the spelling a resource policy names the role by.
        if let Some(held) = store.roles.get(&iam_store::name_key(role_name)) {
            caller.principals.push(held.arn.clone());
            caller.read_policies_of(&store, &held.arn.clone());
        }
    } else if ::service_common::iam_role::user_name(&caller.arn).is_some() {
        // An IAM user's permissions are its own, under the ARN it was resolved by.
        let user_arn = caller.arn.clone();
        caller.read_policies_of(&store, &user_arn);
    }
    caller
}

/// Every modelled operation of this service, served behind the decision AWS takes in front of
/// a handler: whether IAM lets the caller perform the action.
///
/// It carries a handle on the ONE shared engine, which is what the decision reads the caller's
/// identity, its policies and the addressed resource's policy through. The action is read from
/// the request's own routing key — the key the model names each operation by, which is that
/// operation's `NAME` — so one wrapper judges every operation of this service rather than one
/// per operation, and an operation the model gains is judged the day it is routed. Every
/// request it does not refuse is delegated to the wrapper that announces this service's media
/// type ([`crate::service::RESPONSE_MEDIA_TYPE`]), and through it to the one operation
/// instance the generated routing table built from that same engine, so there is no second
/// instance of any operation and no second store.
pub struct Gated<Eng> {
    engine: Arc<Eng>,
    media_type: ::service_common::response_media_type::ResponseMediaTypeOperation,
}

impl<Eng: Send + Sync + 'static> Gated<Eng> {
    /// Wrap this service's operations, judged against the policies held in `engine`.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self {
            engine,
            media_type:
                ::service_common::response_media_type::ResponseMediaTypeOperation::announcing_to_a_request_declaring_another(
                    super::RESPONSE_MEDIA_TYPE,
                ),
        }
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for Gated<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // IAM's decision, taken before the operation reads or writes anything: the action
            // is the operation the request named under this service's prefix, and the
            // resource is the one the REQUEST addresses. A refused request never reaches the
            // delegate, so it mints nothing and reports nothing.
            //
            // The routing key is read, used and dropped inside this one block:
            // `&dyn ErasedServiceDefinition` is not `Sync`, so holding it across the await
            // below would make this future non-`Send`.
            let operation = {
                let definition = svc.definition();
                definition
                    .protocol()
                    .routing_key(req)
                    .ok()
                    .map(str::to_string)
            };
            if let Some(operation) = operation {
                let resource = judged_resource(ctx, req);
                if let Err(denial) = authorize(&*self.engine, ctx, &operation, &resource) {
                    return self
                        .media_type
                        .announce_for(req, refusal_response(&denial));
                }
            }
            self.media_type.run(svc, req, ctx).await
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The wrapper is not an operation of its own: the request is signed (or not) as the
        // MODEL says for the operation it names, so authentication is decided by the modelled
        // operation this wrapper stands in front of.
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the refusal names the principal, the action, the resource the request addressed
    /// and which of IAM's rules refused — every part taken from the request and the stored
    /// policies — and it names no resource for a request that addresses none.
    #[test]
    fn the_refusal_names_the_principal_the_action_and_the_resource() {
        let principal = format!(
            "arn:aws:sts::{}:assumed-role/probe/session",
            ::emulator_server::emulator_account_id()
        );
        let bot = ::emulator_server::emulator_arn(
            crate::state::LEX_ARN_VENDOR,
            "us-east-1",
            "bot/BOT1234567",
        );
        // (case, the operation, the resource it addressed, the clause the sentence carries)
        let rows: &[(&str, &str, &str, String)] = &[
            (
                "an operation that addresses no resource",
                "ListBots",
                ANY_RESOURCE,
                String::new(),
            ),
            (
                "an operation addressing a bot of this service",
                "DescribeBot",
                &bot,
                format!(" on resource: {bot}"),
            ),
        ];
        for (case, operation, resource, clause) in rows {
            let action = format!("{}:{operation}", crate::state::LEX_ARN_VENDOR);
            for reason in [
                iam::IDENTITY_POLICY_EXPLICIT_DENY.to_string(),
                iam::no_identity_policy_allows(&action),
            ] {
                let refused = not_authorized(&principal, &action, resource, &reason);
                assert_eq!(
                    refused.message,
                    format!(
                        "User: {principal} is not authorized to perform: {action}{clause} {reason}"
                    ),
                    "case {case:?}: expected IAM's wording, got {:?}",
                    refused.message
                );
            }
        }
    }

    /// RULE: a request is judged against the resource its own URI addresses — the bot of a
    /// `/bots/{botId}…` call, the alias of a `/bots/{botId}/botaliases/{botAliasId}…` call,
    /// the ARN a policy or tagging label carries — and against no resource at all where the
    /// URI names none.
    #[test]
    fn the_judged_resource_is_the_one_the_uri_addresses() {
        /// An ARN as an SDK writes it into an `@httpLabel`: every character the label
        /// grammar reserves percent-encoded, which for an ARN is its separators.
        fn label(value: &str) -> String {
            value.replace(':', "%3A").replace('/', "%2F")
        }
        let bot = |bot_id: &str| crate::state::PolicyResource::Bot {
            bot_id: bot_id.to_string(),
        };
        let alias = |bot_id: &str, bot_alias_id: &str| crate::state::PolicyResource::BotAlias {
            bot_id: bot_id.to_string(),
            bot_alias_id: bot_alias_id.to_string(),
        };
        let bot_arn = ::emulator_server::emulator_arn(
            crate::state::LEX_ARN_VENDOR,
            "eu-west-2",
            "bot/BOT1234567",
        );
        // (case, the request's URI path, what it addresses)
        let rows: Vec<(&str, String, Addressed)> = vec![
            (
                "the bot collection a create and a listing address",
                "/bots".to_string(),
                Addressed::Any,
            ),
            (
                "one bot",
                "/bots/BOT1234567".to_string(),
                Addressed::Resource(bot("BOT1234567")),
            ),
            (
                "a locale of one version of that bot",
                "/bots/BOT1234567/botversions/DRAFT/botlocales/en_GB".to_string(),
                Addressed::Resource(bot("BOT1234567")),
            ),
            (
                "an intent defined in that locale",
                "/bots/BOT1234567/botversions/DRAFT/botlocales/en_GB/intents/INTENT1234"
                    .to_string(),
                Addressed::Resource(bot("BOT1234567")),
            ),
            (
                "the alias collection of that bot",
                "/bots/BOT1234567/botaliases".to_string(),
                Addressed::Resource(bot("BOT1234567")),
            ),
            (
                "one alias of that bot",
                "/bots/BOT1234567/botaliases/TSTALIASID".to_string(),
                Addressed::Resource(alias("BOT1234567", "TSTALIASID")),
            ),
            (
                "the policy of a bot, whose label is its ARN",
                format!("/policy/{}", label(&bot_arn)),
                Addressed::Arn(bot_arn.clone()),
            ),
            (
                "one statement of that policy",
                format!("/policy/{}/statements/grant", label(&bot_arn)),
                Addressed::Arn(bot_arn.clone()),
            ),
            (
                "the tags of a bot, whose label is its ARN too",
                format!("/tags/{}", label(&bot_arn)),
                Addressed::Arn(bot_arn.clone()),
            ),
            (
                "a tagging call naming an ARN of another service",
                format!("/tags/{}", label("arn:aws:s3:::a-bucket")),
                Addressed::Any,
            ),
            (
                "an export job, which carries no ARN spelling",
                "/exports/EXPORT1234".to_string(),
                Addressed::Any,
            ),
            (
                "a test set, which carries none either",
                "/testsets/TESTSET123".to_string(),
                Addressed::Any,
            ),
            ("the root path", "/".to_string(), Addressed::Any),
        ];
        for (case, path, expected) in rows {
            let actual = addressed(&path);
            assert_eq!(
                actual, expected,
                "case {case:?}: {path:?} expected {expected:?}, got {actual:?}"
            );
        }
    }
}
