// SPDX-License-Identifier: CC0-1.0

//! One modelled operation served with its boundary refusals STATED the way this endpoint
//! states one: every clause quoting the value the request carried, worded for the operation
//! that was refused, and the clauses of one member in the order this endpoint reports them.
//!
//! # Why the request has to still be here
//!
//! Two of the three things this endpoint states about a refusal are unreachable from
//! [`Service::override_refusal`], the seam the framework hands a refused request's violations
//! to:
//!
//! * the value a clause quotes is the caller's own bytes, IN FULL. The framework's constraint
//!   walk renders a value longer than a ceiling of its own as a byte-bounded prefix plus
//!   `... [<n> bytes]` (`vendor/smithy-schema-server/src/constraints.rs`), which is wire text
//!   no AWS message carries; by the time that seam is reached the value behind the elision is
//!   gone, so restoring it takes the request
//!   ([`service_common::validation::refusing_violations_with_echoes`], the shared collecting
//!   walk that owns every bound on what one clause may quote).
//! * which member a violation is about is `(operation, member path)` rather than the path
//!   alone — `CollectionName`, `CollectionGroupName` and `PolicyName` all declare the same
//!   trait at the same member path `name` — and that seam is handed no operation. Here the
//!   operation is in scope as `O::NAME`, filed with the wrapper.
//!
//! The third, the ORDER of one member's clauses, is stated in both places from the one
//! derivation ([`crate::service::stated_violations`], over this service's own record of which
//! positions state which order), so a refusal this wrapper renders and one the framework's
//! seam renders cannot read differently.
//!
//! # Why not the shared quoting wrapper
//!
//! [`service_common::quoted_refusals::QuotedRefusals`] restores the same clause from the same
//! walk, and this wrapper takes BOTH of those from it rather than spelling either again: the
//! collecting walk and the restoring step below are that module's and this crate adds neither.
//! What it cannot do is state the other two facts above, because it renders its refusal through
//! [`Service::override_refusal`], which is handed the violations alone — so a clause whose
//! wording or whose order depends on WHICH operation was refused would come out of it worded
//! for no operation. That is the whole of what is here.
//!
//! # What it does NOT re-implement
//!
//! The violations are the framework's own deserializer and constraint walk, the status, the
//! envelope and the error code are the framework's own refusal renderer's, and every request
//! this wrapper does not refuse is handed to the operation behind it — which runs the whole
//! generated deserialize -> validate -> handle -> serialize sequence as it always does. The
//! cost is DELIBERATE, and the same one [`service_common::quoted_refusals`] states: EVERY
//! request this service serves is read twice, once here and once by the walk behind it,
//! because the framework hands no already-built input to an operation — so the collecting walk
//! is the only place a clause's value half can be restored from. A refusal answered here is
//! not counted in the framework's per-operation telemetry.
//!
//! The wrapper is ONE type for every operation, not one per operation: what it needs of the
//! operation is the operation's NAME, the walk bound to its input schema, and the operation
//! itself behind an [`ErasedOperation`], and the walk travels as a function POINTER — the
//! reason `service_common`'s own quoting wrapper holds its own that way — so the body below is
//! compiled once instead of 54 times.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::constraints::envelope;
use aws_smithy_schema_server::ProtocolError;
use service_common::validation::SubmittedEcho;
use service_common::validation_message::quoting_the_whole_submitted_value;
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, Refused, ServerHttpProtocol, Service,
    Violation,
};

use super::{stated_violations, VALIDATION_EXCEPTION};

/// How this layer reads one request: the shared collecting walk, bound to ONE operation's
/// input schema, pairing each violation with how a clause can state the value it is about.
type Collect = fn(&dyn ServerHttpProtocol, &RtRequest) -> Vec<(Violation, SubmittedEcho)>;

