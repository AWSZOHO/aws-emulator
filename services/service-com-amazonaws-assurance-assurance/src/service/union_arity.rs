// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a request that does not set EXACTLY ONE member of a union-typed
//! input member.
//!
//! # The rule
//!
//! A union carries exactly one member, and the unions this service's inputs reach document
//! that rule for the caller: `EnvironmentLookup` is "The criteria used to identify the
//! environment. Provide exactly one of `environmentArn` or `domain`"
//! (`smithy_query(query="shape",shape="EnvironmentLookup")`). A request that sets both, or
//! none, is refused with the modelled `ValidationException` (its own `@httpError` 400) whose
//! message states that rule and names the alternatives the union declares — the only thing
//! that tells a caller the ARITY was the problem rather than one of the values inside it.
//!
//! # Why a front is needed for it
//!
//! A union's arity is not a constraint: it is decided while the request is READ, by the
//! generated union reader, which fails with a codec error carrying no violation. That error
//! travels the framework's pre-dispatch renderer, which words it from the reader's own text
//! (`union '<Shape>' had more than one member set`) — an internal phrasing that names the
//! shape the model declares rather than the rule the API documents, and that reaches no
//! handler, so no handler can state it instead.
//!
//! [`UnionArity`] closes that gap. Every operation of this service whose input reaches a
//! union is served through it: it asks the workspace's shared walks what the request left
//! unstated about its input shapes (`service_common::unstated_members`, which drives the
//! operation's OWN generated reader and reports every union member the request set other than
//! once) and answers the modelled shape. A request that breaks one of the MODEL's own
//! constraints is handed to the generated walk, which words those refusals as it always did,
//! and so is every request this front finds nothing to state.

use std::marker::PhantomData;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use service_common::unstated_members::unstated_members;
use service_common::validation::refusing_violations;
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, ErasedServiceDefinition, Operation, OperationContext, Service,
};

use crate::ops::types::{ValidationException, ENVIRONMENT_LOOKUP_SCHEMA, SCHEMA_VALIDATION_EXCEPTION};

/// The HTTP status a `ValidationException` carries: the `@httpError(400)` the model declares
/// on it, restated here because this front serializes the error itself rather than returning
/// it through an operation's error channel.
const VALIDATION_STATUS: u16 = 400;

/// The union the input member `member` of `operation` targets, for the members a refusal of
/// its arity names.
///
/// The binding is the MODEL's and cannot be read off the runtime member schema a walk reports
/// (a member schema carries its member's name and type, not its target shape), so it is stated
/// here from the model: `smithy_query(query="operation",operation="GetEnvironment")` reports
/// `lookup` as targeting `EnvironmentLookup`. The other union-typed input members this model
/// declares — `UpdateEnvironment`'s `identityStore` and `organizationalUnitIds`, and
/// `CreateEnvironmentConnection`'s `config` — belong to operations that are still scaffolded,
/// and answer 501 rather than reaching any input rule; each belongs here the moment its
/// operation is implemented.
fn union_declaring(operation: &str, member: &str) -> Option<&'static Schema> {
    match (operation, member) {
        ("GetEnvironment", "lookup") => Some(ENVIRONMENT_LOOKUP_SCHEMA),
        _ => None,
    }
}

/// The whole message of a refusal of a union's arity: the rule the union documents, naming
/// each alternative the union declares as the model spells it.
///
/// FIXED text of that error class, with the member names its only variable part — and they
/// come from the model rather than from the request, so what a caller sent cannot reach the
/// sentence.
fn exactly_one_member_message(members: &[&str]) -> String {
    let quoted: Vec<String> = members.iter().map(|member| format!("'{member}'")).collect();
    let alternatives = match quoted.split_last() {
        None => String::new(),
        Some((last, &[])) => last.clone(),
        Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
    };
    format!("Exactly one of {alternatives} must be provided")
}

/// The alternatives `union_schema` declares, in the order the model declares them.
fn alternatives_of(union_schema: &'static Schema) -> Vec<&'static str> {
    union_schema
        .members()
        .iter()
        .filter_map(|member| aws_smithy_schema::Schema::member_name(member))
        .collect()
}

/// Serves `O` through the modelled `ValidationException` when the request set a union-typed
/// input member other than exactly once, and hands every other request to the generated walk.
///
/// Holds no operation and no engine: it carries the operation TYPE, which is all the walks
/// need (the input shape to read the request into and its `Schema` to validate against),
/// beside the auth schemes the generated operation reports for itself. A request this front
/// states nothing about is delegated to the one operation instance the service's own routing
/// table built, so there is no second instance of any operation and no second store.
pub(crate) struct UnionArity<O: Operation> {
    /// The operation this front stands in front of, carried as a type alone.
    operation: PhantomData<fn() -> O>,
    /// The auth schemes the GENERATED operation of this key reports, read off the service's
    /// own routing table when this front was built and answered verbatim
    /// ([`ErasedOperation::auth_schemes`]), so standing in front of an operation cannot change
    /// what authentication its requests are held to.
    auth_schemes: Option<&'static [&'static str]>,
}

