Issue-Source: trace-sweep-divergence
Issue-Trace: ses-send-bulk-templated-email-replacement-data-over-limit-rejected
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ses-send-bulk-templated-email-replacement-data-over-limit-rejected ses-send-templated-email-template-data-over-limit-rejected ses-receipt-rule-s3-action-role-arn-over-length-rejected
Issue-Shape-Id: com.amazonaws.ses#SimpleEmailService
Issue-Key: ses|SendBulkTemplatedEmail|2xx->4xx|$.SendBulkTemplatedEmailResponse
Issue-Key: ses|SendBulkTemplatedEmail|2xx->4xx|status
Issue-Key: ses|SendTemplatedEmail|2xx->4xx|$.SendTemplatedEmailResponse
Issue-Key: ses|SendTemplatedEmail|2xx->4xx|status
Issue-Key: ses|CreateReceiptRule|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Related: 20261217T173401Z-ses-validation-messages-echo-the-rejected-value-and.md
Issue-Finder-Service: com.amazonaws.ses#SimpleEmailService
Issue-Trace-Services: com.amazonaws.ses#SimpleEmailService
Issue-Commit: b49681a84b4b51157b23f41383eee6d54c2e4745

# ses: template-data and role-ARN checks refuse legal requests and pick the wrong error class

> _Note: this issue was identified against the code base at commit `b49681a84b4b51157b23f41383eee6d54c2e4745`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendBulkTemplatedEmail

## Description
Three independent root causes where SES refuses a request AWS accepts, or refuses it in the wrong error class. Each cause below must be closed before this issue is submitted.

Cause 1 of 3: SendBulkTemplatedEmail rejects replacement template data that is exactly at the modelled ceiling — the length bound is applied exclusively.
AWS: Smithy: BulkEmailDestination.ReplacementTemplateData targets TemplateData with @length {min:0, max:262144}; @length max is INCLUSIVE, so a value of exactly 262144 bytes satisfies it. Recorded behavior: the step that follows the over-limit refusal sends the same request with replacement data at exactly the ceiling and is answered HTTP 200 with SendBulkTemplatedEmailResult.Status.member = {MessageId: <minted id>, Status: `Success`} and a ResponseMetadata.RequestId.
Emulator: answers HTTP 400 with no `SendBulkTemplatedEmailResponse`, i.e. it refuses the boundary value as if the bound were `< 262144`.
Why: a client sending the largest legal replacement payload — the exact case a client sizes its batches against — is refused, and the emulator cannot be used to validate behaviour at the documented limit. The off-by-one also means no payload size can be trusted: the emulator's effective ceiling is one byte below the published one.
Fix: the SendBulkTemplatedEmail input validation — compare the member length with `<=` against the modelled maximum.
Traces: ses-send-bulk-templated-email-replacement-data-over-limit-rejected#task#3.

Cause 2 of 3: SendTemplatedEmail rejects TemplateData that is exactly at the modelled ceiling.
AWS: Smithy: SendTemplatedEmail.TemplateData is required and targets TemplateData with @length {min:0, max:262144}. Recorded behavior: template data of exactly 262144 bytes is accepted — HTTP 200 with SendTemplatedEmailResult.MessageId and a ResponseMetadata.RequestId.
Emulator: HTTP 400, no `SendTemplatedEmailResponse`.
Why: as cause 1, on the single-destination send path. Filed as its own cause because this operation validates a top-level member through a different request shape and must be re-replayed separately after the bound is corrected.
Fix: the SendTemplatedEmail input validation — inclusive comparison against the modelled maximum.
Traces: ses-send-templated-email-template-data-over-limit-rejected#task#3.

Cause 3 of 3: an over-length S3Action role ARN is refused as InvalidS3Configuration ("Could not write to bucket") instead of InvalidParameterValue ("Invalid role ARN").
AWS: Smithy: CreateReceiptRule declares both InvalidS3ConfigurationException (awsQueryError code `InvalidS3Configuration`) and — via the service's common refusal for malformed action parameters — `InvalidParameterValue`; S3Action.IamRoleArn carries @length {min:20,max:2048} and the role @pattern. Recorded behavior: when the role ARN is past its length bound but the request is otherwise well formed, SES answers HTTP 400 with Error.Code `InvalidParameterValue` and the fixed message `Invalid role ARN` (no variable part — the rejected ARN is not quoted). It does NOT report anything about the bucket.
Emulator: HTTP 400 with Error.Code `InvalidS3Configuration` and the message `Could not write to bucket: <bucket name>` — fixed text `Could not write to bucket: ` plus the request's BucketName. It blames the destination bucket for a malformed role ARN.
Why: a client branching on `InvalidParameterValue` does not match and is told its bucket is unwritable, so it retries or reconfigures the wrong resource; the actual fault (the ARN it supplied) is never surfaced. The same spurious bucket check appears to be what makes a legal S3 receipt rule unconstructible — see the sibling `email`-token issue covering receipt-rule-s3-action-role-arn-must-name-a-role-rejected#task#7.
Fix: the CreateReceiptRule handler's S3Action validation — validate IamRoleArn before (and independently of) any bucket reachability check, and refuse it with InvalidParameterValue / `Invalid role ARN`.
Traces: ses-receipt-rule-s3-action-role-arn-over-length-rejected#task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (service `ses`):

Cause 1 — ses-send-bulk-templated-email-replacement-data-over-limit-rejected#task#3 (SendBulkTemplatedEmail): status expected 200, got 400; $.SendBulkTemplatedEmailResponse missing (expected {'SendBulkTemplatedEmailResult': {'Status': {'member': {'MessageId': <shaped>, 'Status': 'Success'}}}, 'ResponseMetadata': {'RequestId': <shaped>}}, got None). The preceding step task#2 sends 262145 bytes and is correctly refused, so the emulator's accept/refuse boundary sits one byte low.

Cause 2 — ses-send-templated-email-template-data-over-limit-rejected#task#3 (SendTemplatedEmail): status expected 200, got 400; $.SendTemplatedEmailResponse missing (expected {'SendTemplatedEmailResult': {'MessageId': <shaped>}, 'ResponseMetadata': {'RequestId': <shaped>}}, got None). Step task#2 of the same fixture sends 262145 bytes and is correctly refused.

Cause 3 — ses-receipt-rule-s3-action-role-arn-over-length-rejected#task#4 (CreateReceiptRule):
  $.ErrorResponse.Error.Code: expected 'InvalidParameterValue', got 'InvalidS3Configuration'
  $.ErrorResponse.Error.Message: expected 'Invalid role ARN', got 'Could not write to bucket: sim2real-probe-ses-inbox-b93928a5' (the bucket name is the request's own BucketName filling the emulator's template; the fixed text is 'Could not write to bucket: ').

## Steps to Reproduce
Replay trace set simparity-wire-aws-v1 against the emulator:
1. ses-send-bulk-templated-email-replacement-data-over-limit-rejected, step task#3 — after task#2's 262145-byte refusal, SendBulkTemplatedEmail with Destinations[0].ReplacementTemplateData of exactly 262144 bytes; expect HTTP 200 with Status.member.Status 'Success'.
2. ses-send-templated-email-template-data-over-limit-rejected, step task#3 — SendTemplatedEmail with TemplateData of exactly 262144 bytes; expect HTTP 200 with a MessageId.
3. ses-receipt-rule-s3-action-role-arn-over-length-rejected, step task#4 — CreateReceiptRule whose S3Action.IamRoleArn is past the 2048-character bound with an otherwise valid S3Action; expect 400 InvalidParameterValue / 'Invalid role ARN'.
