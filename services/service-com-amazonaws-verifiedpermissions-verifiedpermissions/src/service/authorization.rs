// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets a request to this service perform the action it asks for — the
//! decision taken in front of EVERY operation, before a handler reads or writes
//! anything.
//!
//! RULE: AWS decides authorization at the IAM layer, ahead of the service, so a call is
//! served only where the identity-based policies in force on the principal its credential
//! names ALLOW `verifiedpermissions:<OperationName>` on an ARN the action is performed ON —
//! the POLICY STORE for every action over a store and its contents, the ALIAS itself for an
//! operation whose subject is one alias (its read, its deletion) — and, for a request
//! addressed THROUGH an alias, only where no readable document explicitly DENIES the caller
//! the READ of that alias (`verifiedpermissions:GetPolicyStoreAlias` on the alias's own
//! ARN), which is the access the service performs when it resolves which store the alias
//! points at. So an alias ARN is never a substitute for a grant on the store it points at —
//! a grant naming only the alias grants nothing that is performed on the store — while a
//! `Deny` naming the alias blocks exactly the requests addressed through that alias and not
//! the same request addressed to the store directly. Every other call is refused
//! `AccessDeniedException` at HTTP 403 — the shape this model declares on every operation
//! (`smithy_query(query="digest")`: `AccessDeniedException` is a service-common error) —
//! and performs nothing.
//!
//! Three pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for, read from the SAME
//!    place `sts:GetCallerIdentity` answers from ([`sts_store::resolve_caller`]) for a
//!    session credential, and from IAM's own `access_keys` map (the map `iam:GetUser`
//!    resolves a caller through) for a long-term key;
//! 2. **what it may do** — the identity-based policy documents in force on that principal
//!    and the permissions boundary that caps them, read through the IAM service's OWN
//!    accessors (`principal_policies`, `permissions_boundary_document`), so a document
//!    `iam:PutRolePolicy` wrote takes effect on the next call and deleting it lifts it
//!    again;
//! 3. **the decision and the sentence** — [`::service_common::iam_authorization`], the one
//!    shared evaluation of those documents against `(action, resource)` and the one
//!    wording of the refusal, so nothing of IAM's rule or its prose is spelled here.
//!
//! Only the store LOOKUPS live here. They stay in this service crate because the IAM crate
//! depends on `service-common`, so the shared crate cannot read IAM's store without a
//! dependency cycle.
//!
//! ## The action and the resources
//!
//! The action is `<signing name>:<OperationName>` — this service's `arnNamespace`, which is
//! also its `sigv4Name` — read off the request's own resolved identity rather than restated
//! here, so one statement scoped to this service's actions covers every operation of it and
//! nothing outside it.
//!
//! Which resources a request addresses is decided by the member the MODEL binds the
//! reference to, per operation ([`Addressing`]), rather than by any member a body happens to
//! carry: a `policyStoreId` ("to specify a policy store, use its ID or alias name"), the
//! `aliasName` an alias call is about, or the `resourceArn` a tag call names. The store ARN
//! is a pure function of the store's id ([`crate::state::policy_store_arn`]), so it is
//! stated without reading the store — which keeps the decision independent of whether that
//! store exists, and keeps a refused call from telling an unauthorized caller whether it
//! does. Only the alias -> store mapping is read from state, because nothing but the
//! alias record says which store an alias points at.
//!
//! A request whose input binds NO single resource of this service — `CreatePolicyStore`,
//! the two listings over the whole account, and `BatchGetPolicy`, whose stores are named
//! per item — is judged against [`ANY_RESOURCE`], the resource IAM writes for a request
//! that addresses no resource of its own. For those the GRANT question is the weaker one
//! `iam_authorization` states for a gate that does not know the resource ARN: whether any
//! readable `Allow` covers the action at all. Refusing them on the resource element instead
//! would deny calls AWS permits.
//!
//! ## The callers this gate does not bound
//!
//! * **The account's own published credential.** A request whose access key id neither STS
//!   nor IAM holds a record for resolves to [`sts_store::ambient_identity`], which is not a
//!   principal the IAM store holds policies for — the position AWS account root credentials
//!   are in. Such a request is allowed.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed policy
//!   belongs to AWS rather than to the account, so the IAM store holds no document for it;
//!   refusing on a grant this emulator cannot see would deny access AWS permits. An
//!   explicit `Deny` in a document that CAN be read still refuses, and a permissions
//!   boundary the store DOES hold still caps the grant.
//!
//! An expired session credential speaks for nobody: it carries no document, so every action
//! it asks for is refused, and the refusal names that state rather than the key it
//! presented, which this module never quotes back.
//!
//! LOCK ORDER: the caller is resolved first (STS's store, then IAM's), then the alias
//! reference is resolved against this service's own store; no two of those guards are ever
//! held at once, and all three are released before the operation behind the gate runs.

