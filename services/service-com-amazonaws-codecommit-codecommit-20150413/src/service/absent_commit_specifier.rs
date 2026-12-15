// SPDX-License-Identifier: CC0-1.0

//! The refusal this service answers a request that sent NO commit specifier with:
//! `CommitRequiredException`, the error code and the status alone, carrying no
//! `message` member at all.
//!
//! # The rule
//!
//! `CommitRequiredException` is the refusal for a commit specifier member the request
//! did not send, and the service answers it with the code and the status and nothing
//! else — no `message` member is serialized for it, so a client can tell a refusal the
//! service associated no message with from one it did
//! ([`crate::state::COMMIT_REQUIRED_MESSAGE`], where this crate words that code). An
//! error shape's DOCUMENTATION sentence is not a wire message: it states the refusal
//! for a reader of the model, while the member is "any message associated with the
//! exception", which this refusal associates none with.
//!
//! A specifier that IS present and carries no character is a different refusal and
//! carries a message of its own: `InvalidCommitException` stating that a commit
//! specifier cannot be empty ([`crate::state::EMPTY_COMMIT_SPECIFIER_MESSAGE`]),
//! raised by the handler that reads the member, because `CommitName` carries no
//! modelled constraint and such a value reaches the handler.
//!
//! This module states WHICH members and WHICH modelled error that class of refusal is;
//! why it is answered before dispatch rather than at the refusal seam, and how, lives
//! once in [`super::absent_required_member`].

/// The members that carry a commit SPECIFIER — a branch name, a tag, `HEAD` or a full
/// commit id — and that the model marks `@required`: the two sides a merge is
/// evaluated between, and the after side of a comparison. Every other member of the
/// service that carries a `CommitName` is optional (a comparison's
/// `beforeCommitSpecifier`, a content read's `commitSpecifier`), so no request can
/// leave one of those out.
const REQUIRED_COMMIT_SPECIFIER_MEMBERS: &[&str] = &[
    "sourceCommitSpecifier",
    "destinationCommitSpecifier",
    "afterCommitSpecifier",
];

super::absent_required_member::messageless_absence!(CommitRequiredException {
    members: REQUIRED_COMMIT_SPECIFIER_MEMBERS,
    message: crate::state::COMMIT_REQUIRED_MESSAGE,
    operations: [
        get_differences::GetDifferences / GetDifferencesErrorModeled,
        get_merge_options::GetMergeOptions / GetMergeOptionsErrorModeled,
        get_merge_conflicts::GetMergeConflicts / GetMergeConflictsErrorModeled,
        get_merge_commit::GetMergeCommit / GetMergeCommitErrorModeled,
        describe_merge_conflicts::DescribeMergeConflicts / DescribeMergeConflictsErrorModeled,
        batch_describe_merge_conflicts::BatchDescribeMergeConflicts
            / BatchDescribeMergeConflictsErrorModeled,
        create_unreferenced_merge_commit::CreateUnreferencedMergeCommit
            / CreateUnreferencedMergeCommitErrorModeled,
        merge_branches_by_fast_forward::MergeBranchesByFastForward
            / MergeBranchesByFastForwardErrorModeled,
        merge_branches_by_squash::MergeBranchesBySquash / MergeBranchesBySquashErrorModeled,
        merge_branches_by_three_way::MergeBranchesByThreeWay / MergeBranchesByThreeWayErrorModeled,
    ],
});
