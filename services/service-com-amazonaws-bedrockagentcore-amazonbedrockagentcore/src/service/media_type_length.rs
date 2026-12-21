// SPDX-License-Identifier: CC0-1.0

//! The modelled LENGTH of a MEDIA TYPE, which this service declares and does not apply to a
//! request.
//!
//! # The rule
//!
//! A media type is the HTTP exchange's own metadata — what the body is in, and what the caller
//! will read an answer in — carried in the header fields HTTP defines for it (`Content-Type`
//! and `Accept`), and a call of this service is served whatever length the caller's header
//! value has: a parameterised vendor media type is long, and nothing about serving the call
//! depends on how long it is. So the `@length` the model declares on a member bound to one of
//! those two header fields is not applied to a request, while every other member of the same
//! operation — the session id, the trace context, the account and the payload — is held to its
//! own.
//!
//! The members are the two this service binds to those header fields, named by the MODELLED
//! member name, which is the path the validating walk reports a violation of one at (source:
//! `smithy_query(query="operation", operation="InvokeAgentRuntime")` and the same for
//! `InvokeAgentRuntimeCommand`, the only two operations of this service whose input binds
//! `Content-Type` or `Accept`; both target `MimeType` with `@length` 1..256).
//!
//! # Why a seam in front of the request walk
//!
//! The walk that refuses such a request is model-driven and runs inside the framework's own
//! deserialize -> validate -> handle -> serialize sequence, before any handler is reached, so
//! no handler can admit a value that walk rejects. An operation this service reads the request
//! of itself says so where it assembles the refusal
//! (`service_common::event_stream::read_request_admitting`, which
//! [`crate::ops::invoke_agent_runtime_command`] drives with [`is_unapplied`]); an operation the
//! generated sequence serves needs a layer in FRONT of that sequence, which is what
//! [`WhateverTheMediaTypesLength`] is. Both ask this module the same question about the same
//! violation, so one class of request cannot be answered two ways on two operations of one
//! service.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::{Violation, ViolationKind};
use smithy_server_runtime::{BoxFuture, ErasedOperation, Operation, OperationContext, Service};

/// The members this service carries the HTTP media types of the exchange in: `contentType` is
/// bound to `Content-Type` and `accept` to `Accept`, on both operations that bind either.
pub(crate) const MEDIA_TYPE_MEMBERS: [&str; 2] = ["contentType", "accept"];

/// Whether `violation` is one this service does NOT hold a request to: the `@length` of a
/// member carrying one of the exchange's media types ([`MEDIA_TYPE_MEMBERS`]).
///
/// Keyed on the member path and the CLASS of violation alone, so every other requirement of
/// those members, and every requirement of every other member, keeps its refusal.
pub(crate) fn is_unapplied(violation: &Violation) -> bool {
    matches!(
        violation.kind,
        ViolationKind::MinLength(_) | ViolationKind::MaxLength(_)
    ) && MEDIA_TYPE_MEMBERS.contains(&violation.path.as_str())
}

/// `violations` with every requirement this service does NOT apply left out — what a refusal
/// is worded over, so a refusal never states a requirement this service does not apply.
///
/// A request that breaks a requirement the service DOES apply beside a media type's declared
/// length is refused on the applied requirement alone, which is what the sibling operation that
/// reads its own request answers too
/// (`service_common::event_stream::read_request_admitting`): one class of request cannot be
/// answered two ways on two operations of one service.
pub(crate) fn applied(violations: &[Violation]) -> Vec<Violation> {
    violations
        .iter()
        .filter(|violation| !is_unapplied(violation))
        .cloned()
        .collect()
}

/// One modelled operation of this service, served in FRONT of the framework's constraint walk:
/// a request that walk refuses only for a media type's declared length ([`is_unapplied`]) is
/// read, handled and serialized by the same three steps that sequence runs, and every other
/// request is handed to the generated [`ErasedOperation::run`], which owns
/// deserialize -> validate -> handle -> serialize and every modelled error.
///
/// Wraps the one operation instance this service serves that route with, rather than standing
/// beside a second one: the run slots an invocation waits for are held by the operation, so a
/// second instance would hand each path a bound of its own.
pub(crate) struct WhateverTheMediaTypesLength<O> {
    /// The operation this front stands in front of, built from the shared engine.
    operation: O,
}

