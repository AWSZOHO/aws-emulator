// SPDX-License-Identifier: CC0-1.0

//! The refusals this service answers a request that did not send a `@required` member
//! with: the code the model names for that class of value, and — for the two classes
//! below — a message only where the code alone does not say which value was required.
//!
//! # The rule
//!
//! CodeCommit models one error per value an operation cannot run without —
//! `CommitRequiredException` for a commit specifier ([`super::absent_commit_specifier`]),
//! `BlobIdRequiredException` for the object name of a blob
//! ([`super::blob_id_refusals`]) — and answers each of them the same way
//! ([`crate::state::absent_required_member_message`]): the code and the status, with no
//! `message` member, because such a member is found absent while the request is being
//! READ and the answer states which value was required through its code — except where
//! the OPERATION takes another member of the same class that the model does not
//! require, where the code does not say which of the two the operation cannot run
//! without and the refusal names the member the request left out.
//!
//! A member that IS present and carries a value the operation cannot use is a
//! different refusal and carries a message of its own, raised by the handler that
//! reads it, because the shapes these members target carry no modelled constraint and
//! such a value reaches the handler.
//!
//! # Why it lives here and not at the refusal seam
//!
//! A member the model marks `@required` never reaches a handler — it is non-`Option`
//! on the generated input shape, so the request is refused while it is being read —
//! and the one seam over that refusal,
//! [`smithy_server_runtime::Service::override_refusal`], words a refusal from the
//! member at fault ALONE ([`smithy_server_runtime::Refused`]): one table keyed on the
//! member's name, for every operation of the service at once. These classes are not
//! that, because the same member name is `@required` on one operation and optional on
//! another, and the code belongs to the OPERATION rather than to the name — so each is
//! stated through the operation's own modelled error enum, at the seam that runs
//! earlier ([`smithy_server_runtime::Service::override_operation`], where
//! [`super::conflict_resolution`] states its own).
//!
//! Nothing about the model is written down here. WHICH member the request left out
//! comes from the framework's own deserializer and constraint walk over it
//! ([`service_common::validation::refusing_violations`], the collecting half every
//! service that words its own pre-handler refusal shares), so this layer cannot find a
//! different refusal from the walk that runs behind it; the code and the status come
//! from the operation's modelled error. A request this layer declines is handed to the
//! operation the routing table names, which still owns deserialize -> validate ->
//! handle -> serialize and every modelled error.
//!
//! The cost is that such a request's body is read twice before it is answered (once
//! where the decision is made, in `override_operation`, and again when this operation
//! re-derives it from the request the router passes back — that seam hands back a
//! BORROWED operation, so there is nowhere to carry the first answer), and a third
//! time by the dispatch that serves it when this layer leaves it alone. It is paid
//! only by the operations the classes below name; the routing key decides that before
//! a byte of the body is read.
//!
//! # How a class is stated
//!
//! This module holds the machinery ONCE — which violation it answers, how the modelled
//! refusal is serialized, and the operation the router is handed — and each class of
//! refusal is one module naming its own members, its modelled error shape and the
//! operations that take such a member, through [`absent_member_refusal`].

use std::marker::PhantomData;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use service_common::validation::refusing_violations;
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, OperationError, ServerHttpProtocol,
    Service, Violation, ViolationKind,
};

/// An operation one of whose `@required` members this service answers the ABSENCE of
/// with that class's own code — the error enum is per operation, so the refusal is
/// reached through this trait rather than by naming one error channel.
pub(super) trait AbsentMemberRefusal: Operation {
    /// This operation's members whose absence earns that refusal.
    const REFUSED_ABSENT_MEMBERS: &'static [&'static str];

    /// The modelled refusal for `member`, the one this request left out, carrying the
    /// message the service words that absence with.
    fn absent_member_refusal(member: &str) -> Self::Error;
}

/// State one class of absent-member refusal: implement [`AbsentMemberRefusal`] for
/// each operation that takes such a member, and dispatch [`probe`] on the routing key
/// over the same list.
///
/// The class names its modelled error shape, the members that earn it, the function
/// this crate words it with (taking the absent member's wire name), and one line per
/// operation — that operation's module, its generated operation type (whose name is
/// also its routing key) and its modelled error enum.
macro_rules! absent_member_refusal {
    (
        $variant:ident {
            members: $members:expr,
            message: $message:expr,
            operations: [$($module:ident :: $operation:ident / $errors:ident),+ $(,)?],
        }
    ) => {
        $(
            impl<Eng: Send + Sync + 'static>
                $crate::service::absent_required_member::AbsentMemberRefusal
                for $crate::ops::$module::$operation<Eng>
            {
                const REFUSED_ABSENT_MEMBERS: &'static [&'static str] = $members;

                fn absent_member_refusal(member: &str) -> Self::Error {
                    $crate::ops::$module::$errors::$variant(
                        $crate::ops::types::$variant {
                            message: $message(member),
                        },
                    )
                    .into()
                }
            }
        )+

        /// The response this class answers `req` with, or `None` where this class has
        /// nothing to say about it.
        pub(super) fn refusal_response_for<Eng: Send + Sync + 'static>(
            key: &str,
            protocol: &dyn ::smithy_server_runtime::ServerHttpProtocol,
            req: &::aws_smithy_runtime_api::http::Request,
        ) -> Option<::aws_smithy_runtime_api::http::Response> {
            match key {
                $(
                    stringify!($operation) => {
                        $crate::service::absent_required_member::probe::<
                            $crate::ops::$module::$operation<Eng>,
                        >(protocol, req)
                    }
                )+
                _ => None,
            }
        }
    };
}

