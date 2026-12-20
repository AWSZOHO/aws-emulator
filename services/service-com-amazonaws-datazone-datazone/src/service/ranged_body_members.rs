// SPDX-License-Identifier: CC0-1.0

//! The one constraint clause of this service whose wording depends on WHERE the request
//! carried the value it refused: a value outside a modelled `@range`.
//!
//! # The rule
//!
//! DataZone words a `@range` violation two ways, and which one it words depends on the
//! binding the model declares for the member:
//!
//! * a member the request carried in its BODY — the document the service validates — is
//!   refused with the rejected value in the clause, exactly as the request sent it:
//!   `Value '<v>' at '<member>' failed to satisfy constraint: Member must have value less
//!   than or equal to <max>`;
//! * a member the model binds into the request itself (`@httpQuery`, and likewise
//!   `@httpLabel` or `@httpHeader`) is refused as a PARAMETER rather than as a member of that
//!   document, and the clause names the member alone:
//!   `Value at '<member>' failed to satisfy constraint: …`.
//!
//! Both halves are recorded of the same member of the same shape: `maxResults` targets
//! `MaxResults` (`@range` min 1, max 50) in every operation that takes it, and the live wire
//! states the value for `SearchUserProfiles`, which carries it in the body, while withholding
//! it for `ListDataSources`, which binds it `@httpQuery("maxResults")`. Every other clause of
//! this service — a length bound, an enum value set, repeated items — names the member alone
//! wherever the value arrived ([`super::validation_message`]), so this is the one place a
//! binding decides a sentence.
//!
//! # Why a front is needed for it
//!
//! The framework validates the built input against the model BEFORE any handler runs and
//! renders what it refuses through
//! [`smithy_server_runtime::Service::override_refusal`], which is handed the violations and
//! nothing else: a violation carries the member PATH and the constraint it broke, never the
//! HTTP binding that carried the value and never the operation that was named, so the two
//! wordings above cannot be told apart there. [`RangedBodyMembers`] closes that gap. The
//! operations whose model can carry a `@range` member in the body are served through it, and
//! a request it finds such a value out of range in is answered with the value stated;
//! everything else falls through to the generated walk unchanged, so a query parameter
//! outside its range is still the member named alone.
//!
//! The violations come from the tree's shared collector
//! ([`service_common::validation::refusing_violations`], which drives the protocol's own
//! deserializer and the framework's constraint walk over the built input), the BINDING from
//! the operation's own input schema (`O::INPUT_SCHEMA`, whose member schemas carry the
//! `@httpQuery`/`@httpLabel`/`@httpHeader` traits codegen attaches) and the sentence from
//! [`super::validation_message::worded`], so this front cannot refuse a different set of
//! requests than the walk behind it, nor word any other clause differently — only state the
//! one clause above as the service states it.

use std::marker::PhantomData;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::ProtocolError;
use service_common::validation::refusing_violations;
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, Service, Violation, ViolationKind,
};

/// What separates the segments of the member path a violation names.
const MEMBER_PATH_SEPARATOR: char = '.';

/// Whether the value the violation at `path` refused arrived in the request BODY of the
/// operation whose input `input_schema` describes.
///
/// Read off the MEMBER SCHEMAS of the shape being refused — the member the path OPENS with,
/// which is the input member the value travelled in whether the path names that member itself
/// or something the member holds — so it holds for every member of every operation and is
/// keyed to no operation, member or value. A member the model binds into the request
/// (`@httpLabel`, `@httpQuery`, `@httpHeader`) carried its value there; everything else the
/// request carried in the document its body is.
fn carried_in_the_body(input_schema: &Schema, path: &str) -> bool {
    let carrying_member = path
        .split(MEMBER_PATH_SEPARATOR)
        .next()
        .unwrap_or(path);
    !input_schema.members().iter().any(|declared| {
        declared.member_name() == Some(carrying_member)
            && (declared.http_label().is_some()
                || declared.http_query().is_some()
                || declared.http_header().is_some())
    })
}

/// Whether the clause about `violation` STATES the value it refused: a `@range` violation of
/// a member the request carried in the body of the operation whose input `input_schema`
/// describes, and nothing else.
///
/// A member the framework marked `@sensitive` keeps its value withheld whatever constraint
/// it broke, and a violation carrying no value has none to state.
fn states_its_value(input_schema: &Schema, violation: &Violation) -> bool {
    if violation.sensitive || violation.value.is_none() {
        return false;
    }
    matches!(
        violation.kind,
        ViolationKind::MinValue(_) | ViolationKind::MaxValue(_)
    ) && carried_in_the_body(input_schema, &violation.path)
}

/// Serves `O` with the `@range` clause of a body-carried member stating the value it
/// refused, and hands every other request to the generated walk.
///
/// Generic over the OPERATION, not over this service: the input shape to read, the schema to
/// validate against and the member schemas the binding is read off are the operation's own,
/// taken from its `impl Operation` (`O::INPUT_SCHEMA`, `O::NAME`) rather than spelled out
/// here, so this front validates exactly what the generated walk would and cannot drift from
/// the model.
pub(crate) struct RangedBodyMembers<O>(pub(crate) PhantomData<O>);

