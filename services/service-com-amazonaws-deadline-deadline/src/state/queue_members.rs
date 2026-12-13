// SPDX-License-Identifier: CC0-1.0

//! The queue memberships this store holds: what `AssociateMemberToQueue` writes, what
//! `DisassociateMemberFromQueue` takes away, and what `ListQueueMembers` reports.
//!
//! A membership is reached only through its own queue, exactly as the model's paths nest it
//! (`/2023-10-12/farms/{farmId}/queues/{queueId}/members/{principalId}`), so it hangs off
//! the queue the way an environment does and the membership of another queue is not found
//! through this one. The principal is the identity, so a queue holds at most one membership
//! per principal and the association is a PUT: it is `@idempotent` in the model and
//! assigning a level to a principal that already holds one re-assigns that one principal's
//! level rather than adding a second record.

use std::time::SystemTime;

use super::ComAmazonawsDeadlineDeadlineState;

/// `resourceType` this service names a queue membership by, which is the level that is full
/// in the 402 an association past [`MAX_MEMBERS_PER_QUEUE`] earns.
///
/// Spelled the way the addressed path spells the kind — the `/members/` segment, in the
/// singular — as every other kind this service names after its collection segment is
/// (`crate::state::RESOURCE_TYPE_QUEUE`, `RESOURCE_TYPE_STEP`).
pub const RESOURCE_TYPE_MEMBER: &str = "member";

/// How many memberships one queue holds at once. See [`super::MAX_FARMS`] for why each
/// level of this store carries a bound of its own.
pub const MAX_MEMBERS_PER_QUEUE: usize = 500;

/// A persisted queue membership, as `AssociateMemberToQueue` stored it under its queue.
///
/// `principal_id` is the record's key under the queue as well as a field of it, because
/// `ListQueueMembers` reports it on every member it answers with.
#[derive(Debug, Clone)]
pub struct QueueMembership {
    pub principal_id: String,
    pub principal_type: String,
    pub identity_store_id: String,
    pub membership_level: String,
    /// The region of the identity store the principal comes from, which the association
    /// optionally carries. `QueueMember` has no member for it
    /// (`smithy_query(query="shape", shape="QueueMember")`), so no read reports it; it is
    /// held because it is part of what the caller said about this membership.
    pub identity_center_region: Option<String>,
    /// When the membership was first assigned. Kept across a re-assignment of the same
    /// principal's level, so the order `ListQueueMembers` pages over does not move when a
    /// level changes.
    pub created_at: SystemTime,
}

impl QueueMembership {
    /// This membership as the modelled `QueueMember` a read reports.
    ///
    /// The two ids come from the queue the membership hangs off, and everything else from
    /// the stored record, so a read answers what was stored and not what a request carried.
    pub fn detail(&self, farm_id: &str, queue_id: &str) -> crate::ops::types::QueueMember {
        crate::ops::types::QueueMember {
            farm_id: farm_id.to_string(),
            queue_id: queue_id.to_string(),
            principal_id: self.principal_id.clone(),
            principal_type: self.principal_type.clone(),
            identity_store_id: self.identity_store_id.clone(),
            membership_level: self.membership_level.clone(),
        }
    }
}

impl ComAmazonawsDeadlineDeadlineState {
    /// The membership `principal_id` holds UNDER `farm_id`/`queue_id`: a membership of
    /// another queue is not found here, because the model reaches one only through its own
    /// queue's path.
    pub fn queue_member(
        &self,
        farm_id: &str,
        queue_id: &str,
        principal_id: &str,
    ) -> Option<&QueueMembership> {
        self.queue(farm_id, queue_id)?.members.get(principal_id)
    }

    /// Every membership of `farm_id`/`queue_id` in the one order every read of them reports:
    /// oldest first, with the principal id breaking a tie, so a pagination token names one
    /// place in the list however often it is walked.
    pub fn ordered_queue_members(&self, farm_id: &str, queue_id: &str) -> Vec<String> {
        let Some(queue) = self.queue(farm_id, queue_id) else {
            return Vec::new();
        };
        let mut ordered: Vec<(SystemTime, String)> = queue
            .members
            .values()
            .map(|member| (member.created_at, member.principal_id.clone()))
            .collect();
        ordered.sort();
        ordered
            .into_iter()
            .map(|(_, principal_id)| principal_id)
            .collect()
    }
}
