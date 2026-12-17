Issue-Source: trace-sweep-divergence
Issue-Trace: codebuild-report-group-export-packaging-values
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codebuild-report-group-export-packaging-values
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild|BatchGetReportGroups|2xx->2xx|$.reportGroups[arn="arn:aws:codebuild:us-west-2:000000000000:report-group/sim2real-probe-codebuild-pkgdef-d81ab1d1"].exportConfig.s3Destination.encryptionKey
Issue-Key: codebuild|BatchGetReportGroups|2xx->2xx|$.reportGroups[arn="arn:aws:codebuild:us-west-2:000000000000:report-group/sim2real-probe-codebuild-pkgdef-d81ab1d1"].exportConfig.s3Destination.packaging
Issue-Key: codebuild|BatchGetReportGroups|2xx->2xx|$.reportGroups[arn="arn:aws:codebuild:us-west-2:000000000000:report-group/sim2real-probe-codebuild-pkgzip-327bab4c"].exportConfig.s3Destination.encryptionKey
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Commit: c5e27df55e9d73157e80501985ef2547d59981df

# BatchGetReportGroups omits s3Destination encryptionKey and packaging on report-group read-back

> _Note: this issue was identified against the code base at commit `c5e27df55e9d73157e80501985ef2547d59981df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetReportGroups

## Description
1 cause.

Cause 1 of 1: BatchGetReportGroups returns HTTP 200 with each report group's exportConfig.s3Destination stripped of its encryption key, and of the packaging value the service defaults, so the S3 export configuration a caller just created is not reported on read-back.

AWS: Smithy (services/service-com-amazonaws-codebuild-codebuild-20161006/smithy-model/com-amazonaws-codebuild-codebuild-20161006.json): ReportExportConfig.s3Destination -> S3ReportExportConfig, whose members include encryptionKey (target NonEmptyString, @length min 1) and packaging (target ReportPackagingType, values [ZIP, NONE]) documented as "NONE: CodeBuild creates the raw data in the output bucket. This is the default if packaging is not specified." BatchGetReportGroups returns the stored ReportGroup, so for a report group created with an S3 export config AWS serves exportConfig.s3Destination.encryptionKey for every group (the account/region default S3 KMS alias ARN of the form arn:<partition>:kms:<region>:<account>:alias/aws/s3 when the request named no key — the alias path is fixed text, the partition/region/account are environment values) and exportConfig.s3Destination.packaging = NONE for the group whose create request omitted packaging.

Emulator: the 200 body omits those members entirely. For the group created with an explicit ZIP packaging, s3Destination.encryptionKey is missing; for the group that let packaging default, both s3Destination.encryptionKey and s3Destination.packaging are missing (expected 'NONE').

Why: a client that reads report groups back to verify its export configuration cannot tell whether exported raw data is encrypted or under which key, and cannot distinguish a report group that will ZIP its raw data from one that will not — the default-vs-explicit distinction AWS exposes is invisible. Infrastructure tooling that reconciles desired against actual state sees the key and packaging as unset and will keep re-applying them.

Fix: the report-group store / BatchGetReportGroups response serializer — persist the full S3ReportExportConfig (including the defaulted encryptionKey and packaging) when the report group is created, and emit both members on the read path.

Traces: codebuild-report-group-export-packaging-values#task#6.

Related: the open issue 20261216T233226Z-codebuild-drops-modeled-defaults-and-configuration-fields-from.md describes the same family of dropped export fields, but its replay keys for this operation are pinned to report-group ARNs from an earlier run (…pkgdef-f8d58740, …pkgzip-a875df4e), so this cluster is reported as unowned by the replay and is filed here with its own replay key.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (score 89.9%, 68 mismatched steps).

Cluster: service=codebuild|BatchGetReportGroups|status=200->200|keys=...exportConfig.s3Destination.encryptionKey,...packaging
- fixture codebuild-report-group-export-packaging-values, step task#6, verdict=mismatch, expected_status 200, actual_status 200, owned_by=[] (not covered by any open issue's replay key), stub_path=""
- $.reportGroups[arn="…:report-group/sim2real-probe-codebuild-pkgzip-327bab4c"].exportConfig.s3Destination.encryptionKey: missing (expected the account/region aws/s3 alias ARN, recorded as 'arn:aws:kms:us-west-2:000000000000:alias/aws/s3'; the ARN's account and region are environment values, not requirements)
- $.reportGroups[arn="…:report-group/sim2real-probe-codebuild-pkgdef-d81ab1d1"].exportConfig.s3Destination.encryptionKey: missing (same expectation)
- $.reportGroups[arn="…:report-group/sim2real-probe-codebuild-pkgdef-d81ab1d1"].exportConfig.s3Destination.packaging: missing (expected 'NONE')

Expected (AWS): each returned reportGroups[*].exportConfig.s3Destination carries encryptionKey, and carries packaging='NONE' where the create request omitted it.
Actual (emulator): both members absent from the 200 body.

Model evidence (smithy_query on com-amazonaws-codebuild-codebuild-20161006): S3ReportExportConfig.encryptionKey -> NonEmptyString @length min 1; S3ReportExportConfig.packaging -> ReportPackagingType [ZIP, NONE] documented "NONE … is the default if packaging is not specified".

## Steps to Reproduce
1. Clone this checkout and boot the emulator from it.
2. Replay fixture codebuild-report-group-export-packaging-values. Steps task#1-task#5 create two report groups with ReportExportConfig.exportConfigType=S3 and an s3Destination: one naming packaging=ZIP, one omitting packaging (and neither naming an encryptionKey).
3. Replay step task#6 (BatchGetReportGroups over both report-group ARNs) and inspect the 200 body: reportGroups[*].exportConfig.s3Destination has no encryptionKey member for either group, and no packaging member for the group that omitted it.
4. Compare against the recorded AWS response, which carries encryptionKey (the account/region arn:aws:kms:<region>:<account>:alias/aws/s3 default) for both and packaging='NONE' for the defaulted one.
