Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild.build-inherits-defaulted-queued-timeout-unless-overridden codebuild.code-coverage-page-size-bounds codebuild.report-group-coverage-trend-of-a-test-group-reads-empty-beside-its-test-trend codebuild.report-group-trend-without-num-of-reports-spans-every-report-and-one-keeps-the-newest codebuild.s3-artifacts-without-namespace-or-packaging-land-unzipped-at-one-shared-key codebuild.start-build-variable-override-reaches-build-while-project-keeps-none
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild.build-inherits-defaulted-queued-timeout-unless-overridden|_builds_done#18|AssertionError|raise AssertionError(f"builds not terminal within {budget_s:.0f}s: {states!r}")
Issue-Key: codebuild.code-coverage-page-size-bounds|_finished#16|AssertionError|raise AssertionError(f"build still {build['buildStatus']!r} at the deadline")
Issue-Key: codebuild.report-group-coverage-trend-of-a-test-group-reads-empty-beside-its-test-trend|_finish#10|AssertionError|assert time.monotonic() < deadline, (
Issue-Key: codebuild.report-group-trend-without-num-of-reports-spans-every-report-and-one-keeps-the-newest|_finish#10|AssertionError|assert time.monotonic() < deadline, (
Issue-Key: codebuild.s3-artifacts-without-namespace-or-packaging-land-unzipped-at-one-shared-key|_finish#13|AssertionError|assert time.monotonic() < deadline, (
Issue-Key: codebuild.start-build-variable-override-reaches-build-while-project-keeps-none|_builds_done#19|AssertionError|raise AssertionError(f"builds not terminal within {budget_s:.0f}s: {states!r}")
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Commit: 33253e9fb94adab2ac5b4a3be716e56a82e92588

# CodeBuild: builds started on the assembled emulator never reach a terminal buildStatus — six further checks hang at currentPhase QUEUED / IN_PROGRESS, so no artifact, report, coverage or exported variable is ever readable

> _Note: this issue was identified against the code base at commit `33253e9fb94adab2ac5b4a3be716e56a82e92588`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetBuilds

## Description
Cause 1 of 1: a build minted by StartBuild on the assembled emulator never settles — it is reported IN_PROGRESS (and, where the check reads it, with currentPhase still 'QUEUED') until the check's poll budget is exhausted — so every assertion that depends on a finished build (coverage pages, report trends, S3 artifact layout, exported environment variables, queuedTimeout behaviour) is unreachable.

RELATED, NOT COVERED: the open issue 20261217T090000Z-codebuild-some-builds-never-leave-in-progress-on-the-assembled-emulator.md describes the same family of symptom, but it carries only three replay keys (report-group-delete-with-reports-flag-removes-build-report, report-group-delete-without-reports-flag-rejected-while-report-held, start-build-secondary-artifact-bucket-owner-access-outside-enum-rejected). The six checks listed below are NOT on that issue's key list and so are not re-replayed by closing it; they are filed here so a fixer confirms them too. If the two are closed by one change, close this issue against this trace_ids list.

AWS: Smithy: Build.buildStatus targets com.amazonaws.codebuild#StatusType with values SUCCEEDED, FAILED, FAULT, TIMED_OUT, IN_PROGRESS, STOPPED. A build is a terminal-state resource: whatever its buildspec declares, it leaves QUEUED, runs its phases and settles on SUCCEEDED/FAILED/FAULT/TIMED_OUT/STOPPED, at which point buildComplete is true, phases carry end times, artifacts.location names the uploaded artifact, reportArns names the reports the buildspec's reports: section minted, and exportedEnvironmentVariables carries the buildspec's exported-variables. The unqualified QUEUED phase is bounded by queuedTimeoutInMinutes (project default 480, overridable per build by queuedTimeoutInMinutesOverride), after which AWS settles the build rather than leaving it queued for ever.

