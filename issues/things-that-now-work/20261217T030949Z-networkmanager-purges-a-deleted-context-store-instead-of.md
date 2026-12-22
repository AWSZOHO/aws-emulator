Issue-Source: trace-sweep-divergence
Issue-Trace: networkmanager-context-store-lifecycle
Issue-Step: task#11
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: networkmanager-context-store-lifecycle networkmanager-context-store-lifecycle-and-context-reads networkmanager-context-store-lifecycle-deleted-state networkmanager-context-store-recreate-after-delete networkmanager-context-store-transit-gateway-association-lifecycle networkmanager-context-store-transit-gateway-association
Issue-Shape-Id: com.amazonaws.networkmanager#NetworkManager
Issue-Key: networkmanager|GetContextStore|2xx->4xx|$
Issue-Key: networkmanager|GetContextStore|2xx->4xx|$.ContextStore
Issue-Key: networkmanager|GetContextStore|2xx->4xx|$.ContextStore.State
Issue-Key: networkmanager|GetContextStore|2xx->4xx|status
Issue-Key: networkmanager|UpdateContextStore|4xx->4xx|$.Message
Issue-Key: networkmanager|UpdateContextStore|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: networkmanager|UpdateContextStore|4xx->4xx|status
Issue-Key: networkmanager|GetContextStore|4xx->4xx|$.Message
Issue-Key: networkmanager|ListContexts|4xx->4xx|$.Message
Issue-Key: networkmanager|ListContexts|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: networkmanager|ListContexts|4xx->4xx|status
Issue-Key: networkmanager|ListContextStores|2xx->2xx|$.ContextStores[*]
Issue-Key: networkmanager|DeleteContextStore|4xx->4xx|$.Message
Issue-Key: networkmanager|DeleteContextStore|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: networkmanager|DeleteContextStore|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.networkmanager#NetworkManager
Issue-Trace-Services: com.amazonaws.networkmanager#NetworkManager
Issue-Commit: e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7

# networkmanager purges a deleted context store instead of retaining it in State DELETED, so reads 404 and invalid-state refusals never happen

