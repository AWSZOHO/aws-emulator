// SPDX-License-Identifier: CC0-1.0

//! The CLEANUP PHASE a stack's update — and the rollback of one — goes through before it
//! reaches its terminal status.
//!
//! ## The rule this module implements
//!
//! An update does not go straight from applying its changes to its terminal status:
//! "UPDATE_COMPLETE_CLEANUP_IN_PROGRESS — the stack update was successful, and CloudFormation is
//! deleting the old resources", and the rollback of one has the phase of its own under its own
//! status. The phase is a record of the stack's own event stream, and it belongs to EVERY such
//! operation — whether or not that revision left a physical resource to take down — so this
//! module holds the two places it can fall due: the WALK that enters it ahead of the removals it
//! covers, and the conclusion that reports it for an operation with nothing to remove. The two
//! cannot both report it, which is what [`StoredStack::cleanup_phase_reported_for`] records.
//!
//! Its own file for the reason the modules beside it have theirs: one concern each, and
//! [`super`] stays inside the length the build holds every file to.

use super::*;

impl StoredStack {
    /// Record the CLEANUP phase of an UPDATE or of a ROLLBACK of one that is completing at
    /// `at`.
    ///
    /// Both documented phases, in one place, because they are one rule: an update does not go
    /// straight from applying its changes to its terminal status — "UPDATE_COMPLETE_CLEANUP_IN_PROGRESS
    /// — the stack update was successful, and CloudFormation is deleting the old resources" —
    /// and neither does the rollback of one: "UPDATE_ROLLBACK_COMPLETE_CLEANUP_IN_PROGRESS —
    /// CloudFormation is cleaning up the resources after the rollback". Each phase is a status
    /// of its own in the stack's event stream, which is what a client auditing the documented
    /// phases of an update reads, and it belongs to EVERY such operation: the phase is the
    /// update's own last step, so it is reported whether or not that particular revision left
    /// a replaced resource to take down. For the rollback it belongs to every rollback alike:
    /// the one a failed update owed, the one `RollbackStack` asked for and the one
    /// `ContinueUpdateRollback` resumed, all of which reach their terminal status through here.
    ///
    /// The phase falls due at the instant the operation's terminal status does, because by
    /// then the change itself is through: [`Self::settle`] holds that status back until the
    /// resources the operation acted on are settled ([`Self::owed_rollback`] for the work a
    /// rollback owed the owning services), and what is left is the removal this phase reports.
    ///
    /// `terminal` is the status the operation is settling into, so nothing is recorded for an
    /// operation that is neither an update nor the rollback of one. An operation whose own
    /// WALK already reported the phase — one that really had old physical resources to take
    /// down, which the phase OPENS ([`Self::walk_with_cleanup_phase`]) — records no second
    /// copy of it, and neither does a stack already reporting the phase as its status
    /// ([`Self::report_update_cleanup`], which a replaced resource held for its provider's
    /// answer drives): one phase is reported once.
    ///
    /// The phase is an EVENT of the operation and not a status the stack rests in: the
    /// terminal status falls due at the same instant, and it is what a client reading the
    /// stack sees, so nothing here writes [`Self::status`].
    pub(super) fn record_cleanup_phase(
        &mut self,
        at: SystemTime,
        terminal: &str,
        operation_id: Option<String>,
        client_request_token: Option<String>,
    ) {
        let Some(phase) = cleanup_phase_of(terminal) else {
            return;
        };
        if self.status == phase {
            return;
        }
        if self.cleanup_phase_reported_for.is_some()
            && self.cleanup_phase_reported_for == operation_id
        {
            return;
        }
        self.record_event(at, phase, None, operation_id, client_request_token);
    }

    /// `transitions` with the stack's own CLEANUP PHASE event where the walk that recorded
    /// them HAS that phase.
    ///
    /// "UPDATE_COMPLETE_CLEANUP_IN_PROGRESS — the stack update was successful, and
    /// CloudFormation is deleting the old resources" is a phase the update ENTERS before it
    /// takes those resources down, so the phase's event comes before their own: a client
    /// driving a progress display off the event stream reads that the change landed and that
    /// what follows is the cleanup, rather than deletions with nothing to account for them.
    /// The rollback of an update has the same phase of its own, under its own status, and
    /// enters it the same way.
    ///
    /// A walk the phase does not apply to is answered unchanged: one belonging to an
    /// operation that is neither an update nor the rollback of one, and one that has nothing
    /// to take down after the change — whose phase is its conclusion's to report
    /// ([`Self::record_cleanup_phase`]), since there is no removal for it to open. The two
    /// cannot both report it: this records WHICH operation's phase the walk carries.
    ///
    /// A walk that does NOTHING BUT remove is still a change followed by its cleanup: the
    /// phase is where CloudFormation takes down what the operation stopped recording — "the
    /// stack update was successful, and CloudFormation is deleting the old resources" — so an
    /// update that only drops declarations, and the rollback of one that only has to take down
    /// what the failed update introduced, open the phase ahead of those removals exactly as a
    /// walk that changed something else does. The removals are what the phase is FOR, not a
    /// change it follows.
    pub(super) fn walk_with_cleanup_phase(
        &mut self,
        transitions: &[provisioning::ResourceTransition],
    ) -> Vec<provisioning::ResourceTransition> {
        let mut walked = transitions.to_vec();
        let Some(pending) = self.pending.as_ref() else {
            return walked;
        };
        let (Some(phase), operation_id) = (
            cleanup_phase_of(&pending.status),
            pending.operation_id.clone(),
        ) else {
            return walked;
        };
        let removing = |transition: &provisioning::ResourceTransition| {
            transition.status.starts_with(DELETE_STATUS_PREFIX)
        };
        let Some(cleanup) = walked.iter().position(removing) else {
            return walked;
        };
        walked.insert(
            cleanup,
            provisioning::ResourceTransition {
                logical_id: self.stack_name.clone(),
                resource_type: STACK_RESOURCE_TYPE.to_string(),
                physical_resource_id: Some(self.stack_id.clone()),
                status: phase.to_string(),
                reason: None,
                // The stack's own phase configures no resource, so it reports no detailed
                // status ([`super::detailed_status`]).
                detailed_status: None,
                // The stack is not a resource the template declared properties for.
                resource_properties: None,
                // ...and a phase of the stack is no Hook invocation either.
                hook: None,
                // ...nor a name conflict about any resource.
                name_conflict: None,
            },
        );
        self.cleanup_phase_reported_for = operation_id;
        walked
    }
}