Emulator: BatchGetBuilds returns buildStatus 'IN_PROGRESS' indefinitely for these builds; where the check reads currentPhase it is still 'QUEUED'. Replay output:
- build-inherits-defaulted-queued-timeout-unless-overridden: AssertionError: builds not terminal within -60s: {'sim2real-cbqto-...:8c6fab2a-...': 'IN_PROGRESS', 'sim2real-cbqto-...:8c792691-...': 'IN_PROGRESS'} (both the inheriting and the overriding build).
- code-coverage-page-size-bounds: AssertionError: build still 'IN_PROGRESS' at the deadline.
- report-group-coverage-trend-of-a-test-group-reads-empty-beside-its-test-trend: AssertionError: build still IN_PROGRESS at phase 'QUEUED' when the budget ran out.
- report-group-trend-without-num-of-reports-spans-every-report-and-one-keeps-the-newest: same assertion, phase 'QUEUED'.
- s3-artifacts-without-namespace-or-packaging-land-unzipped-at-one-shared-key: same assertion, phase 'QUEUED'.
- start-build-variable-override-reaches-build-while-project-keeps-none: AssertionError: builds not terminal within -60s: both builds 'IN_PROGRESS'.
(The ids and the host/port in those messages are per-run values, not requirements; the requirement is that the build settles.)

Why: a client that starts a build and polls BatchGetBuilds — which is every CI driver, the AWS CLI's `codebuild start-build` + wait loops, Step Functions' .sync integration and CodePipeline's build stage — blocks for ever and times out. Nothing a finished build produces is observable: DescribeCodeCoverages returns no coverage to page, GetReportGroupTrend has no reports to span, the S3 artifact is never uploaded to its key, and exportedEnvironmentVariables never carries the StartBuild environmentVariablesOverride. A build also never honours queuedTimeoutInMinutes, so it cannot even end as TIMED_OUT.

Fix: the build-run state machine of the CodeBuild service — the code that claims a queued build, performs its phases and records the result — not the readers. A phase step that reaches a sibling service and never answers must still record an outcome (fail/fault the build) instead of returning the run claim and leaving the record at IN_PROGRESS; the queued-timeout deadline must settle a build that is still QUEUED.

Traces: the six failing check ids in trace_ids. Code pointers named by the related open issue: services/service-com-amazonaws-codebuild-codebuild-20161006/src/state/build_run.rs (settle_due_builds), src/state/build_queue.rs (release_claimed_run).

## Evidence
Expected (AWS): StartBuild's build leaves QUEUED, runs, and BatchGetBuilds reports a terminal buildStatus from StatusType (SUCCEEDED | FAILED | FAULT | TIMED_OUT | STOPPED) with buildComplete=true; a build still QUEUED past queuedTimeoutInMinutes ends TIMED_OUT.
Actual (emulator): buildStatus stays 'IN_PROGRESS' (currentPhase 'QUEUED') for the whole poll budget in all six checks, e.g. "builds not terminal within -60s: {...: 'IN_PROGRESS', ...: 'IN_PROGRESS'}" and "build still IN_PROGRESS at phase 'QUEUED' when the budget ran out". No report, coverage, artifact or exported variable is ever produced.

## Steps to Reproduce
1. Against the ASSEMBLED emulator (core/router, with S3, IAM, CloudWatch Logs and EventBridge mounted beside CodeBuild), create a service role trusting codebuild.amazonaws.com.
2. CreateProject with source type NO_SOURCE and a buildspec whose build phase runs a command (and, for the report checks, declares a reports: section; for the artifact check, artifacts type S3 with no namespaceType/packaging).
3. StartBuild (for start-build-variable-override..., one plain build and one with environmentVariablesOverride; for build-inherits-defaulted-queued-timeout..., one plain and one with queuedTimeoutInMinutesOverride).
4. Poll BatchGetBuilds. Observed: buildStatus remains IN_PROGRESS with currentPhase QUEUED indefinitely; expected a terminal StatusType value.
