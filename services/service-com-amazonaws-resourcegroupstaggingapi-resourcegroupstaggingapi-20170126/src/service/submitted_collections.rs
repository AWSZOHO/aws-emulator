// SPDX-License-Identifier: CC0-1.0

//! What THIS service states about its own constraint clauses, and the operations it serves
//! through the layer that states them.
//!
//! The rule, the wrapper and every guard around it are the tree's shared ones
//! (`service_common::submitted_collections`, the one home for the halves of a constraint
//! refusal the framework's walk cannot state — the COLLECTION a clause about a collection
//! member is about: a `@length` on a map or a list is checked ON THE MEMBER, so the only
//! rendering the framework has for the rejected value is a summary of its size, where AWS
//! states the collection itself; and the MAP MEMBER a constraint broken by one of that map's
//! VALUES is reported at, carrying the value shape's whole declared constraint set, where
//! the framework reports the offending entry and the one constraint that failed).
//!
//! This file supplies only the facts that are this service's own: the error code its
//! constraint refusals carry, the order it states a map's entries in — the order the REQUEST
//! wrote them, which the built input (a `HashMap`) does not keep — that it states a
//! constraint its map VALUES or its list ELEMENTS broke at the collection member, that it
//! quotes a value the framework elided in full, and what this model declares for the KEYS of
//! its one map member, which no walk ahead of a handler checks. A `@pattern` is quoted as the
//! expression a value has to satisfy rather than as the whole-value expression the model
//! writes (`service_common::validation::unanchored`).
//!
//! `TagResources`' `Tags` is the one map member this model declares; `TagValue`'s set is the
//! three constraints AWS enumerates for a tag value and `TagKey`'s the three for a tag key
//! (`smithy_query(query="shape",shape="TagValue")`: `@length 0..256`, `@pattern ^[\s\S]*$`;
//! `smithy_query(query="shape",shape="TagKey")`: `@length 1..128`, `@pattern ^[\s\S]*$`). The
//! one collection whose elements a clause of this service is stated at inside a NESTED
//! structure is `TagFilter`'s `Values`
//! (`smithy_query(query="shape",shape="TagFilter")`), so that shape is the one declaring
//! shape named below.

use std::sync::Arc;

use service_common::submitted_collections::{StatedClause, StatedClauseTable, StatedMapKeys};
use service_common::validation::unanchored;
use smithy_server_runtime::OperationRoutingTable;

use crate::ops::types::TagFilter;

/// The error code a constraint refusal carries, which is the one the framework's own
/// renderer picks for it on this service's JSON protocol: the restated message travels with
/// the code it would have travelled with, because a client branches on the code.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// What the KEYS of this model's one map member have to satisfy: `TagResources`' `Tags`
/// targets `TagMap`, whose key targets `TagKey`
/// (`smithy_query(query="shape",shape="TagMap")`: `@length 1..50`, key `TagKey`).
///
/// Named here because no walk ahead of a handler reads a map's keys at all — the framework's
/// own constraint walk treats a key as a path segment, and codegen captures a collection
/// member's element constraints for its VALUES only — so without this a key outside `TagKey`'s
/// declared set would be applied to a resource.
const MAP_KEYS: &[StatedMapKeys] = &[StatedMapKeys {
    member: "tags",
    min_length: 1,
    max_length: 128,
    pattern: Some(r"^[\s\S]*$"),
}];

/// The shapes a member path of this service names a member of beside an operation's own
/// input: `TagFilter`, which declares the `Values` list whose elements a clause about
/// `GetResources`' tag filters is stated at.
const DECLARING_SHAPES: &[&::aws_smithy_schema::Schema] = &[&TagFilter::SCHEMA];

/// Serve one `crate::ops::<module>::<Operation>` per line through the shared layer, each
/// built from the shared engine and filed under its own modelled name.
macro_rules! serve {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.quoting(
                crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
            );
        )+
    };
}

/// The same modelled operations the generated table holds, each served so that a constraint
/// clause about a collection member states the collection the request carried and one about
/// a map's values, a collection's elements or a map's keys is stated at that collection, and
/// built from the SAME shared engine, so a wrapped operation reads and writes the one store.
pub(super) fn quoting_submitted_collections<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
) -> OperationRoutingTable {
    let mut table = StatedClauseTable::new(
        StatedClause::under(VALIDATION_EXCEPTION)
            .grouping_map_values(unanchored)
            .grouping_list_elements(unanchored)
            .restoring_elided_values()
            .checking_map_keys(MAP_KEYS, unanchored)
            .declaring(DECLARING_SHAPES),
    );
    serve!(
        table,
        engine,
        describe_report_creation::DescribeReportCreation,
        get_compliance_summary::GetComplianceSummary,
        get_resources::GetResources,
        get_tag_keys::GetTagKeys,
        get_tag_values::GetTagValues,
        list_required_tags::ListRequiredTags,
        start_report_creation::StartReportCreation,
        tag_resources::TagResources,
        untag_resources::UntagResources,
    );
    table.finish()
}