use std::sync::Arc;
use std::time::SystemTime;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use ::aws_smithy_types::body::SdkBody;
use ::serde_json::Value;
use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, OperationContext, ServerHttpProtocol, Service,
};

use crate::ops::types::AccessDeniedException;

/// The resource IAM writes for a request that addresses no resource of its own.
pub const ANY_RESOURCE: &str = "*";

/// The shape name a client resolves this refusal's class from, and the status the model
/// gives that shape (`httpError: 403`).
const ACCESS_DENIED_CODE: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 403;

/// The media type this `awsJson1_0` service renders a fault in, for the one case the
/// protocol's own serializer cannot ([`refusal_response`]).
const JSON_CONTENT_TYPE: &str = "application/x-amz-json-1.0";

/// What a refusal names as the principal of a request whose session credential has already
/// expired: that credential speaks for nobody, and the key it presented is not quoted back.
const EXPIRED_CREDENTIAL_PRINCIPAL: &str = "an expired session credential";

/// The input member a request names a policy store by, as the model spells it.
const POLICY_STORE_MEMBER: &str = "policyStoreId";

/// The input member an alias call names its alias by.
const ALIAS_MEMBER: &str = "aliasName";

/// The input member a tag call names its target by.
const RESOURCE_ARN_MEMBER: &str = "resourceArn";

/// The operation whose action AWS authorizes the RESOLUTION of a policy store alias as:
/// reading which policy store an alias points at is a read of that alias, so a request
/// addressed THROUGH an alias performs this read on it before anything is performed on the
/// store it resolves to.
const ALIAS_RESOLUTION_OPERATION: &str = "GetPolicyStoreAlias";

/// Which member of one operation's input names the resource the request addresses.
///
/// Read off the model's own input shapes
/// (`smithy_query(query="shape", shape="<Operation>Input")`), so a request is never judged
/// against a resource read out of a member the operation does not act on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Addressing {
    /// `policyStoreId`, documented as "to specify a policy store, use its ID or alias
    /// name" — so the value is a store id or an alias reference, and an alias reference
    /// addresses BOTH the alias and the store it points at.
    StoreReference,
    /// `policyStoreId` documented as an ID only ("the alias name cannot be used"), beside
    /// the `aliasName` the call is about: `CreatePolicyStoreAlias` addresses the store it
    /// names and the alias it is creating.
    StoreIdAndAlias,
    /// `aliasName` alone: the store addressed is the one that alias points at.
    AliasName,
    /// `resourceArn`: the ARN of the resource of this service the call is about.
    ResourceArn,
    /// No member of the input names a single resource of this service.
    NoResource,
}

/// The ARNs of this service one request addresses.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Addressed {
    /// The policy store's own ARN, when the request names a store or an alias that
    /// resolves to one.
    pub store: Option<String>,
    /// The ARN of the policy store alias the request is addressed through, when it names
    /// one.
    pub alias: Option<String>,
    /// Whether the ALIAS is the resource the action is performed on — an alias's own read
    /// or deletion, where the alias is what the operation is about — rather than a way of
    /// addressing the store an action is performed on.
    pub alias_is_the_resource: bool,
}