impl<O: Operation> ErasedOperation for RangedBodyMembers<O> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The protocol the service answers in — its own `override_protocol`, which reads
            // this service's codec, falling back to the model's for a service that overrides
            // none.
            let protocol = svc
                .override_protocol()
                .unwrap_or_else(|| svc.definition().wire_protocol(req).protocol());
            let violations = refusing_violations::<O>(protocol, req);
            let states = |violation: &Violation| states_its_value(O::INPUT_SCHEMA, violation);
            if violations.iter().any(&states) {
                // The envelope, the status and every header stay the framework's: this is
                // the same refusal the walk behind this front would render, worded as the
                // service words it.
                let chosen = super::validation_message::worded(&violations, &states);
                return svc.definition().refusal_response(
                    ProtocolError::Invalid(violations),
                    chosen,
                    req,
                );
            }
            // Nothing this front states: run the generated deserialize -> validate ->
            // handle -> serialize walk, which also renders a refusal this front declined
            // through `override_refusal`. Reached through the routing table rather than
            // through `override_operation`, which would route straight back here.
            match svc.definition().routing_table().get(O::NAME) {
                Some(op) => op.run(svc, req, ctx).await,
                None => svc.definition().routing_error_response(req),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::states_its_value;
    use aws_smithy_schema::Schema;
    use smithy_server_runtime::{Violation, ViolationKind};

    /// One row: the case, the input shape of the operation the request named, the violation
    /// the walk found, and whether the clause about it states the value it refused.
    type Row = (&'static str, &'static Schema, Violation, bool);

    /// A violation of `kind` at `path`, carrying `value` as the request sent it.
    fn violation(path: &str, kind: ViolationKind, value: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some(value.to_string()),
            sensitive: false,
        }
    }

    /// RULE: a `@range` clause states the value it refused when the member arrived in the
    /// request BODY, and names the member alone when the model binds that member to the
    /// request URI; no other constraint states a value wherever its member arrived.
    ///
    /// Every row hands in the GENERATED input schema of a real operation, so what is checked
    /// is the binding the model declares rather than a list this module carries. The rows
    /// differ along what the rule generalises over: which bound of the range broke, which
    /// operation took the member and how that operation binds it, how deep in the input the
    /// member sits, which constraint was broken, and whether the member is `@sensitive`.
    /// SOURCE for every binding named: `smithy_query(query="operation",
    /// operation="SearchUserProfiles,SearchTypes,ListDataSources,QueryGraph")` and
    /// `smithy_query(query="shape", shape="RelationPattern")`.
    #[test]
    fn only_a_range_clause_about_a_body_member_states_the_value_it_refused() {
        use crate::ops::types::{
            LIST_DATA_SOURCES_INPUT_SCHEMA, QUERY_GRAPH_INPUT_SCHEMA, SEARCH_TYPES_INPUT_SCHEMA,
            SEARCH_USER_PROFILES_INPUT_SCHEMA,
        };
        let rows: Vec<Row> = vec![
            (
                "the recorded case: above the maximum, in the body",
                SEARCH_USER_PROFILES_INPUT_SCHEMA,
                violation(
                    "maxResults",
                    ViolationKind::MaxValue("50".to_string()),
                    "51",
                ),
                true,
            ),
            (
                "below the minimum, in the body",
                SEARCH_USER_PROFILES_INPUT_SCHEMA,
                violation("maxResults", ViolationKind::MinValue("1".to_string()), "0"),
                true,
            ),
            (
                "the same member of another operation that carries it in the body",
                SEARCH_TYPES_INPUT_SCHEMA,
                violation(
                    "maxResults",
                    ViolationKind::MaxValue("50".to_string()),
                    "51",
                ),
                true,
            ),
            (
                "a range member nested inside a body member",
                QUERY_GRAPH_INPUT_SCHEMA,
                violation(
                    "match.1.member.relationPattern.maxPathLength",
                    ViolationKind::MaxValue("5".to_string()),
                    "6",
                ),
                true,
            ),
            (
                "the same bound on a member bound to the query string",
                LIST_DATA_SOURCES_INPUT_SCHEMA,
                violation(
                    "maxResults",
                    ViolationKind::MaxValue("50".to_string()),
                    "51",
                ),
                false,
            ),
            (
                "the page size of a graph query, which the URI carries",
                QUERY_GRAPH_INPUT_SCHEMA,
                violation(
                    "maxResults",
                    ViolationKind::MaxValue("50".to_string()),
                    "100",
                ),
                false,
            ),
            (
                "a length bound broken by a body member",
                SEARCH_TYPES_INPUT_SCHEMA,
                violation("searchText", ViolationKind::MaxLength(512), "s"),
                false,
            ),
            (
                "an enum value set broken by a body member",
                SEARCH_TYPES_INPUT_SCHEMA,
                violation(
                    "searchScope",
                    ViolationKind::EnumValue(vec!["ASSET_TYPE".to_string()]),
                    "TABLE_TYPE",
                ),
                false,
            ),
            (
                "a body member the framework marked sensitive",
                SEARCH_USER_PROFILES_INPUT_SCHEMA,
                Violation {
                    path: "maxResults".to_string(),
                    kind: ViolationKind::MaxValue("50".to_string()),
                    value: None,
                    sensitive: true,
                },
                false,
            ),
        ];

        for (case, input_schema, violation, states) in rows {
            let actual = states_its_value(input_schema, &violation);
            assert_eq!(
                actual, states,
                "case {case:?}: expected stating the value to be {states:?}, got {actual:?} \
                 for {violation:?}"
            );
        }
    }
}
