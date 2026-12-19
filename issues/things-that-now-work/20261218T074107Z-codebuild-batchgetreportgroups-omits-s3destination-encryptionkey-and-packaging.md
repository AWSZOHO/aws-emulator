Issue-Source: trace-sweep-divergence
Issue-Trace: codebuild-report-group-export-packaging-values
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codebuild-report-group-export-packaging-values
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild|BatchGetReportGroups|2xx->2xx|$.reportGroups[arn="arn:aws:codebuild:us-west-2:000000000000:report-group/sim2real-probe-codebuild-pkgdef-9366b12d"].exportConfig.s3Destination.encryptionKey
Issue-Key: codebuild|BatchGetReportGroups|2xx->2xx|$.reportGroups[arn="arn:aws:codebuild:us-west-2:000000000000:report-group/sim2real-probe-codebuild-pkgdef-9366b12d"].exportConfig.s3Destination.packaging
Issue-Key: codebuild|BatchGetReportGroups|2xx->2xx|$.reportGroups[arn="arn:aws:codebuild:us-west-2:000000000000:report-group/sim2real-probe-codebuild-pkgzip-9ee29632"].exportConfig.s3Destination.encryptionKey
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Commit: 37f7a89afeadd8b2e570b01f5eba226a3fcf03d8

# CodeBuild BatchGetReportGroups omits s3Destination encryptionKey and packaging

> _Note: this issue was identified against the code base at commit `37f7a89afeadd8b2e570b01f5eba226a3fcf03d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetReportGroups

## Description
1 cause.

Cause 1 of 1: BatchGetReportGroups serves report groups whose S3 export configuration has lost its encryption key and its packaging default.

AWS: Smithy (com-amazonaws-codebuild-codebuild-20161006): ReportExportConfig.s3Destination -> S3ReportExportConfig; S3ReportExportConfig.packaging -> ReportPackagingType, documented "NONE: CodeBuild creates the raw data in the output bucket. This is the default if packaging is not specified."; S3ReportExportConfig.encryptionKey -> NonEmptyString (@length min 1). Recorded behavior: when a report group is created with an S3 export destination, AWS stores and returns an encryptionKey for that destination - the account/region default S3 KMS alias ARN when the request names none (the form arn:aws:kms:<region>:<account>:alias/aws/s3, where region and account are environment values and the alias path is fixed) - and materializes packaging=NONE when the request omits packaging. BatchGetReportGroups returns each stored ReportGroup, so both members are present on every read-back, for every report group named in the request, not only the one created most recently.

Emulator: the step returns HTTP 200 but the body drops those members: exportConfig.s3Destination.encryptionKey is absent for BOTH report groups returned in the batch, and exportConfig.s3Destination.packaging is additionally absent for the report group that let packaging default. No status or error code is involved - the shape is simply incomplete.

Why: a client that reads report groups back to verify where and how report artifacts are exported cannot tell whether raw results will be encrypted and with which key, nor whether they will be zipped. Because the omission is on the READ path as well as the create path, the loss is permanent: no CodeBuild API call ever reports the export settings the client configured, so IaC/drift tooling sees a report group that differs from the one it submitted and will try to "correct" it on every run.

Fix: the report-group state record and the BatchGetReportGroups response serializer - persist S3ReportExportConfig.encryptionKey (defaulting to the account/region aws/s3 alias ARN) and S3ReportExportConfig.packaging (defaulting to NONE) when the report group is stored, and emit both members for every report group the batch returns.

Related open issue: 20261216T233226Z-codebuild-drops-modeled-defaults-and-configuration-fields-from.md describes the same family of dropped export fields, and its Cause 5 names this same fixture step - but its replay keys pin per-run generated report-group ARNs (…report-group/sim2real-probe-codebuild-pkgdef-f8d58740, …pkgzip-a875df4e), which do not match this run's generated names (…pkgdef-9366b12d, …pkgzip-9ee29632), so the replay reported this cluster as unowned (owned_by empty). This issue is filed so the divergence is not left unclaimed; it may be closed together with that issue once BatchGetReportGroups serves the export fields.

Traces: codebuild-report-group-export-packaging-values#task#6.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200).

Cluster: service=codebuild|BatchGetReportGroups|status=200->200|keys=...exportConfig.s3Destination.encryptionKey,...packaging
fixture_id: codebuild-report-group-export-packaging-values, step_key: task#6, verdict=mismatch, expected_status 200, actual_status 200, affected_count 1, stub_path empty, owned_by empty.

Detail as reported:
- $.reportGroups[arn=".../report-group/<zip-packaging group>"].exportConfig.s3Destination.encryptionKey: missing (expected the account/region aws/s3 alias ARN, got None)
- $.reportGroups[arn=".../report-group/<defaulted-packaging group>"].exportConfig.s3Destination.encryptionKey: missing (expected the account/region aws/s3 alias ARN, got None)
- $.reportGroups[arn=".../report-group/<defaulted-packaging group>"].exportConfig.s3Destination.packaging: missing (expected 'NONE', got None)
(The report-group name suffixes in the recorded ARNs are per-run generated values and are not part of the requirement; the requirement is that both members are present for each requested report group.)

Model evidence (smithy_query on services/service-com-amazonaws-codebuild-codebuild-20161006/smithy-model/com-amazonaws-codebuild-codebuild-20161006.json): S3ReportExportConfig.packaging documents NONE as the default when packaging is not specified; S3ReportExportConfig.encryptionKey is a modeled NonEmptyString member of the same structure.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay fixture codebuild-report-group-export-packaging-values. Steps task#1-task#5 create two report groups with an S3 ReportExportConfig: one specifying packaging=ZIP and one omitting packaging.
3. Replay step task#6: BatchGetReportGroups for both report-group ARNs.
4. Observe the 200 response: neither reportGroups[*].exportConfig.s3Destination carries encryptionKey, and the report group that omitted packaging carries no packaging member either. AWS returns encryptionKey (the account/region aws/s3 alias ARN when none was supplied) for both and packaging=NONE for the defaulted one.