impl Addressed {
    /// The ARNs an `Allow` may be about for this request to be granted: the policy store,
    /// which is what an action on a store is performed on, and the alias too where the
    /// alias is the resource the action is performed on. [`ANY_RESOURCE`] for a request
    /// that addresses neither — see the module docs for what the grant question then is.
    #[must_use]
    fn granting(&self) -> Vec<&str> {
        let mut granting: Vec<&str> = Vec::new();
        if self.alias_is_the_resource {
            granting.extend(self.alias.as_deref());
        }
        granting.extend(self.store.as_deref());
        if granting.is_empty() {
            granting.push(ANY_RESOURCE);
        }
        granting
    }

    /// The ARN of the alias this request had to RESOLVE to reach the store it acts on —
    /// set only where the alias is the way the request addressed that store, since an
    /// operation whose own subject is the alias reads it as its own action instead.
    #[must_use]
    fn resolved_through(&self) -> Option<&str> {
        (!self.alias_is_the_resource)
            .then_some(self.alias.as_deref())
            .flatten()
    }
}

/// The string `body` carries at `member`, or `None` for a body that is not a JSON object or
/// carries no string there.
fn member<'body>(body: &'body Value, member: &str) -> Option<&'body str> {
    body.as_object()?.get(member)?.as_str()
}

/// The ARN of the alias `body` names at [`ALIAS_MEMBER`], in `region`.
///
/// A name without the documented `policy-store-alias/` prefix names no alias at all — the
/// operation refuses it — so it addresses nothing here.
fn named_alias(body: &Value, region: &str) -> Option<String> {
    member(body, ALIAS_MEMBER)
        .filter(|name| name.starts_with(crate::state::ALIAS_PREFIX))
        .map(|name| crate::state::alias_arn(region, name))
}

/// The ARNs the request `body` addresses, for an operation whose input binds its reference
/// the way `addressing` says, signed for `region`.
///
/// `resolve` maps a store REFERENCE (an id, or an alias name) to the id of the store it
/// resolves to — this service's own `resolve_store_id`, taken as a function so this body
/// names no engine type and no store guard is held while it runs.
#[must_use]
pub fn addressed(
    addressing: Addressing,
    body: &Value,
    region: &str,
    resolve: &dyn Fn(&str) -> Option<String>,
) -> Addressed {
    let store_of = |reference: &str| Some(crate::state::policy_store_arn(reference));
    let aliased_store = |reference: &str| resolve(reference).map(|id| crate::state::policy_store_arn(&id));
    match addressing {
        Addressing::NoResource => Addressed::default(),
        Addressing::StoreReference => match member(body, POLICY_STORE_MEMBER) {
            None => Addressed::default(),
            Some(reference) if reference.starts_with(crate::state::ALIAS_PREFIX) => Addressed {
                store: aliased_store(reference),
                alias: Some(crate::state::alias_arn(region, reference)),
                // The action is performed on the STORE; the alias is how the request
                // addressed it.
                alias_is_the_resource: false,
            },
            Some(id) => Addressed {
                store: store_of(id),
                ..Addressed::default()
            },
        },
        Addressing::StoreIdAndAlias => Addressed {
            store: member(body, POLICY_STORE_MEMBER).and_then(store_of),
            alias: named_alias(body, region),
            // Creating an alias acts on the policy store it is created for — the alias
            // does not exist yet, so nothing is performed on it.
            alias_is_the_resource: false,
        },
        Addressing::AliasName => match member(body, ALIAS_MEMBER) {
            Some(name) if name.starts_with(crate::state::ALIAS_PREFIX) => Addressed {
                store: aliased_store(name),
                alias: Some(crate::state::alias_arn(region, name)),
                // The alias itself is what such an operation reads or deletes.
                alias_is_the_resource: true,
            },
            _ => Addressed::default(),
        },
        Addressing::ResourceArn => {
            let Some(arn) = member(body, RESOURCE_ARN_MEMBER)
                .filter(|value| ::service_common::arn::is_resource_arn_of(value, crate::state::ARN_SERVICE))
            else {
                return Addressed::default();
            };
            match ::service_common::arn::resource(arn)
                .filter(|resource| resource.starts_with(crate::state::ALIAS_PREFIX))
            {
                // An ARN naming an ALIAS addresses the alias and the store it points at,
                // exactly as a `policy-store-alias/<name>` reference does — and names the
                // alias as the resource the call is about.
                Some(alias_name) => Addressed {
                    store: aliased_store(alias_name),
                    alias: Some(arn.to_string()),
                    alias_is_the_resource: true,
                },
                None => Addressed {
                    store: Some(arn.to_string()),
                    ..Addressed::default()
                },
            }
        }
    }
}

