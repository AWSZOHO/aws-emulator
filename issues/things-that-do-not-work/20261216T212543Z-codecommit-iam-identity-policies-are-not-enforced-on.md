Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codecommit.batch-get-repositories-grant-naming-one-repository-denies-a-request-for-two codecommit.list-repositories-grant-scoped-to-repository-arn-denied codecommit.delete-comment-content-without-its-permission-denied codecommit.git-clone-of-a-repository-outside-the-credential-policy-rejected codecommit.git-push-with-a-pull-only-credential-rejected codecommit.git-push-deleting-the-default-branch-rejected codecommit.git-push-of-a-forty-hex-branch-name-rejected codecommit.deleted-branch-commits-stay-readable-by-full-commit-id codecommit.three-way-merge-marks-merged-while-source-branch-delete-closes-unmerged codecommit.list-branches-followed-to-the-end-lists-every-pushed-branch-once-at-its-commit codecommit.approval-rule-template-branch-filter-attaches-only-to-matching-destinations
Issue-Shape-Id: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Key: codecommit.batch-get-repositories-grant-naming-one-repository-denies-a-request-for-two|_refusal#22|AssertionError|raise AssertionError(
Issue-Key: codecommit.list-repositories-grant-scoped-to-repository-arn-denied|_refusal#22|AssertionError|raise AssertionError(f"expected a refusal, but the call returned {answer!r}")
Issue-Key: codecommit.delete-comment-content-without-its-permission-denied|_refusal_of#23|AssertionError|raise AssertionError(f"the call should have been refused, it answered {reply!r}")
Issue-Key: codecommit.git-clone-of-a-repository-outside-the-credential-policy-rejected|run#20|AssertionError|assert denied.headers.get("Content-Type") == "text/xml", (
Issue-Key: codecommit.git-push-with-a-pull-only-credential-rejected|run#38|AssertionError|assert refused.headers.get("Content-Type") == "text/xml", (
Issue-Key: codecommit.git-push-deleting-the-default-branch-rejected|run#29|AssertionError|assert said == ["remote: error: refusing to delete the current default branch 'refs/heads/trunk'."], (
Issue-Key: codecommit.git-push-of-a-forty-hex-branch-name-rejected|run#34|AssertionError|assert refused.returncode != 0, (
Issue-Key: codecommit|GetCommit|CommitIdDoesNotExistException
Issue-Key: codecommit.three-way-merge-marks-merged-while-source-branch-delete-closes-unmerged|_pull_request_when#31|Timeout|time.sleep(1.5)
Issue-Key: codecommit.list-branches-followed-to-the-end-lists-every-pushed-branch-once-at-its-commit|run#28|Timeout|time.sleep(min(2 * 2 ** attempt, 20))
Issue-Key: codecommit.approval-rule-template-branch-filter-attaches-only-to-matching-destinations|run#16|AssertionError|assert len(mine) == 1 and every == mine, (
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Commit: d34b5b5da31b5b49e51c4b081363ade26a1a1fe2

# CodeCommit: IAM identity policies are not enforced on API or git-transport requests, git refusals are not AWS-shaped, ref-name/default-branch push rules are missing, and deleted-branch commits become unreachable (8 causes)

