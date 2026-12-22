// SPDX-License-Identifier: CC0-1.0

//! The modelled `@pattern`s this model DECLARES that the framework's boundary cannot APPLY,
//! applied.
//!
//! # The rule
//!
//! A member's `@pattern` is a rule about the REQUEST: a value the expression does not admit
//! is refused before any state this service holds is looked at, in the constraint envelope
//! [`super::constraint_refusal`] words — naming the member path and quoting the expression,
//! and never storing what the request carried. That holds for EVERY expression the model
//! declares, not only the ones an engine happens to read.
//!
//! The framework's constraint walk compiles a `@pattern` with the `regex` crate and treats one
//! it cannot compile as SATISFIED (`vendor/smithy-schema-server/src/constraints.rs`, read-only
//! from here). A model's own spelling can be what that crate will not read — a literal hyphen
//! written beside a shorthand class inside a character class is a hyphen to the engine AWS
//! validates with and a range boundary to this one — so the requirement reaches no request at
//! all: a value AWS refuses as invalid input is instead ACCEPTED, and this emulator's state
//! ends up holding a resource whose member the real service could never store.
//!
//! Neither the members nor the expressions are named here. Which members carry one is read off
//! the operation's own input schema, and whether the boundary applies an expression and
//! whether a value satisfies it are both asked of the workspace's one home for this rule
//! (`service_common::unapplied_patterns`), so this layer cannot disagree with the request
//! layers of the other services that close the same gap. Only the WORDS are this service's,
//! and they are the ones every other constraint refusal of this service is stated in.
//!
//! An expression NO engine that module reaches can compile — this model declares one, the
//! printable-character class of a host key's description — leaves every value admitted, which
//! is the framework's own treatment of an expression nothing can evaluate; it is left exactly
//! there rather than approximated by a class the model does not state.
//!
//! # Why this layer, and not the refusal seam
//!
//! [`smithy_server_runtime::Service::override_refusal`] is handed the violations the walk
//! FOUND, and the walk finds none for an expression it could not compile — so there is no
//! refusal to reword. The condition therefore has to be decided where the request is still in
//! hand: a layer handed back from [`crate::service::EmulatedService::override_operation`], the
//! same seam [`super::unreadable_values`] and [`super::resource_arn`] are served from.
//!
//! Like those two, only the body's own TOP level is read, as the codec reads it: a member
//! `Schema` in this framework carries its target's kind but not its target's schema, so a
//! value nested inside a structure, a list or a map is left to the walk exactly as it is
//! today. Every position this model declares such an expression at is a top-level member of
//! an operation's input, which the suite below pins.
//!
//! And because this seam has no BUILT input, the walk that states the other clauses of a
//! request cannot be run from here: a request that breaks an expression this layer applies
//! AND a constraint the boundary applies is stated over this layer's clauses alone. The
//! envelope then counts what was detected rather than everything the body holds, which is the
//! same statement the framework's own walk makes of a body past its collecting ceiling
//! (`MAX_VIOLATIONS` in `vendor/smithy-schema-server/src/constraints.rs`).

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::constraints::{path, Violation, ViolationKind};
use serde_json::Value;
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, ErasedServiceDefinition, OperationContext, Service,
};

/// The expression `member` declares that the boundary validator does not apply: the model's
/// own `@pattern`, where the engine that walk validates with cannot compile it.
///
/// `None` for a member declaring no expression, and for one whose expression that engine
/// compiles — those are the clauses the walk itself states, which this layer must not restate.
fn unapplied_pattern(member: &Schema) -> Option<&'static str> {
    let declared = super::resource_arn::declared_pattern(member)?;
    (!::service_common::unapplied_patterns::applied_at_the_boundary(declared)).then_some(declared)
}

/// The clauses refusing `body` against `input`: one per top-level member whose declared
/// expression the boundary does not apply and whose value that expression does not admit.
///
/// The value is read from the body as the codec reads it — under the member's wire name, and
/// only where it is a JSON string, since a value of another class is a refusal of the layer in
/// front of this one and a `null` is absence. Whether the expression admits the value is the
/// shared evaluation every request of this tree is held to a `@pattern` by.
fn violations(input: &'static Schema, body: &[u8]) -> Vec<Violation> {
    // The SCHEMA is read first, and for most requests that is the whole of this layer's
    // work: an operation whose input declares no such expression is handed straight on,
    // without the body being read a second time.
    let covered: Vec<(&'static Schema, &'static str)> = input
        .members()
        .iter()
        .copied()
        .filter_map(|member| Some((member, unapplied_pattern(member)?)))
        .collect();
    if covered.is_empty() {
        return Vec::new();
    }
    let Ok(Value::Object(members)) = serde_json::from_slice::<Value>(body) else {
        return Vec::new();
    };
    covered
        .into_iter()
        .filter_map(|(member, pattern)| {
            let carried = members
                .get(super::resource_arn::wire_name(member))?
                .as_str()?;
            (!::service_common::unapplied_patterns::modelled_pattern_admits(pattern, carried))
                .then(|| Violation {
                    path: path::member(member.member_name().unwrap_or_default()),
                    kind: ViolationKind::Pattern(pattern.to_string()),
                    // No clause of this service's refusals states the value that broke a
                    // constraint ([`super::constraint_refusal`]), so the violation carries
                    // none to state.
                    value: None,
                    sensitive: false,
                })
        })
        .collect()
}

