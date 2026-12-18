Issue-Source: trace-sweep-divergence
Issue-Trace: codecommit-branch-create-name-length-limits
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codecommit-branch-create-name-length-limits codecommit-branch-delete-name-length-limits codecommit-delete-file-repository-and-branch-name-length-edges codecommit-delete-repository-name-length-edge codecommit-approval-template-association-name-length-edge codecommit-approval-rule-template-disassociate-length-edges codecommit-compared-commit-comment-malformed-repository-name-refusals codecommit-compared-commit-comment-without-repository-name
Issue-Shape-Id: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Key: codecommit|CreateBranch|4xx->4xx|$.message
Issue-Key: codecommit|DeleteBranch|4xx->4xx|$.message
Issue-Key: codecommit|DeleteFile|4xx->4xx|$.message
Issue-Key: codecommit|DeleteRepository|4xx->4xx|$.message
Issue-Key: codecommit|AssociateApprovalRuleTemplateWithRepository|4xx->4xx|$.message
Issue-Key: codecommit|DisassociateApprovalRuleTemplateFromRepository|4xx->4xx|$.message
Issue-Key: codecommit|PostCommentForComparedCommit|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Commit: 889e0823b1614be8147bbf8bf4712c835182aed2

# Write operations refuse an over-length repositoryName with the character-set message (7 causes)

