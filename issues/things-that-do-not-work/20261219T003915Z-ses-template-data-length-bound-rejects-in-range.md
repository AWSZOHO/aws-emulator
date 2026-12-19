Issue-Source: trace-sweep-divergence
Issue-Trace: ses-send-bulk-templated-email-replacement-data-over-limit-rejected
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ses-send-bulk-templated-email-replacement-data-over-limit-rejected ses-send-templated-email-template-data-over-limit-rejected
Issue-Shape-Id: com.amazonaws.ses#SimpleEmailService
Issue-Key: ses|SendBulkTemplatedEmail|2xx->4xx|$.SendBulkTemplatedEmailResponse
Issue-Key: ses|SendBulkTemplatedEmail|2xx->4xx|status
Issue-Key: ses|SendTemplatedEmail|2xx->4xx|$.SendTemplatedEmailResponse
Issue-Key: ses|SendTemplatedEmail|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.ses#SimpleEmailService
Issue-Trace-Services: com.amazonaws.ses#SimpleEmailService
Issue-Commit: 95ff463cd7912bc9eadf948f3f86fb05b34e1c7a

# ses: template-data length bound rejects in-range payloads on templated sends

> _Note: this issue was identified against the code base at commit `95ff463cd7912bc9eadf948f3f86fb05b34e1c7a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendBulkTemplatedEmail

## Description
The emulator's length guard on SES template-data members is applied too strictly: after correctly rejecting an over-limit value, it also rejects the following send whose template data is INSIDE the modeled range, so a legitimate templated send never succeeds. Two causes, one per operation.

Cause 1 of 2: SendBulkTemplatedEmail refuses a BulkEmailDestination whose ReplacementTemplateData is within the modeled length range (fixture ses-send-bulk-templated-email-replacement-data-over-limit-rejected, step task#3).
  AWS: Smithy (com.amazonaws.ses) BulkEmailDestination.ReplacementTemplateData targets TemplateData with @length min 0, max 262144; SendBulkTemplatedEmail.DefaultTemplateData carries the same bound. A value of length <= 262144 therefore satisfies the constraint and the request must be accepted: HTTP 200 with SendBulkTemplatedEmailResponse/SendBulkTemplatedEmailResult containing one BulkEmailDestinationStatus member per Destination, each with Status 'Success' and a generated MessageId. The operation's modeled errors (MessageRejected, TemplateDoesNotExist, ConfigurationSetDoesNotExist, AccountSendingPausedException, ConfigurationSetSendingPausedException, MailFromDomainNotVerifiedException) do not cover an in-range template-data value, and the over-limit case in the earlier steps of the same fixture is the only rejection AWS makes here.
  Emulator: answers HTTP 400 and emits no SendBulkTemplatedEmailResponse body at all (replay: "status: expected 200, got 400; $.SendBulkTemplatedEmailResponse: missing"), i.e. the same validation that rejects the over-limit value in the preceding steps also fires for the accepted-size value, so the bound is enforced at or below the maximum instead of above it.
  Why: a client that sends replacement data at or near the documented 262144 maximum gets a hard 400 instead of per-destination Success statuses and MessageIds. The send silently never happens, no message id is returned for correlation, and SDK retry/error handling treats a well-formed request as a client fault — bulk templated sending is unusable at the boundary of its own documented limit.
  Fix: the SendBulkTemplatedEmail input validation in the ses service handler — the @length check on TemplateData (DefaultTemplateData and each Destinations[].ReplacementTemplateData) must reject only values strictly longer than 262144 and let the handler proceed to build the per-destination status list for anything within range.
  Traces: ses-send-bulk-templated-email-replacement-data-over-limit-rejected#task#3.

Cause 2 of 2: SendTemplatedEmail refuses a request whose TemplateData is within the modeled length range (fixture ses-send-templated-email-template-data-over-limit-rejected, step task#3).
  AWS: Smithy (com.amazonaws.ses) SendTemplatedEmail.TemplateData is required and targets TemplateData with @length min 0, max 262144. A value of length <= 262144 satisfies the constraint, so the request must be accepted: HTTP 200 with SendTemplatedEmailResponse/SendTemplatedEmailResult containing a generated MessageId. None of the operation's modeled errors applies to an in-range template-data value.
  Emulator: answers HTTP 400 with no SendTemplatedEmailResponse body (replay: "status: expected 200, got 400; $.SendTemplatedEmailResponse: missing") — the same over-strict length bound as Cause 1, on the single-recipient operation.
  Why: a caller rendering a large template (the documented limit is 256 KiB precisely so large JSON replacement payloads are legal) receives a 400 Sender fault for a request AWS accepts, and gets no MessageId, so the email is never sent and cannot be tracked.
  Fix: the SendTemplatedEmail input validation in the ses service handler — the same TemplateData @length comparison; both operations should share one bound check that is exclusive of the maximum.
  Traces: ses-send-templated-email-template-data-over-limit-rejected#task#3.

Note: no open issue covers either cause. The nearby open SES/SESv2 issues (20261026T094653Z-ses-a-cloudformation-stack-declaring-aws-ses-template.md, 20261027T161051Z-sesv2-sns-sqs-sesv2-sendemail-with-content-template-is-refused-501.md) concern template creation via CloudFormation and the sesv2 SendEmail Content.Template path respectively, not the ses (SES v1) templated-send length bound.

## Evidence
Cause 1 — fixture ses-send-bulk-templated-email-replacement-data-over-limit-rejected, step task#3, operation SendBulkTemplatedEmail:
  Expected: HTTP 200, body {'SendBulkTemplatedEmailResponse': {'SendBulkTemplatedEmailResult': {'Status': {'member': {'MessageId': '<shaped-not-asserted>', 'Status': 'Success'}}}, 'ResponseMetadata': {'RequestId': '<shaped-not-asserted>'}}} — Status 'Success' is fixed text, MessageId and RequestId are per-run generated values.
  Actual:   HTTP 400; $.SendBulkTemplatedEmailResponse missing (got None).
  The earlier steps of the same fixture, which submit an OVER-limit ReplacementTemplateData, pass — so the rejection is not a missing check but a check whose bound is wrong.

Cause 2 — fixture ses-send-templated-email-template-data-over-limit-rejected, step task#3, operation SendTemplatedEmail:
  Expected: HTTP 200, body {'SendTemplatedEmailResponse': {'SendTemplatedEmailResult': {'MessageId': '<shaped-not-asserted>'}, 'ResponseMetadata': {'RequestId': '<shaped-not-asserted>'}}} — MessageId/RequestId are per-run values, not asserted literally.
  Actual:   HTTP 400; $.SendTemplatedEmailResponse missing (got None).

Model evidence (smithy_query, services/service-com-amazonaws-ses-simpleemailservice/smithy-model/com-amazonaws-ses-simpleemailservice.json):
  TemplateData: string, @length {min: 0, max: 262144}
  SendTemplatedEmailRequest.TemplateData: required, target TemplateData, length {min 0, max 262144}
  SendBulkTemplatedEmailRequest.DefaultTemplateData: required, length {min 0, max 262144}
  BulkEmailDestination.ReplacementTemplateData: target TemplateData, length {min 0, max 262144}
  Neither operation models an error for an in-range template-data value.

## Steps to Reproduce
1. git_clone() and boot the emulator from the checkout.
2. replay_wire_corpus().
3. Cause 1: fixture ses-send-bulk-templated-email-replacement-data-over-limit-rejected — the fixture's earlier steps submit SendBulkTemplatedEmail with an over-limit ReplacementTemplateData and are correctly refused 400; step task#3 then submits SendBulkTemplatedEmail with template data inside the @length max of 262144 and expects HTTP 200 with one Status member of 'Success' plus a MessageId. The emulator answers 400 with no SendBulkTemplatedEmailResponse.
4. Cause 2: fixture ses-send-templated-email-template-data-over-limit-rejected — step task#3 submits SendTemplatedEmail with TemplateData inside the same 262144 bound and expects HTTP 200 with SendTemplatedEmailResult.MessageId. The emulator answers 400 with no SendTemplatedEmailResponse.
5. Re-replay both fixture#step bindings above after the fix; both must return 200 with the documented result shapes, while the preceding over-limit steps must keep returning 400.