/// The clauses refusing `req`, read against the input of the operation it names.
///
/// `None` is "nothing for THIS layer to refuse": every covered value satisfies its
/// expression; the operation's input declares no such expression; the body is not a JSON
/// object; or the request names no operation this service serves.
fn refused(definition: &dyn ErasedServiceDefinition, req: &RtRequest) -> Option<Vec<Violation>> {
    let key = definition
        .wire_protocol(req)
        .protocol()
        .routing_key(req)
        .ok()?;
    let input = super::unreadable_values::input_schema(key)?;
    let violations = violations(input, req.body().bytes().unwrap_or_default());
    (!violations.is_empty()).then_some(violations)
}

/// Whether this layer refuses `req`: a value its body carries is outside an expression the
/// model declares for the member it is bound to and the boundary validator does not apply.
pub(super) fn refuses(definition: &dyn ErasedServiceDefinition, req: &RtRequest) -> bool {
    refused(definition, req).is_some()
}

/// The operation this service serves for such a request.
///
/// An [`ErasedOperation`] rather than a response built in `Service::override_operation`,
/// because that seam hands the router a BORROWED operation. It holds no state: the refusal is
/// re-derived from the same request the router passes back into [`ErasedOperation::run`], so
/// one value serves every such request.
pub(super) struct UnappliedPatterns;

/// The one value of [`UnappliedPatterns`] this service hands back.
pub(super) static UNAPPLIED_PATTERNS: UnappliedPatterns = UnappliedPatterns;

