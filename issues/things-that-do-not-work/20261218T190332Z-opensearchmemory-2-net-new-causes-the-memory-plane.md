Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: opensearchmemory.memory-access-rejected-outside-its-actor-and-strategy
Issue-Shape-Id: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Key: opensearchmemory.memory-access-rejected-outside-its-actor-and-strategy|run#13|AssertionError|assert got == ("ResourceNotFoundException", _NOT_FOUND_READ), (
Issue-Finder-Service: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Trace-Services: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Commit: 5625d75555938cf83705f95b679848663f168198

# opensearchmemory: 2 net-new causes — the memory-plane not-found refusal message is emulator-authored (and discloses the requested ids), and DeleteMemory is still an unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `5625d75555938cf83705f95b679848663f168198`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMemory, DeleteMemory

## Description
Two net-new root causes in the opensearchmemory emulator's memory plane, both grounded in the failing behavioral check opensearchmemory.memory-access-rejected-outside-its-actor-and-strategy. A fixer must close BOTH before submitting. Neither is covered by an existing open issue: 20261216T225953Z-opensearchmemory-4-net-new-causes-clienttoken-conflict-and.md and 20261217T171113Z-opensearchmemory-not-found-and-conflict-refusals-answer-the-modeled.md describe the SPACE-not-found and EVENT-not-found refusal wordings (crate::state::space_not_found and the event plane) and carry no key for the MEMORY-not-found payload or for DeleteMemory; the open stub issues cover SearchMemories, UpdateSpace, ListMemories and DeleteEvent only.

Cause 1 of 2 — GetMemory's not-found refusal carries emulator-authored text and echoes the ids the request supplied (GetMemory, and every read of a memory the space does not serve).
AWS: Smithy: GetMemory models ResourceNotFoundException (errorKind client, httpError 404); the actorId and strategyName member docs state that a scope that does not match the stored memory fails "with ResourceNotFoundException, as if the memory did not exist", and the operation doc states that a never-existing, still-indexing or expired memory "reads as not found ... the same answer as for an ID that does not exist". Recorded behavior: that refusal's message is exactly "No memory with the requested id exists in the space." — the WHOLE string is fixed text; no spaceId, memoryId, actorId or strategyName is interpolated into it, because the service deliberately does not disclose which memory (or whose) was asked for. The same check asserts this identical message for the owner's read of a memory that was deleted, so it is the wording for this whole refusal class and not one recording's text. The sibling refusal from DeleteMemory uses a DIFFERENT template beginning with the fixed prefix "No memory record ".
Emulator: the error class and 404 are right, but the message is "Memory not found: spaceId=<spaceId>, memoryId=<memoryId>" — fixed text "Memory not found: spaceId=" and ", memoryId=" with the spaceId and memoryId taken from the request spliced in. Produced by crate::state::memories::memory_not_found and lifted by the GetMemory handler for every not-found reason (absent id, scope mismatch, still indexing, expired).
Why: a client that classifies this refusal by message text, or surfaces it to a user, gets wording AWS never emits; worse, an out-of-scope read (another actor's or another strategy's) is answered with the ids the caller guessed echoed back, where AWS answers a scope-free sentence — a caller probing ids can distinguish "exists but not yours" from "does not exist" in a way AWS's answer does not allow.
Fix: the shared memory-not-found refusal payload in the service's state module (crate::state::memories::memory_not_found) as lifted by the memory read/write handlers — not the serializer, and not the scope-matching logic, which is already correct.
Traces: opensearchmemory.memory-access-rejected-outside-its-actor-and-strategy.