/// `Some(message)` when IAM does not let `caller` perform `operation` on what the request
/// addressed — the sentence the refusal carries — and `None` when it does. `namespace` is
/// this service's IAM action namespace, which both actions below are published under.
///
/// TWO access requests, in the order the service makes them:
///
/// 1. **resolving the alias**, for a request addressed THROUGH one
///    ([`Addressed::resolved_through`]): reading which store an alias points at is a read of
///    that alias — `<namespace>:GetPolicyStoreAlias` on the ALIAS's own ARN — so a principal
///    some readable document explicitly DENIES that read to cannot address anything through
///    that alias, while the same call addressed to the store directly needs no resolution
///    and is unaffected. Only the DENY is asked here, not a grant: refusing a caller that
///    holds the store's own actions but no statement about the alias would deny calls AWS
///    permits.
/// 2. **the operation itself**, as `<namespace>:<OperationName>` on the resources it is
///    performed on ([`Addressed::granting`]).
///
/// Within each, IAM's own order: an explicit `Deny` refuses whatever else the principal
/// carries, whichever layer states it — the identity's own documents, the session policies
/// its credential was minted with, the permissions boundary that caps it; otherwise an
/// `Allow` is needed, which a caller this gate does not bound has by definition (see the
/// module docs), and that grant must survive each capping layer: "the resulting session's
/// permissions are the intersection of the role's identity-based policy and the session
/// policies" (`AssumeRoleRequest$PolicyArns`) and "a permissions boundary sets the maximum
/// permissions that an identity-based policy can grant" (IAM, permissions boundaries).
///
/// One body for every operation: it names no engine type, so the decision is compiled once.
#[must_use]
fn decided(
    caller: &Caller,
    namespace: &str,
    operation: &str,
    addressed: &Addressed,
) -> Option<String> {
    let documents = iam::prepare_documents(&caller.documents);
    // What the SCOPE this credential was minted with says, through the tree's one reading of
    // a resolved scope: a credential no mint scoped is capped by nothing.
    let scope = caller.scope.prepare();
    let boundary = caller
        .boundary
        .as_ref()
        .map(|boundary| iam::prepare_documents(::std::slice::from_ref(boundary)));
    let layers = Layers {
        documents: &documents,
        scope: &scope,
        boundary: boundary.as_deref(),
    };

    // 1. The read the request performs on the alias it came through, before anything is
    //    performed on the store it resolves to.
    if let Some(alias) = addressed.resolved_through() {
        let read = iam::iam_action(namespace, ALIAS_RESOLUTION_OPERATION);
        if let Some((denied, reason)) = layers.explicit_deny(&read, &[alias]) {
            return Some(not_authorized(&caller.arn, &read, denied, reason));
        }
    }

    // 2. The operation itself, on the resources it is performed on.
    let action = iam::iam_action(namespace, operation);
    let granting = addressed.granting();
    // The resource a refusal is blamed on: the first one an `Allow` would have to be about.
    // `granting` never answers an empty list, and the fallback is the resource IAM writes
    // for a request that addresses none, so nothing here indexes into what it was handed.
    let blamed = granting.first().copied().unwrap_or(ANY_RESOURCE);
    if let Some((denied, reason)) = layers.explicit_deny(&action, &granting) {
        return Some(not_authorized(&caller.arn, &action, denied, reason));
    }
    if !(allows(&documents, &action, &granting) || caller.identity_is_unbounded()) {
        return Some(not_authorized(
            &caller.arn,
            &action,
            blamed,
            &iam::no_identity_policy_allows(&action),
        ));
    }
    if !scope_allows(&scope, &action, &granting) {
        return Some(not_authorized(
            &caller.arn,
            &action,
            blamed,
            &iam::no_session_policy_allows(&action),
        ));
    }
    if boundary.is_some_and(|boundary| !allows(&boundary, &action, &granting)) {
        return Some(not_authorized(
            &caller.arn,
            &action,
            blamed,
            &iam::no_permissions_boundary_allows(&action),
        ));
    }
    None
}

