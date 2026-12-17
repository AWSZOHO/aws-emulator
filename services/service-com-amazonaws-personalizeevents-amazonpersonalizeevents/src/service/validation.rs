// SPDX-License-Identifier: CC0-1.0

//! How this service states a request the framework refused before any handler ran, and
//! the gate that finds EVERY member such a request broke a rule about rather than only the
//! first.
//!
//! The framework hands a refusal over structurally — one [`Violation`] per rule the
//! request broke, carrying the path it sits at, what it failed and what it held — and
//! leaves the words to the service, because no model records them. This module is that
//! wording for every constrained member of every operation of this service, so no
//! operation can state a refusal its own way, and nothing here is keyed to an operation
//! or to a submitted value.
//!
//! The dialect it implements, over the envelope AWS states every constraint refusal in
//! (`N validation error(s) detected: ` over one clause per violated constraint, joined
//! with `; `):
//!
//! * a clause names the offending MEMBER PATH and the CONSTRAINT it broke and states NO
//!   value — `Value at '<path>' failed to satisfy constraint: <requirement>` — neither
//!   the bytes a present member submitted nor the `null` an ABSENT member would otherwise
//!   be stated with: this service's refusals name the member and the requirement, which
//!   is what a caller acts on, and echo nothing back;
//! * a `@pattern` requirement is quoted WITHOUT the `^`/`$` a whole-value pattern is
//!   written with, so a caller that lifts the expression out of the message and
//!   pre-validates its own input compiles the expression the service advertises;
//! * EVERY violated member is stated, at the member path it sits at however deep in the
//!   body that is, in member-path order, and the count the envelope opens with is the
//!   number of clauses that follow.
//!
//! Only the last of those needs more than the framework's own refusal: absence is found
//! while READING a request and a value outside a bound while the BUILT input is walked, and
//! the generated deserializer stops at the first `@required` member it cannot fill
//! (`missing_member` in the generated `deserialize`), so a request that left two members out
//! — or that left one out AND carried a value outside its bound — reaches the refusal seam
//! describing one of them, which is handed the violations alone and so cannot find the rest.
//! [`ConstraintGate`] is what closes that: before the operation runs it asks the tree's own
//! re-reading walk ([`service_common::unstated_members`]) for every member the request left
//! unstated, at every depth of the body, and for every value the request DID send that is
//! outside its member's constraints, and hands a request hiding nothing behind the first
//! absence straight to the generated handler. Which members a shape requires, which values a
//! constraint admits and how a position is spelled are the generated deserializer's and the
//! framework's walk's throughout: nothing of the model is restated here.
//!
//! One reading of a request is this service's own: a member the body states with JSON
//! `null` states no value for it, so the request is read as the one that leaves that member
//! unstated ([`service_common::stated_nulls`]) — the framework's codec reads a null leaf as
//! a value of the wrong type and fails the whole read, which names no member at all.
//!
//! The envelope, the clause, the member paths and the `@pattern` rendering are
//! [`service_common::validation_message`]'s and the framework's, so nothing about them can
//! drift per crate; this module chooses only that every clause withholds its value half
//! and that the clauses are ordered by member path.

use std::marker::PhantomData;

use aws_smithy_schema_server::ProtocolError;
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, Refusal, Refused, Service, Violation,
};

/// How this service states `refusal`, or `None` to keep the framework's wording.
///
/// Only an input-constraint refusal is reworded: an authentication refusal is a different
/// failure with a different code and status, and nothing about it is this service's to
/// word.
///
/// The CODE travels with the message and is the shared renderer's: the recorded refusals of
/// this service carry the boundary's own `ValidationException` rather than a modelled error
/// shape, which is also what the framework already answered, so nothing a client branches on
/// changes here — only the words.
pub(crate) fn refused(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    // `withholds_value` is answered for EVERY member path: a clause of this service names
    // the member and the requirement and states no value at all, which is also how an
    // absent member is stated here — so the `null` the framework writes for one is dropped
    // with it.
    service_common::validation_message::aws_validation_refusal_withholding(
        &Refusal::Invalid(in_member_path_order(violations)),
        |_| true,
    )
}

/// `violations` ordered by the member path each is stated at.
///
/// A request can break several rules at once, and the order the clauses are stated in is
/// then part of the message. The framework's walk reports them in the order it reached
/// them — the input shape's member order for a value, and the deserializer's for an absent
/// member — which is a fact about the model rather than about the request; AWS states them
/// ordered by the member they name, so that is the order rendered here.
fn in_member_path_order(violations: &[Violation]) -> Vec<Violation> {
    let mut ordered = violations.to_vec();
    ordered.sort_by(|left, right| left.path.cmp(&right.path));
    ordered
}

