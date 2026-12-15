// SPDX-License-Identifier: CC0-1.0

//! The `AWS:InstanceInformation` inventory a node LEAVES BEHIND: what Systems Manager still
//! holds about a managed node whose Amazon EC2 instance is no longer running.
//!
//! Two different views of one machine come apart the moment its instance stops or terminates:
//!
//! * `DescribeInstanceInformation` "does not return information for nodes that are either
//!   Stopped or Terminated", so such a node leaves the registry
//!   ([`super::ComAmazonawsSsmAmazonssmState::managed_nodes`]) that describe reports;
//! * `GetInventory` is where that status is REPORTED: it "query[s] inventory information.
//!   This includes managed node status, such as `Stopped` or `Terminated`", so the node's
//!   inventory item survives its instance and carries the state the instance reached.
//!
//! So the registry keeps dropping the node and this store keeps the item — one entry per node
//! that has left, written once, when it leaves ([`super::node_registration::settle_registrations`],
//! the one walk that withdraws a registration an instance made), and dropped again when the
//! machine comes back and its agent registers afresh.
//!
//! WHAT the item still carries is what the node still reports: its id and that status, and
//! nothing the AGENT would have had to report. Every other attribute of the type — the agent
//! build, the host name, the address, the operating system — is something a running agent
//! collects from inside the guest, and a node whose machine is down collects nothing, so the
//! item holds no value for them. That is also what takes such a node out of an aggregation
//! over one of those attributes while leaving its item readable: "a node that holds no value
//! for the attribute satisfies no filter on it" is the same rule
//! ([`super::inventory::matches_filter`]) the counts are grouped by, so a terminated node is
//! counted under no platform while a query for its own item still answers.
//!
//! Bounded by the instance store this view is derived from (Amazon EC2's own
//! `MAX_STORED_INSTANCES`): at most one entry per instance of that store, per Region.

use ::std::time::SystemTime;

use super::{ComAmazonawsSsmAmazonssmState, ManagedNodeRecord};

/// The `InstanceStatus` of a node whose instance Amazon EC2 holds `stopped` (or on its way
/// there): one of the two statuses `GetInventory` documents this inventory type as carrying
/// ("managed node status, such as `Stopped` or `Terminated`").
pub const NODE_STATUS_STOPPED: &str = "Stopped";

/// The `InstanceStatus` of a node whose instance Amazon EC2 holds `terminated` (or on its way
/// there) — the other of that pair.
pub const NODE_STATUS_TERMINATED: &str = "Terminated";

impl ComAmazonawsSsmAmazonssmState {
    /// Keep the `AWS:InstanceInformation` item of the node `node_id` names in `region`,
    /// reporting `instance_status`, as of `at`.
    ///
    /// Writes nothing for a node this store already holds an item of: the item was captured
    /// when the node stopped reporting, so every later read reports that same capture rather
    /// than moving it forward on each call.
    pub fn retire_node_inventory(
        &mut self,
        region: &str,
        node_id: &str,
        instance_status: &str,
        at: SystemTime,
    ) {
        self.retired_node_inventory
            .entry((region.to_string(), node_id.to_string()))
            .or_insert_with(|| {
                let mut node = ManagedNodeRecord::default();
                node.properties.instance_id = Some(node_id.to_string());
                node.properties.instance_state = Some(instance_status.to_string());
                // The item was captured when the node's state changed, which is what
                // `InventoryResultItem$CaptureTime` reports for it
                // ([`super::inventory::capture_time`], over
                // [`super::node_listing::captured_at`]).
                node.properties.last_ping_date_time = Some(super::wire_instant(at));
                node
            });
    }

    /// Drop the retired item of the node `node_id` names in `region`, if one is held.
    ///
    /// What a node's agent REGISTERING again does: the machine is back, so the item a read
    /// reports for it is the live node's own rather than the one it left behind.
    pub fn resume_node_inventory(&mut self, region: &str, node_id: &str) {
        self.retired_node_inventory
            .remove(&(region.to_string(), node_id.to_string()));
    }

    /// Every retired inventory item `region` holds, in ascending node-id order, as
    /// `(node id, record)` — the same shape and order
    /// [`ComAmazonawsSsmAmazonssmState::managed_nodes_in_region`] answers in, so an inventory
    /// query walks the two together.
    ///
    /// An item for a node the registry holds again is NOT answered: the live node is the one
    /// that reports, so one machine is one entity of an inventory query however its views were
    /// written.
    pub fn retired_node_inventory_in_region<'a>(
        &'a self,
        region: &'a str,
    ) -> impl Iterator<Item = (&'a str, &'a ManagedNodeRecord)> + 'a {
        self.retired_node_inventory
            .iter()
            .filter(move |((held, _), _)| held == region)
            .map(|((_, id), node)| (id.as_str(), node))
            .filter(move |(id, _)| self.managed_node(region, id).is_none())
    }
}