/// The three document sets one decision is made from, so an explicit deny is looked for in
/// each of them in IAM's own order rather than once per call site.
struct Layers<'a> {
    /// The identity-based documents in force on the principal.
    documents: &'a [iam::PreparedDocument],
    /// The scope the credential was minted with.
    scope: &'a iam_store::PreparedScopingPolicies,
    /// The permissions boundary that caps the principal, where it carries one.
    boundary: Option<&'a [iam::PreparedDocument]>,
}

impl Layers<'_> {
    /// The first of `resources` a readable document explicitly DENIES `action` on, with the
    /// clause naming which layer denied it.
    fn explicit_deny<'a>(
        &self,
        action: &str,
        resources: &[&'a str],
    ) -> Option<(&'a str, &'static str)> {
        if let Some(denied) = denied_about(self.documents, action, resources) {
            return Some((denied, iam::IDENTITY_POLICY_EXPLICIT_DENY));
        }
        if let Some(denied) = scope_denied_about(self.scope, action, resources) {
            return Some((denied, iam::SESSION_POLICY_EXPLICIT_DENY));
        }
        self.boundary
            .and_then(|boundary| denied_about(boundary, action, resources))
            .map(|denied| (denied, iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY))
    }
}

/// The first of `resources` an explicit `Deny` in `documents` is about, if any.
fn denied_about<'a>(
    documents: &[iam::PreparedDocument],
    action: &str,
    resources: &[&'a str],
) -> Option<&'a str> {
    resources.iter().copied().find(|resource| {
        iam::identity_decision_prepared(documents, &iam::Request::new(action, resource, &[]))
            == Decision::Denied
    })
}

/// The first of `resources` the credential's own scope explicitly DENIES the action on.
fn scope_denied_about<'a>(
    scope: &iam_store::PreparedScopingPolicies,
    action: &str,
    resources: &[&'a str],
) -> Option<&'a str> {
    resources
        .iter()
        .copied()
        .find(|resource| scope.decision(&iam::Request::new(action, resource, &[])) == Decision::Denied)
}

/// Whether that scope leaves `action` on any of `resources` standing.
fn scope_allows(
    scope: &iam_store::PreparedScopingPolicies,
    action: &str,
    resources: &[&str],
) -> bool {
    resources.iter().any(|resource| {
        scope.decision(&iam::Request::new(action, resource, &[])) == Decision::Allowed
            || (*resource == ANY_RESOURCE && scope.may_allow_action(action))
    })
}

/// Whether `documents` allow `action` on any of `resources`.
fn allows(documents: &[iam::PreparedDocument], action: &str, resources: &[&str]) -> bool {
    resources.iter().any(|resource| {
        iam::is_allowed(
            iam::identity_decision_prepared(documents, &iam::Request::new(action, resource, &[])),
            Decision::NotStated,
        ) || may_allow(documents, action, resource)
    })
}

/// Whether `documents` could allow `action` at all, asked only for a request judged against
/// [`ANY_RESOURCE`] — one whose input binds no resource of this service, and so may still
/// be about a resource a statement is scoped to (see the module docs).
///
/// A request that DOES address a store is decided against that store's ARN, where the
/// resource element is what AWS matches it on.
fn may_allow(documents: &[iam::PreparedDocument], action: &str, resource: &str) -> bool {
    resource == ANY_RESOURCE && iam::identity_may_allow_action(documents, action)
}