impl<O> WhateverTheMediaTypesLength<O> {
    /// Wrap one operation, already constructed from the shared engine.
    pub(crate) fn new(operation: O) -> Self {
        Self { operation }
    }
}

impl<O: Operation + ErasedOperation> ErasedOperation for WhateverTheMediaTypesLength<O> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // Judged in one call that reads, uses and drops the protocol: `&dyn
            // ErasedServiceDefinition` is not `Sync`, so holding one across the await below
            // would make this future non-`Send`.
            if serves_past_the_walk::<O>(svc, req) {
                // `None` is a body that does not read as this operation's input at all, which
                // the framework's own sequence answers in this service's envelope.
                if let Some(served) = ::service_common::past_the_walk::served_past_the_walk(
                    &self.operation,
                    svc,
                    req,
                    ctx,
                )
                .await
                {
                    return served;
                }
            }
            self.operation.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: standing in front of an operation must
    /// not change which schemes sign its requests.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

/// Whether the walk refuses `req` and everything it found is a media type's declared length —
/// the request the three steps above serve.
///
/// The violations come from the framework's OWN deserializer and constraint walk, through the
/// one shared judgement (`service_common::past_the_walk`), so this and the walk behind it
/// cannot find a different set.
fn serves_past_the_walk<O: Operation>(svc: &dyn Service, req: &RtRequest) -> bool {
    let protocol = svc.definition().protocol();
    ::service_common::past_the_walk::only_unapplied_requirements::<O>(protocol, req, is_unapplied)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation at `path` of class `kind`, as the walk builds one.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some("a value".to_string()),
            sensitive: false,
        }
    }

    /// RULE: only the declared LENGTH of a member carrying one of the exchange's media types
    /// goes unapplied — at either end of the bound, on either member — and every other
    /// requirement of those members, and every requirement of every other member of either
    /// invocation path, is applied.
    #[test]
    fn only_the_media_types_declared_length_is_unapplied() {
        let cases: Vec<(&str, Violation, bool)> = vec![
            (
                "a content type past the declared maximum",
                violation("contentType", ViolationKind::MaxLength(256)),
                true,
            ),
            (
                "an accept past the declared maximum",
                violation("accept", ViolationKind::MaxLength(256)),
                true,
            ),
            (
                "a content type below the declared minimum",
                violation("contentType", ViolationKind::MinLength(1)),
                true,
            ),
            (
                "an accept below the declared minimum",
                violation("accept", ViolationKind::MinLength(1)),
                true,
            ),
            (
                "a content type the request omits, which is no value of it at all",
                violation("contentType", ViolationKind::MissingRequiredMember),
                false,
            ),
            (
                "the session id past its own maximum",
                violation("runtimeSessionId", ViolationKind::MaxLength(256)),
                false,
            ),
            (
                "the session id below its own minimum",
                violation("runtimeSessionId", ViolationKind::MinLength(33)),
                false,
            ),
            (
                "the trace state past its own maximum",
                violation("traceState", ViolationKind::MaxLength(512)),
                false,
            ),
            (
                "the MCP session id past its own maximum",
                violation("mcpSessionId", ViolationKind::MaxLength(1024)),
                false,
            ),
            (
                "the payload past its own maximum",
                violation("payload", ViolationKind::MaxLength(100_000_000)),
                false,
            ),
            (
                "the account outside its own pattern",
                violation("accountId", ViolationKind::Pattern("^[0-9]{12}$".to_string())),
                false,
            ),
        ];

        for (case, violation, expected) in &cases {
            let actual = is_unapplied(violation);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected is_unapplied == {expected}, got {actual}"
            );
        }
    }
}