> _Note: this issue was identified against the code base at commit `e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetContextStore

## Description
Seven net-new root causes from the wire replay, all downstream of one behavior the emulator does not implement: after DeleteContextStore, AWS RETAINS the context-store record in State DELETED and keeps answering reads about it, while refusing further operations on it as an invalid-state ValidationException. The emulator removes the record, so every later call answers 404 ResourceNotFoundException "Resource not found.". Each cause must be closed before this issue is submitted. No open networkmanager issue covers any of them.

Cause 1 of 7: GetContextStore on a deleted store answers 404 instead of 200 with State DELETED.
AWS: Smithy: GetContextStore (GET /context-stores/{ContextStoreId}) returns ContextStore {GlobalNetworkId, ContextStoreId, ContextStoreArn, Description, CreatedAt, State, Tags}; ContextStoreState enumerates PENDING, AVAILABLE, UPDATING, DELETING, DELETED — DELETED is a readable state, not an absence. Recorded behavior: after DeleteContextStore the store settles to State "DELETED" and GetContextStore keeps answering 200 with the full record (arn, id, description as last updated, global network id, empty Tags).
Emulator: answers 404 ResourceNotFoundException with Message "Resource not found." (ResourceType "context-store"); the fixture's poll for State DELETED never converges and is cut off at the 180s cap after 37 attempts.
Why: the documented way to confirm a delete completed is to poll GetContextStore until State is DELETED. A client doing that hangs until its own timeout, and cannot distinguish "deleted" from "never existed".
Fix: the context-store state — DeleteContextStore must transition the record (DELETING then DELETED) and leave it readable, rather than removing it from the store.
Traces: networkmanager-context-store-lifecycle#task#11 (cluster also covers networkmanager-context-store-lifecycle-and-context-reads#task#11, networkmanager-context-store-lifecycle-deleted-state#task#7, networkmanager-context-store-recreate-after-delete#task#7 and #task#11, networkmanager-context-store-transit-gateway-association-lifecycle#task#18).

Cause 2 of 7: the same 404 breaks the teardown read of a deleted store.
AWS: as cause 1 — GetContextStore answers 200 for a store in State DELETED.
Emulator: 404 ResourceNotFoundException "Resource not found."; the poll for State DELETED is again capped.
Why: same as cause 1; a fixture or client that waits for the terminal state at teardown never observes it.
Fix: same state change as cause 1 (listed separately because this step is a distinct replay unit a fixer must re-run).
Traces: networkmanager-context-store-transit-gateway-association#teardown#21.

Cause 3 of 7: ListContextStores omits the deleted store.
AWS: Smithy: ListContextStores (GET /context-stores) returns ContextStores of ContextStore. Recorded behavior: the listing still contains the deleted store, with State "DELETED".
Emulator: the listing is empty — the entry is gone.
Why: a client reconciling its inventory sees the store vanish rather than reach a terminal state, so it cannot tell a completed delete from a store it never created, and tag/description history disappears.
Fix: the ListContextStores projection over the context-store state — DELETED records must be included.
Traces: networkmanager-context-store-lifecycle-deleted-state#task#8.

Cause 4 of 7: UpdateContextStore on a deleted store answers 404 instead of the invalid-state refusal.
AWS: Smithy: UpdateContextStore (PATCH /context-stores/{ContextStoreId}) models ValidationException (400) and ResourceNotFoundException (404). Recorded behavior: updating a store in State DELETED is refused 400 ValidationException with Message "Context Store <context-store-id> is in invalid state." — fixed text "Context Store " and " is in invalid state.", the single variable part being the store id from the request path.
Emulator: 404 ResourceNotFoundException, Message "Resource not found.", x-amzn-errortype ResourceNotFoundException.
Why: a client branching on ValidationException/400 to report "this store is already deleted, create a new one" instead sees a not-found and may retry the update believing the id was mistyped.
Fix: the UpdateContextStore handler's state precondition, once the record is retained (cause 1): a record in a non-mutable state must raise the invalid-state ValidationException.
Traces: networkmanager-context-store-lifecycle#task#12.

Cause 5 of 7: ListContexts on a deleted store answers 404 instead of the invalid-state refusal.
AWS: Smithy: ListContexts (GET /context-stores/{ContextStoreId}/contexts) models ValidationException (400) and ResourceNotFoundException (404). Recorded behavior: listing the contexts of a store in State DELETED is refused 400 ValidationException "Context Store <context-store-id> is in invalid state." (same template as cause 4).
Emulator: 404 ResourceNotFoundException "Resource not found.".
Why: same misclassification as cause 4 for the read path — the caller is told the store does not exist when AWS says it exists in a state that cannot serve contexts.
Fix: the ListContexts handler's state precondition.
Traces: networkmanager-context-store-lifecycle-and-context-reads#task#12.

Cause 6 of 7: DeleteContextStore on an already-deleted store answers 404 instead of the invalid-state refusal.
AWS: Smithy: DeleteContextStore (DELETE /context-stores/{ContextStoreId}) models ValidationException (400), ConflictException (409) and ResourceNotFoundException (404). Recorded behavior: deleting a store already in State DELETED is refused 400 ValidationException "Context Store <context-store-id> is in invalid state.".
Emulator: 404 ResourceNotFoundException "Resource not found.".
Why: delete is commonly retried; the retry must be reported as an invalid state on an existing record, not as a missing resource, or idempotency logic draws the wrong conclusion about whether the resource ever existed.
Fix: the DeleteContextStore handler's state precondition.
Traces: networkmanager-context-store-lifecycle-deleted-state#task#9.

Cause 7 of 7: the 404 for an id that never existed carries a generic message instead of naming the store.
AWS: Smithy: ResourceNotFoundException requires Message, ResourceId and ResourceType. Recorded behavior: GetContextStore on a well-formed ContextStoreId (pattern ^context-store-([0-9a-f]{8,17})$) that names no store answers 404 with Message "Context Store <context-store-id> was deleted or does not exist." — fixed text "Context Store " and " was deleted or does not exist.", the variable part being the id from the request path.
Emulator: Message "Resource not found." (status and ResourceId/ResourceType are correct).
Why: clients and operators match or display the documented wording; the generic message loses which store the refusal is about in multiplexed callers.
Fix: the shared not-found constructor used by the context-store handlers (crate::state::resource_not_found in the service's state module) must build the per-resource message AWS words for a context store.
Traces: networkmanager-context-store-lifecycle-and-context-reads#task#9.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (all steps networkmanager):

Cause 1 — networkmanager-context-store-lifecycle task#11 GetContextStore: status expected 200, got 404; expected body {'ContextStore': {..., 'State': 'DELETED', 'Tags': []}}, got {'__type': 'ResourceNotFoundException', 'Message': 'Resource not found.', 'ResourceId': '<context-store-id>', 'ResourceType': 'context-store'}; $.ContextStore.State poll: not in ['DELETED'] after 37 attempt(s), capped at 180s. Cluster of 6 steps across 5 fixtures.

Cause 2 — networkmanager-context-store-transit-gateway-association teardown#21 GetContextStore: status expected 200, got 404, same ResourceNotFoundException body; poll capped at 180s.

Cause 3 — networkmanager-context-store-lifecycle-deleted-state task#8 ListContextStores (200/200): $.ContextStores[0] missing (expected the store with 'State': 'DELETED').

Cause 4 — networkmanager-context-store-lifecycle task#12 UpdateContextStore: status expected 400, got 404; $.Message expected 'Context Store <id> is in invalid state.', got 'Resource not found.'; x-amzn-errortype got 'ResourceNotFoundException'.

Cause 5 — networkmanager-context-store-lifecycle-and-context-reads task#12 ListContexts: status expected 400, got 404; same message divergence.

Cause 6 — networkmanager-context-store-lifecycle-deleted-state task#9 DeleteContextStore: status expected 400, got 404; same message divergence.

Cause 7 — networkmanager-context-store-lifecycle-and-context-reads task#9 GetContextStore (404/404): $.Message expected 'Context Store <id> was deleted or does not exist.', got 'Resource not found.'.

(The context-store ids, arns, descriptions and timestamps in the recordings are that run's values; the requirement is the status, error code and message template.)

## Steps to Reproduce
1. Replay the simparity-wire-aws-v1 fixtures networkmanager-context-store-lifecycle, -lifecycle-and-context-reads, -lifecycle-deleted-state, -recreate-after-delete and -transit-gateway-association(-lifecycle).
2. By hand: CreateContextStore in a global network, wait for AVAILABLE, UpdateContextStore to set a Description, then DeleteContextStore.
3. Poll GetContextStore on that id — expect 200 with ContextStore.State "DELETED" (the emulator answers 404 forever).
4. ListContextStores — expect the deleted store to still be listed with State "DELETED".
5. Call UpdateContextStore, ListContexts and DeleteContextStore on the deleted store — expect 400 ValidationException "Context Store <id> is in invalid state." for each.
6. Call GetContextStore with a well-formed context-store id that was never created — expect 404 ResourceNotFoundException "Context Store <id> was deleted or does not exist.".
