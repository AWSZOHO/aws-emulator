Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild.build-inherits-defaulted-queued-timeout-unless-overridden codebuild.start-build-variable-override-reaches-build-while-project-keeps-none codebuild.code-coverage-page-size-bounds codebuild.report-group-coverage-trend-of-a-test-group-reads-empty-beside-its-test-trend codebuild.report-group-trend-without-num-of-reports-spans-every-report-and-one-keeps-the-newest codebuild.build-reads-nested-and-space-named-source-files-by-relative-path codebuild.codebuild-src-dir-stays-fixed-across-phases-while-relative-writes-land-in-it codebuild.root-buildspec-with-mismatched-case-is-rejected-while-yml-and-yaml-names-build codebuild.describe-test-cases-entries-carry-report-arn-raw-data-path-and-suite codebuild.describe-code-coverages-untokened-call-restarts-at-the-first-file codebuild.artifact-encryption-defaults-on-and-a-build-override-stays-with-that-build codebuild.project-encryption-key-given-as-alias-encrypts-artifacts-under-the-aliased-key codebuild.s3-artifacts-are-kms-encrypted-unless-encryption-is-disabled codebuild.s3-artifact-namespace-defaults-to-none-and-omits-the-build-id codebuild.s3-artifacts-without-namespace-or-packaging-land-unzipped-at-one-shared-key codebuild.project-with-optional-members-omitted-reads-back-defaults-and-its-build-inherits-them codebuild.report-group-trend-num-of-reports-analyzes-only-the-most-recent-reports codebuild.e2e-build-batch-lifecycle
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild.build-inherits-defaulted-queued-timeout-unless-overridden|_builds_done#18|AssertionError|raise AssertionError(f"builds not terminal within {budget_s:.0f}s: {states!r}")
Issue-Key: codebuild.start-build-variable-override-reaches-build-while-project-keeps-none|_builds_done#19|AssertionError|raise AssertionError(f"builds not terminal within {budget_s:.0f}s: {states!r}")
Issue-Key: codebuild.code-coverage-page-size-bounds|_finished#16|AssertionError|raise AssertionError(f"build still {build['buildStatus']!r} at the deadline")
Issue-Key: codebuild.report-group-coverage-trend-of-a-test-group-reads-empty-beside-its-test-trend|_finish#10|AssertionError|assert time.monotonic() < deadline, (
Issue-Key: codebuild.report-group-trend-without-num-of-reports-spans-every-report-and-one-keeps-the-newest|_finish#10|AssertionError|assert time.monotonic() < deadline, (
Issue-Key: codebuild.build-reads-nested-and-space-named-source-files-by-relative-path|run#23|AssertionError|assert build["buildStatus"] == "SUCCEEDED", (
Issue-Key: codebuild.codebuild-src-dir-stays-fixed-across-phases-while-relative-writes-land-in-it|run#22|AssertionError|assert build["buildStatus"] == "SUCCEEDED", (
Issue-Key: codebuild.root-buildspec-with-mismatched-case-is-rejected-while-yml-and-yaml-names-build|run#27|AssertionError|assert built["buildStatus"] == "SUCCEEDED", (
Issue-Key: codebuild.describe-test-cases-entries-carry-report-arn-raw-data-path-and-suite|run#26|AssertionError|assert src_dir.startswith("/") and len(src_dir) > 1, (
Issue-Key: codebuild.describe-code-coverages-untokened-call-restarts-at-the-first-file|run#17|AssertionError|assert len(reports) == 1, f"the build produced {len(reports)} reports, expected 1"
Issue-Key: codebuild.artifact-encryption-defaults-on-and-a-build-override-stays-with-that-build|run#28|AssertionError|assert sse == {"inherited/result.txt": "aws:kms", "overridden/result.txt": "AES256"}, (
Issue-Key: codebuild.project-encryption-key-given-as-alias-encrypts-artifacts-under-the-aliased-key|run#36|AssertionError|assert sealed == ("aws:kms", key_arn), (
Issue-Key: codebuild.s3-artifacts-are-kms-encrypted-unless-encryption-is-disabled|run#26|AssertionError|assert sealed == {"default": "aws:kms", "disabled": "AES256"}, (
Issue-Key: codebuild.s3-artifact-namespace-defaults-to-none-and-omits-the-build-id|run#22|AssertionError|assert stored.get("namespaceType") == "NONE", (
Issue-Key: codebuild.s3-artifacts-without-namespace-or-packaging-land-unzipped-at-one-shared-key|run#10|AssertionError|assert (stored.get("namespaceType"), stored.get("packaging")) == ("NONE", "NONE"), (
Issue-Key: codebuild.project-with-optional-members-omitted-reads-back-defaults-and-its-build-inherits-them|run#11|AssertionError|assert _shape(created) == expected, f"CreateProject answered {_shape(created)!r}, expected {expected!r}"
Issue-Key: codebuild.report-group-trend-num-of-reports-analyzes-only-the-most-recent-reports|run#20|AssertionError|assert abs(stats["average"] - pooled) < 0.01, (
Issue-Key: codebuild.e2e-build-batch-lifecycle|run#11|AssertionError|assert in_progress["buildBatchStatus"] in ("IN_PROGRESS", "SUCCEEDED"), (
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Commit: ebf7eb769b29483587fbc5c881961ef8144e24b9

