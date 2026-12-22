Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild.report-group-delete-with-reports-flag-removes-build-report codebuild.report-group-delete-without-reports-flag-rejected-while-report-held codebuild.start-build-secondary-artifact-bucket-owner-access-outside-enum-rejected
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild.report-group-delete-with-reports-flag-removes-build-report|_wait_build#14|AssertionError|assert time.monotonic() < deadline, f"build still {build['buildStatus']!r} at the deadline"
Issue-Key: codebuild.report-group-delete-without-reports-flag-rejected-while-report-held|_wait_build#14|AssertionError|assert time.monotonic() < deadline, f"build still {build['buildStatus']!r} at the deadline"
Issue-Key: codebuild.start-build-secondary-artifact-bucket-owner-access-outside-enum-rejected|_wait_terminal#31|AssertionError|raise AssertionError(f"build stayed {build['buildStatus']!r} past its wait")
Issue-Commit: ba4bfcbb4d5f6e55c973c195e2c243d4cc4bafdd

# CodeBuild: some builds never leave IN_PROGRESS on the assembled emulator, so no terminal status, report or test case is ever readable

> _This is cause 6 of
> `20261209T154136Z-codebuild-build-runtime-diverges-on-8-causes-buildspec.md`, split
> out of it: the other seven causes of that issue are fixed and its report has moved to
> `issues/things-that-now-work/`, while this one is still open and is tracked here._

## Operation
BatchGetBuilds (the build a StartBuild minted never reaches a terminal `buildStatus`)

## Description
Three recorded checks start a build, poll `BatchGetBuilds` and never see it complete:

* `report-group-delete-with-reports-flag-removes-build-report` and
  `report-group-delete-without-reports-flag-rejected-while-report-held` — each creates a
  report group, a project whose buildspec declares a `reports:` section naming that group,
  and starts a build. `BatchGetBuilds` reports `buildStatus` `IN_PROGRESS` for the whole
  poll budget (~600 s), so the report the build would mint is never created and nothing
  downstream (`ListReportsForReportGroup`, `DescribeTestCases`, `DeleteReportGroup` with and
  without `deleteReports`) can be exercised.
* `start-build-secondary-artifact-bucket-owner-access-outside-enum-rejected` — after the
  refusal it asserts (now served correctly), it starts a build carrying a
  `secondaryArtifactsOverride` and waits for that build to reach a terminal status; it
  "stayed 'IN_PROGRESS' past its wait".

AWS: a build is a terminal-state resource. Whatever its buildspec declares, it reaches
`SUCCEEDED`/`FAILED`, and a build whose buildspec declares a `reports` section creates one
report per declared group while it runs.

## What is already established
The run itself is correct in the CodeBuild crate, so the cause is NOT the reports reading or
the JSON form of the buildspec:

* `state::buildspec::run_commands` reads a JSON-form buildspec, runs its commands, writes the
  declared result file and `state::build_reports::report_runs` reads the report run out of
  it;
* driven end to end over the wire in the crate's own suites — including with IAM and
  CloudWatch Logs mounted beside CodeBuild on one engine, a real service role, a created
  report group and a JUNITXML document the build's own command writes — the build reaches
  `SUCCEEDED`, `buildComplete` is true and the build reports the minted report's ARN in
  `reportArns`;
* a build started with a `secondaryArtifactsOverride` likewise reaches a terminal status
  (`tests/all/start_build_environment_and_artifacts_input.rs` waits for one).

So the divergence needs the ASSEMBLED emulator, where the run's steps reach the services the
crate's own harness does not mount (Amazon S3 for the artifact upload, EventBridge for the
build's state changes, beside IAM and CloudWatch Logs). A run that never RECORDS what it
answered leaves the build's run claim given back and the record untouched, which is exactly
what a reader then reports: `IN_PROGRESS`, for ever
(`state::build_run::settle_due_builds`, `state::build_queue::release_claimed_run`).

## Steps to Reproduce
1. `CreateReportGroup` (type `TEST`, `NO_EXPORT`).
2. `CreateProject` (`NO_SOURCE`) whose `source.buildspec` declares
   `reports: {<group-arn>: {files: [junit.xml], base-directory: out, file-format: JUNITXML}}`
   and whose build phase writes `out/junit.xml`.
3. `StartBuild`, then poll `BatchGetBuilds` — `buildStatus` stays `IN_PROGRESS`.

Drive it against the ASSEMBLED emulator (`core/router`), not against a router carrying
CodeBuild alone: the crate's own suites already pass.

## Where to look
* `services/service-com-amazonaws-codebuild-codebuild-20161006/src/state/build_run.rs` —
  `settle_due_builds` spawns the run and records it; a step of `perform` that never answers
  leaves the build as it was.
* The steps that reach another service: `withheld_log_delivery` and
  `super::build_tools::role_withholds` (IAM), `build_secrets::resolve_environment`,
  `build_source::download`/`build_cache::restore` (S3), `deliver_log`
  (`::service_common::cloudwatch_logs`), `artifact_upload::upload` (S3) and
  `build_events::publish_build_state_changes` (EventBridge).
