Issue-Source: trace-sweep-divergence
Issue-Trace: networkmanager-context-store-transit-gateway-association
Issue-Step: task#13
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: networkmanager-context-store-transit-gateway-association networkmanager-context-store-transit-gateway-association-lifecycle networkmanager-context-store-lifecycle-and-context-reads
Issue-Shape-Id: com.amazonaws.networkmanager#NetworkManager
Issue-Key: networkmanager|AssociateContextStore|4xx->2xx|$.Message
Issue-Key: networkmanager|AssociateContextStore|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: networkmanager|AssociateContextStore|4xx->2xx|status
Issue-Key: networkmanager|GetContextStoreAssociation|4xx->4xx|$.Message
Issue-Key: networkmanager|ListContextChanges|4xx->2xx|$.Message
Issue-Key: networkmanager|ListContextChanges|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: networkmanager|ListContextChanges|4xx->2xx|status
Issue-Related: 20261217T030949Z-networkmanager-purges-a-deleted-context-store-instead-of.md
Issue-Finder-Service: com.amazonaws.networkmanager#NetworkManager
Issue-Trace-Services: com.amazonaws.networkmanager#NetworkManager
Issue-Commit: e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7

# networkmanager context-store association and context-change refusals answer the wrong status and wrong message

> _Note: this issue was identified against the code base at commit `e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateContextStore

## Description
Four net-new root causes from the wire replay on the context-store association and context-read paths. They share one fault: the refusals these operations owe a caller are either not raised at all or carry a message the service never emits. Each must be closed before this issue is submitted. No open networkmanager issue covers any of them; the companion issue filed from this same sweep about the DELETED context-store state covers the lifecycle reads, not these.

Cause 1 of 4: AssociateContextStore re-associating the same transit gateway succeeds with 200 instead of being refused.
AWS: Smithy: AssociateContextStore (POST /context-stores/{ContextStoreId}/associations) takes ContextStoreId and TransitGatewayArn and models ValidationException (400), ConflictException (409) and ResourceNotFoundException (404). Recorded behavior: associating a transit gateway that is ALREADY associated with that context store is refused 400 with Message "Association <context-store-id> to <transit-gateway-arn> already exists." — fixed text "Association ", " to " and " already exists."; the variable parts are the context store id from the path and the transit gateway ARN from the request body.
Emulator: answers HTTP 200 with a ContextStoreAssociation, no Message and no x-amzn-errortype — the duplicate association is silently (re-)created.
Why: a client that treats a successful associate as "this is the only association" will create what it believes are distinct associations, and reconciliation loops never learn that the association already existed; the state the emulator then holds for that gateway is whatever the last call wrote.
Fix: the AssociateContextStore handler's precondition — look up an existing association for (ContextStoreId, TransitGatewayArn) and raise the modeled refusal with AWS's message before writing.
Traces: networkmanager-context-store-transit-gateway-association#task#13.

Cause 2 of 4: DeleteContextStore's "has associations" refusal uses a different message and does not name the associations.
AWS: Smithy: DeleteContextStore models ValidationException (400). Recorded behavior: deleting a context store that still has associations is refused 400 with Message "Context Store has undeleted associations: <transit-gateway-arn>[, <arn> ...]." — fixed text "Context Store has undeleted associations: " and the trailing "."; the variable part is the list of the ARNs still associated, read from the emulator's own state.
Emulator: answers 400 (status correct) with Message "Context Store cannot be deleted due to an existing context store association associated with it." — a different sentence that names no association.
Why: the caller's remedy is to disassociate the named gateways; AWS's message tells it which, the emulator's does not, and any client matching the documented wording fails to classify the refusal.
Fix: the DeleteContextStore handler's association precondition — build the message from the live association list.
Traces: networkmanager-context-store-transit-gateway-association#task#14 (cluster also covers networkmanager-context-store-transit-gateway-association-lifecycle#task#12).

Cause 3 of 4: GetContextStoreAssociation's not-found message is the generic one.
AWS: Smithy: GetContextStoreAssociation (GET /context-stores/{ContextStoreId}/associations/{TransitGatewayArn}) models ResourceNotFoundException (404), whose shape requires Message, ResourceId and ResourceType. Recorded behavior: reading an association that was deleted or never created answers 404 with Message "Association <context-store-id> to <transit-gateway-arn> was deleted or does not exist." — fixed text "Association ", " to " and " was deleted or does not exist."; variable parts taken from the request path.
Emulator: 404 with Message "Resource not found.".
Why: callers that surface or match the message lose which association the refusal is about; in a loop over several gateways the responses become indistinguishable.
Fix: the shared not-found constructor (crate::state::resource_not_found in the service's state module) must render the per-resource message for a context-store association.
Traces: networkmanager-context-store-transit-gateway-association#task#17 (cluster also covers networkmanager-context-store-transit-gateway-association-lifecycle#task#15).

Cause 4 of 4: ListContextChanges answers 200 for a store that has no contexts, where AWS refuses with 404.
AWS: Smithy: ListContextChanges (GET /context-stores/{ContextStoreId}/context-changes, required query fromVersionId) models ResourceNotFoundException (404). Recorded behavior: when the addressed context store holds no contexts at all, the request is refused 404 with Message "No contexts found for context store: <context-store-id>" — fixed text "No contexts found for context store: ", the variable part being the store id from the request path (note: no trailing period).
Emulator: answers HTTP 200 with no Message and no x-amzn-errortype.
Why: a client diffing context versions cannot distinguish "no changes between these versions" from "this store has no context data to diff", so it treats an unpopulated store as an up-to-date one.
Fix: the ListContextChanges handler's precondition — refuse with the modeled not-found when the store has no contexts, before paginating.
Traces: networkmanager-context-store-lifecycle-and-context-reads#task#8.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator:

Cause 1 — networkmanager-context-store-transit-gateway-association task#13 AssociateContextStore: status expected 400, got 200; $.Message missing (expected 'Association <context-store-id> to <tgw-arn> already exists.'); $headers.x-amzn-errortype missing.

Cause 2 — same fixture task#14 DeleteContextStore (400/400): $.Message expected 'Context Store has undeleted associations: <tgw-arn>.', got 'Context Store cannot be deleted due to an existing context store association associated with it.' (cluster also covers networkmanager-context-store-transit-gateway-association-lifecycle#task#12).

Cause 3 — same fixture task#17 GetContextStoreAssociation (404/404): $.Message expected 'Association <context-store-id> to <tgw-arn> was deleted or does not exist.', got 'Resource not found.' (cluster also covers ...-lifecycle#task#15).

Cause 4 — networkmanager-context-store-lifecycle-and-context-reads task#8 ListContextChanges: status expected 404, got 200; $.Message missing (expected 'No contexts found for context store: <context-store-id>'); x-amzn-errortype missing.

(The context-store ids and transit-gateway ARNs in the recordings are that run's values; the requirement is the status, error code and message template with values taken from the request and the emulator's own state.)

## Steps to Reproduce
1. Replay the simparity-wire-aws-v1 fixtures networkmanager-context-store-transit-gateway-association, networkmanager-context-store-transit-gateway-association-lifecycle and networkmanager-context-store-lifecycle-and-context-reads.
2. By hand: create a context store in a global network and a transit gateway; AssociateContextStore(ContextStoreId, TransitGatewayArn); call it again with the same ARN — expect 400 "Association <id> to <arn> already exists.".
3. With that association live, DeleteContextStore — expect 400 "Context Store has undeleted associations: <arn>.".
4. DisassociateContextStore, then GetContextStoreAssociation for the same pair — expect 404 "Association <id> to <arn> was deleted or does not exist.".
5. On a freshly created context store with no contexts, ListContextChanges(ContextStoreId, fromVersionId=<any>) — expect 404 "No contexts found for context store: <id>", not 200.
