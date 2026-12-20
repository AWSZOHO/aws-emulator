Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: opensearchmemory.create-event-client-token-replay-returns-same-event opensearchmemory.get-space-after-delete-space-rejected-not-found opensearchmemory.get-space-after-delete-rejected-not-found opensearchmemory.event-calls-on-deleted-space-rejected opensearchmemory.list-events-metadata-filter-value-over-256-rejected opensearchmemory.list-events-sixteen-metadata-filters-rejected
Issue-Shape-Id: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Key: opensearchmemory.create-event-client-token-replay-returns-same-event|run#21|AssertionError|assert got == (
Issue-Key: opensearchmemory.get-space-after-delete-space-rejected-not-found|run#16|AssertionError|assert (code, message) == ("ResourceNotFoundException", f"Space not found: {space_id}"), (
Issue-Key: opensearchmemory.get-space-after-delete-rejected-not-found|run#16|AssertionError|assert _not_found(got), f"GetSpace on the deleted space: {got!r}"
Issue-Key: opensearchmemory.event-calls-on-deleted-space-rejected|run#20|AssertionError|assert got == missing, f"GetEvent on the deleted space answered {got!r}, expected {missing!r}"
Issue-Key: opensearchmemory.list-events-metadata-filter-value-over-256-rejected|_wait_active#6|AssertionError|raise AssertionError(f"the space never reached ACTIVE; last status {status!r}")
Issue-Key: opensearchmemory.list-events-sixteen-metadata-filters-rejected|_wait_active#6|AssertionError|raise AssertionError(f"the space never reached ACTIVE; last status {status!r}")
Issue-Finder-Service: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Trace-Services: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Commit: 8835da7893412b2914409d308a74c9408138da0f

# opensearchmemory: 4 net-new causes — clientToken-conflict and space-not-found refusal messages are emulator-authored, and a space CreateSpace just minted never becomes readable

