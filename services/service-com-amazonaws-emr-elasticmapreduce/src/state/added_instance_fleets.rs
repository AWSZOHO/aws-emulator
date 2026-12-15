// SPDX-License-Identifier: CC0-1.0

//! Which instance FLEET a cluster that is already running may be given.
//!
//! One concern of this service's state, reached from the [`crate::state`] root like every
//! other primitive there, and the fleet sibling of the readings an added instance GROUP is
//! held to ([`super::added_instance_groups`]): "Adds an instance fleet to a running
//! cluster" (`AddInstanceFleet` doc, Smithy model) states the same `InstanceFleetConfig` a
//! launch states, so the bounds on one configuration are the ones already in place. What
//! is only true of an ADDITION is here: which NODE TYPE a fleet may host when the cluster
//! is already up.

use super::*;

/// The node type an instance fleet added to a RUNNING cluster hosts.
///
/// "Valid values are MASTER, CORE, and TASK" (`InstanceFleetConfig$InstanceFleetType` doc)
/// is the whole set the member is drawn from, and the model states no more than that; which
/// of them an addition may name is recorded behavior: a cluster's primary and core fleets
/// are provisioned WITH the cluster — the primary fleet runs the one primary node and the
/// core fleet holds the file system — so a fleet added at job flow runtime hosts the task
/// node type and no other, whatever fleets the cluster already carries.
pub const ADDED_INSTANCE_FLEET_TYPE: &str = instance_group_type::TASK;

/// How Amazon EMR refuses an instance fleet added at runtime that hosts any other node
/// type.
///
/// Recorded behavior for the text, which is wholly FIXED: it states the one node type an
/// addition may name and echoes nothing of the request, so every other node type is refused
/// by the same sentence. The class carries no `ErrorCode`: Amazon EMR publishes no
/// discriminator for it, as it publishes none for the other classes this operation refuses
/// a submitted fleet by.
pub fn non_task_instance_fleet_message() -> String {
    "Only task instance fleet may be added at job flow runtime.".to_string()
}

/// The refusal the node type `instance_fleet_type` earns on an addition, or `None` when it
/// is the one type a fleet may be added with.
///
/// The node type arrives as the request spelled it; the model's own enum walk has already
/// refused anything outside the declared set by the time a handler reads it, so what is left
/// to judge is which of the declared types this is.
pub fn added_instance_fleet_type_refusal(instance_fleet_type: &str) -> Option<String> {
    (instance_fleet_type != ADDED_INSTANCE_FLEET_TYPE).then(non_task_instance_fleet_message)
}
