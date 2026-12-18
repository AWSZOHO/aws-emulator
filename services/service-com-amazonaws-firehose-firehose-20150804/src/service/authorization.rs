// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets the CALLER of a request to this service perform the action it asks for —
//! the decision every operation is served behind, taken before any handler reads or writes a
//! stream.
//!
//! Every request to an AWS service is signed, and the credential it is signed with speaks for
//! a principal: an IAM user's long-term access key, or a temporary session the token service
//! minted for a ROLE. AWS decides such a request at the IAM layer, ahead of the service
//! looking at the stream the request named: a principal whose policies do not allow the action
//! is told it is not authorized and nothing about the stream, and the call has NO effect — a
//! refused `PutRecord` buffers no record and a refused `CreateDeliveryStream` stores nothing.
//!
//! Three pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for, and which IAM identity's
//!    documents are in force for it: the token service's OWN resolution of both
//!    ([`sts_store::resolve_request_caller`] and [`sts_store::Caller::identity_policies_arn`],
//!    the same readings `sts:GetCallerIdentity` answers from), so the principal a refusal
//!    blames is the one the caller reads back for the credentials it signed with;
//! 2. **what it may do** — the identity-based policy documents the IAM store holds for that
//!    identity and the permissions boundary that caps them, read through the IAM service's OWN
//!    accessors (`principal_policies`, `permissions_boundary_document`), so a document
//!    `iam:PutRolePolicy` wrote takes effect on the next request and deleting it lifts it
//!    again;
//! 3. **the decision** — [`::service_common::iam_authorization`], the tree's ONE evaluation of
//!    those documents against `(action, resource, condition context)`, and the SENTENCE a
//!    refusal carries, which is that module's wording and the reason clauses beside it, so
//!    nothing of IAM's wording is spelled here.
//!
//! Only the store LOOKUPS live here; neither the collection nor the decision does. They stay
//! in this service crate because the shared crate cannot read another service's store without
//! a dependency cycle.
//!
//! ## The action, the resource and the condition context
//!
//! The action is `firehose:<OperationName>` ([`action_for`]): `firehose` is this service's
//! `arnNamespace` and its `sigv4Name` alike (`smithy_query(query="service_info")`), which is
//! the namespace its actions are published under.
//!
//! The RESOURCE is the Firehose stream the request's own input addresses — every operation of
//! this API but one names it in `DeliveryStreamName` (`smithy_query(query="digest")`) — read
//! off the built input through the tree's one rendering of a shape as a document
//! ([`recorded_shape`]) rather than per operation, so an operation added later is decided
//! against the resource its own input names without a second hand-kept table. That rendering
//! is BOUNDED in depth and in how many values it writes, which is what keeps the cost of
//! reading it independent of the body a caller sent; a request whose destination
//! configuration is large enough to fill that budget before a trailing `Tags` member is
//! reached carries no `aws:RequestTag/<key>` into the context, and a statement conditioned on
//! one is then left undecided — which never grants, and is why a `Deny` so conditioned is the
//! one clause such a request could escape.
//!
//! A request that addresses NO resource of its own — `ListDeliveryStreams`, which names no
//! stream at all — is decided against [`EVERY_RESOURCE`], and that is the whole of it: such an
//! action supports no resource-level permission, so only a statement whose own resource
//! element covers every resource is about it, and a grant written about particular streams, or
//! conditioned on what one of them carries, is about some other request. A refusal of it names
//! no resource either, because there is none to name.
//!
//! The CONDITION CONTEXT is the global tag keys this gate can answer for
//! ([`PUBLISHED_CONDITION_KEYS`]): `aws:ResourceTag/<key>` for the tags the addressed stream
//! HOLDS, and `aws:RequestTag/<key>` with `aws:TagKeys` for the tags the request CARRIES. That
//! is what lets a grant scoped to a tagged stream be decided here exactly as IAM decides it —
//! and, for a request that addresses no stream, what makes such a clause decide rather than go
//! unanswered: there is no resource, so there is no resource tag, and the statement states a
//! value the request does not have.
//!
//! ## The callers this gate does not bound
//!
//! * **The account's own published credential.** A request whose access key id neither the
//!   token service nor IAM holds a record for resolves to the account's own identity
//!   ([`sts_store::identity_is_account_credential`]), which is not a principal the IAM store
//!   holds policies for — the position AWS account root credentials are in. Such a request is
//!   allowed.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed policy
//!   belongs to AWS rather than to this account, so the IAM store holds no document for it;
//!   refusing on a grant this emulator cannot see would deny access AWS permits. An explicit
//!   `Deny` in a document that CAN be read still refuses, and a permissions boundary the store
//!   DOES hold still caps the grant.
//! * **An engine carrying no IAM store**, where no policy and no role can exist.
//! * **A session whose mint passed a SCOPE.** The decision reads the identity-based documents
//!   and the permissions boundary; the session policies a mint passed
//!   ([`sts_store::Caller::session_policies`]) are not read here, so a call those documents
//!   allow is served even where such a scope would have withheld it. The clause that refusal
//!   carries is stated beside the rest of this family
//!   ([`iam::no_session_policy_allows`]) for a gate that reads it.
//!
//! An expired session credential speaks for nobody: it carries no document, so every action it
//! asks for is refused, and the refusal names that state rather than the key it presented,
//! which this module never quotes back.
//!
//! Resolving the caller goes through the token service's own resolution, which first
//! materialises the session expiries the clock has already made due; that write is owed at the
//! same instant whether or not anybody called, which is why a REPORTING operation of this
//! service may take this decision too.

