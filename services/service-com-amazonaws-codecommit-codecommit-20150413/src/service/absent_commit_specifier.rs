// SPDX-License-Identifier: CC0-1.0

//! The refusal this service answers a request that sent NO commit specifier with:
//! `CommitRequiredException`, naming the member the request left out.
//!
//! # The rule
//!
//! `CommitRequiredException` is the refusal for a commit specifier member the request
//! did not send, worded by the one rule every refusal this service earns from an
//! absent `@required` member shares
//! ([`crate::state::commit_required_message`]): the member as the request carries it
//! on the wire, then that it is required. One request may carry TWO specifiers (a
//! merge takes a source and a destination side), so naming the absent one is how a
//! caller learns which side it left out.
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

super::absent_required_member::absent_member_refusal!(CommitRequiredException {
    members: REQUIRED_COMMIT_SPECIFIER_MEMBERS,
    message: crate::state::commit_required_message,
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
