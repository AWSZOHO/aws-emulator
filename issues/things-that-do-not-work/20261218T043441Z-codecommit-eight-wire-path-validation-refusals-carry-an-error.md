Issue-Source: trace-sweep-divergence
Issue-Trace: codecommit-fast-forward-target-branch-length-bound
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codecommit-fast-forward-target-branch-length-bound codecommit-approval-rule-template-create-length-edges codecommit-create-repository-name-and-description-length-edges codecommit-commit-entry-content-and-source-file-refused codecommit-create-commit-repository-and-branch-name-length-edges codecommit-put-file-path-conflicts-between-file-and-folder-refused codecommit-pull-request-create-missing-title-targets-or-source-refused codecommit-pull-request-title-and-description-length-edges codecommit-pull-request-status-update-missing-or-unknown-values-refused codecommit-pull-request-comment-repository-name-absent-refusals codecommit-pull-request-comment-without-pull-request-id-refused codecommit-pull-request-line-comment-version-path-and-name-refusals
Issue-Shape-Id: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Key: codecommit|MergeBranchesByFastForward|4xx->4xx|$.__type
Issue-Key: codecommit|MergeBranchesByFastForward|4xx->4xx|$.message
Issue-Key: codecommit|CreateApprovalRuleTemplate|4xx->4xx|$.message
Issue-Key: codecommit|CreateRepository|4xx->4xx|$.message
Issue-Key: codecommit|CreateCommit|4xx->4xx|$.message
Issue-Key: codecommit|PutFile|4xx->4xx|$.message
Issue-Key: codecommit|CreatePullRequest|4xx->4xx|$.message
Issue-Key: codecommit|UpdatePullRequestStatus|4xx->4xx|$.message
Issue-Key: codecommit|PostCommentForPullRequest|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Commit: 889e0823b1614be8147bbf8bf4712c835182aed2

# Eight wire-path validation refusals carry an error class or message that is not AWS's