use ::std::sync::Arc;
use ::std::time::SystemTime;

use ::serde_json::Value;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};
use ::service_common::management_events::{recorded_member_name, recorded_shape, WithheldFromRecord};
use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, PreDispatchProtocol, Service,
};

/// The action namespace this service's operations are published under, which is its
/// `arnNamespace` and its SigV4 signing name alike (`smithy_query(query="service_info")`): a
/// policy statement spells one of them `firehose:<OperationName>`.
pub const ACTION_PREFIX: &str = "firehose";

/// The resource an action that addresses no single resource is decided against: every
/// resource, which is what a statement has to cover to be about such a call at all.
pub const EVERY_RESOURCE: &str = "*";

/// What a refusal names as the principal of a request whose session credential has already
/// expired: that credential speaks for nobody, and the key it presented is not quoted back.
const EXPIRED_CREDENTIAL_PRINCIPAL: &str = "an expired session credential";

/// The condition keys this gate can answer for, whether or not a request carries a value for
/// each: the global tag families, written up to and including the separator their members are
/// named after. A key outside this set leaves its statement undecided, which never grants and
/// never weakens a deny.
const PUBLISHED_CONDITION_KEYS: &[&str] = &["aws:RequestTag/", "aws:ResourceTag/", "aws:TagKeys"];

/// The members a request's identifiers are never read out of, and which are left out of the
/// document the resource and the tags are read from: the record payloads a write carries.
/// Nothing in them addresses a resource or names a tag, and a caller controls their size.
const PAYLOAD_MEMBERS: &[&str] = &["Record", "Records"];

/// The member every operation of this API but `ListDeliveryStreams` names its stream in
/// (`smithy_query(query="digest")`).
const STREAM_NAME_MEMBER: &str = "DeliveryStreamName";

/// The member a tag-carrying request holds its tags in: a list of `Tag` structures, whose own
/// members are `Key` and `Value` (`smithy_query(query="shape",shape="Tag")`).
const TAGS_MEMBER: &str = "Tags";

/// The member `UntagDeliveryStream` names the tags it removes by
/// (`smithy_query(query="operation",operation="UntagDeliveryStream")`).
const TAG_KEYS_MEMBER: &str = "TagKeys";

/// The `Tag` members a tag's key and value are read from.
const TAG_KEY_MEMBER: &str = "Key";
const TAG_VALUE_MEMBER: &str = "Value";

/// The envelope a pre-dispatch failure of one of this service's operations renders in: this
/// service speaks `awsJson1_1` (`smithy_query(query="service_info")`), which is the same value
/// the generated per-operation shim passes.
const JSON_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::Json {
    content_type: "application/x-amz-json-1.1",
    // The awsJson families convey the error type in the body's `__type`, not in a header.
    errortype_header: false,
};

/// The IAM action `operation` is performed under: `firehose:<OperationName>`.
#[must_use]
pub fn action_for(operation: &str) -> String {
    iam::iam_action(ACTION_PREFIX, operation)
}

