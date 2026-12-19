// SPDX-License-Identifier: CC0-1.0

//! What this service SAYS about a commit a request names: the specifier it reads
//! when a request names none, and the wording of every refusal that is about the
//! commit a caller asked for rather than about the repository holding it.
//!
//! One concern, gathered here so no two operations can word one of these codes
//! differently: `CommitDoesNotExistException` has a template per kind of lookup,
//! `InvalidCommitException` words a specifier that is present and names no commit at
//! all, and `CommitRequiredException` is the refusal for a specifier the request did
//! not send — which carries no message at all
//! ([`commit_required_message`]).

/// The commit specifier an operation reads when the request names none.
///
/// `CommitName` documents the default on every member that takes one — GetFile's
/// and ListFileCommitHistory's "If none is provided, the head commit is used" and
/// GetFolder's "If no specifier is provided, the folder content is returned as it
/// exists in the HEAD commit" — so an absent specifier RESOLVES to `HEAD`
/// ([`super::Repository::resolve_commit`] takes it from there, to the repository's
/// default branch) and a refusal names `HEAD` rather than an empty string.
pub const DEFAULT_COMMIT_SPECIFIER: &str = "HEAD";

/// `CommitDoesNotExistException`'s message where a COMPARISON or a MERGE resolved
/// a commit SPECIFIER — a branch name, a tag, `HEAD` or a full commit id, the
/// forms `CommitName` documents — to no commit.
///
/// The template's single slot is that specifier, so the message names the
/// reference that resolved to nothing (`HEAD` for a request that named none) and
/// NOT the repository. The second sentence is the actionable half of the text for
/// those operations: a side of a diff or a merge that names nothing here is as
/// often a reference the caller holds only locally as one that does not exist at
/// all.
///
/// The single-commit CONTENT reads word the same code with the shorter
/// [`commit_not_found_message`], a member the model types as a raw object id
/// (`CommitId`) rather than as a specifier is NOT resolved at all, so it is worded
/// by [`commit_object_missing_message`], and the INITIAL side of a comparison a
/// comment listing reports is worded by [`initial_commit_absent_message`]: one code,
/// four templates, each picked by what the operation was doing when it failed to find
/// the commit.
pub fn commit_does_not_exist_message(specifier: &str) -> String {
    format!(
        "AWS CodeCommit could not find the commit specifier {specifier}. Either the specifier \
         does not exist, or the commit has not yet been pushed to the remote repository."
    )
}

/// `CommitDoesNotExistException`'s message where the git lookup found no commit to
/// work from: the fixed words `Could not find commit ` and then the commit the call
/// named. Nothing else of the request reaches the text — not the repository, not the
/// path, not the other side of a comparison.
///
/// Two kinds of call word the code this way: a single-commit CONTENT read — one that
/// resolves ONE specifier and then looks a path up in that commit's tree, where the
/// slot is the request's `commitSpecifier` when it names one and
/// [`DEFAULT_COMMIT_SPECIFIER`] when it names none — and a side of a COMPARISON the
/// model types as a raw `CommitId`, so the slot is the id that named no commit. It is
/// the commit sibling of [`super::file_does_not_exist_message`], the same lookup's
/// miss on the path: such a call states which thing it could not find and stops there,
/// where a comparison read or a merge adds the second sentence
/// ([`commit_does_not_exist_message`]). The one side worded differently is the INITIAL
/// commit of a comparison a comment listing reports
/// ([`initial_commit_absent_message`]).
pub fn commit_not_found_message(specifier: &str) -> String {
    format!("Could not find commit {specifier}")
}

/// `CommitDoesNotExistException`'s message where the LISTING of the comments posted on
/// a commit comparison names an INITIAL commit the repository holds no commit for.
///
/// The comparison's initial commit is the version it starts from: the BEFORE side when
/// the request names one, and otherwise the after side, since a request naming one side
/// alone compares that commit against the state before it. The template's single slot
/// is that id, as the request spelled it; nothing else of the request reaches the text,
/// in particular neither the repository nor the other side.
///
/// The LATER side of a named pair answers the lookup's own short miss
/// ([`commit_not_found_message`]) instead, so a caller is told WHICH end of the
/// comparison is not there — which the id alone cannot say, since either member may
/// carry it.
pub fn initial_commit_absent_message(commit_id: &str) -> String {
    format!("The initial commit {commit_id} does not exist")
}

/// `CommitDoesNotExistException`'s message for a WRITE that named a raw commit
/// OBJECT id — a member the model types `CommitId` — that the repository does not
/// hold.
///
/// Such a member is not a reference to resolve: it is a git object name, looked up
/// in the repository's object store, so the refusal is the git plumbing's own and
/// carries exactly the id that named no object. Nothing else of the request
/// reaches the text — in particular not the repository, and not the reference the
/// caller was pointing at that object. A comment write's sides of a comparison are
/// `CommitId`s too, and they answer the lookup's other short sentence
/// ([`commit_not_found_message`]).
pub fn commit_object_missing_message(commit_id: &str) -> String {
    format!("Object missing: {commit_id}")
}