> _Note: this issue was identified against the code base at commit `8835da7893412b2914409d308a74c9408138da0f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEvent, GetSpace, GetEvent, ListEvents

## Description
Four distinct root causes in the opensearchmemory emulator, all grounded in failing behavioral checks. A fixer must close ALL FOUR before submitting.

Cause 1 of 4 — a reused clientToken is refused with an emulator-authored ConflictException message (CreateEvent, and every create that shares the same helper).
AWS: Smithy: CreateEvent.clientToken is @idempotencyToken, @length 1..512, pattern ^[!-~]+$; CreateEvent models ConflictException (errorKind client, httpError 409). The member doc states that reusing the token with different parameters fails with ConflictException. Recorded behavior: that refusal's message is exactly "clientToken reused with different request content" — the whole string is FIXED text; no token, id, name or other request/state value is interpolated into it. The same message is expected by the CreateSpace and CreateMemory token-reuse checks of this suite, so it is the service-wide wording for this error class, not one recording's text.
Emulator: the code and 409 status are right, but the message is "The client token <clientToken> was already used with different parameters. Use a different client token, and then retry." — emulator-authored text that additionally echoes the token back. Produced by crate::state::token_reused.
Why: a client that classifies a token-reuse conflict by message text (or logs/asserts on it, as the AWS-documented wording) sees text AWS never emits, and the echoed token leaks a value AWS's message does not carry.
Fix: the shared refusal payload in the service's state module (crate::state::token_reused) and the create handlers that lift it, so the message is the fixed AWS text for this class.
Traces: opensearchmemory.create-event-client-token-replay-returns-same-event.

Cause 2 of 4 — the control-plane "space not found" message is wrong (GetSpace, UpdateSpace).
AWS: Smithy: GetSpace models ResourceNotFoundException (errorKind client, httpError 404); DeleteSpace's doc says that when deletion finishes GetSpace returns ResourceNotFoundException. Recorded behavior: the refusal's message is "Space not found: <spaceId>" — fixed text "Space not found: " followed by the spaceId taken from the request. UpdateSpace on the same deleted space answers the identical template.
Emulator: ResourceNotFoundException with "Space <spaceId> doesn't exist." — different fixed text, and it does not even contain the substring "not found", so a client matching on that phrase also fails.
Why: a client distinguishing a deleted space from another 404 class by message text, or surfacing the refusal to a user, gets wording AWS never produces.
Fix: the space-not-found refusal payload in the service's state module (crate::state::space_not_found) as used by the GetSpace/UpdateSpace handlers.
Traces: opensearchmemory.get-space-after-delete-space-rejected-not-found, opensearchmemory.get-space-after-delete-rejected-not-found.

Cause 3 of 4 — the event-plane "space not found" message is wrong and discloses the spaceId (GetEvent, CreateEvent, ListEvents).
AWS: Smithy: GetEvent, CreateEvent and ListEvents each model ResourceNotFoundException (errorKind client, httpError 404). Recorded behavior: when the named space does not exist (here, after DeleteSpace completed), all three answer ResourceNotFoundException with the message "Space not found: it does not exist, or its collection is not provisioned yet." — the entire string is FIXED text; unlike the control-plane template of Cause 2, no spaceId is interpolated, because the data plane does not disclose which of the two conditions holds.
Emulator: the event operations reuse the control-plane payload and answer "Space <spaceId> doesn't exist."
Why: a client cannot tell the "gone or not yet provisioned" data-plane condition from any other 404, and the emulator emits text AWS never emits while echoing an id AWS withholds.
Fix: a data-plane-specific not-found refusal in the GetEvent/CreateEvent/ListEvents handlers (they currently call the shared crate::state::space_not_found).
Traces: opensearchmemory.event-calls-on-deleted-space-rejected.

Cause 4 of 4 — a space that CreateSpace just minted is never readable: GetSpace refuses it with ResourceNotFoundException for the whole poll window.
AWS: CreateSpace's own doc: "The operation returns before provisioning finishes, with status CREATING. Call GetSpace until the status is ACTIVE, and then use the space." So from the moment CreateSpace answers, GetSpace must report that spaceId — first CREATING, then ACTIVE (or FAILED with statusReason); it must never answer ResourceNotFoundException for a space that was just created and not deleted.
Emulator: in two checks CreateSpace succeeded and returned a well-formed sp-<12 lowercase hex> id (the shape assertion before the poll passed), yet every subsequent GetSpace for that id in the check's wait window was refused ResourceNotFoundException — the poll never observed ANY status, not even CREATING (the check reports its last seen status as None, which it only holds when no GetSpace ever returned a body). Every data-plane step behind the wait (the ListEvents metadataFilters behavior those checks exist to exercise, including the modeled MetadataMap @length max 15 and the 256-character value bound) is therefore unreachable.
Hypothesis: the stored space record is not visible to the following request — the service store is re-initialised between requests or the server process is replaced and the store starts empty (minted ids restarting at sp-000000000001 across checks is consistent with a fresh store), rather than CreateSpace failing to insert, since CreateSpace reads its own response back out of the record it stored.
Why: no client can ever use a space it creates; the documented create-then-poll-until-ACTIVE flow never terminates.
Fix: the ownership/lifetime of this service's engine state as the CreateSpace and GetSpace handlers reach it (crate::state::service_state and the store it hands back), not the handler bodies' logic.
Traces: opensearchmemory.list-events-metadata-filter-value-over-256-rejected, opensearchmemory.list-events-sixteen-metadata-filters-rejected.

## Evidence
Cause 1 — opensearchmemory.create-event-client-token-replay-returns-same-event:
  expected: ("ConflictException", "clientToken reused with different request content")
  actual:   ('ConflictException', 'The client token <clientToken> was already used with different parameters. Use a different client token, and then retry.')
  (the recording's run showed the literal token 1e7c6b3e-38f3-449c-ace3-7039a2fd4d41 in that message; the token value itself is per-run, the divergence is the message template)

Cause 2 — opensearchmemory.get-space-after-delete-space-rejected-not-found:
  expected: ("ResourceNotFoundException", "Space not found: <spaceId>")
  actual:   ('ResourceNotFoundException', "Space <spaceId> doesn't exist.")
  opensearchmemory.get-space-after-delete-rejected-not-found asserts only code == ResourceNotFoundException and "not found" in message.lower(); the emulator's message fails that too.

Cause 3 — opensearchmemory.event-calls-on-deleted-space-rejected (GetEvent on the deleted space):
  expected: ('ResourceNotFoundException', 'Space not found: it does not exist, or its collection is not provisioned yet.')
  actual:   ('ResourceNotFoundException', "Space <spaceId> doesn't exist.")
  The same check asserts the identical refusal for CreateEvent and ListEvents on that space (not reached because the GetEvent assertion failed first).

Cause 4 — opensearchmemory.list-events-metadata-filter-value-over-256-rejected and opensearchmemory.list-events-sixteen-metadata-filters-rejected:
  AssertionError: the space never reached ACTIVE; last status None
  Both raised from the create-then-poll helper, after CreateSpace had returned an sp-<12 hex> spaceId that passed the shape assertion on the preceding line. The helper records a status only when GetSpace returns a body and swallows only ResourceNotFoundException, so 'None' means every GetSpace for that just-created id was refused as not found.

## Steps to Reproduce
Cause 1: CreateSpace a space and wait until GetSpace reports ACTIVE. CreateEvent in it with clientToken T and some payload; repeat with T and the SAME payload (the replay returns the same eventId — this works). Now CreateEvent with T and a DIFFERENT payload: the emulator answers ConflictException with "The client token T was already used with different parameters. Use a different client token, and then retry." instead of the message "clientToken reused with different request content".

Cause 2: CreateSpace, wait for ACTIVE, DeleteSpace, then poll GetSpace until it is refused. The refusal is ResourceNotFoundException "Space <id> doesn't exist." instead of "Space not found: <id>". UpdateSpace on the same id shows the same wrong message.

Cause 3: CreateSpace, wait for ACTIVE, CreateEvent in it, DeleteSpace and wait until GetSpace reports not found. Then call GetEvent (and CreateEvent, and ListEvents) naming that spaceId: each is refused ResourceNotFoundException "Space <id> doesn't exist." instead of "Space not found: it does not exist, or its collection is not provisioned yet.".

Cause 4: Call CreateSpace(name=<unique>, tags=[...], clientToken=<uuid>) and note the returned spaceId; then poll GetSpace(spaceId=<that id>). Every call is refused ResourceNotFoundException, so the space never reports CREATING or ACTIVE and the create-then-use flow cannot proceed.

## Resolution

Cause 1 of 4: FIXED already in an earlier change and now re-verified. `crate::state::token_reused`
carries the fixed sentence for the class and interpolates nothing, so every create of this service
that takes an `@idempotencyToken` answers it. Replay:
`opensearchmemory.create-event-client-token-replay-returns-same-event` passes.

Cause 2 of 4: FIXED. `crate::state::space_not_found` now words the space plane's refusal as the
fixed text `Space not found: ` plus the `spaceId` the request carried, which is what `GetSpace`,
`UpdateSpace` and `DeleteSpace` lift. Replay: `opensearchmemory.get-space-after-delete-space-rejected-not-found`
and `opensearchmemory.get-space-after-delete-rejected-not-found` pass.

Cause 3 of 4: FIXED. The operations that act on the CONTENTS of a space answer the new
`crate::state::space_contents_not_found` — one fixed sentence naming neither the id nor which of the
two conditions it covers — wherever they cannot resolve the space, both for a space that is gone and
for one whose collection is not serving yet. Replay: `opensearchmemory.event-calls-on-deleted-space-rejected`
passes.

Cause 4 of 4: DECLINED — the requirement was already implemented, and is now pinned by a test. A
space `CreateSpace` mints is reported by the very next `GetSpace` as `CREATING` and, once the move
the clock owes comes due, as `ACTIVE`, for every shape of create request and for every space an
account holds (`tests/all/space_not_found_refusals.rs`,
`a_created_space_is_readable_as_soon_as_its_create_answers`); the store is one per service in the
shared engine and outlives every request (`tests/all/state_roundtrip.rs`), and the four other checks
of this issue now drive create -> poll -> delete -> poll over many requests against it. A diagnostic
build in which `GetSpace` answered HTTP 200 `ACTIVE` for EVERY spaceId, so that no refusal of it was
possible at all, left both of this cause's checks reporting `last status None` unchanged while every
other check of the issue immediately observed `ACTIVE` — so the poll those two checks abandon never
takes an answer from this service, and no answer this service can give changes their outcome.