/// The refusal a request to `operation` gets when the documents in force do not allow it — the
/// sentence IAM states such a refusal with — and `None` when they do.
///
/// `operation` is the operation's own name ([`Operation::NAME`]) and `request` the built
/// input as a document ([`recorded_shape`]), which is what the resource and the condition
/// context are read from.
#[must_use]
pub fn refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    operation: &str,
    request: &Value,
) -> Option<String> {
    let addressed = addressed(engine, ctx, request);
    let context = condition_context(request, &addressed);
    caller(engine, ctx).refusal(&action_for(operation), &addressed.resource, &context)
}

/// The Firehose stream a request addresses, as the decision needs it.
#[derive(Debug, Clone, Default)]
struct Addressed {
    /// The ARN IAM judges the action against, or [`EVERY_RESOURCE`] for a request that
    /// addresses no stream of its own.
    resource: String,
    /// The tags the addressed stream HOLDS, which are the values of `aws:ResourceTag/<key>`.
    resource_tags: Vec<(String, String)>,
}

/// The stream the request addresses: the ARN this service holds it under together with the
/// tags on it, the ARN the name the request carried would have in the Region it was signed for
/// when this account holds no such stream, and [`EVERY_RESOURCE`] when the request names none.
///
/// A READ of this service's own store, taken and given up again before the operation runs, so
/// it changes nothing a later caller sees.
fn addressed<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    request: &Value,
) -> Addressed {
    let Some(name) = member(request, STREAM_NAME_MEMBER) else {
        return Addressed {
            resource: EVERY_RESOURCE.to_string(),
            resource_tags: Vec::new(),
        };
    };
    let region = crate::state::request_region(ctx);
    let mut addressed = Addressed {
        resource: stream_arn(&region, name),
        resource_tags: Vec::new(),
    };
    let Some(state) = crate::state::service_state(engine) else {
        return addressed;
    };
    let store = state.lock();
    if let Some(stream) = store.streams.get(name) {
        addressed.resource.clone_from(&stream.arn);
        addressed.resource_tags = stream
            .tags
            .iter()
            .map(|(tag, value)| (tag.clone(), value.clone()))
            .collect();
    }
    addressed
}

/// The ARN a Firehose stream of this account carries in `region`, which is the value
/// `CreateDeliveryStream` mints and `DescribeDeliveryStream` reports.
#[must_use]
fn stream_arn(region: &str, name: &str) -> String {
    ::engine::emulator_arn(ACTION_PREFIX, region, &format!("deliverystream/{name}"))
}

/// The condition keys this request carries values for: the tags the addressed stream holds,
/// and the tags the request itself names.
fn condition_context(request: &Value, addressed: &Addressed) -> Vec<(String, String)> {
    let mut context = Vec::new();
    for (tag, value) in &addressed.resource_tags {
        context.push((format!("aws:ResourceTag/{tag}"), value.clone()));
    }
    for (tag, value) in request_tags(request) {
        context.push((format!("aws:RequestTag/{tag}"), value));
        // `aws:TagKeys` carries one value per key the request names, which is what IAM's set
        // qualifiers compare against.
        context.push(("aws:TagKeys".to_string(), tag));
    }
    for tag in removed_tag_keys(request) {
        context.push(("aws:TagKeys".to_string(), tag));
    }
    context
}

/// The tags a request carries, as `(key, value)` pairs. `Tags` is a LIST of `Tag` structures
/// on this service's tag-carrying operations, so a document holding one in any other shape
/// carries no tag this gate can read.
fn request_tags(request: &Value) -> Vec<(String, String)> {
    let Some(tags) = request
        .get(recorded_member_name(TAGS_MEMBER))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    tags.iter()
        .filter_map(|tag| {
            let key = member(tag, TAG_KEY_MEMBER)?;
            let value = member(tag, TAG_VALUE_MEMBER).unwrap_or_default();
            Some((key.to_string(), value.to_string()))
        })
        .collect()
}