Cause 2 of 2 — DeleteMemory is not implemented: it answers the scaffold's NotImplemented instead of deleting the memory or refusing it (DeleteMemory).
AWS: Smithy: DeleteMemory takes spaceId (required), memoryId (required) and the optional actorId/strategyName scope, returns the deleted memoryId (required) and models AccessDeniedException, InternalServerException, ResourceNotFoundException (404), ThrottlingException and ValidationException. A scope outside the memory's owner must be refused ResourceNotFoundException with a message beginning "No memory record " and must leave the memory readable; the owner's scope must delete it and echo back the same memoryId, after which GetMemory stops finding it.
Emulator: services/service-com-amazonaws-opensearchmemory-opensearchmemory/src/ops/delete_memory.rs is still the generated scaffold — handle() binds its arguments and returns crate::scaffolded::Scaffolded::not_implemented("DeleteMemory"), so every call is answered "operation DeleteMemory is scaffolded but not implemented in this emulator" with no state change. The check above stops at Cause 1's assertion before it reaches its first DeleteMemory call, so Cause 1 masks this; fixing Cause 1 alone leaves the same check failing on the stub.
Why: a memory can be created and read but never removed — the scoped-delete refusal contract, the owner delete and any read-after-delete or erasure flow built on DeleteMemory are all unavailable.
Fix: implement the DeleteMemory handler against the space's memory store (scope filter identical to GetMemory's, then removal), returning the deleted memoryId, and drop the SCAFFOLDED marker.
Traces: opensearchmemory.memory-access-rejected-outside-its-actor-and-strategy.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against the emulator.

Cause 1 — [mismatch] opensearchmemory.memory-access-rejected-outside-its-actor-and-strategy, check line 134:
  assert got == ("ResourceNotFoundException", _NOT_FOUND_READ)
  AssertionError: GetMemory scoped to ['actorId'] outside the memory's owner gave ('ResourceNotFoundException', 'Memory not found: spaceId=sp-000000000001, memoryId=mem-000000000001')
  expected: ('ResourceNotFoundException', 'No memory with the requested id exists in the space.')
  actual:   ('ResourceNotFoundException', 'Memory not found: spaceId=<spaceId>, memoryId=<memoryId>')
  The identifiers sp-000000000001 and mem-000000000001 are this run's values spliced into the emulator's template; the requirement is that NO such value appears in the message at all — the expected string is wholly fixed text. The steps preceding the assertion passed: CreateSpace, the poll to ACTIVE, CreateMemory, and the owner's scoped GetMemory returning the stored content, so scoping and the error class are right and only the message diverges.
  Source of the diverging text: services/service-com-amazonaws-opensearchmemory-opensearchmemory/src/state/memories.rs:249-255 (memory_not_found), lifted at src/ops/get_memory.rs:210-215.

Cause 2 — same check, the DeleteMemory steps behind that assertion (check lines 306-321: the two out-of-scope deletes that must be refused with a message starting "No memory record " and leave the memory readable, then the owner's delete that must echo the memoryId):
  services/service-com-amazonaws-opensearchmemory-opensearchmemory/src/ops/delete_memory.rs:166-184 — handle() is the untouched scaffold and returns crate::scaffolded::Scaffolded::not_implemented("DeleteMemory"), i.e. every DeleteMemory call is answered NotImplemented ("operation DeleteMemory is scaffolded but not implemented in this emulator"). No open issue names DeleteMemory (the filed stub issues cover SearchMemories, UpdateSpace, ListMemories, DeleteEvent).

## Steps to Reproduce
Cause 1: CreateSpace(name=<unique>, memoryStrategies=[{type: SEMANTIC, name: 'itinerary-facts', configuration:{consolidationEnabled:false}}, {type: SEMANTIC, name: 'itinerary-recaps', ...}]) and poll GetSpace until status ACTIVE. CreateMemory(spaceId, name='itinerary-facts', actorId=<owner>, content=<text>, sessionId=<unique>) and poll GetMemory(spaceId, memoryId, actorId=<owner>, strategyName='itinerary-facts') until it returns the memory. Now call GetMemory(spaceId, memoryId, actorId=<a different actor>) — and again with strategyName='itinerary-recaps'. Each is refused ResourceNotFoundException with message "Memory not found: spaceId=<spaceId>, memoryId=<memoryId>" instead of the fixed "No memory with the requested id exists in the space.". The same wrong message is returned for a memoryId that was never created and for the owner's read of a memory after it was deleted.

Cause 2: With that memory in place, call DeleteMemory(spaceId, memoryId, actorId=<a different actor>): the emulator answers NotImplemented ("operation DeleteMemory is scaffolded but not implemented in this emulator") instead of ResourceNotFoundException with a message starting "No memory record ". DeleteMemory(spaceId, memoryId, actorId=<owner>, strategyName='itinerary-facts') is answered the same way instead of echoing memoryId and removing the memory.