> _Note: this issue was identified against the code base at commit `889e0823b1614be8147bbf8bf4712c835182aed2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBranch

## Description
SEVEN net-new root causes, one per mutating operation. CodeCommit distinguishes TWO InvalidRepositoryNameException refusal classes - a name that breaks the character-set/pattern rule, and a name that is merely too long - and gives each its own leading sentence. On all seven write paths below the emulator returns the correct HTTP status (400) and the correct error code but emits the CHARACTER-SET sentence where AWS emits the OVER-LENGTH one. A fixer must close ALL SEVEN.

Shared AWS requirement: Smithy RepositoryName @length min 1 max 100, pattern ^[\w\.-]+$; every operation below models InvalidRepositoryNameException (client, httpError 400 [defaulted]). For a repositoryName that satisfies the pattern but exceeds 100 characters the recorded AWS response is HTTP 400, __type 'InvalidRepositoryNameException', message 'The repository name exceeds the maximum number of allowed characters. Repository names can be any valid combination of letters, numbers, periods, underscores, and dashes between 1 and 100 characters in length. Names are case sensitive. For more information, see Limits in the AWS CodeCommit User Guide.' - entirely fixed text (1 and 100 are the modeled bounds); no request or state value appears in it.

Shared emulator behavior: HTTP 400 and the modeled code are right; the message's leading sentence is 'The repository name is not valid.' - AWS's wording for the pattern violation - with the remainder identical.

Shared why: the leading sentence is the only signal separating the two refusal classes, so a caller provisioning repositories is told its name contains illegal characters when it is only too long and cannot choose between stripping characters and truncating; clients that branch on AWS's documented sentence mis-handle every one of these write paths.

Shared fix: the repositoryName validator reached by these handlers must emit the over-length sentence when the only broken rule is @length max 100, keeping the character-set sentence for a pattern violation. If one formatter backs them all, one correction closes all seven - but each fixture/step must still be re-replayed.

=== Cause 1 of 7: CreateBranch ===
AWS: as above, for CreateBranch.
Emulator: character-set sentence instead of the over-length sentence.
Why / Fix: as above, in the CreateBranch handler's input validation. (The open issue 20261022T171422Z-codecommit-events-sqs-codecommit-createbranch-is-a-501-stub-and-no.md calls CreateBranch a 501 stub; on this replay it answers 400 with the modeled code, so the surviving defect is the message, and that issue carries no wire replay key for it.)
Traces: codecommit-branch-create-name-length-limits#task#3 (cluster also covers #task#4).

=== Cause 2 of 7: DeleteBranch ===
AWS: as above, for DeleteBranch.
Emulator: character-set sentence.
Why / Fix: as above, in the DeleteBranch handler's input validation.
Traces: codecommit-branch-delete-name-length-limits#task#4 (cluster also covers #task#5).

=== Cause 3 of 7: DeleteFile ===
AWS: as above, for DeleteFile.
Emulator: character-set sentence.
Why / Fix: as above, in the DeleteFile handler's input validation.
Traces: codecommit-delete-file-repository-and-branch-name-length-edges#task#4 (cluster also covers #task#5).

=== Cause 4 of 7: DeleteRepository ===
AWS: as above, for DeleteRepository.
Emulator: character-set sentence.
Why / Fix: as above, in the DeleteRepository handler's input validation.
Traces: codecommit-delete-repository-name-length-edge#task#3.

=== Cause 5 of 7: AssociateApprovalRuleTemplateWithRepository ===
AWS: as above, for AssociateApprovalRuleTemplateWithRepository.
Emulator: character-set sentence.
Why / Fix: as above, in the AssociateApprovalRuleTemplateWithRepository handler's input validation.
Traces: codecommit-approval-template-association-name-length-edge#task#4.

=== Cause 6 of 7: DisassociateApprovalRuleTemplateFromRepository ===
AWS: as above, for DisassociateApprovalRuleTemplateFromRepository.
Emulator: character-set sentence.
Why / Fix: as above, in the DisassociateApprovalRuleTemplateFromRepository handler's input validation.
Traces: codecommit-approval-rule-template-disassociate-length-edges#task#5.

=== Cause 7 of 7: PostCommentForComparedCommit ===
AWS: as above, for PostCommentForComparedCommit.
Emulator: character-set sentence.
Why / Fix: as above, in the PostCommentForComparedCommit handler's input validation.
Traces: codecommit-compared-commit-comment-malformed-repository-name-refusals#task#6 (cluster also covers codecommit-compared-commit-comment-without-repository-name#task#4).

Not covered by any open issue: 20261216T212543Z-codecommit-10-validation-refusals-carry-an-error-message.md names this message split only for UpdateRepositoryName and holds no wire replay key for any operation here.

## Evidence
Wire corpus replay 'simparity-wire-aws-v1' against the emulator built from this checkout (emulator_up true, bootstrap_signal false, 1216 steps, 1141 passed, 75 mismatched, score 93.8%). Every cause is verdict 'mismatch' with expected_status 400 and actual_status 400; the single diverging key is $.message.

expected $.message (all seven causes): 'The repository name exceeds the maximum number of allowed characters. Repository names can be any valid combination of letters, numbers, periods, underscores, and dashes between 1 and 100 characters in length. Names are case sensitive. For more information, see Limits in the AWS CodeCommit User Guide.'
actual   $.message (all seven causes): 'The repository name is not valid. Repository names can be any valid combination of letters, numbers, periods, underscores, and dashes between 1 and 100 characters in length. Names are case sensitive. For more information, see Limits in the AWS CodeCommit User Guide.'

1. CreateBranch - codecommit-branch-create-name-length-limits#task#3 (+#task#4)
2. DeleteBranch - codecommit-branch-delete-name-length-limits#task#4 (+#task#5)
3. DeleteFile - codecommit-delete-file-repository-and-branch-name-length-edges#task#4 (+#task#5)
4. DeleteRepository - codecommit-delete-repository-name-length-edge#task#3
5. AssociateApprovalRuleTemplateWithRepository - codecommit-approval-template-association-name-length-edge#task#4
6. DisassociateApprovalRuleTemplateFromRepository - codecommit-approval-rule-template-disassociate-length-edges#task#5
7. PostCommentForComparedCommit - codecommit-compared-commit-comment-malformed-repository-name-refusals#task#6 (+ codecommit-compared-commit-comment-without-repository-name#task#4)

Model consulted: services/service-com-amazonaws-codecommit-codecommit-20150413/smithy-model/com-amazonaws-codecommit-codecommit-20150413.json - RepositoryName @length min 1 max 100, pattern ^[\w\.-]+$; each of the seven operations lists InvalidRepositoryNameException (errorKind client, httpError 400 [defaulted]).

## Steps to Reproduce
1. git clone the repo, build and boot the emulator from this checkout.
2. Point an AWS client at the emulator's data listener.
3. Call each of create_branch, delete_branch, delete_file, delete_repository, associate_approval_rule_template_with_repository, disassociate_approval_rule_template_from_repository and post_comment_for_compared_commit with repositoryName = 101 legal characters (e.g. 'a' * 101) and otherwise valid arguments.
4. Each answers HTTP 400 with __type 'InvalidRepositoryNameException'; compare $.message with the expected text in Evidence - the emulator's begins 'The repository name is not valid.' instead of 'The repository name exceeds the maximum number of allowed characters.'
5. Re-replay codecommit-branch-create-name-length-limits#task#3 and every fixture#step in trace_ids; all must pass.