/// The tag keys an untagging request names, which are values of `aws:TagKeys` exactly as the
/// keys of a tag-carrying request are.
fn removed_tag_keys(request: &Value) -> Vec<String> {
    request
        .get(recorded_member_name(TAG_KEYS_MEMBER))
        .and_then(Value::as_array)
        .map(|keys| {
            keys.iter()
                .filter_map(Value::as_str)
                .filter(|key| !key.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// One string member of a document, when it states a non-empty one. The document names its
/// members as [`recorded_member_name`] spells them, which is the form [`recorded_shape`]
/// writes.
fn member<'a>(document: &'a Value, name: &str) -> Option<&'a str> {
    document
        .get(recorded_member_name(name))
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
}

/// The principal a request speaks for, and everything the decision is made from.
#[derive(Debug, Clone, Default)]
struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
    arn: String,
    /// The identity-based policy documents in force on the principal.
    documents: Vec<String>,
    /// The permissions boundary in force on the principal, when it carries one whose document
    /// this emulator holds.
    boundary: Option<String>,
    /// Set when nothing the identity-based decision found can refuse this caller once no
    /// readable document DENIES the action: the account's own published credential, which
    /// holds no IAM policies, or a principal carrying a grant this emulator cannot read (see
    /// the module docs).
    unbounded: bool,
}

impl Caller {
    /// `Some(message)` when the documents in force do not let this caller perform `action` on
    /// `resource` under `context` — the sentence the refusal carries — and `None` when they
    /// do.
    ///
    /// IAM's order: an explicit `Deny` in a document that CAN be read refuses the request
    /// whatever else the principal carries; otherwise a grant is needed, which a caller this
    /// gate does not bound has by definition (see the module docs); and a grant is capped by
    /// the permissions boundary, since "a permissions boundary sets the maximum permissions
    /// that an identity-based policy can grant" (IAM, permissions boundaries), which takes
    /// permissions away and grants none of its own.
    fn refusal(
        &self,
        action: &str,
        resource: &str,
        context: &[(String, String)],
    ) -> Option<String> {
        // An identity-based document states no `Principal` element, so the decision rests on
        // the action, the resource and the context alone. This service's model publishes no
        // resource-based policy for a stream, so there is no second document to read.
        let request = iam::Request::new(action, resource, &[])
            .with_context(context)
            .with_published_keys(PUBLISHED_CONDITION_KEYS);
        let said = iam::identity_decision(&self.documents, &request);
        if said == Decision::Denied {
            return Some(self.refused(action, resource, iam::IDENTITY_POLICY_EXPLICIT_DENY));
        }
        if said != Decision::Allowed && !self.unbounded {
            return Some(self.refused(action, resource, &iam::no_identity_policy_allows(action)));
        }
        // The ceiling in force on the principal. Read only for a call that was granted: one a
        // document explicitly denies is already refused on that deny.
        if let Some(boundary) = &self.boundary {
            let reason = match iam::identity_decision(::std::slice::from_ref(boundary), &request) {
                Decision::Allowed => return None,
                // An explicit deny is a fact about the boundary document, so the clause names
                // it; a boundary that merely states nothing withheld the grant.
                Decision::Denied => iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY.to_string(),
                Decision::NotStated => iam::no_permissions_boundary_allows(action),
            };
            return Some(self.refused(action, resource, &reason));
        }
        None
    }

    /// This caller's refusal of one action, in IAM's own wording: the principal that signed,
    /// the action it asked for, the resource it addressed where it addressed one, and which of
    /// IAM's rules withheld the grant. A request that addresses no resource has none to name,
    /// so its sentence closes after the action.
    fn refused(&self, action: &str, resource: &str, reason: &str) -> String {
        if resource == EVERY_RESOURCE {
            return format!(
                "{} {reason}",
                iam::not_authorized_to_perform_action(&self.arn, action)
            );
        }
        iam::not_authorized_by_identity_policy(&self.arn, action, resource, reason)
    }
}

/// The principal this request speaks for, with the identity-based policies in force on it.
///
/// The IAM guard is taken and given up again around the session registry's rather than held
/// across it, so no request holds the two at once.
fn caller<Eng: Send + Sync + 'static>(engine: &Eng, ctx: &OperationContext<'_>) -> Caller {
    let access_key_id = ::engine::extract_akid(&ctx.parts().headers);
    let iam_state = sts_store::iam_state(engine);
    // A LONG-TERM access key speaks for the IAM user that holds it, and a key IAM holds no
    // record of is the account's own published credential — the identity service's own
    // reading of both.
    let long_term = match &iam_state {
        Some(iam) => sts_store::long_term_identity(Some(&iam.lock()), &access_key_id),
        None => sts_store::ambient_identity(),
    };
    let (arn, policies_arn, unbounded) = match sts_store::service_state(engine) {
        Some(sts) => {
            let resolved = {
                let mut sessions = sts.lock();
                sts_store::resolve_request_caller(
                    &mut sessions,
                    &access_key_id,
                    SystemTime::now(),
                    ctx.credential_store(),
                    long_term,
                )
            };
            match resolved {
                Ok(resolved) => (
                    resolved.identity.arn.clone(),
                    resolved.identity_policies_arn().to_string(),
                    resolved.identity_is_account_credential(),
                ),
                // An expired session credential speaks for nobody: it carries no document, so
                // every action it asks for is refused — and the refusal names the credential's
                // STATE rather than the key id that was presented, which this module never
                // quotes back.
                Err(_) => {
                    return Caller {
                        arn: EXPIRED_CREDENTIAL_PRINCIPAL.to_string(),
                        ..Caller::default()
                    };
                }
            }
        }
        // No session registry on this engine: the only identity a request can present is a
        // long-term one.
        None => {
            let account = sts_store::identity_is_account_credential(&long_term.arn);
            (long_term.arn.clone(), long_term.arn, account)
        }
    };
    let mut caller = Caller {
        arn,
        unbounded,
        ..Caller::default()
    };
    let Some(iam) = &iam_state else {
        return caller;
    };
    let store = iam.lock();
    if let Some(policies) = store.principal_policies(&policies_arn) {
        caller.documents = policies.documents;
        // An attachment the collection resolved no document for is an entry of AWS's own
        // catalog this emulator does not carry: a grant it cannot read.
        caller.unbounded |= !policies.uncarried.is_empty();
    }
    caller.boundary = store.permissions_boundary_document(&policies_arn);
    caller
}

