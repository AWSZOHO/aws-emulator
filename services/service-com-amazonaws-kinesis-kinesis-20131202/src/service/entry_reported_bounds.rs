// SPDX-License-Identifier: CC0-1.0

//! The bounds this api does NOT refuse a request for: the ones declared on a member INSIDE a
//! batch ENTRY of an operation that reports each entry's outcome in its response.
//!
//! "The result for each entry is reported individually in the response. Because the request can
//! result in a combination of successful and unsuccessful entries, check the Failed list even
//! when the call returns an HTTP status code of 200"
//! (`smithy_query(query="operation",operation="UpdateQueueRecordsVisibility")`): the output of
//! such an operation carries a required `Successful` and a required `Failed` list, so a fault
//! about ONE entry is an entry of `Failed` inside a 200 — never a request-level refusal, which
//! would discard every well-formed sibling entry of the same batch and hand a batching client
//! the wrong error class entirely.
//!
//! The framework's constraint walk is model-driven and runs inside its own deserialize ->
//! validate -> handle -> serialize sequence, ahead of any handler, so no handler can report such
//! a value: the only layer that can is one in FRONT of that sequence, which is this service's
//! [`super::StatedPerOperation`]. The two steps are the tree's shared ones
//! (`service_common::past_the_walk`) — this module only names WHICH requirement this api does not
//! apply, and the HANDLER applies the rule, reporting the entry in `Failed` after resolving its
//! receipt handle ([`crate::state::VisibilityChange`]).
//!
//! What is left to the walk, deliberately: every bound of the request ITSELF — the `QueueARN` the
//! batch addresses, the number of entries it carries, and the receipt handle an entry carries,
//! whose own `@length` bounds a value no entry can report a fault for (`super::queue_parameters`
//! states why). A request breaking one of those is refused with everything it carried, which is
//! what the recordings of this surface show.

use ::aws_smithy_schema_server::constraints::{path, Violation, ViolationKind};
use ::smithy_server_runtime::{
    ErasedServiceDefinition, Operation, OperationContext, ServerHttpProtocol, Service,
};
use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};

use super::unreadable_values::Wire;

/// The member a batch operation of this surface carries its entries in, as the model names it
/// (`UpdateQueueRecordsVisibilityInput$Entries` and its dead-letter sibling, each `@length`
/// 1..10).
const ENTRIES: &str = "Entries";

/// The operations whose response reports the outcome of EACH entry it was given, and so report a
/// bound broken inside an entry there rather than refusing the request: the visibility updates,
/// the operations of the queue record surface whose request entry declares a bound of its own
/// besides the receipt handle
/// (`smithy_query(query="shape",shape="UpdateQueueRecordsVisibilityRequestEntry")` ->
/// `VisibilityTimeoutSeconds` `@range` 0..43200).
///
/// Keyed by [`Operation::NAME`], the name the generated routing table is keyed by, and checked
/// against the MODEL by the tests below, so an operation that grows such a bound is a test
/// failure rather than a batch silently refused as a whole.
const REPORTS_ENTRY_BOUNDS: &[&str] = &[
    "UpdateDeadLetterQueueRecordsVisibility",
    "UpdateQueueRecordsVisibility",
];

/// Whether `violation` is about a bound this api reports for the ENTRY instead of refusing the
/// request: a `@range` broken by a value positioned inside an element of the batch member, on an
/// operation that reports each entry's outcome ([`REPORTS_ENTRY_BOUNDS`]).
///
/// The POSITION is what decides it rather than the member's name: the bound belongs to a member
/// of the request-entry shape, and the path a violation carries names the element the value sat
/// in (`entries.1.member.visibilityTimeoutSeconds`), so a bound on the batch member itself — the
/// number of entries — is not one of these.
fn reported_per_entry<O: Operation>(violation: &Violation) -> bool {
    if !REPORTS_ENTRY_BOUNDS.contains(&O::NAME) {
        return false;
    }
    if !matches!(
        violation.kind,
        ViolationKind::MinValue(_) | ViolationKind::MaxValue(_)
    ) {
        return false;
    }
    violation
        .path
        .starts_with(&format!("{}.", path::member(ENTRIES)))
}

/// Whether `req` is one to serve past the constraint walk for the operation `O`: the walk refuses
/// it, and every violation it found is a bound this api reports per entry
/// ([`reported_per_entry`]).
///
/// The violations come from the framework's OWN deserializer and constraint walk, through the one
/// shared judgement (`service_common::past_the_walk`), so this and the walk behind it cannot find
/// a different set; they are collected in the ENCODING the request arrived in, because that is the
/// codec that reads its body ([`super::cbor`]).
pub(super) fn serves_past_the_walk<O: Operation>(
    definition: &dyn ErasedServiceDefinition,
    wire: Wire,
    req: &RtRequest,
) -> bool {
    // Asked only about the operations that report entry outcomes, so no other request of this
    // service pays for a second read of its body.
    if !REPORTS_ENTRY_BOUNDS.contains(&O::NAME) {
        return false;
    }
    let protocol: &dyn ServerHttpProtocol = match wire {
        Wire::Cbor => super::cbor::protocol(),
        Wire::Json => definition.protocol(),
    };
    ::service_common::past_the_walk::only_unapplied_requirements::<O>(protocol, req, |violation| {
        reported_per_entry::<O>(violation)
    })
}

