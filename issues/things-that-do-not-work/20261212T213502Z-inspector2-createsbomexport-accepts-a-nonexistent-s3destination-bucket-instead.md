Issue-Source: trace-sweep-divergence
Issue-Trace: inspector2-findings-report-and-sbom-export-destination-rejected
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: inspector2-findings-report-and-sbom-export-destination-rejected
Issue-Shape-Id: com.amazonaws.inspector2#Inspector2
Issue-Key: inspector2|CreateSbomExport|4xx->2xx|$.message
Issue-Key: inspector2|CreateSbomExport|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: inspector2|CreateSbomExport|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.inspector2#Inspector2
Issue-Trace-Services: com.amazonaws.inspector2#Inspector2
Issue-Commit: 8e2bcd15cb6f89e1af2d8eece6e9bbaec9739a19

# inspector2 CreateSbomExport accepts a nonexistent s3Destination bucket instead of refusing with ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `8e2bcd15cb6f89e1af2d8eece6e9bbaec9739a19`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSbomExport

## Description
Cause 1 of 1: CreateSbomExport does not validate that the S3 bucket named by the required `s3Destination` member exists in the current region, so an export is created against a destination nothing stands behind.

AWS: Smithy (services/service-com-amazonaws-inspector2-inspector2/smithy-model/com-amazonaws-inspector2-inspector2.json) models CreateSbomExport (POST /sbomexport/create, success 200) with required input member `s3Destination` of shape `Destination` (required members `bucketName`, `kmsKeyArn`), and declares the error `ResourceNotFoundException` (errorKind client, httpError 404, required member `message`; doc "The operation tried to access an invalid resource. Make sure the resource is specified correctly."). The recorded response for an export whose `s3Destination.bucketName` names a bucket that does not exist in the current region is HTTP 404 with the awsJson/restJson error type header `x-amzn-errortype: ResourceNotFoundException` and body `{"message": "Bucket not found, provide a bucket that exists in current region"}`. That message is entirely FIXED text for this error class — it interpolates nothing from the request or from state (it names neither the rejected bucket nor the region), so it must be reproduced verbatim. Only the surrounding envelope (error type header, status 404) is the shape requirement.

Emulator: the step answers HTTP 200 with a freshly minted `reportId` and no error at all — `$.message` is absent (expected 'Bucket not found, provide a bucket that exists in current region', got None) and `$headers.x-amzn-errortype` is absent. The handler at services/service-com-amazonaws-inspector2-inspector2/src/ops/create_sbom_export.rs makes only one decision after the boundary walk — whether the report store can take another record — and comments that `s3Destination` "carries both of its required members here whatever the request sent", treating member presence as the whole precondition. No existence check is performed on `s3Destination.bucketName` (nor on `kmsKeyArn`/`expectedBucketOwner`) before the record is minted.

Why: a client that relies on AWS's behavior uses the 404 as its signal that the export destination is misconfigured, before it waits on the report. Against the emulator the call succeeds, the client stores a report id, and GetSbomExport then reports a record that can never deliver an object; a caller that branches on ResourceNotFoundException to create or re-point the bucket never takes that branch, and negative-path tests for destination validation pass vacuously. Validation that only exists on the real service is validation a client's error handling is never exercised against.

Fix: CreateSbomExport's handler/validation in services/service-com-amazonaws-inspector2-inspector2/src/ops/create_sbom_export.rs — before calling `state.create_sbom_export(..)`, resolve `input.s3_destination.bucket_name` against the emulator's known buckets for the current region and, when it does not resolve, return `Err(CreateSbomExportErrorModeled::ResourceNotFoundException(ResourceNotFoundException { message: <the fixed AWS text above> }).into())` so the serializer emits 404 with `x-amzn-errortype: ResourceNotFoundException`. The same destination precondition belongs on CreateFindingsReport, whose handler in the same crate is still the not-implemented scaffold.

Traces: inspector2-findings-report-and-sbom-export-destination-rejected#task#2 (CreateSbomExport, expected 404, got 200).

Related open issues, none of which covers this step: 20261209T120553Z-inspector2-tagging-account-status-and-filter-reads-diverge.md (tagging/account-status/filter reads) and 20261029T202306Z-inspector2-four-behavioral-control-plane-reads-answer-notimplemented.md.

## Evidence
Step inspector2-findings-report-and-sbom-export-destination-rejected#task#2, operation CreateSbomExport.

Expected (recorded AWS response):
  HTTP 404
  x-amzn-errortype: ResourceNotFoundException
  {"message": "Bucket not found, provide a bucket that exists in current region"}

Actual (emulator):
  HTTP 200
  no x-amzn-errortype header
  body carries a minted reportId; $.message missing (got None)

Replay detail verbatim: "status: expected 404, got 200 / $.message: missing (expected 'Bucket not found, provide a bucket that exists in current region', got None) / $headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)".

Model evidence: Smithy CreateSbomExport input member s3Destination (Destination) required; Destination.bucketName required; modeled error ResourceNotFoundException httpError 404. Code evidence: src/ops/create_sbom_export.rs lines 162-185 mint a report id with no destination existence check.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture inspector2-findings-report-and-sbom-export-destination-rejected.
2. At step task#2, POST /sbomexport/create (inspector2 CreateSbomExport) with a valid reportFormat (e.g. CYCLONEDX_1_4) and an s3Destination whose bucketName names a bucket that does not exist in the current region, plus the required kmsKeyArn.
3. Observe the emulator answers HTTP 200 with a reportId.
4. Expected: HTTP 404, header x-amzn-errortype: ResourceNotFoundException, body {"message": "Bucket not found, provide a bucket that exists in current region"}.
