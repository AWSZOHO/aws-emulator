// SPDX-License-Identifier: CC0-1.0

//! The modelled `@pattern`s of this model held to the WHOLE value, applied before any handler
//! of this service runs — and every constraint one request breaks stated together.
//!
//! # The rule
//!
//! A member's `@pattern` is a requirement about the REQUEST: a value the expression does not
//! account for END TO END is refused `BadRequestException` (HTTP 400) naming that member and
//! quoting the expression, before any state this service holds is looked at. A request that
//! breaks SEVERAL constraints is one refusal counting all of them, however many members and
//! however many requirements of one member were broken.
//!
//! The framework's constraint walk compiles a `@pattern` with the `regex` crate and SEARCHES
//! the value with it, which is what a Smithy `@pattern` states; the validator in front of this
//! service MATCHES the whole value instead. The difference is not academic for this model:
//! every identifier shape here writes its branches as a top-level alternation inside one
//! `^`…`$` pair (`^<name>|<name>/<id>|arn:…$`), so the search is satisfied by any value whose
//! FIRST characters match the first branch — a value of any length, carrying anything at all
//! after them. Such a value was admitted here and refused there, so a request AWS refuses as
//! invalid input travelled into a handler and was answered from a state lookup (a different
//! class and a different status), and a value breaking that expression AND a declared bound
//! was reported as the bound alone, under a count that never exceeded one.
//!
//! Both halves of that gap — an expression the boundary cannot compile at all, and one it
//! compiles and searches where this service matches the whole value — are closed by the
//! tree's one statement of this rule
//! (`::service_common::unapplied_patterns::unapplied_violations_over_whole_values`), which
//! this module calls; the violations it finds are stated together with the walk's own in one
//! counted envelope, with the clauses about ONE member stating its expression requirement
//! before its bound requirement, which is the order this service's refusals state them in.
//!
//! Neither a member nor an expression is named here: which positions of an operation's input
//! carry an expression is read off that operation's own input schema, and the CHECK is the
//! model's own expression text. So the requirement reaches a request for whatever member of
//! whatever operation declares one, and a model refresh needs no edit here.
//!
//! What is this service's OWN stays where it already is: the words such a refusal is stated
//! in are [`super::constraint_refusal`]'s — the one wording every constraint refusal of this
//! service is carried in — and the member an error body reports its text in is
//! [`super::error_message_member`]'s, so a refusal taken here reads exactly like one the
//! framework's own boundary took.
//!
//! # Why a wrapper
//!
//! [`smithy_server_runtime::Service::override_refusal`] is handed the violations ALONE — no
//! request and no operation — so an expression cannot be applied there: it has to be applied
//! to the REQUEST, against the input schema of the operation the request named. A
//! per-operation wrapper has both, which is why this is one.
//!
//! A request whose values the boundary and this service read the same way is handed to the
//! operation behind the wrapper untouched, so the framework still owns the whole
//! deserialize -> validate -> handle -> serialize sequence and every status, shape and
//! message it answers with.

use std::marker::PhantomData;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::service_common::front_door::worded_rejection;
use ::service_common::unapplied_patterns::{
    stated_together, unapplied_violations_over_whole_values,
};
use ::service_common::validation::refusing_violations;
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, Service,
};

/// One modelled operation of this service, served so that every constraint its request breaks
/// is stated — the ones the boundary validator applies and the ones it declares and applies
/// differently.
///
/// It makes no routing decision and holds no state of its own: `served` is the operation the
/// generated routing table names for this key, built from the SAME shared engine, and a
/// request this wrapper has nothing to say about is handed to it untouched.
struct ApplyingModelledPatterns<Op> {
    /// The operation as this service otherwise serves it.
    served: Box<dyn ErasedOperation>,
    /// The operation this wrapper stands in front of, carried as a TYPE alone: the check needs
    /// its input shape to read the request into and its input schema to read the declared
    /// expressions off, and nothing else.
    operation: PhantomData<fn() -> Op>,
}

impl<Op: Operation> ApplyingModelledPatterns<Op> {
    /// How this service refuses `req` when one of its values does not account for its
    /// member's modelled expression end to end — and `None` when every value does, which
    /// leaves the request, and every refusal the framework's own boundary states, exactly
    /// where they were.
    ///
    /// The walk's own violations are collected only once there IS such a value, so a request
    /// the boundary alone decides is answered by the boundary alone and this layer changes
    /// nothing about it.
    ///
    /// The protocol is read, used and dropped inside this one function, so nothing borrowed
    /// from the service definition is held across the caller's await.
    fn refusal(&self, svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
        // The codec the request is SERVED in, resolved the way the framework's own dispatch
        // resolves it: a layer that read the request with a different codec from the operation
        // behind it would find a different violation set, or none at all.
        let protocol = svc
            .override_protocol()
            .unwrap_or_else(|| svc.definition().wire_protocol(req).protocol());
        // The expressions the boundary declares and applies differently from this service.
        let unapplied = unapplied_violations_over_whole_values::<Op>(protocol, req, |_| false);
        if unapplied.is_empty() {
            return None;
        }
        // The constraints the boundary DOES apply, from the same shared collecting walk the
        // framework's own refusal travels through, so a request breaking both classes is one
        // counted refusal stating a clause for each.
        let walked = refusing_violations::<Op>(protocol, req);
        let violations = stated_together(Op::INPUT_SCHEMA, walked, unapplied);
        let refused = super::constraint_refusal(&violations);
        // The service's own words, and the member its error bodies carry them in: a refusal
        // taken here is the same answer the framework's own boundary gives for the clauses it
        // does state.
        Some(super::error_message_member::with_modelled_message_member(
            worded_rejection(svc, req, violations, refused),
        ))
    }
}

impl<Op: Operation> ErasedOperation for ApplyingModelledPatterns<Op> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The whole refusal is decided — and the borrow of the definition it is rendered
            // through taken and dropped — BEFORE the await below: `&dyn
            // ErasedServiceDefinition` is not `Sync`, so holding one across that await would
            // make this future non-`Send`.
            if let Some(refused) = self.refusal(svc, req) {
                return refused;
            }
            self.served.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.served.auth_schemes()
    }
}

/// `served` — one already-wrapped modelled operation — served behind this check.
#[must_use]
pub(super) fn applying_the_modelled_patterns_of<Op: Operation>(
    served: Box<dyn ErasedOperation>,
) -> Box<dyn ErasedOperation> {
    Box::new(ApplyingModelledPatterns::<Op> {
        served,
        operation: PhantomData,
    })
}
