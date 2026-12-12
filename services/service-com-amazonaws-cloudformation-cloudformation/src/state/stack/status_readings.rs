// SPDX-License-Identifier: CC0-1.0

//! The free readings a stack's writers take of one STATUS or of the reason a transition carries:
//! which statuses are a rollback's, the failed status an operation in flight settles into, the
//! cleanup phase a deployment goes through before its terminal status, and the fixed reasons
//! those transitions report.
//!
//! One file of [`super`]'s own concern, split out so the stack's own state and the readings its
//! transitions make of a status each live in one place.

use super::*;

/// Whether a terminal status is the one a ROLLBACK settles into, so the reason that rollback
/// carries has already been reported by the event that opened it.
///
/// CloudFormation explains a failure once in a stack's event stream: the event of the
/// transition that accounts for it — the failed status the stack RESTS in
/// ([`StoredStack::fail_transition`]), or the rollback that supersedes that status and
/// carries the failure with the clause saying the rollback was asked for
/// ([`StoredStack::begin_rollback`]). The rollback's terminal event reports that the rollback
/// finished, nothing about why it ran, so a client counting the events that carry a failure
/// counts one failure per failure.
pub(super) fn concludes_a_rollback(terminal: &str) -> bool {
    matches!(
        terminal,
        status::ROLLBACK_COMPLETE
            | status::UPDATE_ROLLBACK_COMPLETE
            | status::IMPORT_ROLLBACK_COMPLETE
    )
}

/// Whether the status an operation is RUNNING in is a rollback's own: the in-progress status
/// a rollback carries, and the documented cleanup phase it reaches before its terminal one.
///
/// A rollback reports its reason on the event that OPENS it, so its terminal event adds no
/// second copy ([`concludes_a_rollback`]). Every other operation that settles into one of
/// those statuses — a deletion CloudFormation CANCELLED, which puts the stack back in the
/// status it held — has reported no reason yet, so its own terminal event is the one that
/// carries it.
pub(super) fn is_rolling_back(running_in: &str) -> bool {
    matches!(
        running_in,
        status::ROLLBACK_IN_PROGRESS
            | status::UPDATE_ROLLBACK_IN_PROGRESS
            | status::UPDATE_ROLLBACK_COMPLETE_CLEANUP_IN_PROGRESS
    )
}

/// The status an operation that cannot be carried out leaves the stack in, by the
/// `*_IN_PROGRESS` status it is in.
///
/// One rule, read off the operation in flight: a failure leaves the stack in the `*_FAILED`
/// status of the operation that failed — which is what a client polling that operation stops
/// on, and, for an update's rollback, the one status `ContinueUpdateRollback` resumes from
/// ("a stack goes into the UPDATE_ROLLBACK_FAILED state when CloudFormation can't roll back
/// all changes after a failed stack update"). An update that has applied every change and is
/// removing the resources it replaced is still that UPDATE, so its own failed status is the
/// update's. Anything else is a create, the status a stack that never completed one reports.
pub(crate) fn failed_status_of(in_progress: &str) -> &'static str {
    match in_progress {
        status::UPDATE_IN_PROGRESS | status::UPDATE_COMPLETE_CLEANUP_IN_PROGRESS => {
            status::UPDATE_FAILED
        }
        status::DELETE_IN_PROGRESS => status::DELETE_FAILED,
        status::ROLLBACK_IN_PROGRESS => status::ROLLBACK_FAILED,
        status::UPDATE_ROLLBACK_IN_PROGRESS => status::UPDATE_ROLLBACK_FAILED,
        _ => status::CREATE_FAILED,
    }
}

/// The `ResourceStatus` prefix of every event of a resource being DELETED, which is what
/// tells the removals of a walk from the change that precedes them
/// ([`StoredStack::walk_with_cleanup_phase`]).
pub(super) const DELETE_STATUS_PREFIX: &str = "DELETE_";

/// The stack's own CLEANUP PHASE status for an operation settling into `terminal`, or `None`
/// for an operation that has no such phase — one that is neither an update nor the rollback
/// of one.
///
/// The one reading of that mapping: the walk that enters the phase
/// ([`StoredStack::walk_with_cleanup_phase`]) and the conclusion that reports it for an
/// operation with nothing to take down ([`StoredStack::record_cleanup_phase`]) name the same
/// status for the same operation.
pub(super) fn cleanup_phase_of(terminal: &str) -> Option<&'static str> {
    match terminal {
        status::UPDATE_ROLLBACK_COMPLETE => {
            Some(status::UPDATE_ROLLBACK_COMPLETE_CLEANUP_IN_PROGRESS)
        }
        status::UPDATE_COMPLETE => Some(status::UPDATE_COMPLETE_CLEANUP_IN_PROGRESS),
        _ => None,
    }
}

/// The `ResourceStatusReason` CloudFormation reports for a resource a resumed rollback
/// SKIPPED: the resource reaches `UPDATE_COMPLETE` without having been put back, and this is
/// the sentence that says why.
///
/// "CloudFormation sets the status of the specified resources to UPDATE_COMPLETE and
/// continues to roll back the stack" (`ContinueUpdateRollbackInput$ResourcesToSkip`) is the
/// STATUS; the reason beside it is recorded behaviour — CloudFormation writes this sentence,
/// verbatim and entire, on the skipped resource's `UPDATE_COMPLETE` event, which is what
/// distinguishes a resource the rollback really put back from one it was told to leave as the
/// failed update made it. Entirely FIXED text: no part of the stack, the resource or the
/// request reaches it, and the model documents no event wording at all.
pub const RESOURCE_SKIPPED_DURING_UPDATE_ROLLBACK: &str =
    "Resource skipped during UpdateRollback";

/// The `ResourceStatusReason` CloudFormation reports on the event that COMPLETES a rollback it
/// was told to FORCE past the resources it could not put back: the rollback reached
/// `UPDATE_ROLLBACK_COMPLETE` without putting every resource back, and this is the sentence
/// that says what that leaves behind ([`StoredStack::rollback_skipped_resources`]).
///
/// "CloudFormation sets the status of the skipped resources to UPDATE_COMPLETE and continues
/// to roll back the stack... Drift detection reports skipped resources as NOT_CHECKED"
/// (`ContinueUpdateRollbackInput$ForceRollback`) is what the operation DOES; the sentence
/// beside it is recorded behaviour — CloudFormation writes it verbatim and entire on the
/// stack's own completing event, which is the only statement in the event stream that the
/// rollback that completed is INCOMPLETE: those resources were not rolled back, may have
/// drifted, and have to be reconciled before the next update. Entirely FIXED text: no part of
/// the stack, of the resources it skipped or of the request reaches it, and the model documents
/// no event wording at all.
pub const ROLLBACK_SKIPPED_RESOURCES: &str =
    "One or more resources were skipped during UpdateRollback. These resources were not \
     rolled back and may have drifted from the template. Run drift detection \
     (DetectStackDrift) to review their current state before your next update.";

/// The `ResourceStatusReason` CloudFormation reports for a resource whose work has been
/// STARTED and has not finished: it records that the resource's creation — or, for an
/// update, its update — was initiated, which is what distinguishes a resource being worked
/// on from one merely queued behind another.
pub(super) fn initiated_reason(in_progress_status: &str) -> &'static str {
    match in_progress_status {
        resource_status::UPDATE_IN_PROGRESS => "Resource update Initiated",
        _ => "Resource creation Initiated",
    }
}