/// One modelled operation, served with the refusals of its own constraints stated this
/// endpoint's way.
pub struct StatedRefusal {
    /// The operation shape name, which is what tells a collection name from a policy name at
    /// the member path they share.
    name: &'static str,
    collect: Collect,
    /// The operation a request this wrapper does not refuse is served by, held erased so the
    /// wrapper is one type: it is constructed from the SAME shared engine the generated entry
    /// threads into every operation, so it reads and writes the one store.
    operation: Box<dyn ErasedOperation>,
}

impl StatedRefusal {
    /// State the refusals of `operation`, already constructed from the shared engine.
    pub fn of<O: Operation + ErasedOperation + 'static>(operation: O) -> Self {
        Self {
            name: O::NAME,
            collect: service_common::validation::refusing_violations_with_echoes::<O>,
            operation: Box::new(operation),
        }
    }

    /// How this endpoint refuses `req` for its own constraints, or `None` when the request
    /// breaks none of them — which leaves it to the operation behind this wrapper.
    fn refusal(&self, svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
        let definition = svc.definition();
        let protocol = svc
            .override_protocol()
            .unwrap_or_else(|| definition.protocol());
        // The value half of every clause the framework ELIDED restored to the bytes the
        // request carried; a clause the walk wrote from anything else — a collection's size
        // summary, a value it has no rendering for — keeps the framework's own text, and a
        // value that walk WITHHELD (a `@sensitive` member's, of which this model declares
        // none) is put back only as far as that walk's own ceiling, which is the shared
        // restoring step's rule and not this crate's.
        let restored: Vec<Violation> = (self.collect)(protocol, req)
            .into_iter()
            .map(|(violation, echo)| quoting_the_whole_submitted_value(violation, &echo))
            .collect();
        if restored.is_empty() {
            return None;
        }
        let stated = stated_violations(Some(self.name), &restored);
        let chosen = Refused {
            code: VALIDATION_EXCEPTION.to_string(),
            message: envelope(&stated)?,
        };
        // The status and the wire envelope stay with the framework's own refusal channel,
        // which is what the walk behind this wrapper would have answered through.
        Some(definition.refusal_response(ProtocolError::Invalid(stated), Some(chosen), req))
    }
}

impl ErasedOperation for StatedRefusal {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // Computed before the await: `&dyn ErasedServiceDefinition` is not `Sync` and
            // this future is, so nothing read off the definition may cross one.
            if let Some(refusal) = self.refusal(svc, req) {
                return refusal;
            }
            self.operation.run(svc, req, ctx).await
        })
    }

    /// The WRAPPED operation's own modelled auth schemes: wrapping an operation must not
    /// change which schemes sign it, so the router reads the same answer for a wrapped
    /// operation as for the generated one behind it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: wrapping an operation leaves the signing requirement exactly as the model states
    /// it — the wrapper answers the schemes of the operation behind it, whatever they are.
    ///
    /// The rows span the kinds of operation this service publishes: a create, a batch read, a
    /// listing and a tag write.
    #[test]
    fn the_wrapper_declares_the_wrapped_operations_own_schemes() {
        let engine = ::std::sync::Arc::new(::engine::InMemoryEngine::new());
        /// One row: the wrapped operation's own schemes beside the wrapper's.
        macro_rules! rows {
            ($($module:ident :: $operation:ident),+ $(,)?) => {
                [$((
                    <crate::ops::$module::$operation<::engine::InMemoryEngine> as Operation>::NAME,
                    crate::ops::$module::$operation::new(::std::sync::Arc::clone(&engine))
                        .auth_schemes(),
                    StatedRefusal::of(crate::ops::$module::$operation::new(
                        ::std::sync::Arc::clone(&engine),
                    ))
                    .auth_schemes(),
                )),+]
            };
        }
        for (operation, modelled, wrapped) in rows!(
            create_collection::CreateCollection,
            batch_get_collection::BatchGetCollection,
            list_collections::ListCollections,
            tag_resource::TagResource,
        ) {
            assert_eq!(
                wrapped, modelled,
                "case {operation:?}: expected the wrapper to declare the operation's own \
                 schemes {modelled:?}, got {wrapped:?}"
            );
        }
    }
}
