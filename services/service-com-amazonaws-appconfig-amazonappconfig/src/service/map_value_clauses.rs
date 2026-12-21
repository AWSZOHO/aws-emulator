// SPDX-License-Identifier: CC0-1.0

//! A constraint one of a MAP's VALUES broke, stated at the MAP MEMBER.
//!
//! # The rule
//!
//! A constraint a model declares on the VALUE SHAPE of a map is checked on each ENTRY, so
//! the framework's validating walk reports it where it found it — at `<map member>.<key>`,
//! carrying the one constraint that failed and that entry's own value. AppConfig reports
//! such a refusal at the MAP MEMBER instead: the clause names that member and states the
//! value shape's WHOLE declared constraint set, nested inside `Map value must satisfy
//! constraint: [ … ]`. So one offending map is ONE validation error, however many of its
//! entries — or of one entry's constraints — were broken.
//!
//! A map the model marks `@sensitive` is quoted NOWHERE: the clause names the member and the
//! requirement alone. The grouping is about WHICH member a refusal names, which the mark says
//! nothing about, so a marked map still earns the grouped clause — with no value between the
//! quotes, because quoting the map there would disclose exactly what the mark withholds. That
//! is also why this service collects its violations with the validating walk's redaction KEPT
//! (`service_common::validation::refusing_violations_withholding_sensitive`, which
//! [`super::unenforced_treatments_bound::judged`] calls): a value the model marks is never
//! read back into a clause of this service.
//!
//! # Where the facts come from
//!
//! Nothing here is re-derived. WHICH violations group, the constraint SET (read off the
//! member's own schema, because the refusal carries only the constraints that FAILED), the
//! nested sentence, the map a clause of an UNMARKED member quotes and every bound on what one
//! clause may quote are the shared module's
//! (`service_common::submitted_collections::stated_map_value_clauses_quoting`); what is
//! AppConfig's own and stated here is the two renderings that belong to its dialect — the
//! expression a `@pattern` requirement advertises ([`super::quoted_pattern`]) and the order
//! this service states a map's entries in.

use ::std::collections::HashMap;

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::Violation;
use ::service_common::submitted_collections::{
    stated_map_value_clauses_quoting_below, MapQuoting,
};

/// How many steps of a clause's member path may name the MAP, which a path cannot say for
/// itself: a constrained map of this model is declared either on an operation's own input
/// (`parameters`, `tags`) or on ONE nested structure member of it
/// (`deploymentParameters.dynamicExtensionParameters`,
/// `smithy_query(query="shape",shape="DeploymentParameters")`), so two steps is the deepest
/// such member and everything past it is the caller's own key.
const DEEPEST_MAP_MEMBER: usize = 2;

/// The shapes a nested map member's constraint set is read off, beside the called
/// operation's own input: the structures this service's inputs nest a constrained map on. A
/// member schema carries its own traits and not the members of the shape it targets, so the
/// set for `deploymentParameters.dynamicExtensionParameters` is declared by this shape rather
/// than by any input.
fn nesting_shapes() -> &'static [&'static Schema] {
    &[&crate::ops::types::DeploymentParameters::SCHEMA]
}

/// The clause each of `violations` earns as a constraint one of a MAP's VALUES broke, keyed
/// by the member path that earned it — and nothing at all for a violation that is not one,
/// which keeps the framework's own clause for it.
///
/// Two entries of one map, and two constraints of one entry, earn the SAME clause — it names
/// the member, the whole set and (for an unmarked map) the whole map — so a caller stating
/// each distinct clause once states one validation error for one offending map.
///
/// `input_schema` is the called operation's own `Operation::INPUT_SCHEMA`, which is where the
/// value shape's constraint set is read from for a map declared on the input itself; a map
/// declared on a structure the input NESTS is read off that structure's own schema
/// ([`nesting_shapes`]).
pub(super) fn stated_clauses(
    violations: &[Violation],
    req: &RtRequest,
    input_schema: &'static Schema,
) -> HashMap<String, String> {
    let mut schemas: Vec<&'static Schema> = vec![input_schema];
    schemas.extend_from_slice(nesting_shapes());
    stated_map_value_clauses_quoting_below(
        violations,
        req,
        &schemas,
        super::quoted_pattern,
        super::stated_map_entry_order,
        // The echo ceiling is the shared one, since no map of this model declares a value
        // longer than it; a map the model MARKS earns the grouped clause too, with no value
        // between its quotes.
        MapQuoting {
            states_marked_maps: true,
            ..MapQuoting::shared()
        },
        DEEPEST_MAP_MEMBER,
    )
}
