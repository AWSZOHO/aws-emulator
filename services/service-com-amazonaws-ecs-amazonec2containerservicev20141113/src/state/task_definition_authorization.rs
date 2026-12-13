// SPDX-License-Identifier: CC0-1.0

//! WHICH revision of a task definition a placement is AUTHORIZED over.
//!
//! `RunTask$taskDefinition` is "the family and revision (`family:revision`) or full ARN of
//! the task definition to run. If a revision isn't specified, the latest ACTIVE revision
//! is used", and `RunTask` states what that means for authorization: "On March 21, 2024, a
//! change was made to resolve the task definition revision before authorization. When a
//! task definition revision is not specified, authorization will occur using the latest
//! revision of a task definition." So the resource `ecs:RunTask` is taken on is one
//! REVISION's ARN whichever of those three forms the request named, and the resolution
//! happens before the decision rather than after it.
//!
//! This module is that one resolution, exposed for a CALLER that has to name the resource
//! a placement would be taken on before it makes the call — the service that performs a
//! workflow's container task acting as a role of the account, which decides the call
//! against the documents in force on that role and so has to ask this store which revision
//! the reference resolves to.
//!
//! A pure READ: it takes this store's guard, copies the revision's ARN out and releases it,
//! so nothing a later caller sees is changed.

use super::*;

/// The ARN of the revision the `taskDefinition` reference `reference` names in `region` —
/// the resource a placement of it is authorized over (see the module docs).
///
/// A reference that NAMES a revision is resolved to that revision's own record, and one
/// that names a bare family to "the latest ACTIVE revision" of it
/// ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::referenced_revision`], the
/// same reading every call that puts a reference to work goes through).
///
/// `None` when nothing of the kind can be read: a value that is no reference to a task
/// definition, a reference this store holds no revision for, and an engine carrying no
/// store of this service. A caller is then left with the reference as it stands, which is
/// what the request itself named.
#[must_use]
pub fn placement_resource_arn<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    reference: &str,
) -> Option<String> {
    let (family, revision) = parse_task_definition_reference(reference)?;
    let state = service_state(engine)?;
    let store = state.lock();
    let record = store.referenced_revision(region, &family, revision)?;
    Some(record.arn.clone())
}
