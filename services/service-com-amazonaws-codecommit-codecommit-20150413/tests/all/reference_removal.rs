// SPDX-License-Identifier: CC0-1.0

//! What removing a REFERENCE leaves behind: the commits it led to, and the pull requests
//! that were reading from it.
//!
//! The rules under test:
//!
//! 1. Removing a reference drops only the reference. The commit it pointed at stays
//!    readable by its full commit id — through every read addressed by one — and creating
//!    a branch at that id brings the work back, which is the documented way to recover a
//!    branch deleted by accident.
//! 2. An OPEN pull request reading FROM a removed branch is closed by the removal, with
//!    its target unmerged: its source no longer exists, so there is nothing left to merge.
//!    A pull request reading INTO that branch, and one that is already closed, are left
//!    exactly as they stand.
//!
//! Both rules hold for every face of the service that removes a reference, so the tables
//! drive the removal through `DeleteBranch` AND through the git transport's push of a
//! deletion.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::git_transport::{command, parse_pkts, push_body, rpc, NULL_ID};
use crate::repository_lifecycle::{base64, emulator, error, ok, string_at};
use crate::wire::fresh_client_request_token;

/// The branch the repository keeps as its default, which no row removes.
const DEFAULT_BRANCH: &str = "main";

/// `PullRequestStatusEnum`'s two values.
const STATUS_OPEN: &str = "OPEN";
const STATUS_CLOSED: &str = "CLOSED";

/// How a row removes the reference.
#[derive(Debug, Clone, Copy)]
enum Removal {
    /// The API operation that removes one.
    DeleteBranch,
    /// A push whose ref update sets the reference to the null object name.
    Push,
}

/// A repository with a commit on its default branch and one more on `work`.
struct Repo {
    name: String,
    clone_url: String,
    /// The commit the default branch stands at.
    base: String,
    /// The commit `work` stands at, which only that branch reaches.
    work: String,
}

async fn repository(router: &MultiServiceRouter, name: &str) -> Repo {
    let created = ok(router, "CreateRepository", &json!({ "repositoryName": name })).await;
    let clone_url = string_at(&created, "/repositoryMetadata/cloneUrlHttp");
    let base = string_at(
        &ok(
            router,
            "PutFile",
            &json!({
                "repositoryName": name,
                "branchName": DEFAULT_BRANCH,
                "filePath": "README.md",
                "fileContent": base64(b"seed\n"),
                "commitMessage": "seed",
            }),
        )
        .await,
        "/commitId",
    );
    ok(
        router,
        "CreateBranch",
        &json!({ "repositoryName": name, "branchName": "work", "commitId": base }),
    )
    .await;
    let work = string_at(
        &ok(
            router,
            "PutFile",
            &json!({
                "repositoryName": name,
                "branchName": "work",
                "filePath": "work.txt",
                "fileContent": base64(b"work\n"),
                "commitMessage": "on the work branch",
                "parentCommitId": base,
            }),
        )
        .await,
        "/commitId",
    );
    Repo {
        name: name.to_string(),
        clone_url,
        base,
        work,
    }
}

/// Remove `branch` from `repo` the way `removal` says, asserting the removal landed.
async fn remove(router: &MultiServiceRouter, repo: &Repo, case: &str, branch: &str, tip: &str, removal: Removal) {
    match removal {
        Removal::DeleteBranch => {
            let deleted = ok(
                router,
                "DeleteBranch",
                &json!({ "repositoryName": repo.name, "branchName": branch }),
            )
            .await;
            assert_eq!(
                string_at(&deleted, "/deletedBranch/commitId"),
                tip,
                "case {case:?}: the removal reports the commit the reference held"
            );
        }
        Removal::Push => {
            let reply = rpc(
                router,
                &repo.clone_url,
                "git-receive-pack",
                push_body(
                    &[command(
                        tip,
                        NULL_ID,
                        &format!("refs/heads/{branch}"),
                        "report-status",
                    )],
                    &[],
                ),
            )
            .await;
            let (report, _) = parse_pkts(&reply.body);
            assert!(
                report
                    .iter()
                    .any(|line| line.trim_end() == format!("ok refs/heads/{branch}")),
                "case {case:?}: the push must remove the reference, got {report:?}"
            );
        }
    }
    let refused = error(
        router,
        "GetBranch",
        &json!({ "repositoryName": repo.name, "branchName": branch }),
        400,
    )
    .await;
    assert_eq!(
        refused, "BranchDoesNotExistException",
        "case {case:?}: the reference must be gone, got {refused}"
    );
}

