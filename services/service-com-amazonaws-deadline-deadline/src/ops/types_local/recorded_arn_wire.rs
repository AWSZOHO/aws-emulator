// SPDX-License-Identifier: CC0-1.0

//! The member schema an answer whose schema this crate writes out by hand names its
//! resource's `arn` under.
//!
//! Every recorded answer that reports a farm, fleet, queue, job, worker or budget carries
//! that resource's own Amazon Resource Name beside its ids, and the published model
//! snapshot declares the member on none of those shapes
//! (`smithy-model/LOCAL-ADDITIONS.md`). Most of those shapes are declared from the overlay
//! model beside the snapshot, which states the member; the few whose schema this crate
//! writes out instead — the shapes the vendored codegen cannot express a `date-time`
//! member of — append it here, with one member schema built the single way below rather
//! than six times over.
//!
//! The member is named in a namespace of its own, so a reader of the schema can tell a
//! member this crate appends from one the service's model declares.
//!
//! WHERE THIS MODULE IS DECLARED: `src/ops/types_local/mod.rs`, for the reason stated
//! there — `shared_types`, which used to carry this, is rewritten from the model by every
//! model update.

/// The namespace the appended member is named in: this service's own, qualified so the
/// member is distinguishable from the shapes the snapshot declares.
const RECORDED_NAMESPACE: &str = "com.amazonaws.deadline.recorded";

/// The `arn` member of a hand-written answer schema, at `index` in that shape's member
/// list — which is after the model's own members, because the model declares none of it.
///
/// `shape_id` is the member's absolute id in [`RECORDED_NAMESPACE`], e.g.
/// `com.amazonaws.deadline.recorded#GetBudgetResponse$arn`.
pub const fn recorded_arn_member(
    shape_id: &'static str,
    index: usize,
) -> ::aws_smithy_schema::Schema {
    ::aws_smithy_schema::Schema::new_member(
        ::aws_smithy_schema::ShapeId::from_static(shape_id, RECORDED_NAMESPACE, ARN_MEMBER),
        ::aws_smithy_schema::ShapeType::String,
        ARN_MEMBER,
        index,
    )
}

/// The member name itself, which is the same on every shape that reports a resource.
const ARN_MEMBER: &str = "arn";
