Issue-Source: trace-sweep-divergence
Issue-Trace: networkmanager-get-sse-connect-refusals
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: networkmanager-get-sse-connect-refusals sse-connect-tgw-attachment-listing-and-unknown-connect networkmanager-create-sse-connect-attachment-refusals networkmanager-delete-sse-connect-refusals networkmanager-sse-connect-routes-unknown-sse-connect networkmanager-sse-connect-tgw-attachment-create-unknown-sse-connect networkmanager-sse-connect-tgw-attachment-delete-unknown-id networkmanager-sse-connect-tgw-attachment-get-unknown-id networkmanager-update-sse-connect-refusals
Issue-Shape-Id: com.amazonaws.networkmanager#NetworkManager
Issue-Key: networkmanager|GetSseConnect|4xx->4xx|$.Message
Issue-Key: networkmanager|CreateSseConnectAttachment|4xx->4xx|$.Message
Issue-Key: networkmanager|DeleteSseConnect|4xx->4xx|$.Message
Issue-Key: networkmanager|GetSseConnectRoutes|4xx->4xx|$.Message
Issue-Key: networkmanager|CreateSseConnectTransitGatewayAttachment|4xx->4xx|$.Message
Issue-Key: networkmanager|CreateSseConnectTransitGatewayAttachment|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: networkmanager|CreateSseConnectTransitGatewayAttachment|4xx->4xx|status
Issue-Key: networkmanager|ListSseConnectTransitGatewayAttachments|4xx->4xx|$.Message
Issue-Key: networkmanager|DeleteSseConnectTransitGatewayAttachment|4xx->4xx|$.Message
Issue-Key: networkmanager|GetSseConnectTransitGatewayAttachment|4xx->4xx|$.Message
Issue-Key: networkmanager|UpdateSseConnect|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.networkmanager#NetworkManager
Issue-Trace-Services: com.amazonaws.networkmanager#NetworkManager
Issue-Commit: e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7

# networkmanager SSE Connect not-found refusals return the generic Resource not found message, and one returns ValidationException instead of 404