/// The sentence IAM refuses with: who was refused, which action, on which resource, and
/// which of IAM's rules refused it. Every value comes from the request and from the stored
/// policies — the principal from the credential the request presented, the action from the
/// operation it named, the resource from what its input addressed.
///
/// A request that addresses no resource of this service is judged against [`ANY_RESOURCE`],
/// and the sentence states no resource clause for it: there is nothing to name.
fn not_authorized(principal: &str, action: &str, resource: &str, reason: &str) -> String {
    if resource == ANY_RESOURCE {
        format!(
            "{} {reason}",
            iam::not_authorized_to_perform_action(principal, action)
        )
    } else {
        iam::not_authorized_by_identity_policy(principal, action, resource, reason)
    }
}

/// The wire answer to a request this gate refused, serialized through the SAME protocol a
/// handler-returned error of the shape goes through, so a refusal taken in this layer and
/// one taken in a handler are indistinguishable to a client.
#[must_use]
fn refusal_response(protocol: &dyn ServerHttpProtocol, message: &str) -> RtResponse {
    protocol
        .serialize_error(
            &AccessDeniedException {
                message: message.to_string(),
            },
            &crate::ops::types::SCHEMA_ACCESS_DENIED_EXCEPTION,
            ACCESS_DENIED_CODE,
            ACCESS_DENIED_STATUS,
        )
        .unwrap_or_else(|_| hand_built(message))
}

/// The one case the serializer can fail — a value it cannot render — answered as the
/// refusal it is, carrying the three things a client branches on: the status, the shape in
/// `x-amzn-errortype` and the prose member this service's model declares.
#[must_use]
fn hand_built(message: &str) -> RtResponse {
    let body = ::serde_json::json!({
        "__type": ACCESS_DENIED_CODE,
        "message": message,
    });
    let mut response = RtResponse::new(
        StatusCode::try_from(ACCESS_DENIED_STATUS).expect("the status is a constant of this module"),
        SdkBody::from(body.to_string()),
    );
    response
        .headers_mut()
        .insert("content-type", JSON_CONTENT_TYPE);
    response
        .headers_mut()
        .insert("x-amzn-errortype", ACCESS_DENIED_CODE);
    response
}

/// One modelled operation, served behind the decision AWS takes in front of a handler.
///
/// Generic over the ENGINE alone — the shared one the generated entry threads into every
/// operation, which is what the IAM, STS and this service's own stores are read through.
/// The operation itself is named by the routing key the model gives it, so one compiled
/// body serves every operation of this service and the request is served by the instance
/// the generated table already holds: no operation is constructed a second time.
pub struct Gated<Eng> {
    engine: Arc<Eng>,
    /// The routing key the generated table holds this operation under, which is also the
    /// `<OperationName>` half of the IAM action.
    operation: &'static str,
    /// Which member of this operation's input names the resource it addresses.
    addressing: Addressing,
}

impl<Eng: Send + Sync + 'static> Gated<Eng> {
    /// Put the operation `operation` behind the decision.
    pub fn new(engine: Arc<Eng>, operation: &'static str, addressing: Addressing) -> Self {
        Self {
            engine,
            operation,
            addressing,
        }
    }

    /// The sentence this gate refuses `req` with, or `None` to serve it.
    ///
    /// Only the two steps that NEED the engine live here — reading the caller's policies out
    /// of the IAM and STS stores, and resolving an alias reference against this service's
    /// own — so the decision itself is one body ([`decided`]).
    #[must_use]
    fn refusal(
        &self,
        namespace: &str,
        req: &RtRequest,
        ctx: &OperationContext<'_>,
    ) -> Option<String> {
        let caller = caller(&*self.engine, ctx);
        let body: Value = req
            .body()
            .bytes()
            .and_then(|bytes| ::serde_json::from_slice(bytes).ok())
            .unwrap_or(Value::Null);
        // An alias name is scoped to the account AND Region, so which alias a reference
        // names is asked of the Region the request was signed for — the same Region the
        // operation behind this gate resolves it in.
        let region = crate::state::request_region(ctx.parts());
        let state = crate::state::service_state(&*self.engine);
        let resolve = |reference: &str| {
            state
                .as_ref()
                .and_then(|state| state.lock().resolve_store_id(&region, reference))
        };
        let addressed = addressed(self.addressing, &body, &region, &resolve);
        decided(&caller, namespace, self.operation, &addressed)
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
            // The protocol and the identity are read, used and dropped before anything is
            // awaited: `&dyn ErasedServiceDefinition` is not `Sync`, so holding one across
            // an await would make this future non-`Send`.
            let refused = {
                let definition = svc.definition();
                let namespace = definition.identity().signing_name();
                self.refusal(namespace, req, ctx)
                    .map(|message| refusal_response(definition.protocol(), &message))
            };
            if let Some(response) = refused {
                return response;
            }
            // Nothing this gate refuses: the request is served by the operation the
            // generated table already holds — reached through that table rather than
            // through `override_operation`, which would route straight back here.
            match svc.definition().routing_table().get(self.operation) {
                Some(operation) => operation.run(svc, req, ctx).await,
                // Unreachable in practice: this wrapper is only reachable under the key the
                // generated table registered. Answer the framework's own no-such-operation
                // response rather than inventing one.
                None => svc.definition().routing_error_response(req),
            }
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The wrapper is not an operation of its own: the request is signed as the MODEL
        // says for the operation it names, so authentication is decided by that operation.
        None
    }
}

