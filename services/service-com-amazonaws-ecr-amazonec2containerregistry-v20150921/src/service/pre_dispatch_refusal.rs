// SPDX-License-Identifier: CC0-1.0

//! How this service answers a request it refuses BEFORE dispatch — the plumbing every such
//! refusal shares, written once.
//!
//! Two refusals of this service are decided ahead of the generated operation: a body the
//! protocol cannot frame at all (`super::unreadable_body`), and the non-empty requirement a
//! batch read states on the list it batches over (`super::empty_batch_list`). Both are
//! reached from [`Service::override_operation`], the one seam a service has before dispatch,
//! and that seam hands the router a BORROWED [`ErasedOperation`] — so each of them is a
//! value of [`PreDispatchRefusal`] here rather than a response built in the seam.
//!
//! What differs between two such refusals is only WHAT they refuse and in whose words: the
//! condition and the sentence ([`Sentence`]), the wire error code and status, and the shape
//! the sentence is rendered in. Everything else — re-deriving the decision from the request
//! the router hands back, falling through to the generated routing table when it no longer
//! holds, serializing the sentence in the protocol's own error envelope, and authenticating
//! the request exactly as the operation it addressed would — is one behaviour and lives
//! here, so the two cannot drift apart.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
use aws_smithy_schema::Schema;
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, ErasedServiceDefinition, OperationContext, Service,
};

/// What a pre-dispatch layer refuses, and in what words: the sentence refusing `req`, or
/// `None` when there is nothing for that layer to refuse about it.
///
/// It is handed the service's own definition as well as the request, because which
/// operation a request addressed is read through that definition's protocol — so a layer
/// cannot disagree with the router about what the request named.
pub(super) type Sentence = fn(&dyn ErasedServiceDefinition, &RtRequest) -> Option<String>;

/// One refusal this service answers before any handler runs.
///
/// Holds no request state: the decision is re-derived from the same request the router
/// passes into [`ErasedOperation::run`], so one value serves every request that layer
/// refuses.
pub(super) struct PreDispatchRefusal {
    /// The wire error code (`__type`) the refusal carries, which is the code a client
    /// branches on.
    pub code: &'static str,
    /// The HTTP status it carries.
    pub status: u16,
    /// The shape the sentence is rendered in.
    pub schema: &'static Schema,
    /// The member of that shape carrying the sentence.
    pub member: &'static Schema,
    /// What this layer refuses ([`Sentence`]).
    pub sentence: Sentence,
}

/// The body of a pre-dispatch refusal: the one sentence it states, written under the member
/// the layer's shape carries it in.
#[derive(Debug, Clone)]
struct Refused {
    /// The member [`PreDispatchRefusal::member`] names.
    member: &'static Schema,
    /// The sentence [`PreDispatchRefusal::sentence`] produced.
    message: String,
}

impl SerializableStruct for Refused {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        s.write_string(self.member, self.message.as_str())?;
        Ok(())
    }
}

impl ErasedOperation for PreDispatchRefusal {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        let definition = svc.definition();
        // The same decision `Service::override_operation` made, re-derived from the same
        // request: this operation is reached only when that seam answered `Some`, so the
        // sentence is found again. Were it somehow not, the request is served exactly as
        // the generated routing table would serve it rather than refused in words nothing
        // decided.
        let Some(message) = (self.sentence)(definition, req) else {
            return match definition
                .protocol()
                .routing_key(req)
                .ok()
                .and_then(|key| definition.routing_table().get(key))
            {
                Some(op) => op.run(svc, req, ctx),
                None => Box::pin(std::future::ready(definition.routing_error_response(req))),
            };
        };
        let refused = definition
            .protocol()
            .serialize_error(
                &Refused {
                    member: self.member,
                    message: message.clone(),
                },
                self.schema,
                self.code,
                self.status,
            )
            // The protocol writes one string member into its own envelope, so this cannot
            // fail; a codec that somehow could not is answered in the envelope the framework
            // renders a malformed request in, at the same status.
            .unwrap_or_else(|_| {
                definition.framework_error_response(
                    ::aws_smithy_schema_server::ProtocolError::Malformed(message),
                    req,
                )
            });
        Box::pin(std::future::ready(refused))
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` is "defer to the modelled operation the routing key names", so a request a
        // pre-dispatch layer refuses is still authenticated exactly as the operation it
        // addressed is: neither an unreadable body nor an empty list is a reason to answer
        // an unsigned caller.
        None
    }
}
