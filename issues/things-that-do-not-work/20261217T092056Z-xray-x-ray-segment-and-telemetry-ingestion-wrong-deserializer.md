Issue-Source: trace-sweep-divergence
Issue-Trace: xray-put-telemetry-records-absent-required-members
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: xray-put-telemetry-records-absent-required-members xray-put-trace-segments-document-list-shape-mistakes
Issue-Shape-Id: com.amazonaws.xray#AWSXRay
Issue-Key: xray|PutTelemetryRecords|4xx->4xx|$.Message
Issue-Key: xray|PutTraceSegments|4xx->4xx|$.Message
Issue-Key: xray|PutTraceSegments|2xx->4xx|$.UnprocessedTraceSegments
Issue-Key: xray|PutTraceSegments|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.xray#AWSXRay
Issue-Trace-Services: com.amazonaws.xray#AWSXRay
Issue-Commit: 481f74e9e41a566ebd3e26ecd6ed3c0f880fd010

# X-Ray segment and telemetry ingestion: wrong deserializer messages and a 400 instead of UnprocessedTraceSegments

> _Note: this issue was identified against the code base at commit `481f74e9e41a566ebd3e26ecd6ed3c0f880fd010`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTraceSegments

## Description
Three causes in the trace-segment / telemetry ingestion path: two deserializer refusals use text other than AWS's, and a segment whose content is missing is refused with a 400 instead of being reported per-segment in a 200 response.

Cause 1 of 3: PutTelemetryRecords' wrong-JSON-type message.
AWS: Smithy: PutTelemetryRecords.TelemetryRecords targets TelemetryRecordList (a list) and is required; modeled 400 is InvalidRequestException. When the member arrives as a JSON string instead of a list, AWS's deserializer refuses with HTTP 400 and $.Message = "Expected list or null" (entirely fixed text — it names neither the member nor the offending value).
Emulator: returns HTTP 400 with $.Message = "STRING_VALUE can not be converted to a List".
Why: a client (or an SDK test) matching the deserializer refusal sees a message AWS never produces for this case, so the wrong-shape path cannot be recognized.
Fix: the PutTelemetryRecords request deserializer's type-mismatch message.
Traces: xray-put-telemetry-records-absent-required-members#task#4.

Cause 2 of 3: PutTraceSegments reports the container type instead of the member type.
AWS: Smithy: PutTraceSegments.TraceSegmentDocuments targets TraceSegmentDocumentList, whose MEMBER is a string. When a list element arrives as a JSON number, AWS refuses with HTTP 400 and $.Message = "NUMBER_VALUE can not be converted to a String" — the fixed text names the target type of the element (String), not of the list.
Emulator: returns HTTP 400 with $.Message = "NUMBER_VALUE can not be converted to a List", naming the container type.
Why: the message points the client at the wrong part of its payload — it reads as "the list itself is wrong" when the defect is one element — so the client cannot locate the malformed segment document.
Fix: the PutTraceSegments request deserializer — report the member's target type for element-level type mismatches.
Traces: xray-put-trace-segments-document-list-shape-mistakes#task#3 (also #task#4).

Cause 3 of 3: a content-less segment document is refused instead of reported as unprocessed.
AWS: Smithy: PutTraceSegments returns UnprocessedTraceSegments (an UnprocessedTraceSegmentList of {Id, ErrorCode, Message}) with http code 200. For a well-typed but content-less segment document, AWS returns HTTP 200 and reports the segment in UnprocessedTraceSegments with ErrorCode "MissingContent", Id null (no id could be parsed), and Message = fixed text "Invalid segment. ErrorCode: " + that ErrorCode.
Emulator: returns HTTP 400 and no UnprocessedTraceSegments member at all.
Why: per-segment ingestion errors are AWS's contract for partial success — an agent batching segments expects 200 plus a per-segment report and keeps its remaining segments flowing; a 400 makes it treat the whole batch as a request error and retry or drop everything.
Fix: the PutTraceSegments handler — classify unparseable/content-less segments into UnprocessedTraceSegments rather than refusing the request.
Traces: xray-put-trace-segments-document-list-shape-mistakes#task#5.

## Evidence
Cause 1: status 400 both sides; $.Message expected 'Expected list or null', got 'STRING_VALUE can not be converted to a List' (xray-put-telemetry-records-absent-required-members#task#4).
Cause 2: status 400 both sides; $.Message expected 'NUMBER_VALUE can not be converted to a String', got 'NUMBER_VALUE can not be converted to a List' (xray-put-trace-segments-document-list-shape-mistakes#task#3, #task#4).
Cause 3: status expected 200, got 400; $.UnprocessedTraceSegments expected [{'ErrorCode': 'MissingContent', 'Id': None, 'Message': 'Invalid segment. ErrorCode: MissingContent'}], got None (xray-put-trace-segments-document-list-shape-mistakes#task#5).

## Steps to Reproduce
1. POST /TelemetryRecords with TelemetryRecords as a JSON string rather than a list -> expect 400 $.Message 'Expected list or null' (fixture xray-put-telemetry-records-absent-required-members, task#4).
2. POST /TraceSegments with a JSON number as an element of TraceSegmentDocuments -> expect 400 $.Message 'NUMBER_VALUE can not be converted to a String' (fixture xray-put-trace-segments-document-list-shape-mistakes, task#3/#task#4).
3. POST /TraceSegments with a well-typed but content-less segment document -> expect 200 with UnprocessedTraceSegments reporting ErrorCode 'MissingContent' and Message 'Invalid segment. ErrorCode: MissingContent' (same fixture, task#5).
