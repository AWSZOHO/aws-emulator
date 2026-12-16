Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-peer-domains-connection-dry-run-and-package-listing
Issue-Step: task#16
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-peer-domains-connection-dry-run-and-package-listing
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: es|DescribeInboundConnections|2xx->2xx|$.Connections[*].ConnectionStatus.Message
Issue-Key: es|DeleteInboundConnection|2xx->2xx|$.Connection.ConnectionStatus.Message
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 2dd4b8e582ecd43aeea5a74c46e5d786daa0f7a8

# es: inbound cross-cluster connection responses omit ConnectionStatus.Message

> _Note: this issue was identified against the code base at commit `2dd4b8e582ecd43aeea5a74c46e5d786daa0f7a8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInboundConnections

## Description
Every response that serializes an InboundConnection drops the ConnectionStatus.Message member. The member is part of the modeled status structure and AWS always emits it alongside StatusCode; the emulator emits StatusCode only, so the status object a client deserializes has one member where AWS has two. 2 causes, both on the inbound cross-cluster connection surface of the service answering on the `es` endpoint (the OpenSearch Service API).

Cause 1 of 2: DescribeInboundConnections omits Connections[].ConnectionStatus.Message.
AWS: Smithy (com.amazonaws.opensearch): InboundConnection.ConnectionStatus targets InboundConnectionStatus {StatusCode: InboundConnectionStatusCode (PENDING_ACCEPTANCE|APPROVED|PROVISIONING|ACTIVE|REJECTING|REJECTED|DELETING|DELETED), Message: ConnectionStatusMessage, documented "Information about the connection."}. The recording shows AWS serializing Message on every listed inbound connection: for a connection carrying no status detail the member is PRESENT and carries the fixed literal text "None" (recorded behavior only for that placeholder text; the requirement the model states is that the Message member is serialized, with the status detail for the connection's current StatusCode as its value). Status 200 on both sides.
Emulator: the member is absent from each element of $.Connections[] -- replay reports `$.Connections[0].ConnectionStatus.Message: missing (expected 'None', got None)`.
Why: a client that reads ConnectionStatus.Message to surface why a cross-cluster connection is pending, rejecting or deleting gets a null where AWS always gives it a string; strongly-typed SDK consumers and UIs that render the status detail show nothing, and code that branches on the message being non-null takes the wrong branch.
Fix: the InboundConnectionStatus projection used by the DescribeInboundConnections handler's response serializer in the opensearch service crate -- Message must be populated from the connection's stored status detail, not dropped.
Traces: opensearch-peer-domains-connection-dry-run-and-package-listing#task#16 (cluster also covers #task#18).

Cause 2 of 2: DeleteInboundConnection omits Connection.ConnectionStatus.Message.
AWS: same shape, reached through DeleteInboundConnection's output member Connection (an InboundConnection). On delete the connection moves to StatusCode DELETING and AWS serializes Message with it; the recording shows the member present with the same fixed placeholder text "None". Status 200 on both sides.
Emulator: the member is absent -- replay reports `$.Connection.ConnectionStatus.Message: missing (expected 'None', got None)`.
Why: the delete response is the only confirmation the caller gets for the transition, so a client that logs or asserts on the returned status detail records an empty field where AWS returns text.
Fix: as cause 1, on the delete path's InboundConnection serialization; listed separately because it is a distinct step a fixer must re-replay.
Traces: opensearch-peer-domains-connection-dry-run-and-package-listing#task#17.

Not covered by the open issue 20261209T121148Z-opensearch-cross-cluster-reject-path-refuses-a-pending.md: that issue is about RejectInboundConnection answering 409 and about OutboundConnection.ConnectionProperties being omitted, and its replay key names fixture opensearch-cross-cluster-inbound-reject -- neither of the steps here is exercised by it.

## Evidence
Cause 1 (DescribeInboundConnections, expected 200 / got 200): $.Connections[0].ConnectionStatus.Message: missing (expected 'None', got None). Fixed text of the recorded value: the literal string "None"; no variable part. The member itself is never serialized by the emulator, for any element of Connections[].
Cause 2 (DeleteInboundConnection, expected 200 / got 200): $.Connection.ConnectionStatus.Message: missing (expected 'None', got None). Same omission on the single Connection member.
In both cases StatusCode is serialized correctly and the HTTP status matches; the whole divergence is the missing Message member of InboundConnectionStatus.

## Steps to Reproduce
With a cross-cluster peering between two domains in the account/region (fixture opensearch-peer-domains-connection-dry-run-and-package-listing):
1. Create the outbound connection and let the matching inbound connection exist.
2. Call DescribeInboundConnections and read Connections[0].ConnectionStatus -- AWS returns both StatusCode and Message; the emulator returns StatusCode only (step task#16, same divergence again at task#18).
3. Call DeleteInboundConnection for that connection id and read Connection.ConnectionStatus -- AWS returns StatusCode DELETING together with Message; the emulator omits Message (step task#17).