> _Note: this issue was identified against the code base at commit `889e0823b1614be8147bbf8bf4712c835182aed2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
MergeBranchesByFastForward

## Description
EIGHT net-new root causes, one per refusal class. In cause 1 the emulator returns the WRONG error code (a generic framework ValidationException instead of the modeled CodeCommit exception); in causes 2-8 the HTTP status (400) and the error code match AWS and only the MESSAGE diverges. For each cause the quoted AWS text is the requirement: its fixed sentences exactly, with <...> parts taken from the request or from the emulator's own state - never from one recording. A fixer must close ALL EIGHT.

=== Cause 1 of 8: MergeBranchesByFastForward, targetBranch longer than 100 characters ===
AWS: Smithy BranchName @length min 1 max 256 and MergeBranchesByFastForward.targetBranch targets BranchName; the operation models InvalidBranchNameException (client, httpError 400 [defaulted]). CodeCommit itself caps a branch name at 100 characters, below the modeled 256, and the recorded response for a 257-character targetBranch is HTTP 400 with __type 'InvalidBranchNameException' and message 'Branch name cannot exceed 100 characters.' (entirely fixed text; 100 is the service limit).
Emulator: HTTP 400 but __type 'ValidationException' with the generic Smithy constraint message "1 validation error detected: Value '<the submitted branch name>' at 'targetBranch' failed to satisfy constraint: Member must have length less than or equal to 256" - the framework's generic constraint reporter, not a CodeCommit error at all.
Why: the error CODE is the contract a client switches on. A caller catching InvalidBranchNameException sees an unmodeled ValidationException instead and takes its generic/unknown-error path, and the stated bound is 256 rather than the 100 CodeCommit actually enforces, so a client that trims to 256 is refused again.
Fix: the targetBranch validation in the MergeBranchesByFastForward handler must enforce the 100-character service limit and raise the modeled InvalidBranchNameException with AWS's sentence, instead of letting the generic input-constraint validator answer.
Traces: codecommit-fast-forward-target-branch-length-bound#task#5.

=== Cause 2 of 8: CreateApprovalRuleTemplate, approvalRuleTemplateContent over the 3000-character ceiling ===
AWS: Smithy ApprovalRuleTemplateContent @length min 1 max 3000; CreateApprovalRuleTemplate models InvalidApprovalRuleTemplateContentException (client, 400). Recorded response for well-formed JSON past the ceiling: message 'The content for the approval rule template exceeds the maximum allowed. Maximum allowed characters: 3000.' (all fixed text; 3000 is the modeled maximum).
Emulator: the same status and code with 'The JSON in the approval rule template is not valid. Review the JSON and make sure it is valid, and then try again.' - the malformed-JSON message, although the content parses.
Why: the caller is told its template JSON is syntactically broken when it is merely too long, so it re-serializes or reports a syntax fault instead of trimming the approval pool; the two refusal classes become indistinguishable.
Fix: the content-length check in the CreateApprovalRuleTemplate handler's validation must emit the over-length message instead of falling through to the JSON-parse message. (The open issue 20261216T212543Z-codecommit-10-validation-refusals-carry-an-error-message.md describes the same fall-through for CreatePullRequestApprovalRule, a different operation, and carries no wire replay key for this one.)
Traces: codecommit-approval-rule-template-create-length-edges#task#2.

=== Cause 3 of 8: CreateRepository, repositoryDescription over the 1000-character ceiling ===
AWS: Smithy RepositoryDescription @length min 0 max 1000; CreateRepository models InvalidRepositoryDescriptionException (client, 400). Recorded message: 'The repository description cannot exceed 1000 characters.' (all fixed text; 1000 is the modeled maximum).
Emulator: 'The specified repository description is not valid.'
Why: the limit is stated nowhere in the emulator's refusal, so a caller cannot truncate to a legal length from the message alone; a provisioning client that matches AWS's sentence fails.
Fix: the description-length refusal in the CreateRepository handler's validation. (The same wording defect on UpdateRepositoryDescription is covered behaviorally by 20261216T212543Z-codecommit-10-validation-refusals-carry-an-error-message.md; CreateRepository is a separate handler with no replay key in that issue.)
Traces: codecommit-create-repository-name-and-description-length-edges#task#1 (cluster also covers #task#2).

=== Cause 4 of 8: CreateCommit, a putFiles entry carrying both fileContent and sourceFile ===
AWS: CreateCommit models FileContentAndSourceFileSpecifiedException (client, 400). Recorded message: 'The file cannot be added because two different values were specified as the content of the file. Either provide a string for the file content, or provide one file name and path to the file that contains the content you want to add. Path: <filePath>' - fixed text plus <filePath>, the conflicting entry's path from the request.
Emulator: 'both file content and a source file were specified for <filePath>' - a lower-case sentence of its own invention.
Why: AWS's message states the remedy (pick one of the two forms); the emulator's states only the symptom, and any client matching the documented sentence or parsing the 'Path: ' suffix gets nothing.
Fix: the FileContentAndSourceFileSpecifiedException message template in the CreateCommit handler's putFiles validation.
Traces: codecommit-commit-entry-content-and-source-file-refused#task#3 (cluster also covers codecommit-create-commit-repository-and-branch-name-length-edges#task#4 and #task#5).

=== Cause 5 of 8: PutFile, a filePath whose file name is an existing directory ===
AWS: PutFile models FileNameConflictsWithDirectoryNameException (client, 400). Recorded message: 'Cannot add the file. The file name has the same name as a directory in this repository. Either provide a different name for the file, or save the file in a directory that does not match the file name. Conflicting file name: <fileName>' - fixed text plus <fileName>, the colliding path component from the request.
Emulator: 'the file name <fileName> is the name of a directory in this repository'.
Why: the message is the caller's only guidance on which component collided and what to do about it; a client matching AWS's sentence or extracting the conflicting name after 'Conflicting file name: ' gets neither.
Fix: the FileNameConflictsWithDirectoryNameException message template in the PutFile handler's path validation. (20261216T212543Z-codecommit-10-validation-refusals-carry-an-error-message.md covers the opposite conflict - a path running THROUGH an existing file - behaviorally, and holds no wire key for this one.)
Traces: codecommit-put-file-path-conflicts-between-file-and-folder-refused#task#3 (cluster also covers #task#4).

=== Cause 6 of 8: CreatePullRequest, an empty title ===
AWS: Smithy CreatePullRequest.title is @required, targets Title @length min 0 max 150; the operation models TitleRequiredException (client, 400). Recorded message for an empty-string title: 'A pull request title is required. The title cannot be empty.' (two fixed sentences).
Emulator: only the first sentence, 'A pull request title is required.' - dropping the clause that says an empty string, not just an absent member, is the fault.
Why: a caller that did send the member cannot tell from the emulator's message why it was refused, and clients asserting on AWS's full sentence fail on the pull-request creation path.
Fix: the title-required refusal in the CreatePullRequest handler's validation.
Traces: codecommit-pull-request-create-missing-title-targets-or-source-refused#task#5 (cluster also covers #task#6, #task#7 and codecommit-pull-request-title-and-description-length-edges#task#5, #task#6).

=== Cause 7 of 8: UpdatePullRequestStatus, a pullRequestStatus outside the enum ===
AWS: Smithy PullRequestStatusEnum; UpdatePullRequestStatus models InvalidPullRequestStatusException (client, 400). Recorded message: 'The pull request change type is not valid. The only valid values are Open and Closed.' (entirely fixed text, naming the values in AWS's capitalization).
Emulator: 'The pull request status is not valid. The only valid values are OPEN and CLOSED.' - different leading noun phrase and the wrong casing for the enumerated values.
Why: the message is where a caller learns the acceptable values; a client that echoes or parses them submits 'OPEN'/'CLOSED' spellings taken from the emulator's own text. Related casing divergence in the event payload is noted in 20261216T202848Z-codecommit-events-sqs-pull-request-events-carry-pullrequeststatus.md, which carries no wire replay key for this refusal.
Fix: the InvalidPullRequestStatusException message template in the UpdatePullRequestStatus handler's validation.
Traces: codecommit-pull-request-status-update-missing-or-unknown-values-refused#task#6 (cluster also covers #task#7 and #task#8).

=== Cause 8 of 8: PostCommentForPullRequest, an empty repositoryName ===
AWS: Smithy RepositoryName @length min 1 max 100; PostCommentForPullRequest models RepositoryNameRequiredException (client, 400). CodeCommit words the EMPTY-STRING case distinctly: 'A repository name is required, but the string is empty. Repository names can be any valid combination of letters, numbers, periods, underscores, and dashes between 1 and 100 characters in length. Names are case sensitive. For more information, see Limits in the AWS CodeCommit User Guide.' (entirely fixed text).
Emulator: the generic character-set sentence 'The repository name is not valid. Repository names can be any valid combination of ...' - the message AWS reserves for a name that breaks the pattern.
Why: empty-and-required and illegal-characters are reported identically, so a caller cannot tell that it simply omitted a value; AWS distinguishes the two.
Fix: the repositoryName validation in the PostCommentForPullRequest handler must branch on the empty string and emit the required-but-empty sentence.
Traces: codecommit-pull-request-comment-repository-name-absent-refusals#task#7 (cluster also covers codecommit-pull-request-comment-without-pull-request-id-refused#task#6 and codecommit-pull-request-line-comment-version-path-and-name-refusals#task#11).

## Evidence
Wire corpus replay 'simparity-wire-aws-v1' against the emulator built from this checkout (emulator_up true, bootstrap_signal false, 1216 steps, 1141 passed, 75 mismatched, score 93.8%). Every cause is verdict 'mismatch' with expected_status 400 and actual_status 400.

1. MergeBranchesByFastForward - codecommit-fast-forward-target-branch-length-bound#task#5. expected $.__type 'InvalidBranchNameException', $.message 'Branch name cannot exceed 100 characters.'; actual $.__type 'ValidationException', $.message "1 validation error detected: Value 'release/xxx...' at 'targetBranch' failed to satisfy constraint: Member must have length less than or equal to 256".
2. CreateApprovalRuleTemplate - codecommit-approval-rule-template-create-length-edges#task#2. expected $.message 'The content for the approval rule template exceeds the maximum allowed. Maximum allowed characters: 3000.'; actual 'The JSON in the approval rule template is not valid. Review the JSON and make sure it is valid, and then try again.'
3. CreateRepository - codecommit-create-repository-name-and-description-length-edges#task#1 (+#task#2). expected $.message 'The repository description cannot exceed 1000 characters.'; actual 'The specified repository description is not valid.'
4. CreateCommit - codecommit-commit-entry-content-and-source-file-refused#task#3 (+ codecommit-create-commit-repository-and-branch-name-length-edges#task#4, #task#5). expected $.message 'The file cannot be added because two different values were specified as the content of the file. Either provide a string for the file content, or provide one file name and path to the file that contains the content you want to add. Path: mirror/source-copy.txt'; actual 'both file content and a source file were specified for mirror/source-copy.txt' (the path is the request's value, not part of the template).
5. PutFile - codecommit-put-file-path-conflicts-between-file-and-folder-refused#task#3 (+#task#4). expected $.message 'Cannot add the file. The file name has the same name as a directory in this repository. Either provide a different name for the file, or save the file in a directory that does not match the file name. Conflicting file name: config'; actual 'the file name config is the name of a directory in this repository' ('config' is the request's path component).
6. CreatePullRequest - codecommit-pull-request-create-missing-title-targets-or-source-refused#task#5 (+#task#6, #task#7, codecommit-pull-request-title-and-description-length-edges#task#5, #task#6). expected $.message 'A pull request title is required. The title cannot be empty.'; actual 'A pull request title is required.'
7. UpdatePullRequestStatus - codecommit-pull-request-status-update-missing-or-unknown-values-refused#task#6 (+#task#7, #task#8). expected $.message 'The pull request change type is not valid. The only valid values are Open and Closed.'; actual 'The pull request status is not valid. The only valid values are OPEN and CLOSED.'
8. PostCommentForPullRequest - codecommit-pull-request-comment-repository-name-absent-refusals#task#7 (+ codecommit-pull-request-comment-without-pull-request-id-refused#task#6, codecommit-pull-request-line-comment-version-path-and-name-refusals#task#11). expected $.message 'A repository name is required, but the string is empty. Repository names can be any valid combination of letters, numbers, periods, underscores, and dashes between 1 and 100 characters in length. Names are case sensitive. For more information, see Limits in the AWS CodeCommit User Guide.'; actual 'The repository name is not valid. Repository names can be any valid combination of ... (same tail)'.

Model consulted: services/service-com-amazonaws-codecommit-codecommit-20150413/smithy-model/com-amazonaws-codecommit-codecommit-20150413.json - MergeBranchesByFastForward.targetBranch -> BranchName @length 1..256, errors include InvalidBranchNameException (client, 400 [defaulted]); ApprovalRuleTemplateContent @length 1..3000 with InvalidApprovalRuleTemplateContentException; RepositoryDescription @length 0..1000 with InvalidRepositoryDescriptionException; CreateCommit errors include FileContentAndSourceFileSpecifiedException; PutFile errors include FileNameConflictsWithDirectoryNameException; CreatePullRequest.title @required, Title @length 0..150, errors include TitleRequiredException; UpdatePullRequestStatus.pullRequestStatus -> PullRequestStatusEnum with InvalidPullRequestStatusException; PostCommentForPullRequest errors include RepositoryNameRequiredException.

## Steps to Reproduce
1. git clone the repo, build and boot the emulator from this checkout; point an AWS client at its data listener.
2. Seed a repository, a commit and an open pull request as the fixtures do, then drive one call per cause and compare the (status, __type, message) triple with Evidence:
   - merge_branches_by_fast_forward(targetBranch=<257 characters>) (cause 1);
   - create_approval_rule_template with >3000 characters of VALID rule JSON (cause 2);
   - create_repository(repositoryDescription=<1001 characters>) (cause 3);
   - create_commit with a putFiles entry carrying both fileContent and sourceFile for the same path (cause 4);
   - put_file(filePath='config') where 'config' is an existing DIRECTORY (cause 5);
   - create_pull_request(title='') (cause 6);
   - update_pull_request_status(pullRequestStatus='<off-enum value>') (cause 7);
   - post_comment_for_pull_request(repositoryName='') (cause 8).
3. Re-replay codecommit-fast-forward-target-branch-length-bound#task#5 and every fixture#step in trace_ids; all must pass.
