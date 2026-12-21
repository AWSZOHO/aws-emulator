Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__iam.policy-scoped-to-one-project-name-refuses-update-of-another-rejected codebuild__iam.project-arn-policy-variable-grant-lets-the-build-upload-under-its-own-project-arn codebuild__iam.start-build-grant-scoped-to-one-project-denies-its-sibling-until-granted-rejected codebuild__iam.update-project-role-not-trusting-codebuild-rejected-and-keeps-role
Issue-Key: codebuild__iam.policy-scoped-to-one-project-name-refuses-update-of-another-rejected|_refusal#18|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {result!r}")
Issue-Key: codebuild__iam.project-arn-policy-variable-grant-lets-the-build-upload-under-its-own-project-arn|_wait_complete#27|AssertionError|raise AssertionError(
Issue-Key: codebuild__iam.start-build-grant-scoped-to-one-project-denies-its-sibling-until-granted-rejected|_refusal#17|AssertionError|raise AssertionError(f"expected StartBuild to be refused, it started {got['build']['id']!r}")
Issue-Key: codebuild__iam.update-project-role-not-trusting-codebuild-rejected-and-keeps-role|_refusal#14|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 083a48e06356866d50ffb75c8202cbaa7f700ff0

# CodeBuild ignores IAM authorization, accepts a service role that does not trust codebuild, and leaves started builds in QUEUED forever

> _Note: this issue was identified against the code base at commit `083a48e06356866d50ffb75c8202cbaa7f700ff0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateProject

## Description
Three net-new root causes in CodeBuild.

Cause 1 of 3: CodeBuild operations are served without evaluating the caller's identity policy, so a project-scoped grant does not scope anything.
AWS: a policy that allows codebuild:UpdateProject or codebuild:StartBuild only on one project ARN refuses the same action against a sibling project with HTTP 403 and error code AccessDeniedException, message of the form `User: <caller-arn> is not authorized to perform: codebuild:<Action> on resource: <project-arn> because no identity-based policy allows the codebuild:<Action> action` (fixed text as quoted; caller ARN, action and project ARN come from the request). Smithy (codebuild): UpdateProject/StartBuild model InvalidInputException, ResourceNotFoundException and AccountLimitExceededException but no authorization error, so the denial arrives as the service-common AccessDeniedException — recorded behavior only for the wording.
Emulator: both calls succeed. UpdateProject answers HTTP 200 with the mutated project (the description is actually changed) and StartBuild answers HTTP 200 with a new build id for the sibling project.
Why: project-scoped least privilege gives no isolation at all; one team's grant lets it rewrite and run every other project.
Fix: the authorization step of the codebuild UpdateProject and StartBuild handlers.
Traces: codebuild__iam.policy-scoped-to-one-project-name-refuses-update-of-another-rejected, codebuild__iam.start-build-grant-scoped-to-one-project-denies-its-sibling-until-granted-rejected.

Cause 2 of 3: UpdateProject accepts a serviceRole whose trust policy does not admit codebuild.amazonaws.com.
AWS: CodeBuild validates the service role's trust relationship on UpdateProject and refuses with HTTP 400 and error code InvalidInputException, message of the form `CodeBuild is not authorized to perform: sts:AssumeRole on <role-arn>` (fixed text as quoted; <role-arn> is the serviceRole from the request), leaving the project's previous serviceRole in place.
Emulator: the update is accepted — HTTP 200 with the project echoed back; the foreign role is stored as the project's serviceRole.
Why: a project is left configured with a role CodeBuild can never assume, and the failure that AWS reports at configuration time is deferred to every future build.
Fix: the request validation of the codebuild UpdateProject handler (resolve serviceRole in IAM and check its trust policy).
Traces: codebuild__iam.update-project-role-not-trusting-codebuild-rejected-and-keeps-role.

Cause 3 of 3: a started build never leaves QUEUED.
AWS: StartBuild moves the build through QUEUED -> PROVISIONING -> ... to a terminal buildStatus (SUCCEEDED/FAILED) and BatchGetBuilds reports the transition; a build with a project-ARN policy-variable grant completes and uploads its artifacts.
Emulator: BatchGetBuilds reports the build still in phase `QUEUED` for the whole wait window; the check exhausts its budget (`AssertionError: build still 'QUEUED' after -30 s`) and never observes a terminal status.
Why: anything that waits for a CodeBuild build to finish — CI glue, CDK/CFN custom resources, the console — hangs indefinitely against the emulator.
Fix: the build state machine behind the codebuild StartBuild/BatchGetBuilds handlers, which must advance a build out of QUEUED to a terminal buildStatus.
Traces: codebuild__iam.project-arn-policy-variable-grant-lets-the-build-upload-under-its-own-project-arn.

## Evidence
Cause 1 — expected HTTP 403 `AccessDeniedException`; actual `AssertionError: the call was expected to be refused but succeeded: {'project': {... 'description': 'other changed' ...}, 'ResponseMetadata': {'HTTPStatusCode': 200}}` and `AssertionError: expected StartBuild to be refused, it started '<project>:<build-uuid>'`.
Cause 2 — expected HTTP 400 `InvalidInputException` naming sts:AssumeRole on the role; actual HTTP 200 with the project returned and `serviceRole` replaced.
Cause 3 — expected a terminal buildStatus; actual the build stays in `QUEUED` until the wait budget is exhausted.
Project names, build ids and timestamps in those bodies are this run's values only.

## Steps to Reproduce
Cause 1: create two projects; create a role whose policy allows codebuild:UpdateProject / codebuild:StartBuild only on the first project's ARN; assume it and call the action against the second project — it succeeds.
Cause 2: call UpdateProject with serviceRole set to a role whose trust policy names a service other than codebuild.amazonaws.com — it succeeds.
Cause 3: call StartBuild on a NO_SOURCE project and poll BatchGetBuilds — the build never leaves QUEUED.