pub(super) use absent_member_refusal;

/// The response this layer answers `req` with, or `None` to leave the request to the
/// framework and the operation it names: every class of absent-member refusal, asked in
/// turn. A routing key belongs to at most one class, so the order is immaterial.
pub fn refusal_response_for<Eng: Send + Sync + 'static>(
    key: &str,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<RtResponse> {
    super::absent_commit_specifier::refusal_response_for::<Eng>(key, protocol, req)
        .or_else(|| super::blob_id_refusals::refusal_response_for::<Eng>(key, protocol, req))
}

/// Which of `O`'s members the request did not send, when that is what `violations`
/// describes.
///
/// The service answers the FIRST violation it names an error for (the refusal seam's
/// own order), so this layer answers only when that first violation is such a member.
/// A member the request did not send is found while READING the request, and the
/// reader stops at the first one it meets, so such a refusal normally stands alone: a
/// request that also leaves another member out is refused for whichever of them the
/// reader met first, exactly as the seam refuses it, and a request that broke a
/// declared constraint instead carries no absent member at all.
fn absent_refused_member<O: AbsentMemberRefusal>(violations: &[Violation]) -> Option<String> {
    let violation = violations.first()?;
    (matches!(violation.kind, ViolationKind::MissingRequiredMember)
        && O::REFUSED_ABSENT_MEMBERS.contains(&violation.path.as_str()))
    .then(|| violation.path.clone())
}

/// The absent-member refusal `req` earns before `O`'s handler runs, rendered in this
/// service's own error envelope, or `None` where it earns none.
pub(super) fn probe<O: AbsentMemberRefusal>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<RtResponse> {
    let member = absent_refused_member::<O>(&refusing_violations::<O>(protocol, req))?;
    let refusal = O::absent_member_refusal(&member);
    match protocol.serialize_error(
        refusal.as_serializable(),
        refusal.variant_schema(),
        refusal.shape_name(),
        refusal.http_status(),
    ) {
        Ok(response) => Some(response),
        // A refusal that will not serialize leaves the request to the framework,
        // which refuses it in its own envelope — the very divergence this layer
        // removes, so it is traced rather than passed over silently.
        Err(error) => {
            tracing::warn!(
                operation = O::NAME,
                %error,
                "the refusal for an absent required member would not serialize; it falls back to \
                 the framework's own envelope"
            );
            None
        }
    }
}

/// The operation this service serves a request that sent no such member.
///
/// An [`ErasedOperation`] rather than a response built in `override_operation`,
/// because that seam hands the router a BORROWED operation. It holds no state: the
/// refusal is re-derived from the same request the router passes back into
/// [`ErasedOperation::run`], so one value serves every such request.
///
/// `Eng` is the engine the service is generic over. It is never touched — the refusal
/// reads nothing and writes nothing — but naming it is what lets this value sit on
/// `EmulatedService<Eng>` and reach the per-operation types, which are generic over
/// the same engine.
pub struct AbsentRequiredMember<Eng> {
    engine: PhantomData<Eng>,
}

impl<Eng> AbsentRequiredMember<Eng> {
    /// The one refusal value a service holds.
    pub const fn new() -> Self {
        Self {
            engine: PhantomData,
        }
    }
}

impl<Eng> Default for AbsentRequiredMember<Eng> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for AbsentRequiredMember<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The protocol is read, used and dropped inside this one block: `&dyn
            // ErasedServiceDefinition` is not `Sync`, so holding one across the await
            // below would make this future non-`Send`. The routing key is borrowed
            // from the request, which outlives it.
            let (key, answered) = {
                let protocol: &dyn ServerHttpProtocol = svc.definition().protocol();
                let key = protocol.routing_key(req).ok();
                let answered = key.and_then(|key| refusal_response_for::<Eng>(key, protocol, req));
                (key, answered)
            };
            if let Some(response) = answered {
                return response;
            }
            // Nothing to state: this operation is reached only when
            // `override_operation` answered `Some`, so the refusal is normally found
            // again. If it somehow is not, the request is served by the operation the
            // routing table names, which runs the whole framework sequence over the
            // same bytes — the fail-safe direction.
            let operation = key.and_then(|key| svc.definition().routing_table().get(key));
            match operation {
                Some(operation) => operation.run(svc, req, ctx).await,
                None => svc.definition().routing_error_response(req),
            }
        })
    }

    /// `None` — the framework reads the schemes off the MODELLED operation the
    /// request's routing key names, which is what the model bakes them on, so
    /// answering one refusal here cannot change which schemes sign the request.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        None
    }
}