> _Note: this issue was identified against the code base at commit `e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSseConnect

## Description
Nine net-new root causes from the wire replay, one per SSE Connect operation whose not-found refusal diverges. They share one fault: every handler raises the service's shared generic not-found (crate::state::resource_not_found, Message "Resource not found.") where AWS emits a message naming the resource kind and id, and one operation raises the wrong error class entirely. Each cause must be closed before this issue is submitted. No open networkmanager issue covers any of them.

Shared AWS shape: Smithy: ResourceNotFoundException (HTTP 404) requires Message, ResourceId and ResourceType. Recorded behavior for this resource family: the message names the resource — "SSE Connect <sse-connect-id> not found." for an SSE connect and "SSE Connect transit gateway attachment <sse-connect-tgw-attach-id> not found." for one of its transit gateway attachments. Fixed text: "SSE Connect " / "SSE Connect transit gateway attachment " plus " not found."; the one variable part is the id taken from the request (from the path label, the query parameter, or parsed out of the ARN the body carries). ResourceId/ResourceType are already correct in the emulator; only the message (and, in cause 5, the status and error class) diverges.

Cause 1 of 9: GetSseConnect — Smithy: GET /sse-connects/{SseConnectId}, SseConnectId pattern ^sse-connect-[0-9a-f]{8,17}$, models ResourceNotFoundException (404). Emulator: 404 with Message "Resource not found." instead of "SSE Connect <id> not found.". Traces: networkmanager-get-sse-connect-refusals#task#1 (cluster also covers sse-connect-tgw-attachment-listing-and-unknown-connect#task#5).

Cause 2 of 9: CreateSseConnectAttachment — Smithy: POST /sse-connect-attachments, required SseConnectArn (pattern ^arn:aws[a-z-]*:networkmanager::[0-9]{12}:sse-connect/sse-connect-[0-9a-f]{8,17}$), models ResourceNotFoundException (404). AWS names the sse-connect id carried inside that ARN. Emulator: Message "Resource not found.". Traces: networkmanager-create-sse-connect-attachment-refusals#task#1.

Cause 3 of 9: DeleteSseConnect — Smithy: DELETE /sse-connects/{SseConnectId}, models ResourceNotFoundException (404). Emulator: Message "Resource not found.". Traces: networkmanager-delete-sse-connect-refusals#task#1.

Cause 4 of 9: GetSseConnectRoutes — Smithy: POST /sse-connects/{SseConnectId}/routes, models ResourceNotFoundException (404). Emulator: Message "Resource not found.". Traces: networkmanager-sse-connect-routes-unknown-sse-connect#task#1.

Cause 5 of 9: CreateSseConnectTransitGatewayAttachment answers 400 ValidationException for an unknown SSE connect instead of 404 ResourceNotFoundException. AWS: Smithy: POST /sse-connect-tgw-attachments models BOTH ValidationException (400) and ResourceNotFoundException (404); recorded behavior for a well-formed SseConnectId that names no connect is 404 with "SSE Connect <id> not found.". Emulator: 400 with x-amzn-errortype ValidationException and Message "Sse connect not found." — wrong status, wrong error class, and a message whose capitalization is not AWS's. Why: a client branching on ResourceNotFoundException/404 to decide "create the connect first" never takes that branch and instead treats its own request as malformed. Fix: this handler's SSE-connect lookup must raise the modeled not-found rather than a ValidationException. Traces: networkmanager-sse-connect-tgw-attachment-create-unknown-sse-connect#task#4.

Cause 6 of 9: ListSseConnectTransitGatewayAttachments — Smithy: GET /sse-connect-tgw-attachments with query sseConnectId, models ResourceNotFoundException (404); the filter names a RESOURCE, so an unknown one is refused rather than returning an empty page. Emulator: status 404 correct, Message "Resource not found." instead of "SSE Connect <id> not found.". Traces: networkmanager-sse-connect-tgw-attachment-create-unknown-sse-connect#task#5 (cluster also covers sse-connect-tgw-attachment-listing-and-unknown-connect#task#4).

Cause 7 of 9: DeleteSseConnectTransitGatewayAttachment — Smithy: DELETE /sse-connect-tgw-attachments/{SseConnectTransitGatewayAttachmentId} (pattern ^sse-connect-tgw-attach-[0-9a-f]{17}$), models ResourceNotFoundException (404). Emulator: Message "Resource not found." instead of "SSE Connect transit gateway attachment <id> not found.". Traces: networkmanager-sse-connect-tgw-attachment-delete-unknown-id#task#2.

Cause 8 of 9: GetSseConnectTransitGatewayAttachment — Smithy: GET /sse-connect-tgw-attachments/{SseConnectTransitGatewayAttachmentId}, models ResourceNotFoundException (404). Emulator: Message "Resource not found.". Traces: networkmanager-sse-connect-tgw-attachment-get-unknown-id#task#1.

Cause 9 of 9: UpdateSseConnect — Smithy: PATCH /sse-connects/{SseConnectId}, models ResourceNotFoundException (404). Emulator: Message "Resource not found.". Traces: networkmanager-update-sse-connect-refusals#task#1.

Why (shared): the message is part of the refusal's contract. Clients, SDK retry/branch logic and operators distinguish "this SSE connect does not exist" from "this attachment does not exist" by it, and a caller fanning requests out over several ids gets responses it cannot attribute. Cause 5 additionally misclassifies the failure, which changes which error branch an SDK takes.

Fix (shared): the shared not-found constructor in the service's state module (crate::state::resource_not_found, called with a resource-kind token such as SSE_CONNECT_KIND) must render AWS's per-kind message template instead of the fixed "Resource not found.", and the CreateSseConnectTransitGatewayAttachment handler must raise the not-found class rather than ValidationException.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator. Eight clusters are 404/404 with only $.Message diverging, expected 'SSE Connect <id> not found.' or 'SSE Connect transit gateway attachment <id> not found.', got 'Resource not found.':
- GetSseConnect networkmanager-get-sse-connect-refusals#task#1 (+ sse-connect-tgw-attachment-listing-and-unknown-connect#task#5)
- CreateSseConnectAttachment networkmanager-create-sse-connect-attachment-refusals#task#1
- DeleteSseConnect networkmanager-delete-sse-connect-refusals#task#1
- GetSseConnectRoutes networkmanager-sse-connect-routes-unknown-sse-connect#task#1
- ListSseConnectTransitGatewayAttachments networkmanager-sse-connect-tgw-attachment-create-unknown-sse-connect#task#5 (+ sse-connect-tgw-attachment-listing-and-unknown-connect#task#4)
- DeleteSseConnectTransitGatewayAttachment networkmanager-sse-connect-tgw-attachment-delete-unknown-id#task#2
- GetSseConnectTransitGatewayAttachment networkmanager-sse-connect-tgw-attachment-get-unknown-id#task#1
- UpdateSseConnect networkmanager-update-sse-connect-refusals#task#1

Cause 5 — CreateSseConnectTransitGatewayAttachment networkmanager-sse-connect-tgw-attachment-create-unknown-sse-connect#task#4: status expected 404, got 400; $.Message expected 'SSE Connect <id> not found.', got 'Sse connect not found.'; $headers.x-amzn-errortype got 'ValidationException'.

Source: the handlers build the refusal with crate::state::resource_not_found(crate::state::SSE_CONNECT_KIND, &input.sse_connect_id) (see services/service-com-amazonaws-networkmanager-networkmanager/src/ops/get_sse_connect.rs lines 156-165), and that constructor yields the fixed message. The sse-connect ids in the recordings are that run's values; the requirement is the template.

## Steps to Reproduce
1. Replay the simparity-wire-aws-v1 fixtures listed in trace_ids.
2. By hand, with no SSE connects created, call each of GetSseConnect, DeleteSseConnect, UpdateSseConnect, GetSseConnectRoutes with SseConnectId="sse-connect-<17 hex digits>"; ListSseConnectTransitGatewayAttachments with the same id as the sseConnectId query; CreateSseConnectAttachment with SseConnectArn naming that id — expect 404 ResourceNotFoundException with Message "SSE Connect <that id> not found.".
3. Call CreateSseConnectTransitGatewayAttachment(SseConnectId=<that id>, TransitGatewayArn=<any>) — expect 404 ResourceNotFoundException "SSE Connect <id> not found.", not 400 ValidationException "Sse connect not found.".
4. Call GetSseConnectTransitGatewayAttachment / DeleteSseConnectTransitGatewayAttachment with SseConnectTransitGatewayAttachmentId="sse-connect-tgw-attach-<17 hex digits>" — expect 404 "SSE Connect transit gateway attachment <id> not found.".
