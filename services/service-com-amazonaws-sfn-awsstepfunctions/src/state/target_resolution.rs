// SPDX-License-Identifier: CC0-1.0

//! WHICH resource a `Task` state's integration call is AUTHORIZED over, where the invoked
//! operation resolves the reference its request carries before it decides authorization.
//!
//! An access request is over the resource the call acts on, read out of the request the
//! state built ([`super::integration::access_requests`], over
//! [`super::integration::TARGET_RESOURCES`]): the member that names it, in the form that
//! member spells it. For most operations that value IS the resource — a table name, an
//! ARN, a queue url — and nothing else has to be known to form the pair.
//!
//! One of them names a resource by a reference that stands for SEVERAL, and states what it
//! resolves to before authorization: `RunTask$taskDefinition` is "the family and revision
//! (`family:revision`) or full ARN of the task definition to run. If a revision isn't
//! specified, the latest ACTIVE revision is used", and `RunTask` itself says "On March 21,
//! 2024, a change was made to resolve the task definition revision before authorization.
//! When a task definition revision is not specified, authorization will occur using the
//! latest revision of a task definition". So a placement that names a bare family is
//! decided — and refused, in the sentence a refusal words — over that revision's own ARN,
//! which is also the ARN a policy written for the revision names.
//!
//! WHICH revision that is, is the owning service's own fact, so it is read out of that
//! service's store through its own accessor
//! (`service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::task_definition_authorization::placement_resource_arn`),
//! exactly as WHERE a queue addressed by url is held is read out of Amazon SQS's
//! ([`super::target_addressing`]). A pure READ: the owning store's guard is taken, an ARN
//! is copied out, and the guard is released.
//!
//! A resolution this emulator cannot make — a reference that resolves to no revision of
//! that account — leaves the resource the request itself named, which is what the invoked
//! operation would then refuse for itself.

use super::integration::{Call, ECS_RUN_TASK_INTEGRATION};

/// The resource `resource` names once the invoked operation's own resolution has been
/// applied, or `None` for a call whose operation resolves nothing (which is every call but
/// the one above) and for a reference no revision resolves.
///
/// `resource` is the ARN [`super::integration::access_requests`] formed from the request's
/// own member, and `region` the Region the call is made in, which is where the resource it
/// names is held.
///
/// Call it with no store of this service locked: it takes the owning service's own.
#[must_use]
pub fn authorized_resource<Eng: Send + Sync + 'static>(
    engine: &Eng,
    call: &Call,
    resource: &str,
    region: &str,
) -> Option<String> {
    if call.targets?.integration != ECS_RUN_TASK_INTEGRATION {
        return None;
    }
    ::service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::task_definition_authorization::placement_resource_arn(
        engine, region, resource,
    )
}
