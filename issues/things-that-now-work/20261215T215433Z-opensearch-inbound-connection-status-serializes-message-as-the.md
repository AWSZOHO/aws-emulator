Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-cross-cluster-inbound-reject
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-cross-cluster-inbound-reject
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|RejectInboundConnection|2xx->2xx|$.Connection.ConnectionStatus.Message
Issue-Key: opensearch|DescribeInboundConnections|2xx->2xx|$.Connections[*].ConnectionStatus.Message
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 1d98fbe1e6db24777f2d645d2e5a20487170bb3c

# opensearch inbound connection status serializes Message as the literal string "None"

> _Note: this issue was identified against the code base at commit `1d98fbe1e6db24777f2d645d2e5a20487170bb3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RejectInboundConnection

## Description
Every InboundConnectionStatus the emulator serializes carries a Message member whose value is the four-character placeholder string "None" instead of the member being absent/null. This is a serializer-level leak of an internal null sentinel, not a per-operation bug: it reproduces on both the write path (RejectInboundConnection) and the read path (DescribeInboundConnections) of the same cross-cluster inbound connection. 2 causes.

Cause 1 of 2 — RejectInboundConnection reports Connection.ConnectionStatus.Message as the string "None".
AWS: Smithy: InboundConnection.ConnectionStatus targets InboundConnectionStatus {StatusCode: InboundConnectionStatusCode (enum), Message: ConnectionStatusMessage (string), doc "Information about the connection."}. Message is an optional informational string; when the service has no information to attach to the status it omits the member entirely, so a JSON-1.1 client deserializes it as absent/null. The recorded response for the reject step carries ConnectionStatus with StatusCode set and NO Message member. recorded behavior only for the exact set of statuses that do carry a Message — the model does not enumerate them.
Emulator: emits ConnectionStatus.Message as the JSON string "None" — a non-empty string with the literal text None, i.e. Python's None rendered through string formatting rather than being dropped from the payload.
Why: Message is a free-text field clients surface to an operator or log verbatim. A client that tests `if status.message:` sees a truthy value and reports "connection status: None" as if the service had explained something, and any client that pattern-matches or localizes the message text branches on a value AWS never sends. A strongly typed SDK also records a present optional where AWS records an absent one, so round-tripping the structure back into a request or a cached view changes it.
Fix: the InboundConnectionStatus projection/serializer in the opensearch crate's cross-cluster connection code — an unset Message must be omitted from the serialized structure, never stringified. The same sentinel-to-string conversion should be audited for every optional string in that serializer.
Traces: opensearch-cross-cluster-inbound-reject#task#7.

Cause 2 of 2 — DescribeInboundConnections reports Connections[].ConnectionStatus.Message as the string "None".
AWS: as cause 1, under Connections[].ConnectionStatus.Message; the recorded list response omits Message on the listed connection.
Emulator: emits the literal string "None" on the listed connection's status.
Why: as cause 1, and here it is amplified — the listing is what a client polls to render the inbound-connection table, so every row shows a fabricated status message.
Fix: as cause 1; listed as its own cause because it is a distinct read-path step a fixer must re-replay to confirm the omission holds on the list projection as well as the single-connection response.
Traces: opensearch-cross-cluster-inbound-reject#task#8.

Related but NOT covering: the open issue 20261209T121148Z-opensearch-cross-cluster-reject-path-refuses-a-pending.md covers RejectInboundConnection#task#10 (a 409 refusal with no Connection body) and the missing OutboundConnection.ConnectionProperties. It does not carry the replay keys for task#7 or task#8 and says nothing about the stringified Message sentinel, so these two causes are net-new.

## Evidence
Cause 1 (opensearch-cross-cluster-inbound-reject#task#7, RejectInboundConnection, status 200 expected and 200 returned): $.Connection.ConnectionStatus.Message — type_mismatch, expected None (member absent/null in the recorded response), got 'None' (a JSON string whose content is the four characters N-o-n-e).
Cause 2 (opensearch-cross-cluster-inbound-reject#task#8, DescribeInboundConnections, status 200 expected and 200 returned): $.Connections[0].ConnectionStatus.Message — type_mismatch, expected None, got 'None'.
In both cases the HTTP status, the error-free outcome and every other member of ConnectionStatus match; the only divergence is that an unset optional string is serialized as the text "None" rather than omitted. The fixed part of the requirement is the member's absence when the service has no status information; nothing about the connection id, domain names, account or region in the recording is part of it.

## Steps to Reproduce
With two OpenSearch domains in one account/region and a cross-cluster inbound connection in PENDING_ACCEPTANCE:
1. Call RejectInboundConnection for that connection id and read $.Connection.ConnectionStatus — the Message member must be absent (null), not the string "None" (opensearch-cross-cluster-inbound-reject#task#7).
2. Call DescribeInboundConnections and read $.Connections[0].ConnectionStatus — likewise the Message member must be absent, not the string "None" (opensearch-cross-cluster-inbound-reject#task#8).