impl ErasedOperation for UnappliedPatterns {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        let definition = svc.definition();
        // The same decision `Service::override_operation` made, re-derived from the same
        // request: this operation is reached only when it answered `Some`, so the refusal is
        // found again. Were it somehow not, the request is served exactly as the generated
        // routing table would serve it rather than refused in words nothing decided.
        let Some(violations) = refused(definition, req) else {
            return match definition
                .wire_protocol(req)
                .protocol()
                .routing_key(req)
                .ok()
                .and_then(|key| definition.routing_table().get(key))
            {
                Some(op) => op.run(svc, req, ctx),
                None => Box::pin(std::future::ready(definition.routing_error_response(req))),
            };
        };
        // The words, the code and the envelope every constraint refusal of this service is
        // stated in: the clauses go through the one renderer `override_refusal` states the
        // walk's own violations through, and the status and the envelope stay the
        // framework's, so a clause stated here and a clause stated there are one refusal.
        let chosen = super::stated_refusal(&violations);
        let refusal = definition.refusal_response(
            ::aws_smithy_schema_server::ProtocolError::Invalid(violations),
            chosen,
            req,
        );
        Box::pin(std::future::ready(refusal))
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` is "defer to the modelled operation the routing key names", so a request this
        // layer refuses is still authenticated exactly as the operation it addressed is: a
        // value outside a modelled expression is no reason to answer an unsigned caller.
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types as t;

    /// The members of `input` this layer covers, by the member path a clause names them by.
    fn covered(input: &'static Schema) -> Vec<String> {
        input
            .members()
            .iter()
            .copied()
            .filter(|member| unapplied_pattern(member).is_some())
            .map(|member| path::member(member.member_name().unwrap_or_default()))
            .collect()
    }

    /// RULE: which positions this layer covers is read off the operation's own input schema —
    /// every top-level member whose declared expression the boundary validator cannot compile,
    /// and no other member.
    ///
    /// The rows span the three inputs of this model that declare such an expression and
    /// inputs that declare patterns the boundary DOES compile (an id, a name, an ARN) or none
    /// at all, so a member is covered by what the model declares rather than by its name.
    #[test]
    fn only_the_members_whose_expression_the_boundary_cannot_compile_are_covered() {
        // (case, the input schema, the member paths covered)
        let rows: &[(&str, &Schema, &[&str])] = &[
            (
                "the workflow create, whose description's class writes a hyphen beside a \
                 shorthand class",
                t::CREATE_WORKFLOW_INPUT_SCHEMA,
                &["description"],
            ),
            (
                "the host key import, whose description's class is a property no engine reads",
                t::IMPORT_HOST_KEY_INPUT_SCHEMA,
                &["description"],
            ),
            (
                "the host key update, which declares the same class",
                t::UPDATE_HOST_KEY_INPUT_SCHEMA,
                &["description"],
            ),
            (
                "a create whose patterns the boundary compiles",
                t::CREATE_USER_INPUT_SCHEMA,
                &[],
            ),
            (
                "a read addressed by an id whose pattern the boundary compiles",
                t::DESCRIBE_SERVER_INPUT_SCHEMA,
                &[],
            ),
            (
                "the tag listing, whose member is an ARN the boundary compiles",
                t::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
                &[],
            ),
        ];
        for (case, input, expected) in rows {
            let actual = covered(input);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected the covered members {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a value outside an expression the boundary does not apply is refused with one
    /// clause naming the member path and the expression, and a value the expression admits is
    /// not refused here at all.
    ///
    /// The rows differ along WHAT the class admits and excludes — the word characters, the
    /// underscore, the hyphen and the space it admits, the empty value its repetition admits,
    /// a value at the member's declared length ceiling, and the punctuation and control
    /// characters outside it — and along the body itself: a member absent, carrying
    /// `null`, or carrying a value of another class, which are other layers' refusals.
    #[test]
    fn a_value_outside_an_unapplied_expression_is_the_one_clause_stated() {
        let at_the_ceiling = "w".repeat(256);
        // (case, the body, the member paths refused)
        let rows: Vec<(&str, String, Vec<&str>)> = vec![
            (
                "word characters alone",
                r#"{"Description":"Daily_ingest_2024"}"#.to_string(),
                vec![],
            ),
            (
                "the hyphen and the space the class admits",
                r#"{"Description":"daily ingest - 2024"}"#.to_string(),
                vec![],
            ),
            (
                "the empty value the repetition admits",
                r#"{"Description":""}"#.to_string(),
                vec![],
            ),
            (
                "a value at the member's declared length ceiling",
                format!(r#"{{"Description":"{at_the_ceiling}"}}"#),
                vec![],
            ),
            (
                "a full stop, outside the class",
                r#"{"Description":"daily.ingest"}"#.to_string(),
                vec!["description"],
            ),
            (
                "a colon, outside the class",
                r#"{"Description":"daily:ingest"}"#.to_string(),
                vec!["description"],
            ),
            (
                "a slash, outside the class",
                r#"{"Description":"daily/ingest"}"#.to_string(),
                vec!["description"],
            ),
            (
                "an exclamation mark, outside the class",
                r#"{"Description":"daily ingest!"}"#.to_string(),
                vec!["description"],
            ),
            (
                "a tab, which is whitespace the class does not admit",
                r#"{"Description":"daily\tingest"}"#.to_string(),
                vec!["description"],
            ),
            (
                "one character outside the class among many inside it",
                format!(r#"{{"Description":"{at_the_ceiling}!"}}"#),
                vec!["description"],
            ),
            (
                "the member absent, which no expression is about",
                r#"{"Steps":[]}"#.to_string(),
                vec![],
            ),
            (
                "the member null, which is absence",
                r#"{"Description":null}"#.to_string(),
                vec![],
            ),
            (
                "a value of another class, which the deserialization layer refuses",
                r#"{"Description":42}"#.to_string(),
                vec![],
            ),
            (
                "a body that is not a JSON object",
                "[]".to_string(),
                vec![],
            ),
        ];
        for (case, body, expected) in rows {
            let stated = violations(t::CREATE_WORKFLOW_INPUT_SCHEMA, body.as_bytes());
            let paths: Vec<&str> = stated.iter().map(|one| one.path.as_str()).collect();
            assert_eq!(
                paths, expected,
                "case {case:?}: expected the clauses at {expected:?}, got {stated:?}"
            );
            // The clause a caller reads, through the one renderer every constraint refusal of
            // this service goes through.
            if !expected.is_empty() {
                let message = super::super::stated_refusal(&stated).map(|refused| refused.message);
                let wanted = Some(
                    "1 validation error detected: Value at 'description' failed to satisfy \
                     constraint: Member must satisfy regular expression pattern: [\\w- ]*"
                        .to_string(),
                );
                assert_eq!(
                    message, wanted,
                    "case {case:?}: expected the refusal to state {wanted:?}, got {message:?}"
                );
            }
        }
    }

    /// RULE: an expression NO engine this tree reaches can compile leaves every value
    /// admitted — the framework's own treatment — so no value is refused by a requirement
    /// nothing evaluated.
    ///
    /// The rows span values inside and outside the printable class that member declares.
    #[test]
    fn an_expression_no_engine_compiles_refuses_nothing() {
        for description in ["printable", "", "with a \u{7} bell", "tägliche"] {
            let body = serde_json::json!({
                "ServerId": "s-0123456789abcdef0",
                "HostKeyBody": "-----BEGIN PRIVATE KEY-----",
                "Description": description,
            })
            .to_string();
            let stated = violations(t::IMPORT_HOST_KEY_INPUT_SCHEMA, body.as_bytes());
            assert!(
                stated.is_empty(),
                "case {description:?}: expected no clause for an expression nothing compiles, \
                 got {stated:?}"
            );
        }
    }
}
