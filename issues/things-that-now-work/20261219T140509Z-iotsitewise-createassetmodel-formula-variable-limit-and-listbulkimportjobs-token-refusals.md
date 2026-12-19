Issue-Source: trace-sweep-divergence
Issue-Trace: iotsitewise-transform-formula-ten-variables-accepted-eleven-refused
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iotsitewise-transform-formula-ten-variables-accepted-eleven-refused iotsitewise-list-bulk-import-jobs-unissued-next-token-rejected
Issue-Shape-Id: com.amazonaws.iotsitewise#AWSIoTSiteWise
Issue-Key: iotsitewise|CreateAssetModel|4xx->4xx|$.message
Issue-Key: iotsitewise|CreateAssetModel|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: iotsitewise|CreateAssetModel|4xx->4xx|status
Issue-Key: iotsitewise|ListBulkImportJobs|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.iotsitewise#AWSIoTSiteWise
Issue-Trace-Services: com.amazonaws.iotsitewise#AWSIoTSiteWise
Issue-Commit: 6d8dcf416f2daed6c01afc9d976017c19bcd9d23

# CreateAssetModel formula variable-limit and ListBulkImportJobs token refusals answer the wrong error class and emulator-authored messages

> _Note: this issue was identified against the code base at commit `6d8dcf416f2daed6c01afc9d976017c19bcd9d23`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAssetModel

## Description
TWO causes, both in IoT SiteWise refusal paths that the emulator rejects correctly but reports in its OWN words (and, for the first, in the wrong error class/HTTP status) instead of the AWS error the recordings show. A client that branches on the modeled exception shape or matches the quota message sees a different error than AWS returns.

Cause 1 of 2: CreateAssetModel - a transform/metric expression that defines MORE variables than the per-expression quota (10) is refused as a 400 InvalidRequestException instead of the 410 LimitExceededException AWS returns, with an emulator-authored message.
AWS: Smithy (services/service-com-amazonaws-iotsitewise-awsiotsitewise): CreateAssetModel errors include LimitExceededException with httpError 410 ("You've reached the quota for a resource. For example, this can occur if ... attempting to create more than the allowed number of properties for an asset model") and InvalidRequestException with httpError 400 (malformed JSON / unsupported characters). Exceeding the expression-variable quota is a QUOTA refusal, so AWS answers HTTP 410 with the modeled LimitExceededException and the recorded message 'Expression has too many properties. Maximum allowed limit is: <limit>.' - the fixed text is 'Expression has too many properties. Maximum allowed limit is: ' plus the quota value rendered as a decimal and a trailing '.'; in this recording the quota renders as '10.0'. The x-amzn-errortype header is the modeled shape name (LimitExceededException), not InvalidRequestException. An expression with exactly 10 variables is accepted (the fixture's first half passes), so only the over-quota case is wrong.
Emulator: answers HTTP 400 with x-amzn-errortype: InvalidRequestException and the message '`r0 + r1 + r2 + r3 + r4 + r5 + r6 + r7 + r8 + r9 + r10`: 11 variables are defined, but a formula may define at most 10' - wording the emulator invented, naming the expression text and counts rather than AWS's quota phrasing.
Why: a client that catches LimitExceededException (to back off, request a quota increase, or split the model) never sees it - the call surfaces as a malformed-request error, and a 400 is not retried or escalated the way a 410 quota refusal is. Message matching on the documented quota text also fails.
Fix: CreateAssetModel's expression validation in its handler - the variable-count check must raise the LimitExceededException error type (serialized 410, x-amzn-errortype LimitExceededException) with AWS's quota message template rather than a locally worded InvalidRequestException.
Traces: iotsitewise-transform-formula-ten-variables-accepted-eleven-refused#task#1.

Cause 2 of 2: ListBulkImportJobs - a nextToken the service never issued is refused with an emulator-authored message instead of AWS's continuation-token message.
AWS: Smithy: ListBulkImportJobs is @paginated (inputToken/outputToken nextToken) and models InvalidRequestException (httpError 400) for a bad token; the recording shows HTTP 400 with the message 'Failed to decode continuation token'. That text is entirely fixed - it carries no value from the request or from state.
Emulator: answers HTTP 400 (status correct) with the message 'The nextToken is not a token this operation issued.' - the emulator's own phrasing of the same refusal.
Why: a client or test that asserts on the documented pagination-error text, or a tool that classifies pagination faults by message, does not recognize the emulator's refusal; the status alone does not distinguish a bad token from any other invalid request.
Fix: ListBulkImportJobs' nextToken validation in its handler - emit AWS's fixed continuation-token message for an undecodable/unissued token instead of the local wording.
Traces: iotsitewise-list-bulk-import-jobs-unissued-next-token-rejected#task#2.

Neither cause is covered by the open iotsitewise issues; the nearest, 'Asset-hierarchy refusals answer the wrong error class and emulator-authored messages (AssociateAssets, DisassociateAssets, DeleteAsset)', concerns different operations and carries different replay keys.

## Evidence
Cause 1 - fixture iotsitewise-transform-formula-ten-variables-accepted-eleven-refused, step task#1 (CreateAssetModel):
  expected: HTTP 410, modeled LimitExceededException, $.message = 'Expression has too many properties. Maximum allowed limit is: 10.0.'
  actual:   HTTP 400, $headers.x-amzn-errortype = 'InvalidRequestException', $.message = '`r0 + r1 + r2 + r3 + r4 + r5 + r6 + r7 + r8 + r9 + r10`: 11 variables are defined, but a formula may define at most 10'
  replay detail: "status: expected 410, got 400; $.message: value_mismatch; $headers.x-amzn-errortype: shape_mismatch"
  model: CreateAssetModel errors -> LimitExceededException httpError 410, InvalidRequestException httpError 400.

Cause 2 - fixture iotsitewise-list-bulk-import-jobs-unissued-next-token-rejected, step task#2 (ListBulkImportJobs):
  expected: HTTP 400, $.message = 'Failed to decode continuation token'
  actual:   HTTP 400, $.message = 'The nextToken is not a token this operation issued.'
  replay detail: "$.message: value_mismatch"

Replay summary: 464 steps, 462 passed, 2 mismatched, score 99.6% (trace set simparity-wire-aws-v1).

## Steps to Reproduce
1. Replay fixture iotsitewise-transform-formula-ten-variables-accepted-eleven-refused against the emulator and inspect step task#1: CreateAssetModel with a transform/metric expression defining 11 variables (one more than the 10-variable quota) after an otherwise identical 10-variable model is accepted. Observe HTTP 400 / InvalidRequestException instead of HTTP 410 / LimitExceededException with the quota message.
2. Replay fixture iotsitewise-list-bulk-import-jobs-unissued-next-token-rejected and inspect step task#2: call ListBulkImportJobs with a nextToken the service never issued. Observe HTTP 400 with 'The nextToken is not a token this operation issued.' instead of 'Failed to decode continuation token'.
3. Compare each response's status, x-amzn-errortype header and $.message against the recorded AWS response.