#[tokio::test]
async fn a_removed_reference_leaves_its_commit_readable_by_its_full_id() {
    // The rows span both faces of the service that remove a reference.
    for (case, removal) in [
        ("the API's own removal", Removal::DeleteBranch),
        ("a push that deletes the reference", Removal::Push),
    ] {
        let router = emulator();
        let repo = repository(&router, "removed-reference").await;
        remove(&router, &repo, case, "work", &repo.work, removal).await;

        // Every read addressed by the commit id still answers for it.
        let commit = ok(
            &router,
            "GetCommit",
            &json!({ "repositoryName": repo.name, "commitId": repo.work }),
        )
        .await;
        assert_eq!(
            string_at(&commit, "/commit/commitId"),
            repo.work,
            "case {case:?}: GetCommit must still answer for the commit the reference held"
        );
        let file = ok(
            &router,
            "GetFile",
            &json!({
                "repositoryName": repo.name,
                "commitSpecifier": repo.work,
                "filePath": "work.txt",
            }),
        )
        .await;
        assert_eq!(
            string_at(&file, "/commitId"),
            repo.work,
            "case {case:?}: GetFile must still read the commit's content"
        );
        let folder = ok(
            &router,
            "GetFolder",
            &json!({
                "repositoryName": repo.name,
                "commitSpecifier": repo.work,
                "folderPath": "/",
            }),
        )
        .await;
        assert_eq!(
            string_at(&folder, "/commitId"),
            repo.work,
            "case {case:?}: GetFolder must still list the commit's tree"
        );
        let differences = ok(
            &router,
            "GetDifferences",
            &json!({
                "repositoryName": repo.name,
                "beforeCommitSpecifier": repo.base,
                "afterCommitSpecifier": repo.work,
            }),
        )
        .await;
        assert!(
            differences
                .get("differences")
                .and_then(Value::as_array)
                .is_some_and(|differences| !differences.is_empty()),
            "case {case:?}: GetDifferences must still compare the commit, got {differences}"
        );

        // And the documented recovery path: a branch created at that id brings the work
        // back.
        ok(
            &router,
            "CreateBranch",
            &json!({
                "repositoryName": repo.name,
                "branchName": "recovered",
                "commitId": repo.work,
            }),
        )
        .await;
        let recovered = ok(
            &router,
            "GetBranch",
            &json!({ "repositoryName": repo.name, "branchName": "recovered" }),
        )
        .await;
        assert_eq!(
            string_at(&recovered, "/branch/commitId"),
            repo.work,
            "case {case:?}: the recovered branch must stand at the commit"
        );
    }
}

#[tokio::test]
async fn removing_a_branch_closes_the_pull_requests_reading_from_it() {
    // The rows span both faces that remove a reference; each drives one repository whose
    // pull requests read FROM the removed branch, INTO it, and one already closed.
    for (case, removal) in [
        ("the API's own removal", Removal::DeleteBranch),
        ("a push that deletes the reference", Removal::Push),
    ] {
        let router = emulator();
        let repo = repository(&router, "closed-by-removal").await;
        // A third branch, so a pull request can read INTO the one being removed.
        ok(
            &router,
            "CreateBranch",
            &json!({ "repositoryName": repo.name, "branchName": "feature", "commitId": repo.base }),
        )
        .await;
        let feature_tip = string_at(
            &ok(
                &router,
                "PutFile",
                &json!({
                    "repositoryName": repo.name,
                    "branchName": "feature",
                    "filePath": "feature.txt",
                    "fileContent": base64(b"feature\n"),
                    "commitMessage": "on the feature branch",
                    "parentCommitId": repo.base,
                }),
            )
            .await,
            "/commitId",
        );
        let _ = feature_tip;

        let open = |source: &str, destination: &str| {
            json!({
                "title": format!("{source} into {destination}"),
                "targets": [{
                    "repositoryName": repo.name,
                    "sourceReference": source,
                    "destinationReference": destination,
                }],
                "clientRequestToken": fresh_client_request_token(),
            })
        };
        let reading_from = string_at(
            &ok(&router, "CreatePullRequest", &open("work", DEFAULT_BRANCH)).await,
            "/pullRequest/pullRequestId",
        );
        let reading_into = string_at(
            &ok(&router, "CreatePullRequest", &open("feature", "work")).await,
            "/pullRequest/pullRequestId",
        );
        // A pull request that is already closed is a record of what it was closed at.
        let already_closed = string_at(
            &ok(&router, "CreatePullRequest", &open("work", "feature")).await,
            "/pullRequest/pullRequestId",
        );
        ok(
            &router,
            "UpdatePullRequestStatus",
            &json!({ "pullRequestId": already_closed, "pullRequestStatus": STATUS_CLOSED }),
        )
        .await;

        remove(&router, &repo, case, "work", &repo.work, removal).await;

        let read = |pull_request_id: String| {
            let router = &router;
            async move {
                ok(
                    router,
                    "GetPullRequest",
                    &json!({ "pullRequestId": pull_request_id }),
                )
                .await
            }
        };
        let closed = read(reading_from.clone()).await;
        assert_eq!(
            closed.pointer("/pullRequest/pullRequestStatus").and_then(Value::as_str),
            Some(STATUS_CLOSED),
            "case {case:?}: the pull request reading from the removed branch must close, got \
             {closed}"
        );
        assert_eq!(
            closed
                .pointer("/pullRequest/pullRequestTargets/0/mergeMetadata/isMerged")
                .and_then(Value::as_bool),
            Some(false),
            "case {case:?}: a pull request closed by the removal is NOT merged, got {closed}"
        );
        assert!(
            closed
                .pointer("/pullRequest/pullRequestTargets/0/mergeMetadata/mergedBy")
                .is_none(),
            "case {case:?}: nothing merged it, so nobody is recorded as having, got {closed}"
        );

        let untouched = read(reading_into).await;
        assert_eq!(
            untouched
                .pointer("/pullRequest/pullRequestStatus")
                .and_then(Value::as_str),
            Some(STATUS_OPEN),
            "case {case:?}: a pull request reading INTO the removed branch stays open, got \
             {untouched}"
        );

        // The close is on the pull request's own event log, so a reader sees it.
        let events = ok(
            &router,
            "DescribePullRequestEvents",
            &json!({ "pullRequestId": reading_from }),
        )
        .await;
        let kinds: Vec<String> = events
            .get("pullRequestEvents")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|event| event.get("pullRequestEventType").and_then(Value::as_str))
            .map(str::to_string)
            .collect();
        assert!(
            kinds
                .iter()
                .any(|kind| kind == "PULL_REQUEST_STATUS_CHANGED"),
            "case {case:?}: the close must be recorded on the event log, got {kinds:?}"
        );
    }
}
