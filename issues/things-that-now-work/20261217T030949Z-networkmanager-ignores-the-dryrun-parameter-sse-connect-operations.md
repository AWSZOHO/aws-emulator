Issue-Source: trace-sweep-divergence
Issue-Trace: networkmanager-delete-sse-connect-refusals
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: networkmanager-delete-sse-connect-refusals networkmanager-sse-connect-tgw-attachment-create-unknown-sse-connect networkmanager-sse-connect-tgw-attachment-delete-unknown-id networkmanager-update-sse-connect-refusals
Issue-Shape-Id: com.amazonaws.networkmanager#NetworkManager
Issue-Key: networkmanager|DeleteSseConnect|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: networkmanager|DeleteSseConnect|4xx->4xx|status
Issue-Key: networkmanager|DeleteSseConnectTransitGatewayAttachment|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: networkmanager|DeleteSseConnectTransitGatewayAttachment|4xx->4xx|status
Issue-Key: networkmanager|UpdateSseConnect|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: networkmanager|UpdateSseConnect|4xx->4xx|status
Issue-Related: 20261217T030949Z-networkmanager-sse-connect-not-found-refusals-return-the.md
Issue-Finder-Service: com.amazonaws.networkmanager#NetworkManager
Issue-Trace-Services: com.amazonaws.networkmanager#NetworkManager
Issue-Commit: e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7

# networkmanager ignores the DryRun parameter: SSE Connect operations never answer 412 DryRunOperation

> _Note: this issue was identified against the code base at commit `e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteSseConnect

## Description
Four net-new root causes from the wire replay, one per SSE Connect operation that models DryRun. They share one fault: the emulator does not implement DryRun at all — it proceeds into the handler and answers whatever that handler answers, instead of the 412 DryRunOperation refusal AWS returns without performing the request. Each must be closed before this issue is submitted. No open networkmanager issue covers any of them.

Shared AWS shape: Smithy: DryRunOperation is a modeled error with httpError 412 and a required Message, documented as "You have the required permissions. You specified the DryRun parameter, so the request didn't run." Recorded behavior: when DryRun is set and the caller is permitted, the service answers 412 DryRunOperation with the message "Request would have succeeded, but DryRun flag is set." — entirely fixed text, no variable part. The recorded steps show DryRun is evaluated BEFORE the addressed resource is resolved: each names an id that does not exist and still receives the 412.

Cause 1 of 4: DeleteSseConnect(DryRun=true) — Smithy: DELETE /sse-connects/{SseConnectId} with httpQuery dryRun; models DryRunOperation (412). Emulator: 404 ResourceNotFoundException "Resource not found.", x-amzn-errortype ResourceNotFoundException. Traces: networkmanager-delete-sse-connect-refusals#task#2.

Cause 2 of 4: CreateSseConnectTransitGatewayAttachment(DryRun=true) — Smithy: POST /sse-connect-tgw-attachments, DryRun boolean in the body; models DryRunOperation (412). Emulator: 400 ValidationException "Sse connect not found.". Traces: networkmanager-sse-connect-tgw-attachment-create-unknown-sse-connect#task#3.

Cause 3 of 4: DeleteSseConnectTransitGatewayAttachment(dryRun=true) — Smithy: DELETE /sse-connect-tgw-attachments/{SseConnectTransitGatewayAttachmentId} with httpQuery dryRun; models DryRunOperation (412). Emulator: 404 ResourceNotFoundException "Resource not found.". Traces: networkmanager-sse-connect-tgw-attachment-delete-unknown-id#task#1.

Cause 4 of 4: UpdateSseConnect(DryRun=true) — Smithy: PATCH /sse-connects/{SseConnectId}, DryRun boolean in the body; models DryRunOperation (412). Emulator: 404 ResourceNotFoundException "Resource not found.". Traces: networkmanager-update-sse-connect-refusals#task#2.

Why: DryRun is a feasibility/permission probe. A client that sets it expects a 412 meaning "this would have worked" and treats any other status as "it would not"; here every probe reports failure, so callers that gate a change on a successful dry run never proceed. The converse is worse: because the flag is ignored rather than handled, a DryRun request against a resource that DOES exist is executed — the emulator performs the delete or update the caller explicitly asked it not to perform.

Fix: the DryRun handling these four handlers share — the input's DryRun member must short-circuit with the modeled DryRunOperation error (412, fixed message) before the handler resolves the addressed resource or writes any state. Putting it in one shared helper the four operations call keeps them from drifting.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator; every step sets DryRun and expects 412 with $.Message 'Request would have succeeded, but DryRun flag is set.':

Cause 1 — networkmanager-delete-sse-connect-refusals task#2 DeleteSseConnect: status expected 412, got 404; got Message 'Resource not found.'; x-amzn-errortype 'ResourceNotFoundException'.
Cause 2 — networkmanager-sse-connect-tgw-attachment-create-unknown-sse-connect task#3 CreateSseConnectTransitGatewayAttachment: status expected 412, got 400; got Message 'Sse connect not found.'; x-amzn-errortype 'ValidationException'.
Cause 3 — networkmanager-sse-connect-tgw-attachment-delete-unknown-id task#1 DeleteSseConnectTransitGatewayAttachment: status expected 412, got 404; got 'Resource not found.'.
Cause 4 — networkmanager-update-sse-connect-refusals task#2 UpdateSseConnect: status expected 412, got 404; got 'Resource not found.'.

In all four the recording shows AWS answering 412 even though the addressed id does not exist, which is what establishes that DryRun is evaluated ahead of resource resolution.

## Steps to Reproduce
1. Replay the simparity-wire-aws-v1 fixtures networkmanager-delete-sse-connect-refusals, networkmanager-update-sse-connect-refusals, networkmanager-sse-connect-tgw-attachment-create-unknown-sse-connect and networkmanager-sse-connect-tgw-attachment-delete-unknown-id.
2. By hand: call DeleteSseConnect(SseConnectId="sse-connect-<17hex>", DryRun=true), UpdateSseConnect(SseConnectId="sse-connect-<17hex>", DryRun=true), CreateSseConnectTransitGatewayAttachment(SseConnectId="sse-connect-<17hex>", TransitGatewayArn=<any>, DryRun=true) and DeleteSseConnectTransitGatewayAttachment(SseConnectTransitGatewayAttachmentId="sse-connect-tgw-attach-<17hex>", DryRun=true) — each must answer 412 DryRunOperation with "Request would have succeeded, but DryRun flag is set.".
3. Create a real SSE connect and call DeleteSseConnect on it with DryRun=true, then GetSseConnect — the connect must still exist.