/// The principal a request speaks for, and everything the decision is made from.
#[derive(Debug, Clone, Default)]
struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
    arn: String,
    /// The identity-based policy documents in force on the principal.
    documents: Vec<String>,
    /// The session policies the credential this request signed with was MINTED with, which
    /// cap what those documents grant — read through the tree's one resolution of a
    /// credential's scope ([`iam_store::session_scoping_documents`]). A long-term key, and a
    /// session no mint scoped, carry a scope that caps nothing.
    scope: iam_store::ScopingPolicies,
    /// The permissions boundary in force on the principal, when it carries one whose
    /// document this emulator holds.
    boundary: Option<String>,
    /// Set when this request presents the account's own published credential, which holds
    /// no IAM policies (see the module docs).
    account_credential: bool,
    /// Set when the principal has a policy attached whose document the IAM store does not
    /// hold — an AWS-managed policy (see the module docs).
    unreadable_attachment: bool,
}

impl Caller {
    /// Whether nothing the identity-based decision found can refuse this caller once no
    /// readable document DENIES the action: the account's own credential, which holds no
    /// IAM policies, or a principal carrying a grant this emulator cannot read.
    fn identity_is_unbounded(&self) -> bool {
        self.account_credential || self.unreadable_attachment
    }

    /// Read what the IAM identity `identity_arn` names may do, through the IAM service's OWN
    /// accessors: the documents in force on it, whether it carries an attachment whose
    /// document this emulator cannot read, and the permissions boundary that caps it.
    fn read_policies_of(
        &mut self,
        store: &iam_store::ComAmazonawsIamAwsidentitymanagementv20100508State,
        identity_arn: &str,
    ) {
        if let Some(policies) = store.principal_policies(identity_arn) {
            self.documents = policies.documents;
            // An attachment the collection resolved no document for is an entry of AWS's
            // own catalog this emulator does not carry: a grant it cannot read.
            self.unreadable_attachment = !policies.uncarried.is_empty();
        }
        self.boundary = store.permissions_boundary_document(identity_arn);
    }
}