# CodeBuild build runtime and projections diverge on 8 causes: builds never reach a terminal state, DOWNLOAD_SOURCE fails on an S3 zip source, CODEBUILD_SRC_DIR is empty, no report is produced, artifacts are never KMS-encrypted, artifact/project defaults are wrong, the trend window is ignored and a build batch fails

> _Note: this issue was identified against the code base at commit `ebf7eb769b29483587fbc5c881961ef8144e24b9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBuild

## Description
Eight independent build-runtime and response-projection defects, all grounded in failing behavioral checks of the codebuild service. The open issues 20261209T154136Z-codebuild-build-runtime-diverges-on-8-causes-buildspec.md, 20261217T010516Z-codebuild-iam-codebuild-ignores-iam-authorization-accepts-a-service-role.md (which names builds left QUEUED forever for the codebuild__iam checks) and 20261216T233226Z-codebuild-drops-modeled-defaults-and-configuration-fields-from.md describe neighbouring symptoms but carry none of the replay keys below, so every cause here is net-new and must be closed on its own checks.

8 causes.

Cause 1 of 8: a started build never reaches a terminal state.
AWS: Smithy: StartBuild returns a Build whose buildStatus moves IN_PROGRESS -> SUCCEEDED/FAILED and whose buildComplete flips true; a project's queuedTimeoutInMinutes defaults to 480 and timeoutInMinutes to 60. Recorded behavior: both builds of each check complete well inside the check's budget, with currentPhase COMPLETED.
Emulator: BatchGetBuilds keeps answering buildStatus IN_PROGRESS (currentPhase QUEUED in two checks) until the check's deadline passes, for pairs of builds started concurrently and for single builds alike.
Why: every client that waits on a build — CI orchestration, waiters, the console — hangs forever; no downstream artefact, report or event is ever observable.
Fix: the build execution engine (phase advance / terminal-state transition) and its queue admission.
Traces: codebuild.build-inherits-defaulted-queued-timeout-unless-overridden, codebuild.start-build-variable-override-reaches-build-while-project-keeps-none, codebuild.code-coverage-page-size-bounds, codebuild.report-group-coverage-trend-of-a-test-group-reads-empty-beside-its-test-trend, codebuild.report-group-trend-without-num-of-reports-spans-every-report-and-one-keeps-the-newest.

Cause 2 of 8: a build whose buildspec lives in the S3 source archive FAILS in DOWNLOAD_SOURCE.
AWS: recorded behavior — a build over an S3 zip source whose root holds buildspec.yml (or buildspec.yaml) runs DOWNLOAD_SOURCE SUCCEEDED and goes on to INSTALL/PRE_BUILD/BUILD; a root buildspec whose name differs only in case is the one AWS refuses, with phase context statusCode YAML_FILE_ERROR.
Emulator: DOWNLOAD_SOURCE is FAILED for the well-formed archives too, so the phase list stops at [SUBMITTED, QUEUED, PROVISIONING, DOWNLOAD_SOURCE(FAILED), COMPLETED] and the positive and negative cases are indistinguishable.
Why: the whole source-tree surface (relative paths, nested and space-named files, case sensitivity of the buildspec name) is unobservable, and a correct build is reported as a user error.
Fix: the DOWNLOAD_SOURCE phase — unpack the S3 archive and resolve the root buildspec from the extracted tree.
Traces: codebuild.build-reads-nested-and-space-named-source-files-by-relative-path, codebuild.codebuild-src-dir-stays-fixed-across-phases-while-relative-writes-land-in-it, codebuild.root-buildspec-with-mismatched-case-is-rejected-while-yml-and-yaml-names-build.

Cause 3 of 8: CODEBUILD_SRC_DIR is empty in the build container.
AWS: recorded behavior — the build environment exports CODEBUILD_SRC_DIR as an absolute path to the primary source directory, and a buildspec that echoes it records that path.
Emulator: the build writes an empty string for it, so nothing in the buildspec can address the source root.
Why: every buildspec that cds or writes relative to CODEBUILD_SRC_DIR (the documented contract) misbehaves silently.
Fix: the build container's environment construction.
Traces: codebuild.describe-test-cases-entries-carry-report-arn-raw-data-path-and-suite.

Cause 4 of 8: a buildspec reports: section produces no report.
AWS: recorded behavior — a build whose buildspec declares a reports group writes exactly one report; BatchGetBuilds' reportArns and ListReportsForReportGroup both name it, and DescribeCodeCoverages/DescribeTestCases read off it.
Emulator: the build produces 0 reports, so the paging contract under test (an untokened call restarting at the first file) cannot be exercised at all.
Fix: the report-generation step of the build runtime (reports: handling).
Traces: codebuild.describe-code-coverages-untokened-call-restarts-at-the-first-file.

Cause 5 of 8: S3 artifacts are written with S3-managed encryption instead of the project's KMS key, and encryptionDisabled is ignored.
AWS: Smithy: Project.encryptionKey (NonEmptyString) defaults to the account's aws/s3 alias and ProjectArtifacts.encryptionDisabled documents "set to true if you do not want your output artifacts encrypted". Recorded behavior — an uploaded artifact of a build that inherits encryption carries ServerSideEncryption aws:kms with SSEKMSKeyId resolving to the project's key (including when the project names an alias), while a build that disables encryption, or overrides it, carries the bucket's default S3-managed encryption (AES256).
Emulator: every uploaded object carries AES256 — the inheriting and the disabling build are identical ({'inherited/result.txt': 'AES256', 'overridden/result.txt': 'AES256'} and {'default': 'AES256', 'disabled': 'AES256'}), and an alias-keyed project's artifact reports ('AES256', None) with no key id.
Why: a consumer that asserts customer-managed-key encryption on build output (a compliance control, or a reader that needs kms:Decrypt) cannot distinguish an encrypted artifact from an unencrypted one.
Fix: the UPLOAD_ARTIFACTS step — apply the resolved project/build encryption key to the S3 PutObject, and honour encryptionDisabled.
Traces: codebuild.artifact-encryption-defaults-on-and-a-build-override-stays-with-that-build, codebuild.project-encryption-key-given-as-alias-encrypts-artifacts-under-the-aliased-key, codebuild.s3-artifacts-are-kms-encrypted-unless-encryption-is-disabled.

Cause 6 of 8: project and artifact defaults are wrong on read-back.
AWS: Smithy: ProjectArtifacts.namespaceType -> ArtifactNamespace, documented "NONE: Do not include the build ID. This is the default if namespaceType is not specified", and packaging -> ArtifactPackaging, documented "NONE ... is the default if packaging is not specified". Recorded behavior — a project created without namespaceType reads back namespaceType NONE (and the artifact key then omits the build id), a project created without packaging reads back packaging NONE, and a project created with no tags omits the tags member entirely rather than returning [].
Emulator: namespaceType is absent from the stored artifacts block ({'type': 'S3', 'location': ..., 'path': 'drop', 'name': 'bundle.zip', 'packaging': 'ZIP', 'encryptionDisabled': False}), reads back as None, and tags comes back as [] where AWS omits the member.
Why: a client that reads namespaceType to compute the artifact key, or that distinguishes an absent tags member from an empty list (IaC drift detection does), diverges.
Fix: CreateProject/UpdateProject defaulting and the Project serializer.
Traces: codebuild.s3-artifact-namespace-defaults-to-none-and-omits-the-build-id, codebuild.s3-artifacts-without-namespace-or-packaging-land-unzipped-at-one-shared-key, codebuild.project-with-optional-members-omitted-reads-back-defaults-and-its-build-inherits-them.

Cause 7 of 8: GetReportGroupTrend ignores numOfReports and averages every report.
AWS: Smithy: GetReportGroupTrend.numOfReports -> PageSize @range 1..100, documented as the number of reports to analyze. Recorded behavior — with numOfReports=N the trend's values and its average cover only the N most recent reports of the group.
Emulator: the average over the whole group is returned regardless (75.0 where the two most recent reports average 66.67), so the window is not applied.
Fix: GetReportGroupTrend — order the group's reports newest-first and truncate to numOfReports before computing values/stats.
Traces: codebuild.report-group-trend-num-of-reports-analyzes-only-the-most-recent-reports.

Cause 8 of 8: a build batch fails instead of running its builds.
AWS: Smithy: StartBuildBatch returns a BuildBatch whose phases run SUBMITTED, DOWNLOAD_BATCHSPEC, IN_PROGRESS, COMBINE_ARTIFACTS, SUCCEEDED. Recorded behavior — the batch's IN_PROGRESS and COMBINE_ARTIFACTS phases SUCCEED and the batch ends SUCCEEDED with its member builds reported.
Emulator: status FAILED with phases [SUBMITTED SUCCEEDED, DOWNLOAD_BATCHSPEC SUCCEEDED, IN_PROGRESS FAILED, COMBINE_ARTIFACTS FAILED, FAILED], so no batch member build or combined artifact exists.
Fix: the build-batch execution engine (member build fan-out and artifact combination).
Traces: codebuild.e2e-build-batch-lifecycle.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), service codebuild — 15 failing checks across the 8 causes. Representative details:
- builds not terminal within -60s: {'sim2real-cbqto-...:0b99f696...': 'IN_PROGRESS', 'sim2real-cbqto-...:19a80421...': 'IN_PROGRESS'}; "build still 'IN_PROGRESS' at the deadline"; "build still IN_PROGRESS at phase 'QUEUED' when the budget ran out".
- "the build reading its source tree ended 'FAILED'; phases {'SUBMITTED': 'SUCCEEDED', 'QUEUED': 'SUCCEEDED', 'PROVISIONING': 'SUCCEEDED', 'DOWNLOAD_SOURCE': 'FAILED', 'COMPLETED': None}"; "the zip with a root buildspec.yml ended 'FAILED'" with the same phase list.
- "the build wrote a source directory that is not an absolute path: ''".
- "the build produced 0 reports, expected 1".
- "uploaded objects carry ServerSideEncryption {'inherited/result.txt': 'AES256', 'overridden/result.txt': 'AES256'}; expected the inheriting build's under KMS and the overriding build's under the bucket's default S3-managed encryption"; "the artifact carries encryption ('AES256', None), expected aws:kms under the aliased key"; "the uploaded artifacts carry server-side encryption {'default': 'AES256', 'disabled': 'AES256'}".
- "a project created without namespaceType stored artifacts {'type': 'S3', 'location': ..., 'path': 'drop', 'name': 'bundle.zip', 'packaging': 'ZIP', 'encryptionDisabled': False}"; "artifacts read back with namespaceType=None packaging='NONE'; expected the NONE defaults"; CreateProject answered tags [] where '<member absent>' was expected.
- "numOfReports=2 average is 75.0, expected 66.67 within 0.01".
- "status=FAILED phases=[('SUBMITTED','SUCCEEDED',None), ('DOWNLOAD_BATCHSPEC','SUCCEEDED',None), ('IN_PROGRESS','FAILED',None), ('COMBINE_ARTIFACTS','FAILED',None), ('FAILED',None,None)]".
Model evidence: smithy_query shape ProjectArtifacts documents namespaceType NONE and packaging NONE as the defaults when unspecified and encryptionDisabled as the opt-out; CreateProject.tags -> TagList @length 0..50; StartBuild/StartBuildBatch return Build/BuildBatch with the phase sequences above.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Start two builds on one project and poll BatchGetBuilds — buildStatus stays IN_PROGRESS past any deadline (cause 1).
3. Upload a zip whose root holds buildspec.yml, create an S3-source project over it and StartBuild — DOWNLOAD_SOURCE is FAILED (cause 2); have the buildspec echo $CODEBUILD_SRC_DIR and observe it empty (cause 3).
4. Give a buildspec a reports: section and check reportArns on the finished build — none (cause 4).
5. Run a build with S3 artifacts on a project with an encryptionKey and HeadObject the uploaded key — ServerSideEncryption AES256, no SSEKMSKeyId (cause 5).
6. CreateProject with S3 artifacts omitting namespaceType/packaging and no tags, then BatchGetProjects — namespaceType absent, tags [] (cause 6).
7. Produce three reports in one group and call GetReportGroupTrend(numOfReports=2) — the average covers all three (cause 7).
8. StartBuildBatch on a batch-enabled project — the batch ends FAILED at IN_PROGRESS/COMBINE_ARTIFACTS (cause 8).
9. Re-replay the check ids in trace_ids to confirm.
