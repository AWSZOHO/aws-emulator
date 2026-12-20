// SPDX-License-Identifier: CC0-1.0

//! Which repository a request ADDRESSES when it names none of its own.
//!
//! CodeCommit's one resource type is the repository, and an action on something that
//! LIVES in a repository — a pull request, a comment posted on one or on a commit
//! comparison — is an action on that repository: that is the resource an IAM statement's
//! `Resource` element names for it, so a grant scoped to one repository covers the pull
//! requests and comments of that repository and nothing else.
//!
//! Most requests name the repository themselves, in `repositoryName` or in the
//! `resourceArn` of a tagging call. The ones that do not carry an id INSTEAD — a
//! `pullRequestId`, a `commentId`, the `inReplyTo` of a reply — and the repository that
//! id addresses is the one holding the record, which only stored state knows. These are
//! the lookups that answer it, for the gate that decides such a request
//! ([`crate::service::identity_authorization`]).
//!
//! Each is a READ: it resolves an id to the repository holding it and changes nothing.
//! An id this account holds no record of addresses no repository, which is not an answer
//! about whether one exists — the caller is told nothing either way, because the decision
//! then falls to the resource an action that addresses no repository is judged against.

use super::*;

impl ComAmazonawsCodecommitCodecommit20150413State {
    /// The repository holding the comment `comment_id` names, wherever it was posted.
    ///
    /// The comments live on the repository that holds them ([`Self::comment`] is the same
    /// scan for the comment itself), so this answers the repository that scan found it in.
    pub fn repository_of_comment(&self, comment_id: &str) -> Option<&Repository> {
        self.repositories
            .values()
            .find(|repository| repository.comments.contains_key(comment_id))
    }

    /// The repository holding the pull request `pull_request_id` names.
    ///
    /// Pull requests live on the repository they are opened in ([`Self::pull_request`] is
    /// the same scan for the pull request itself), and an id is minted per ACCOUNT, so at
    /// most one repository holds it.
    pub fn repository_of_pull_request(&self, pull_request_id: u64) -> Option<&Repository> {
        self.repositories
            .values()
            .find(|repository| repository.pull_requests.contains_key(&pull_request_id))
    }
}