/// The principal this request speaks for, with the identity-based policies in force on it
/// and the scope its credential was minted with.
///
/// Resolving the caller goes through STS's own `resolve_request_caller`, which materialises
/// the session expiries the clock has already made due before it answers: that write is owed
/// at the same instant whether or not anybody called, which is why a REPORTING operation of
/// this service takes this decision too.
fn caller<Eng: Send + Sync + 'static>(engine: &Eng, ctx: &OperationContext<'_>) -> Caller {
    let access_key_id = ::engine::extract_akid(&ctx.parts().headers);
    // Who the credential speaks for AND what its mint scoped it to, read together from the
    // session registry: the scope travels with the credential, so the only thing a later
    // request carries is where it has to be read from.
    let resolved = match sts_store::service_state(engine) {
        Some(sts) => sts_store::resolve_request_caller(
            &mut sts.lock(),
            &access_key_id,
            SystemTime::now(),
            ctx.credential_store(),
            sts_store::ambient_identity(),
        ),
        // No STS store on this engine: the only identity a request can present is the
        // account's own published credential, which holds no identity policy and which no
        // mint scoped.
        None => Ok(sts_store::Caller {
            identity: sts_store::ambient_identity(),
            kind: None,
            source_identity: None,
            tags: Vec::new(),
            transitive_tag_keys: Vec::new(),
            role_arn: None,
            role_id: None,
            issued_at: None,
            federating_user_arn: None,
            federated_claims: Vec::new(),
            session_policies: iam_store::SessionPolicies::default(),
            mfa_authenticated: false,
        }),
    };
    // An expired session credential speaks for nobody: it carries no document, so every
    // action it asks for is refused — and the refusal names the credential's STATE rather
    // than the key id that was presented, which this module never quotes back.
    let resolved = match resolved {
        Ok(resolved) => resolved,
        Err(_expired) => {
            return Caller {
                arn: EXPIRED_CREDENTIAL_PRINCIPAL.to_string(),
                ..Caller::default()
            };
        }
    };
    // WHOSE identity-based documents are in force for this credential, read through STS's
    // one answer for it: the role behind an assumed-role session (resolved below to the ARN
    // the account holds the role under, which carries its path), the IAM user behind a
    // federated-user session, and the principal itself otherwise.
    let identity_policies_arn = resolved.identity_policies_arn().to_string();
    let federated_session = resolved.federating_user_arn.is_some();
    let mut caller = Caller {
        account_credential: resolved.identity.arn == sts_store::ambient_identity().arn,
        arn: resolved.identity.arn,
        // The inline document the mint passed scopes the credential whether or not an IAM
        // store is there; where there is one, the scope is re-read below so a managed
        // session policy counts at the version in force NOW.
        scope: iam_store::session_scoping_documents(None, &resolved.session_policies),
        ..Caller::default()
    };
    let Some(iam) = iam_store::service_state(engine) else {
        return caller;
    };
    let store = iam.lock();
    // What the mint scoped this credential to, as the documents read at the instant of this
    // request: a managed session policy stands for its DEFAULT version, so one edited since
    // the mint scopes by what it says now.
    caller.scope = iam_store::session_scoping_documents(Some(&store), &resolved.session_policies);
    // A LONG-TERM access key: STS's store holds SESSIONS, so its answer for a key it never
    // minted is the account's ambient identity — but IAM's store maps an access key id to
    // the user that owns it (the map `iam:GetUser` resolves a caller through), so a request
    // signed with one speaks for THAT user and is judged on the user's policies. A key the
    // IAM store does not hold either really is the account's own published credential.
    if caller.account_credential {
        if let Some(user) = store
            .access_keys
            .get(&access_key_id)
            .and_then(|record| store.users.get(&record.user_key))
        {
            caller.account_credential = false;
            caller.arn = user.arn.clone();
        }
    }
    // Which IAM identity the principal's policies are held under is read through the tree's
    // shared readings of a principal ARN.
    if federated_session {
        // A FEDERATED-user session is judged on the documents of the IAM user whose long-term
        // credentials minted it — "the session permissions are the intersection of the IAM
        // user policies and the session policies that you pass" (`GetFederationToken`) —
        // because the federated user is no IAM identity and carries no document of its own.
        caller.read_policies_of(&store, &identity_policies_arn);
    } else if let Some(role_name) =
        ::service_common::iam_role::assumed_role_session_role_name(&caller.arn)
    {
        // An assumed-role session's permissions are the ROLE's, and the role is addressed by
        // the ARN the account holds it under — which carries its PATH, where the session ARN
        // does not.
        if let Some(role_arn) = store
            .roles
            .get(&iam_store::name_key(role_name))
            .map(|held| held.arn.clone())
        {
            caller.read_policies_of(&store, &role_arn);
        }
    } else if ::service_common::iam_role::user_name(&caller.arn).is_some() {
        // An IAM user's permissions are its own, under the ARN it was resolved by.
        let user_arn = caller.arn.clone();
        caller.read_policies_of(&store, &user_arn);
    }
    caller
}

#[cfg(test)]
mod tests;