> _Note: this issue was identified against the code base at commit `d34b5b5da31b5b49e51c4b081363ade26a1a1fe2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetRepositories

## Description
EIGHT net-new root causes. A fixer must close ALL EIGHT before submitting.

=== Cause 1 of 8: CodeCommit API requests are not authorized against the caller's IAM identity policy ===
AWS: recorded behavior (the authorization rules are in the CodeCommit permissions reference, not in the Smithy model). Every CodeCommit API action is authorized against the caller's identity policy and, where the action has one, against the resource it names. A session whose only grant is codecommit:BatchGetRepositories on repository A is served a batch naming A alone, and a batch naming A and B is refused with AccessDeniedException and the message 'User: <callerArn> is not authorized to perform: codecommit:<Action> on resource: <resourceArn> because no identity-based policy allows the codecommit:<Action> action' — fixed text with the caller's session ARN, the action and the ARN of the resource that is not covered, all taken from the request and the policy. ListRepositories takes no resource, so a grant naming a repository ARN does not authorize it (only Resource "*" does), and a principal allowed to read a comment but not codecommit:DeleteCommentContent is refused DeleteCommentContent.
Emulator: every one of these calls is served. BatchGetRepositories returned both repositories to a session granted only one; ListRepositories returned its page to a principal whose grant names a repository ARN; DeleteCommentContent returned HTTP 200 with the comment marked deleted:true for a principal with no such grant. The positive controls (the same calls under a sufficient grant) also pass, so the emulator is admitting every caller rather than evaluating policy.
Why: authorization is unobservable. Every negative-path test a user writes against the emulator passes vacuously, a least-privilege policy cannot be validated before it reaches AWS, and code that is expected to handle AccessDeniedException never exercises that branch.
Fix: the request-authorization layer the codecommit handlers call before executing an operation — evaluate the caller's identity policy (action + resource ARN, including the no-resource actions) and refuse with AccessDeniedException/400 carrying AWS's sentence.
Traces: codecommit.batch-get-repositories-grant-naming-one-repository-denies-a-request-for-two, codecommit.list-repositories-grant-scoped-to-repository-arn-denied, codecommit.delete-comment-content-without-its-permission-denied.

=== Cause 2 of 8: git smart-HTTP refusals are served as text/plain instead of AWS's text/xml error document ===
AWS: recorded behavior. A git smart-HTTP request the caller's policy does not allow (GET /v1/repos/<repo>/info/refs?service=git-upload-pack for GitPull, ?service=git-receive-pack for GitPush) is answered HTTP 403 with Content-Type 'text/xml' and an XML error body whose code/message are AccessDeniedException and 'User: <callerArn> is not authorized to perform: codecommit:GitPull|GitPush on resource: <repositoryArn> because no identity-based policy allows the codecommit:GitPull|GitPush action'.
Emulator: HTTP 403 (correct) with Content-Type 'text/plain; charset=utf-8', so the body is not the XML error document the check then parses.
Why: tooling that reads CodeCommit's HTTPS git refusals (credential helpers, CI wrappers, proxies) parses the XML error to report the action and resource; a plain-text body gives it nothing, and the Content-Type alone tells a client the response is not an AWS error.
Fix: the error responder of the git smart-HTTP transport in the codecommit service — emit the AWS XML error document with Content-Type text/xml on authorization refusals.
Traces: codecommit.git-clone-of-a-repository-outside-the-credential-policy-rejected, codecommit.git-push-with-a-pull-only-credential-rejected (both reached a correct 403, so the authorization decision on the transport is right and only the response shape diverges).

=== Cause 3 of 8: a push that deletes the default branch is refused without relaying the reason as a `remote:` line ===
AWS: recorded behavior. `git push origin :<defaultBranch>` is refused and the server's reason reaches the client over the sideband as exactly one relayed line, 'remote: error: refusing to delete the current default branch 'refs/heads/<defaultBranch>'.' — fixed text with the full ref name of the repository's current default branch.
Emulator: the push is correctly rejected (git prints '! [remote rejected] <branch> (the default branch cannot be deleted)'), but no `remote:`-prefixed line is sent at all: the relayed-line list was empty. The per-ref status text also differs from AWS's reason.
Why: the sideband line is where a user and any CI log scraper read WHY a push was rejected; without it the operator sees only a generic rejection, and clients matching AWS's message find nothing.
Fix: the receive-pack handler in the codecommit git transport — send the refusal reason as a sideband progress/error line using AWS's sentence, in addition to the per-ref rejection status.
Traces: codecommit.git-push-deleting-the-default-branch-rejected.

=== Cause 4 of 8: a push creating a branch named by exactly 40 hex characters is accepted ===
AWS: recorded behavior (CodeCommit's limits documentation): a ref name that is exactly 40 hexadecimal characters is ambiguous with an object id and is refused by the server; the push fails and the client receives the relayed line 'remote: error: refusing to create funny ref 'refs/heads/<name>' remotely.' A 40-character name that is not all hex (one non-hex letter) is created normally, and after the refusal GetBranch for the hex name answers BranchDoesNotExistException and ListBranches does not list it.
Emulator: the push succeeds (exit 0) and the 40-hex branch is created.
Why: the repository accumulates refs AWS would never allow; every later lookup of that name is ambiguous with a commit id, and a client validating branch names against the service's behavior learns the wrong rule.
Fix: ref-name validation in the receive-pack path of the codecommit git transport (refuse a 40-hex ref name with the 'funny ref' sideband line and create nothing).
Traces: codecommit.git-push-of-a-forty-hex-branch-name-rejected (its positive control, the 40-character non-hex neighbour, was created correctly).

=== Cause 5 of 8: deleting a branch makes its commit unreachable by full commit id ===
AWS: recorded behavior (CodeCommit's delete-branch guide). DeleteBranch drops only the ref: the commit it pointed at still serves GetCommit, GetFile/GetFolder and GetDifferences by its full 40-hex commit id, and CreateBranch at that id brings the work back.
Emulator: after the branch is deleted, GetCommit for that commit id raises CommitIdDoesNotExistException ('Could not retrieve <commitId>'), i.e. the object is treated as gone with the ref.
Why: recovering an accidentally deleted branch — the documented recovery path — is impossible, and any client that holds a commit id across a branch delete (a build record, an event payload, a pull-request target) can no longer read it.
Fix: the commit lookup in the codecommit object/state layer must resolve a commit by id independently of the refs that point at it; DeleteBranch must remove only the reference.
Traces: codecommit.deleted-branch-commits-stay-readable-by-full-commit-id (verdict error: the ClientError propagated out of the check).

=== Cause 6 of 8: an approval rule template associated with a repository is never applied to new pull requests ===
AWS: recorded behavior (CodeCommit's approval-rule-template guide). Once a template is associated with a repository, every pull request whose destinationReference matches the template's DestinationReferences (here refs/heads/main and the wildcard refs/heads/release/*) is created with exactly one approval rule originating from that template (originApprovalRuleTemplate.approvalRuleTemplateName), and EvaluatePullRequestApprovalRules reports that rule as not satisfied; pull requests into non-matching destinations get none.
Emulator: pull requests into main and into release/v1 carry approvalRules == [] — no rule from the template is attached at all (the non-matching half of the check is vacuously satisfied, and the association itself is listed correctly).
Why: the whole point of templates — enforcing approvals on protected branches without touching each pull request — does not happen, so a merge that AWS would block as unapproved is allowed, and approval-gating logic cannot be exercised.
Fix: the pull-request creation path in the codecommit service — on CreatePullRequest, apply every associated template whose DestinationReferences match the target reference (including the trailing wildcard form) and record the originApprovalRuleTemplate linkage.
Traces: codecommit.approval-rule-template-branch-filter-attaches-only-to-matching-destinations.

=== Cause 7 of 8: the three-way-merge / source-branch-delete sequence never reaches a verdict ===
AWS: recorded behavior. MergePullRequestByThreeWay closes its pull request with pullRequestStatus CLOSED and the target's mergeMetadata isMerged true and mergedBy the caller, while a pull request whose source branch is deleted instead closes with isMerged false; each state settles within seconds and the poll the check runs observes it.
Emulator: the check exceeded its 60-second budget without the sequence settling, so no merge verdict was produced — recorded behavior only, since the replay reports a timeout rather than a response. It is the emulator's: the check drives only CodeCommit API calls (create repository, commits, pull requests, MergePullRequestByThreeWay, DeleteBranch, GetPullRequest) and polls GetPullRequest for the merge state.
Why: a client waiting for a merge to be reflected (a pipeline gate, a webhook consumer, a poll loop) waits forever, and the merged/unmerged distinction is unobservable.
Fix: the MergePullRequestByThreeWay handler and the pull-request state it writes (mergeMetadata.isMerged/mergedBy and pullRequestStatus must be set when the merge lands, and the source-branch-delete close must settle too). Diagnose by driving the sequence by hand against a booted emulator and finding which call never returns or never changes state.
Traces: codecommit.three-way-merge-marks-merged-while-source-branch-delete-closes-unmerged.

=== Cause 8 of 8: the ListBranches-after-one-git-push pagination check never reaches a verdict ===
AWS: recorded behavior. ListBranches, followed to the end, lists exactly the branches a single git push created, each once, each readable at its own commit, and an unissued nextToken is refused with InvalidContinuationTokenException.
Emulator: the check exceeded its 60-second budget. It drives an HTTPS git clone/push against the announced cloneUrlHttp (retried in a bounded loop) before it ever calls ListBranches, so the stall is in the git transport the clone/push needs, not in ListBranches itself.
Why: branch pagination over a realistically sized branch set cannot be exercised at all, and the push that seeds it never completes.
Fix: whatever blocks the HTTPS git clone/push against the announced cloneUrlHttp (see the open transport issues named below); then this check's ListBranches pagination must be re-verified.
Traces: codecommit.list-branches-followed-to-the-end-lists-every-pushed-branch-once-at-its-commit. Related open issues that do NOT carry this check's replay key: 20261025T040000Z-codecommit-announced-clone-url-is-served-with-an-untrusted-certificate.md, 20261124T051640Z-codecommit-credential-helper-git-transport-the-announced-cloneurlhttp.md and 20261204T022059Z-codecommit-git-smart-http-push-to-the-announced.md all report faults on the same transport; if one of them is fixed first, re-replaying this check id is all that is needed to close cause 8.

## Evidence
Behavioral suite replay against the emulator built from this checkout (232/307 passed; codecommit 191/235, 44 failed; bootstrap_signal false).

- Cause 1: codecommit.batch-get-repositories-grant-naming-one-repository-denies-a-request-for-two — 'expected a refusal, but the call returned 2 repositories'; the check expects AccessDeniedException with 'User: <assumed-role session arn> is not authorized to perform: codecommit:BatchGetRepositories on resource: <other repository arn> because no identity-based policy allows the codecommit:BatchGetRepositories action'. codecommit.list-repositories-grant-scoped-to-repository-arn-denied — 'expected a refusal, but the call returned {repositories:[{repositoryName:..., repositoryId:...}], HTTPStatusCode: 200}'. codecommit.delete-comment-content-without-its-permission-denied — 'the call should have been refused, it answered {comment:{..., deleted: True}, HTTPStatusCode: 200}'.
- Cause 2: codecommit.git-clone-of-a-repository-outside-the-credential-policy-rejected and codecommit.git-push-with-a-pull-only-credential-rejected — both reached HTTP 403 and then failed at "the refusal's Content-Type is 'text/plain; charset=utf-8'"; the checks assert Content-Type 'text/xml' and then parse (AccessDeniedException, 'User: ... codecommit:GitPull|GitPush ...') out of the XML body.
- Cause 3: codecommit.git-push-deleting-the-default-branch-rejected — "the server's answer to deleting the default branch was []" with git stderr ' ! [remote rejected] trunk (the default branch cannot be deleted)'; expected the single relayed line "remote: error: refusing to delete the current default branch 'refs/heads/trunk'.".
- Cause 4: codecommit.git-push-of-a-forty-hex-branch-name-rejected — "push creating branch '<40 hex chars>' (40 hex characters) was accepted; stdout=''"; expected a non-zero push and the relayed line "remote: error: refusing to create funny ref 'refs/heads/<name>' remotely.", then GetBranch -> BranchDoesNotExistException.
- Cause 5: codecommit.deleted-branch-commits-stay-readable-by-full-commit-id (error) — botocore.errorfactory.CommitIdDoesNotExistException: 'An error occurred (CommitIdDoesNotExistException) when calling the GetCommit operation: Could not retrieve <40-hex commit id>' after the branch holding that commit was deleted.
- Cause 6: codecommit.approval-rule-template-branch-filter-attaches-only-to-matching-destinations — "the pull request into 'release/v1' carries rules [], expected exactly one from the template" (the template's DestinationReferences were refs/heads/main and refs/heads/release/*, and ListAssociatedApprovalRuleTemplatesForRepository did list the association).
- Cause 7: codecommit.three-way-merge-marks-merged-while-source-branch-delete-closes-unmerged — 'Check timed out after 60.0s'; the check uses only CodeCommit API calls.
- Cause 8: codecommit.list-branches-followed-to-the-end-lists-every-pushed-branch-once-at-its-commit — 'Check timed out after 60.0s'; the check requires git and pushes over the announced cloneUrlHttp before listing branches.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator, point botocore at it.
2. Cause 1: create two repositories; create an IAM role/user whose inline policy allows codecommit:BatchGetRepositories on repository A's ARN only; assume it and call batch_get_repositories([A]) (served) then batch_get_repositories([A, B]) — expect AccessDeniedException naming B's ARN, observe both repositories returned. Likewise call list_repositories with a grant naming a repository ARN (expect AccessDeniedException), and delete_comment_content as a principal granted GetComment but not codecommit:DeleteCommentContent (expect AccessDeniedException).
3. Cause 2: create an IAM user with a service-specific credential and a policy allowing codecommit:GitPull on repository A only; GET <cloneUrlHttp of B>/info/refs?service=git-upload-pack with that Basic login — expect HTTP 403, Content-Type text/xml and an XML AccessDeniedException body; observe text/plain. Repeat with ?service=git-receive-pack under a GitPull-only policy.
4. Cause 3: clone a repository whose default branch is 'trunk' and run `git push origin :trunk` — expect the single relayed line "remote: error: refusing to delete the current default branch 'refs/heads/trunk'.".
5. Cause 4: push `HEAD:refs/heads/<40 hexadecimal characters>` — expect a non-zero exit and the 'funny ref' relayed line; observe success.
6. Cause 5: create a branch with one commit, note the commit id, delete the branch, then get_commit(commitId=<that id>) — expect the commit; observe CommitIdDoesNotExistException.
7. Cause 6: create a template with DestinationReferences ['refs/heads/main','refs/heads/release/*'], associate it with a repository, open pull requests into main and release/v1 — expect one approval rule from the template on each (and none for 'releases'/'develop'); observe no rules.
8. Causes 7 and 8: re-run the two timed-out check ids directly and watch which call stalls.
9. Re-replay the 11 check ids in trace_ids; all must pass.