/// `CommitIdDoesNotExistException`'s message where a read named a FULL commit
/// OBJECT id — a member the model types `ObjectId` — and the lookup found no commit
/// for it.
///
/// The template's one slot is that id, as the request spelled it: the fixed words
/// `Could not retrieve ` and then the id. Nothing else of the request reaches the
/// text — in particular NOT the repository the id was looked for in, so a caller
/// learns no repository name from the refusal. The ONE place this crate words that
/// code for a call that FAILS on it, so every single-commit read
/// (`crate::ops::get_commit`) words it alike. A batch read ANSWERS and reports the
/// same cause per entry, which is a different wording
/// ([`batch_commit_id_does_not_exist_message`]).
pub fn commit_id_does_not_exist_message(commit_id: &str) -> String {
    format!("Could not retrieve {commit_id}")
}

/// The per-entry `errorMessage` the BATCH commit read reports for a full commit
/// object id the named repository holds no commit for.
///
/// A batch read SERVES the request — it answers what it can and reports an id it
/// could not answer for only through that id's own entry — so the entry's text says
/// the operation COMPLETED, states the cause, names the id the entry asked for (the
/// template's one slot, as the request spelled it) and closes with what to do about
/// it. Nothing else of the request reaches the text, in particular not the
/// repository. A call that fails outright on the same cause is refused instead, and
/// says so with [`commit_id_does_not_exist_message`]: one code, two templates,
/// picked by whether the call was served or refused.
pub fn batch_commit_id_does_not_exist_message(commit_id: &str) -> String {
    format!(
        "The operation completed, but an error occurred. The specified commit ID does not \
         exist, and so no information could be returned about it. The specified ID was: \
         {commit_id}. Review the ID and make sure that it exists, and then try again."
    )
}

/// The per-entry `errorMessage` the BATCH commit read reports for a listed id that
/// cannot name a git object at all — the shortened SHA id the operation's own
/// documentation names, a reference name, the all-zero name git reserves for no
/// object ([`super::names_an_object`]), or anything else outside the form of an
/// `ObjectId`.
///
/// Worded as the served batch's other entry is
/// ([`batch_commit_id_does_not_exist_message`]): the operation completed, the cause,
/// the id the entry asked for, and the remediation. A call that fails outright on an
/// id of that form is refused with [`super::invalid_commit_id_message`] instead.
pub fn batch_invalid_commit_id_message(commit_id: &str) -> String {
    format!(
        "The operation completed, but an error occurred. A specified commit ID is not a valid \
         Git object ID. The specified ID was: {commit_id}. Make sure that your request includes \
         only valid commit IDs, and then try again."
    )
}

/// `CommitIdsListRequiredException`'s message: entirely fixed text, naming nothing
/// from the request and nothing from the service's state.
///
/// A refusal of the whole call states that the operation cannot be completed, why,
/// and what to do about it — so this text, and NOT the shape's documentation, which
/// states the refusal for a reader of the model. It words BOTH
/// causes the shape is raised for — a `commitIds` member the request left out
/// altogether, which the request boundary (`crate::service`) sees, and one that is
/// present and carries no id, which the handler sees — so one code carries one
/// sentence however the list came to name no commit.
pub const COMMIT_IDS_LIST_REQUIRED_MESSAGE: &str =
    "The operation cannot be completed. A list containing one or more commit IDs is required, \
     but the list was either empty or contained null values. Modify your request and then try \
     again.";

/// `InvalidCommitException`'s message for a commit specifier the request SENT and
/// that carries no character to resolve: entirely fixed text, naming neither the
/// member that carried it nor the repository.
///
/// A specifier that is present and blank is not the same refusal as one the request
/// left out ([`commit_required_message`]): the caller named a value, and the value
/// names no branch, tag or object id — which is what makes it an INVALID commit
/// rather than a missing one. The one place this crate words that code, for every
/// operation that resolves a specifier.
pub const EMPTY_COMMIT_SPECIFIER_MESSAGE: &str = "Commit Specifier cannot be empty";

/// What `CommitRequiredException` says: for a commit specifier the request did not
/// send, what the one rule every refusal this service earns from an ABSENT `@required`
/// blob id or commit specifier shares words
/// ([`crate::state::absent_required_member_message`]) — nothing, the code and status
/// alone, except for a specifier whose operation takes another of the same class the
/// model does not require, which the refusal names.
///
/// A specifier member the request did not send is refused while the request is being
/// READ, before any handler runs, so that is where this is read
/// (`crate::service::absent_commit_specifier`). A specifier that IS present and carries
/// no character reaches the handler, which refuses it as `InvalidCommitException`
/// ([`EMPTY_COMMIT_SPECIFIER_MESSAGE`]) — a sentence of its own, because by then the
/// request has been read.
pub fn commit_required_message(member: &str) -> Option<String> {
    crate::state::absent_required_member_message(member)
}
