// SPDX-License-Identifier: CC0-1.0

//! The COLLECTION a clause of this service quotes when a collection member's own `@length`
//! was broken.
//!
//! # The rule
//!
//! A constraint clause names the value it refused, and the value of a LIST or MAP member is
//! the collection the request carried — a list rendered `[<element>, …]` in its own order, a
//! map `{<key>=<value>, …}` in the order the layer holding it walks its entries
//! ([`super::stated_map_entry_order`]), a modelled structure inside either one
//! `Shape(member=value, …)` over every member its shape declares, with `null` where the
//! request set none. The validating walk cannot state it: a collection's `@length` is checked
//! ON THE MEMBER, before the walk descends into the elements, so the only rendering it has for
//! the rejected value is a summary of its SIZE (`<n> items`, `<n> entries`), which is text no
//! caller ever sent and which a caller cannot read its rejected input back out of.
//!
//! A member the model marks `@sensitive` keeps whatever the walk stored: such a value is one
//! this service never reads back into a clause, so a clause about one states the member and
//! the requirement alone — while a marked member INSIDE a quoted collection is stated as the
//! withheld-value marker in the position it occupied, so the collection is still quoted
//! element for element without disclosing it.
//!
//! # Where the facts come from
//!
//! Nothing here is re-derived. The renderings are the shared collecting walk's own
//! (`service_common::validation::refusing_violations_with_declared_collections_redacting_over`,
//! which collects them from the same built input the constraint walk validated and owns every
//! bound on what one clause may quote), keyed by the member path that walk reports each
//! position at; which clause a rendering may fill is the shared restoring rule's
//! (`service_common::validation_message::quoting_the_submitted_collection`). What is stated
//! here is only that AppConfig quotes such a collection at all.
//!
//! A map of STRINGS is restated from the request body instead ([`super::quoted_maps`]), in the
//! same entry order, and reaches this module already quoted — the restoring rule touches only
//! a clause still carrying the walk's own size summary, so one map is never worded two ways.

use ::std::collections::HashMap;

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_schema_server::Violation;
use ::service_common::submitted_collections::renderings_in_stated_order;
use ::service_common::validation::SubmittedEcho;
use ::service_common::validation_message::quoting_the_submitted_collection;

/// `violations` with every clause about a COLLECTION member quoting the collection the
/// request carried, where the validating walk stored its own summary of that collection's
/// SIZE and `rendered` holds a rendering for the member the clause names.
///
/// `rendered` is the collecting walk's own map of renderings, keyed by the member path it
/// reports each position at, with a MAP's entries restated in the ORDER this service states
/// them ([`super::stated_map_entry_order`]): the one that walk can state is the key order the
/// built input leaves its entries in, while the order a clause of this service states is a
/// function of the keys, which `req` carries — the same order, through the same seam, that a
/// map of strings is restated in ([`super::quoted_maps`]).
///
/// A clause the restoring rule declines — one whose stored value is already the caller's own
/// bytes, one about a member whose value this service withholds, one the walk recorded no
/// rendering for — keeps exactly the text that walk built.
pub(super) fn quoting_rendered_collections(
    violations: Vec<Violation>,
    req: &RtRequest,
    rendered: &HashMap<String, String>,
) -> Vec<Violation> {
    let stated = renderings_in_stated_order(rendered.clone(), req, super::stated_map_entry_order);
    violations
        .into_iter()
        .map(|violation| match stated.get(&violation.path) {
            Some(collection) => quoting_the_submitted_collection(
                violation,
                SubmittedEcho::Rendered(collection.clone()),
            ),
            None => violation,
        })
        .collect()
}