/// Every rule `req` breaks about `O`'s input — each `@required` member it leaves unstated,
/// at every depth of the body, and each value it DOES send that is outside its member's
/// constraints — as the violations a refusal is stated over, and `None` for a request the
/// framework's own sequence already states in full.
///
/// Nothing here decides which members are required, which values a constraint admits or how
/// a position is spelled. The violations are collected by the tree's one collecting half of
/// a pre-handler refusal ([`service_common::validation::refusing_violations`]), which drives
/// the framework's own machinery, so this gate cannot find a different set from the walk that
/// follows it; and where a read that stopped at the FIRST absent member may be hiding the
/// rest — the members behind it, and every value constraint the walk over a built input never
/// got to run — the tree's one re-reading walk is asked for them
/// ([`service_common::unstated_members`]), which drives the operation's OWN generated
/// deserializer and the framework's own constraint walk over what that read builds, and is
/// bounded in passes and in positions by that crate.
///
/// A request breaking ONE rule is answered by the framework's own refusal, worded by
/// [`refused`] through [`Service::override_refusal`] — the same answer, so only a request
/// hiding violations behind the first is refused here.
async fn every_violated_member<O: Operation>(
    protocol: &dyn smithy_server_runtime::ServerHttpProtocol,
    req: &aws_smithy_runtime_api::http::Request,
) -> Option<Vec<Violation>> {
    let violations = service_common::validation::refusing_violations::<O>(protocol, req);
    if !service_common::unstated_members::worth_walking(&violations) {
        return None;
    }
    let unstated = service_common::unstated_members::unstated_members::<O>(protocol, req).await;
    let stated = service_common::unstated_members::stating_every_violation::<O>(
        protocol,
        req,
        violations,
        &unstated.omitted,
    );
    // One violation is what the framework reports for itself; more than one is what only the
    // walk above can state.
    (stated.len() > 1).then_some(stated)
}

/// The status a constraint refusal is answered with: the one the protocol gives a
/// pre-dispatch input refusal, and the one this model's own client-input error declares
/// (`InvalidInputException`, `@httpError 400`). Restated here only to classify the
/// telemetry row below, which is recorded beside the response rather than read off it.
const REFUSAL_STATUS: u16 = 400;

/// States every member of `O` the request violated a rule about — absent or out of bounds —
/// before `O`'s handler runs, and hands a request that broke no rule to the generated handler
/// untouched.
///
/// Why it exists: absence is found while READING the request and a value outside a bound
/// while the BUILT input is walked, and the generated deserializer returns at the FIRST
/// required member it cannot fill, so the refusal seam sees one absent member however many
/// the request omitted and however many of its values are outside their bounds — and a caller
/// told about one of two broken rules fixes it and is refused again. Everything behind that
/// first absence is found by the tree's own re-reading walk ([`every_violated_member`]),
/// which the refusal-wording seam cannot ask for because it is handed the violations alone.
///
/// Nothing about the WORDS is decided here: the violations it states go through the same
/// [`refused`] this service words every boundary refusal with, and the response is
/// rendered by the service's own pre-dispatch envelope
/// ([`smithy_server_runtime::ErasedServiceDefinition::refusal_response`]), so a refusal
/// stated here and one the framework's own walk states are the same answer.
pub(crate) struct ConstraintGate<O> {
    /// The operation whose input rules are checked; its `NAME`, `Input` and
    /// `INPUT_SCHEMA` are all that is used, so no instance of it is held — the generated
    /// routing table owns the one instance built from the shared engine.
    operation: PhantomData<fn() -> O>,
}

impl<O> ConstraintGate<O> {
    pub(crate) const fn new() -> Self {
        Self {
            operation: PhantomData,
        }
    }
}

impl<O: Operation> ErasedOperation for ConstraintGate<O> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r aws_smithy_runtime_api::http::Request,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, aws_smithy_runtime_api::http::Response> {
        Box::pin(async move {
            let started = std::time::Instant::now();
            let protocol = svc.definition().protocol();
            // A member the body states with NULL states no value for it, so the request is
            // read as the one that leaves it unstated — by the walk below and by the
            // operation that serves it, which is the same request either way.
            let unstated = service_common::stated_nulls::with_nulls_unstated(req);
            let req = unstated.as_ref().unwrap_or(req);
            if let Some(broken) = every_violated_member::<O>(protocol, req).await {
                if let Some(stated) = refused(&Refusal::Invalid(broken.clone())) {
                    tracing::debug!(
                        operation = O::NAME,
                        violations = broken.len(),
                        "refused a request that broke several of the input's rules"
                    );
                    // The row the framework sequence would have recorded for this request,
                    // so a refused one is not a hole in the telemetry series.
                    record_refusal::<O>(ctx, started.elapsed(), &stated.code);
                    return svc.definition().refusal_response(
                        ProtocolError::Invalid(broken),
                        Some(stated),
                        req,
                    );
                }
            }
            // Nothing hidden behind a first violation: the generated handler serves the
            // request, which runs the whole framework sequence (deserialize, validate,
            // handle, serialize) plus its telemetry over the same bytes — and words any
            // refusal, of a value or of a single absent member, through this service's own
            // `override_refusal`. Reached through the routing table rather than through
            // `override_operation`, which would route straight back here.
            match svc.definition().routing_table().get(O::NAME) {
                Some(operation) => operation.run(svc, req, ctx).await,
                None => svc.definition().framework_error_response(
                    ProtocolError::UnknownOperation(O::NAME.to_string()),
                    req,
                ),
            }
        })
    }
}

