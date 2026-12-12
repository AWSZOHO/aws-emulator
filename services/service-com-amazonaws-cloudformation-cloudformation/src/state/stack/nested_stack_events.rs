// SPDX-License-Identifier: CC0-1.0

//! What a parent stack's event stream reports for the NESTED STACKS its update applied, in the
//! CLEANUP PHASE of that update.
//!
//! ## The rule this module implements
//!
//! A nested `AWS::CloudFormation::Stack` resource is a STACK, and a parent update applies it by
//! putting that stack through an update of its own ([`crate::state::provisioning::nested_stack`]).
//! A stack's update is not one step but two phases — the changes are applied, and then
//! "UPDATE_COMPLETE_CLEANUP_IN_PROGRESS — the stack update was successful, and CloudFormation is
//! deleting the old resources" — and a nested stack goes through BOTH inside its parent's own
//! update: the child reaches its terminal status when its changes are in force, which is what
//! releases the parent's resource, and reaches it again when its own cleanup phase is through,
//! which happens inside the parent's cleanup phase.
//!
//! So the parent's stream carries the nested-stack resource's terminal `UPDATE_COMPLETE` TWICE
//! for one update it applied in place: once from the walk, where the child's changes landed,
//! and once in the parent's cleanup phase. Both name the child stack — the same, unchanged
//! stack id, since nothing was replaced — and neither carries a reason, because neither reports
//! a failure. A client reconciling a nested deployment off the parent's stream counts one
//! transition per phase, which is what lets it tell "the child finished" from "the parent
//! finished cleaning up".
//!
//! It applies to the resource the update applied IN PLACE: one whose child stack kept the
//! identity it had. A nested stack this update REPLACED took a create rather than an update, so
//! it has no update of its own with a cleanup phase to come through, and the stack it replaced
//! is taken down by the parent's cleanup as any other superseded resource is
//! ([`crate::state::provisioning::replacement_cleanup`]).
//!
//! Its own file for the reason the modules beside it have theirs: one concern each, and
//! [`super`] stays inside the length the build holds every file to.

use super::*;

impl StoredStack {
    /// Record the second terminal event each NESTED STACK the update in flight applied in place
    /// owes, as that update's CLEANUP PHASE falls due.
    ///
    /// Called by [`StoredStack::settle`] where the phase itself is reported, so the records read
    /// in the order they happened: the walk's own events, the phase the stack enters, the nested
    /// stacks completing their own cleanup inside it, and then the operation's terminal event.
    ///
    /// `terminal` is the status the operation is settling into, so nothing is recorded for one
    /// that is not an update that completed — the phase this belongs to is that operation's
    /// ([`cleanup_phase_of`]). The ROLLBACK of an update has a cleanup phase of its own, and no
    /// recorded behaviour says what it reports for a nested stack it put back, so it is left
    /// alone here rather than assumed to report the same thing. `deployment` is the revision the
    /// operation applied, which is where the resources it deployed and the identities in force
    /// for them are read from, and `walked` is what its walk left each resource it acted on in
    /// ([`StoredStack::walked_resource_statuses`]).
    pub(super) fn record_nested_stack_cleanup_completions(
        &mut self,
        at: SystemTime,
        terminal: &str,
        deployment: Option<&PendingDeployment>,
        walked: &BTreeMap<String, String>,
        operation_id: Option<String>,
        client_request_token: Option<String>,
    ) {
        if terminal != status::UPDATE_COMPLETE {
            return;
        }
        let Some(deployment) = deployment else {
            return;
        };
        // Read off the deployment's own records before anything is written, since recording an
        // event borrows the stack.
        let completing: Vec<StoredResource> = deployment
            .resources
            .iter()
            .filter(|resource| resource.resource_type == STACK_RESOURCE_TYPE)
            .filter(|resource| {
                walked.get(&resource.logical_id).map(String::as_str)
                    == Some(resource_status::UPDATE_COMPLETE)
            })
            .filter(|resource| self.applied_in_place(resource))
            .cloned()
            .collect();
        for resource in completing {
            self.record_resource_event(
                at,
                &resource.logical_id,
                super::physical_resource_id(&resource),
                &resource.resource_type,
                resource_status::UPDATE_COMPLETE,
                // Nothing failed and nothing is being announced: the event reports the child
                // stack coming through the last phase of its own update.
                None,
                // ...and it reports no stage of the resource's configuration either, exactly as
                // the terminal event the walk recorded for it does ([`super::detailed_status`]).
                None,
                // `StackEvent$ResourceProperties` is "BLOB of the properties used to create the
                // resource", which for this record is the declaration now in force — the one the
                // walk's own terminal event for the resource carried.
                resource.properties_blob(),
                operation_id.clone(),
                client_request_token.clone(),
            );
        }
    }

    /// Whether the operation in flight applied `resource` IN PLACE: the stack holds that logical
    /// resource already, under the identity the deployment's record carries, so nothing about it
    /// was replaced.
    ///
    /// Read against the records still INSTALLED on the stack, which is what the operation is
    /// about to replace ([`StoredStack::settle`] installs the deployment's own afterwards), and
    /// only ever about a resource an identity is really in force for — a record carrying none has
    /// nothing that could have been kept.
    fn applied_in_place(&self, resource: &StoredResource) -> bool {
        if resource.physical_resource_id.is_empty() {
            return false;
        }
        self.resources.iter().any(|deployed| {
            deployed.resource.logical_id == resource.logical_id
                && deployed.resource.physical_resource_id == resource.physical_resource_id
        })
    }
}
