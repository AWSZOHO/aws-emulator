Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild.report-group-delete-with-reports-flag-removes-build-report codebuild.report-group-delete-without-reports-flag-rejected-while-report-held codebuild.start-build-secondary-artifact-bucket-owner-access-outside-enum-rejected
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild.report-group-delete-with-reports-flag-removes-build-report|_wait_build#14|AssertionError|assert time.monotonic() < deadline, f"build still {build['buildStatus']!r} at the deadline"
Issue-Key: codebuild.report-group-delete-without-reports-flag-rejected-while-report-held|_wait_build#14|AssertionError|assert time.monotonic() < deadline, f"build still {build['buildStatus']!r} at the deadline"
Issue-Key: codebuild.start-build-secondary-artifact-bucket-owner-access-outside-enum-rejected|_wait_terminal#31|AssertionError|raise AssertionError(f"build stayed {build['buildStatus']!r} past its wait")
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Commit: 8f3804f31e15ef1836c7b81f002e63b12fec4026

# CodeBuild: builds that mint a buildspec-declared report or carry a secondaryArtifactsOverride still never leave IN_PROGRESS on the assembled emulator (reopens 20261217T090000Z)

> _Note: this issue was identified against the code base at commit `8f3804f31e15ef1836c7b81f002e63b12fec4026`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetBuilds

## Description
This reopens the resolved issue 20261217T090000Z-codebuild-some-builds-never-leave-in-progress-on-the-assembled-emulator.md: that issue carried exactly these three replay keys, it has moved to issues/things-that-now-work/, and all three checks still fail on the SAME assertions at the same frames (_wait_build / _wait_terminal). Its fix did not settle these builds. It is also the same family as the open issue 20261221T171738Z-codebuild-builds-started-on-the-assembled-emulator-never.md, which explicitly states it does NOT carry these three keys; these three are re-replayed only from this issue's trace_ids.

Cause 1 of 1: a build minted by StartBuild on the ASSEMBLED emulator never reaches a terminal buildStatus — BatchGetBuilds keeps reporting IN_PROGRESS until the check's poll budget is exhausted — so nothing a finished build produces (the report its buildspec's `reports:` section declares, its test cases, its secondary artifact upload) is ever observable. Failing checks: codebuild.report-group-delete-with-reports-flag-removes-build-report, codebuild.report-group-delete-without-reports-flag-rejected-while-report-held, codebuild.start-build-secondary-artifact-bucket-owner-access-outside-enum-rejected.

AWS: Smithy: Build.buildStatus targets com.amazonaws.codebuild#StatusType with values SUCCEEDED, FAILED, FAULT, TIMED_OUT, IN_PROGRESS, STOPPED. A build is a terminal-state resource: it leaves QUEUED, runs its phases and settles on one of SUCCEEDED/FAILED/FAULT/TIMED_OUT/STOPPED, at which point buildComplete is true, every BuildPhase carries an end time, reportArns names the reports the buildspec's `reports:` section minted against the named report group, and the artifacts (including each secondaryArtifactsOverride entry) have been uploaded. A build left unqualified in QUEUED is bounded by queuedTimeoutInMinutes and settles as TIMED_OUT rather than remaining IN_PROGRESS for ever.

Emulator: BatchGetBuilds returns buildStatus 'IN_PROGRESS' indefinitely for all three builds. Replay output:
- report-group-delete-with-reports-flag-removes-build-report: AssertionError: build still 'IN_PROGRESS' at the deadline (check_codebuild_report_group_delete_with_reports_flag_removes_build_report.py:124, _wait_build).
- report-group-delete-without-reports-flag-rejected-while-report-held: AssertionError: build still 'IN_PROGRESS' at the deadline (same frame, line 123).
- start-build-secondary-artifact-bucket-owner-access-outside-enum-rejected: AssertionError: build stayed 'IN_PROGRESS' past its wait (check_..._outside_enum_rejected.py:88, _wait_terminal) — the refusal this check asserts first is served correctly; it is the build started afterwards that never settles.
No report is minted for the declared report group, so ListReportsForReportGroup, DescribeTestCases and DeleteReportGroup with/without deleteReports cannot be exercised at all, and the secondary artifact is never uploaded. (Build ids, host and port in those messages are per-run values, not requirements; the requirement is that the build settles.)

Why: every client that starts a build and polls BatchGetBuilds — the AWS CLI's `codebuild start-build` plus a wait loop, CI drivers, Step Functions' .sync integration, CodePipeline's build stage — blocks for ever and times out. A report group's whole lifecycle becomes untestable against the emulator because the build that would populate it never completes, and a build can never even end as TIMED_OUT since the queued-timeout deadline never settles it.

Fix: the build-run state machine of the CodeBuild service — the code that claims a queued build, performs its phases and RECORDS the outcome — not the readers. A phase step that reaches a sibling service mounted beside CodeBuild in the assembled emulator (S3 for source/cache/artifact upload, IAM for the role checks, CloudWatch Logs for log delivery, EventBridge for state-change publication) and never answers must still record an outcome (settle the build FAILED/FAULT) instead of returning the run claim and leaving the record at IN_PROGRESS; the queued-timeout deadline must settle a build that is still queued.

Traces: the three failing check ids in trace_ids. Code pointers carried by the reopened issue: services/service-com-amazonaws-codebuild-codebuild-20161006/src/state/build_run.rs (settle_due_builds), src/state/build_queue.rs (release_claimed_run).

## Evidence
Expected (AWS): after StartBuild, BatchGetBuilds eventually reports a terminal buildStatus from StatusType (SUCCEEDED | FAILED | FAULT | TIMED_OUT | STOPPED) with buildComplete=true; a build whose buildspec declares a `reports:` section has minted a report against that group (reportArns non-empty), and a build started with secondaryArtifactsOverride has uploaded that artifact.
Actual (emulator): buildStatus remains 'IN_PROGRESS' for the entire poll budget in all three checks — "build still 'IN_PROGRESS' at the deadline" (both report-group-delete checks) and "build stayed 'IN_PROGRESS' past its wait" (the secondary-artifact check). No report, test case or secondary artifact is ever produced.
This is the identical symptom and identical assertion frames as the already-resolved issue 20261217T090000Z-codebuild-some-builds-never-leave-in-progress-on-the-assembled-emulator.md, whose Issue-Key list names exactly these three checks.

## Steps to Reproduce
1. Against the ASSEMBLED emulator (core/router, with S3, IAM, CloudWatch Logs and EventBridge mounted beside CodeBuild), create a service role trusting codebuild.amazonaws.com (for the report checks, scoped to codebuild:CreateReport/UpdateReport/BatchPutTestCases on the report group's ARN).
2. CreateReportGroup (type TEST, export NO_EXPORT).
3. CreateProject with source type NO_SOURCE whose buildspec writes a JUnit XML file and declares a `reports:` section naming that report group — or, for the third check, a project with S3 artifacts.
4. StartBuild (for the third check, after asserting the refusal of an out-of-enum secondaryArtifactsOverride bucketOwnerAccess, start a build carrying a valid secondaryArtifactsOverride).
5. Poll BatchGetBuilds. Observed: buildStatus stays IN_PROGRESS until the poll budget runs out; expected a terminal StatusType value with buildComplete=true (and, for the report checks, reportArns naming the minted report).