impl<O: Operation> UnionArity<O> {
    /// The front for `O` as the boxed operation a service's own table holds, keyed by
    /// [`Operation::NAME`] — the model-derived key the generated table is keyed by, so a
    /// fronted operation cannot be filed under a key the protocol never resolves.
    pub(crate) fn serving(
        served: &dyn ErasedServiceDefinition,
    ) -> (&'static str, Box<dyn ErasedOperation>)
    where
        O: 'static,
    {
        (
            O::NAME,
            Box::new(Self {
                operation: PhantomData,
                auth_schemes: served
                    .routing_table()
                    .get(O::NAME)
                    .and_then(ErasedOperation::auth_schemes),
            }) as Box<dyn ErasedOperation>,
        )
    }
}

impl<O: Operation> ErasedOperation for UnionArity<O> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The protocol the service answers in — its own `override_protocol`, which states
            // the `__type` form every failure this service raises carries, falling back to the
            // model's for a service that overrides none.
            let protocol = svc
                .override_protocol()
                .unwrap_or_else(|| svc.definition().wire_protocol(req).protocol());
            // A request that breaks one of the MODEL's own rules is left to the generated
            // walk, which states those refusals in the framework's envelope: the arity is the
            // one thing that walk cannot report, so it is the only thing stated here.
            if refusing_violations::<O>(protocol, req).is_empty() {
                let unstated = unstated_members::<O>(protocol, req).await;
                if let Some(exception) = unstated
                    .unions
                    .first()
                    .and_then(|member| union_declaring(O::NAME, member))
                    .map(|union_schema| ValidationException {
                        message: exactly_one_member_message(&alternatives_of(union_schema)),
                    })
                {
                    return protocol
                        .serialize_error(
                            &exception,
                            &SCHEMA_VALIDATION_EXCEPTION,
                            ValidationException::shape_name(),
                            VALIDATION_STATUS,
                        )
                        .unwrap_or_else(|error| {
                            svc.definition().framework_error_response(error, req)
                        });
                }
            }
            // Nothing this front states: run the generated deserialize -> validate -> handle
            // -> serialize walk. Reached through the routing table rather than through
            // `override_operation`, which would route straight back here.
            match svc.definition().routing_table().get(O::NAME) {
                Some(operation) => operation.run(svc, req, ctx).await,
                // Unreachable in practice: this front is only reachable under the key the
                // generated table registered. Answer the framework's own no-such-operation
                // response rather than inventing one.
                None => svc.definition().routing_error_response(req),
            }
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The front is not an operation of its own, and it must not be able to widen or narrow
        // what the model requires: what is answered here is what the GENERATED operation of
        // this key reports, read off the routing table when this front was built, since this
        // method is handed no service to look it up through.
        self.auth_schemes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the refusal states the exactly-one rule over the alternatives the union declares,
    /// in the model's own order and spelling. The rows differ along how many alternatives the
    /// union has, which is what the sentence generalises over.
    #[test]
    fn the_refusal_names_every_alternative_the_union_declares() {
        // (case, the alternatives, the sentence)
        let rows: &[(&str, &[&str], &str)] = &[
            (
                "the two arms of this model's environment lookup",
                &["environmentArn", "domain"],
                "Exactly one of 'environmentArn' or 'domain' must be provided",
            ),
            (
                "three alternatives",
                &["s3", "github", "sharepoint"],
                "Exactly one of 's3', 'github' or 'sharepoint' must be provided",
            ),
            (
                "a single alternative",
                &["config"],
                "Exactly one of 'config' must be provided",
            ),
        ];

        for (case, alternatives, expected) in rows {
            let worded = exactly_one_member_message(alternatives);
            assert_eq!(
                worded, *expected,
                "case {case:?}: expected {expected:?}, got {worded:?}"
            );
        }
    }

    /// RULE: the alternatives a refusal names are the union's own members, read off the
    /// model-derived schema rather than listed, so the sentence cannot drift from the model.
    #[test]
    fn the_alternatives_come_from_the_models_own_union_schema() {
        assert_eq!(
            alternatives_of(ENVIRONMENT_LOOKUP_SCHEMA),
            vec!["environmentArn", "domain"],
            "the environment lookup declares these two arms, in this order"
        );
        assert_eq!(
            union_declaring("GetEnvironment", "lookup").map(alternatives_of),
            Some(vec!["environmentArn", "domain"]),
            "the lookup member of GetEnvironment targets that union"
        );
        assert!(
            union_declaring("GetEnvironment", "environmentArn").is_none(),
            "a member that is not union-typed declares no alternatives"
        );
    }
}
