Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__s3.codebuild-report-group-s3-export-writes-raw-results-while-no-export-writes-none
Issue-Key: codebuild__s3.codebuild-report-group-s3-export-writes-raw-results-while-no-export-writes-none|run#36|KeyError|assert report["exportConfig"] == read[group["name"]], (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.s3#AmazonS3
Issue-Commit: c5173d527472636fc7504a307ca78e10e7309c09

# codebuild: a settled Report omits exportConfig, so a report never reports where its raw results were exported

> _Note: this issue was identified against the code base at commit `c5173d527472636fc7504a307ca78e10e7309c09`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetReports

## Description
Cause 1 of 1: the `Report` the emulator serves carries no `exportConfig` member.

AWS: Smithy: com.amazonaws.codebuild#Report declares member `exportConfig` (target ReportExportConfig) — "Information about where the raw data used to generate this report was exported". A report produced by a build against a report group answers with that member set to the group's own export configuration: `{"exportConfigType":"S3","s3Destination":{"bucket":<bucket>,"path":<path>,"packaging":"NONE"}}` for an S3 group, and `{"exportConfigType":"NO_EXPORT"}` for a NO_EXPORT group — i.e. identical to what BatchGetReportGroups reports for the group the report belongs to.

Emulator: the report structure returned once the report settles has no `exportConfig` key at all (the client raises KeyError: 'exportConfig' on `report["exportConfig"]`), so the member is simply absent from the serialized output.

Why: a client that reads a report to find where its raw results landed — the only place the per-report export destination is published — gets nothing, and typed SDKs see an unset optional where AWS always sets it. A consumer cannot distinguish an exported report from a NO_EXPORT one from the report itself.

Fix: the Report serializer/state for CodeBuild reports — the report record must carry the export configuration of its report group and the serializer must emit `exportConfig`. (The open issue 20261217T015810Z-codebuild-s3-report-group-export-configuration-report-export.md covers other report-export checks in this service; this check is not listed by it.)

Traces: codebuild__s3.codebuild-report-group-s3-export-writes-raw-results-while-no-export-writes-none.

## Evidence
Expected: for each report group, report["exportConfig"] equals the group's exportConfig as read by BatchGetReportGroups — {"exportConfigType":"S3","s3Destination":{"bucket":<bucket>,"path":"raw","packaging":"NONE"}} for the S3 group and {"exportConfigType":"NO_EXPORT"} for the other.
Actual: KeyError: 'exportConfig' at check line 193 — the settled report dict has no such key.

## Steps to Reproduce
1. CreateReportGroup(name=<a>, type=TEST, exportConfig={exportConfigType:S3, s3Destination:{bucket,path:"raw"}}) and CreateReportGroup(name=<b>, type=TEST, exportConfig={exportConfigType:NO_EXPORT}).
2. CreateProject with a buildspec whose `reports` block names both group ARNs, StartBuild and wait for SUCCEEDED.
3. Read the report of each group (the report ARN the build produced) and look for `exportConfig` — it is absent.