/// Record the refusal above as the operation row the framework sequence would have
/// recorded: the same classification (from the refusal's status and error code), the same
/// folded handle (this service's signing name and the operation's own name), and the same
/// already-sanitized request metadata. Gated on a client collecting, exactly as the
/// framework gates it.
fn record_refusal<O: Operation>(
    ctx: &OperationContext<'_>,
    latency: std::time::Duration,
    code: &str,
) {
    if !emulator_telemetry::recording_active() {
        return;
    }
    let handle =
        emulator_telemetry::OperationHandle::folded(ctx.identity().signing_name_static(), O::NAME);
    emulator_telemetry::record_generated_operation_with_handle(
        &handle,
        latency,
        Some(emulator_telemetry::OperationFailure::classify(
            REFUSAL_STATUS,
            code,
        )),
        smithy_server_runtime::RequestTelemetry::from_headers(&ctx.parts().headers).into_metadata(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    use smithy_server_runtime::ViolationKind;

    /// RULE: every clause states the member and the requirement and no value, the envelope
    /// counts the clauses, and the clauses are ordered by member path.
    ///
    /// The rows differ along what the rule generalises over: the constraint class (absent
    /// member, pattern, both length bounds), whether the member was absent or carried a
    /// value, and how many members one request broke.
    #[test]
    fn a_clause_names_the_member_and_the_requirement_and_states_no_value() {
        let absent = |member: &str| Violation {
            path: member.to_string(),
            kind: ViolationKind::MissingRequiredMember,
            value: None,
            sensitive: false,
        };
        let outside = |member: &str, kind: ViolationKind, value: &str| Violation {
            path: member.to_string(),
            kind,
            value: Some(value.to_string()),
            sensitive: false,
        };

        let rows: Vec<(&str, Vec<Violation>, &str)> = vec![
            (
                "one absent member",
                vec![absent("trackingId")],
                "1 validation error detected: Value at 'trackingId' failed to satisfy \
                 constraint: Member must not be null",
            ),
            (
                "two absent members, stated in member-path order",
                vec![absent("trackingId"), absent("actionInteractions")],
                "2 validation errors detected: Value at 'actionInteractions' failed to satisfy \
                 constraint: Member must not be null; Value at 'trackingId' failed to satisfy \
                 constraint: Member must not be null",
            ),
            (
                "a value outside its pattern, quoted without the whole-value anchors",
                vec![outside(
                    "datasetArn",
                    ViolationKind::Pattern(
                        r"^arn:([a-z\d-]+):personalize:.*:.*:.+$".to_string(),
                    ),
                    "nope",
                )],
                r"1 validation error detected: Value at 'datasetArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:([a-z\d-]+):personalize:.*:.*:.+",
            ),
            (
                "a value under its length minimum",
                vec![outside("trackingId", ViolationKind::MinLength(1), "")],
                "1 validation error detected: Value at 'trackingId' failed to satisfy \
                 constraint: Member must have length greater than or equal to 1",
            ),
            (
                "a collection over its length maximum",
                vec![outside("items", ViolationKind::MaxLength(10), "11 items")],
                "1 validation error detected: Value at 'items' failed to satisfy constraint: \
                 Member must have length less than or equal to 10",
            ),
            (
                "one absent member and one value out of bounds",
                vec![
                    outside("trackingId", ViolationKind::MinLength(1), ""),
                    absent("actionInteractions"),
                ],
                "2 validation errors detected: Value at 'actionInteractions' failed to satisfy \
                 constraint: Member must not be null; Value at 'trackingId' failed to satisfy \
                 constraint: Member must have length greater than or equal to 1",
            ),
        ];

        for (case, violations, expected) in rows {
            let stated = refused(&Refusal::Invalid(violations)).expect("a refusal is stated");
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// RULE: only a constraint refusal is reworded, and a refusal with nothing to state
    /// keeps the framework's wording.
    #[test]
    fn nothing_but_a_constraint_refusal_is_reworded() {
        assert!(
            refused(&Refusal::Unauthenticated).is_none(),
            "expected an unauthenticated caller to keep the framework's wording"
        );
        assert!(
            refused(&Refusal::Invalid(Vec::new())).is_none(),
            "expected no violations to state nothing"
        );
    }
}