/// Serve `req` past that walk, in the encoding it arrived in: the same three steps the
/// framework's sequence runs with the walk between the read and the handler left out, so the
/// answer — the per-entry report inside a 200, and every modelled error of the operation — is the
/// handler's own.
///
/// `None` for a body that does not READ as the operation's input at all, which the framework's own
/// sequence answers.
pub(super) async fn served<O: Operation>(
    operation: &O,
    svc: &dyn Service,
    wire: Wire,
    req: &RtRequest,
    ctx: &OperationContext<'_>,
) -> Option<RtResponse> {
    match wire {
        Wire::Cbor => {
            ::service_common::past_the_walk::served_past_the_walk_through(
                super::cbor::protocol(),
                operation,
                svc,
                req,
                ctx,
            )
            .await
        }
        Wire::Json => {
            ::service_common::past_the_walk::served_past_the_walk(operation, svc, req, ctx).await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the operations that report a bound per entry are exactly the operations of this
    /// model whose request-entry shape declares a `@range` — read off the MODEL, so an operation
    /// that grows or loses one fails here rather than refusing a batch as a whole.
    #[test]
    fn the_operations_that_report_entry_bounds_are_the_ones_whose_entries_declare_one() {
        // The model's own statement of it: an operation of the queue record surface whose request
        // entry carries a ranged member besides its receipt handle
        // (`smithy_query(query="shape",shape="UpdateQueueRecordsVisibilityRequestEntry,
        // UpdateDeadLetterQueueRecordsVisibilityRequestEntry,AcknowledgeQueueRecordsRequestEntry,
        // AcknowledgeDeadLetterQueueRecordsRequestEntry,RestoreDeadLetterQueueRecordsRequestEntry")`).
        let declared: &[&str] = &[
            "UpdateDeadLetterQueueRecordsVisibility",
            "UpdateQueueRecordsVisibility",
        ];
        assert_eq!(
            REPORTS_ENTRY_BOUNDS, declared,
            "case the surface: expected {declared:?}, got {REPORTS_ENTRY_BOUNDS:?}"
        );
        let mut sorted = REPORTS_ENTRY_BOUNDS.to_vec();
        sorted.sort_unstable();
        assert_eq!(
            sorted.as_slice(),
            REPORTS_ENTRY_BOUNDS,
            "case the order: the names are kept sorted, got {REPORTS_ENTRY_BOUNDS:?}"
        );
    }

    /// RULE: a violation is reported per entry only when it is a `@range` POSITIONED inside an
    /// element of the batch member, on an operation that reports entry outcomes. Every other
    /// violation — another class, another position, another operation — keeps the request-level
    /// refusal the walk gave it.
    #[test]
    fn only_a_range_inside_an_entry_is_reported_per_entry() {
        type Reported = fn(&Violation) -> bool;
        let visibility: Reported = reported_per_entry::<
            crate::ops::update_dead_letter_queue_records_visibility::UpdateDeadLetterQueueRecordsVisibility<
                ::engine::InMemoryEngine,
            >,
        >;
        let acknowledge: Reported = reported_per_entry::<
            crate::ops::acknowledge_dead_letter_queue_records::AcknowledgeDeadLetterQueueRecords<
                ::engine::InMemoryEngine,
            >,
        >;
        // (case, the judging operation, the violation's path, its kind, whether it is reported
        // for the entry)
        let rows: &[(&str, Reported, &str, ViolationKind, bool)] = &[
            (
                "a maximum broken inside an entry",
                visibility,
                "entries.1.member.visibilityTimeoutSeconds",
                ViolationKind::MaxValue("43200".to_string()),
                true,
            ),
            (
                "a minimum broken inside an entry",
                visibility,
                "entries.2.member.visibilityTimeoutSeconds",
                ViolationKind::MinValue("0".to_string()),
                true,
            ),
            (
                "a length broken inside an entry",
                visibility,
                "entries.1.member.receiptHandle",
                ViolationKind::MaxLength(1024),
                false,
            ),
            (
                "the batch's own entry count",
                visibility,
                "entries",
                ViolationKind::MaxLength(10),
                false,
            ),
            (
                "a range on an operation that reports no entry bound",
                acknowledge,
                "entries.1.member.visibilityTimeoutSeconds",
                ViolationKind::MaxValue("43200".to_string()),
                false,
            ),
        ];
        for (case, reported, path, kind, expected) in rows {
            let violation = Violation {
                path: (*path).to_string(),
                kind: kind.clone(),
                value: Some("43201".to_string()),
                sensitive: false,
            };
            let actual = reported(&violation);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected reported_per_entry == {expected}, got {actual}"
            );
        }
    }
}