/// One modelled operation served behind this service's authorization gate: IAM decides the
/// call, and only a call it permits reaches the operation.
///
/// It wraps the operation at the TYPED seam ([`Operation`]), so the gate is handed the
/// deserialized input and reads the resource and the tags off the built shape rather than
/// parsing a body a second time; and the refusal travels through the operation's own error
/// channel, so it is rendered in this service's envelope like every other failure.
pub struct Authorized<O, Eng> {
    /// The operation that serves a call IAM permits.
    operation: O,
    /// The shared engine: the IAM and session stores the decision is read from live there.
    engine: Arc<Eng>,
}

impl<O, Eng> Authorized<O, Eng> {
    /// Wrap one operation, already constructed from the shared engine.
    pub fn new(operation: O, engine: Arc<Eng>) -> Self {
        Self { operation, engine }
    }
}

impl<O, E, Eng> Operation for Authorized<O, Eng>
where
    O: Operation<Error = crate::scaffolded::Scaffolded<E>>,
    E: smithy_server_runtime::OperationError + Send + 'static,
    Eng: Send + Sync + 'static,
{
    type Input = O::Input;
    type Output = O::Output;
    type Error = O::Error;

    const NAME: &'static str = O::NAME;
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = O::INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = O::OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = O::SUCCESS_STATUS;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let request = recorded_shape(
            &input,
            O::INPUT_SCHEMA,
            WithheldFromRecord {
                omitted: PAYLOAD_MEMBERS,
                ..WithheldFromRecord::default()
            },
        );
        if let Some(message) = refusal(&*self.engine, ctx, O::NAME, &request) {
            return Err(crate::scaffolded::Scaffolded::access_denied(message));
        }
        self.operation.handle(input, ctx).await
    }
}

impl<O, E, Eng> ErasedOperation for Authorized<O, Eng>
where
    O: Operation<Error = crate::scaffolded::Scaffolded<E>> + ErasedOperation,
    E: smithy_server_runtime::OperationError + Send + 'static,
    Eng: Send + Sync + 'static,
{
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The framework's own per-request sequence, driven with THIS wrapper as the
            // operation, so the handler it calls is the gated one.
            smithy_server_runtime::run_operation_http(self, svc, req, ctx, JSON_ENVELOPE).await
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The wrapped operation's modelled schemes: gating a call must not change which
        // credentials sign it.
        self.operation.auth_schemes()
    }
}

#[cfg(test)]
mod tests;
