Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-subscription-approved-then-revoked
Issue-Step: task#20
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-subscription-approved-then-revoked datazone-approved-subscription-cancel datazone-asset-filter-update-and-list
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|DeleteProject|4xx->2xx|$
Issue-Key: datazone|DeleteProject|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: datazone|DeleteProject|4xx->2xx|status
Issue-Key: datazone|DeleteProject|2xx->4xx|status
Issue-Key: datazone|ListSubscriptions|2xx->2xx|$.items
Issue-Key: datazone|UpdateAssetFilter|4xx->2xx|$.message
Issue-Key: datazone|UpdateAssetFilter|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: datazone|UpdateAssetFilter|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: c62466f31b8038bf34eb3554f35ab000a8992989

# datazone delete and update guards are not enforced and a cancelled subscription never leaves ListSubscriptions

> _Note: this issue was identified against the code base at commit `c62466f31b8038bf34eb3554f35ab000a8992989`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteProject

## Description
The emulator performs destructive and immutability-constrained writes without consulting the preconditions AWS checks, and never retires a cancelled subscription from its state. The shared fault: the mutating handlers in this surface apply the write first and never evaluate the guard, so a request AWS refuses with 400 succeeds, and state AWS clears is kept forever. 4 causes.

Cause 1 of 4: DeleteProject deletes a project that still has subscriptions, instead of refusing it.
  AWS: Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) models DeleteProject as DELETE /v2/domains/{domainIdentifier}/projects/{identifier} with HTTP 204 on success, an empty output, and a skipDeletionCheck query member (notProperty) - the presence of that member is the model stating there IS a deletion check to skip. Its modeled client errors include ValidationException (httpError 400). The recording shows that, with skipDeletionCheck not set and subscriptions still attached to the project, AWS refuses: HTTP 400 with an x-amzn-errortype header and body {"message": "Project could not be deleted. Subscriptions found"}. That message is entirely fixed text - it carries no id, name or count from the request or state - so the requirement is that exact sentence.
  Emulator: performs the delete and answers 204 with an empty body. No status, no error code and no message are emitted: replay reports status expected 400, got 204; $: empty_body (expected {'message': 'Project could not be deleted. Subscriptions found'}, got {}); $headers.x-amzn-errortype: missing.
  Why: this is data loss a client cannot detect. A caller that deletes a project to tear down an environment relies on AWS refusing while live subscriptions still reference it; against the emulator the project vanishes and the subscriptions it owned are orphaned, and the caller's error-handling branch for "subscriptions still attached" is never taken, so the cleanup it would have run (revoke, then retry, or pass skipDeletionCheck deliberately) never happens.
  Fix: the DeleteProject handler's validation - before the state mutation it must enumerate the project's subscriptions and, unless skipDeletionCheck is true, refuse with the modeled ValidationException (HTTP 400, x-amzn-errortype present) carrying the fixed sentence above.
  Traces: datazone-subscription-approved-then-revoked#task#20.

Cause 2 of 4: the teardown DeleteProject answers 404 where AWS answers 204, because the project was already destroyed by the unguarded delete.
  AWS: same modeled operation - DeleteProject is @idempotent with HTTP 204 and an empty output body; ResourceNotFoundException (404) is modeled for a project that does not exist. In the recording the earlier guarded attempt was refused, so the project is still present at teardown and the teardown delete answers 204 with no body.
  Emulator: answers 404. Replay reports status expected 204, got 404. The emulator's own state diverged at Cause 1 (it deleted the project early), so the project-deletion lifecycle cannot be replayed end to end: a client scripting "refuse while subscriptions exist, revoke, delete" gets a 404 on the final, legitimate delete.
  Why: the observable consequence is that the 204 success a client checks for on its real teardown call is replaced by an error, so an idempotent teardown script aborts. It also means a fixer must restore the project's existence (Cause 1) for this step to pass - the two causes are distinct replay clusters and both must be closed.
  Fix: the DeleteProject handler's state transition, which must only remove the project once the Cause 1 guard admits the delete; the lookup that answers 404 is correct for a genuinely absent project and should not be loosened.
  Traces: datazone-subscription-approved-then-revoked#teardown#24.

Cause 3 of 4: a CANCELLED subscription is never retired, so ListSubscriptions keeps returning it forever.
  AWS: recorded behavior only - the model does not state when a subscription leaves the list surface. The recording shows that after the subscription is cancelled and the owning listing/project are torn down, ListSubscriptions (GET /v2/domains/{domainIdentifier}/subscriptions, output items required) converges to zero items, and the fixture polls for exactly that.
  Emulator: answers 200 but keeps returning one item, a subscription whose status is 'CANCELLED', for all 40 poll attempts. Replay reports $.items: poll: 1 item(s), not 0 after 40 attempt(s).
  Why: a client that polls ListSubscriptions to confirm a teardown has drained hangs forever, and any reconciliation loop that treats a non-empty list as "work still outstanding" never terminates. Dangling CANCELLED rows also make the list surface disagree with the lifecycle a client just drove to completion.
  Fix: the subscription state store / the cancel-and-teardown path - a cancelled subscription must be retired from the ListSubscriptions projection once its lifecycle completes (and must cascade when its owning listing or project is removed).
  Hypothesis: the store marks status = CANCELLED in place and the list handler has no retirement or cascade rule, so the row is returned indefinitely.
  Traces: datazone-approved-subscription-cancel#teardown#23.

Cause 4 of 4: UpdateAssetFilter accepts a rename, instead of refusing the immutable name.
  AWS: Smithy models UpdateAssetFilter as PATCH /v2/domains/{domainIdentifier}/assets/{assetIdentifier}/filters/{identifier} with HTTP 200, an optional input member name (target String) and a required output member name (FilterName, length 1-64, pattern ^[\\w -]+$); its modeled client errors include ValidationException (httpError 400). The recording shows that submitting a name different from the filter's current name is refused: HTTP 400 with an x-amzn-errortype header and body {"message": "Asset filter name is immutable."}. That sentence is entirely fixed text with no variable part, so it is the requirement verbatim.
  Emulator: answers 200 and applies the change. Replay reports status expected 400, got 200; $.message: missing (expected 'Asset filter name is immutable.', got None); $headers.x-amzn-errortype: missing.
  Why: a client that discovers a rename was accepted assumes the filter can be renamed and will key downstream references (grants, row/column filters, dashboards) by a name AWS would never have let it set; against AWS the same call fails, so the two environments diverge permanently in the filter's identity.
  Fix: the UpdateAssetFilter handler's validation - when the input carries a name that differs from the stored filter's name it must refuse with the modeled ValidationException (HTTP 400, x-amzn-errortype present) carrying the fixed message above, and must not write any part of the request.
  Traces: datazone-asset-filter-update-and-list#task#12.

None of the four is covered by an open issue. The issue "datazone approved subscriptions never appear in ListSubscriptions and DeleteProject has no subscription guard" (20261209T121748Z) is RESOLVED, so it covers nothing here, and the replay reports an empty owned_by for all four clusters. The open datazone issues in this replay own domains, domain units, projects' timestamp serialization, asset types, data sources, lineage, tags and ValidationException wording - not these guards.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 783 steps, 487 passed, score 62.2%, 69 divergence clusters (59 already owned by an open issue or blocked by a stub). All four clusters below have an empty owned_by and an empty stub_path.

Cause 1 - DeleteProject, expected 400, actual 204 (cluster of 1 step):
  status: expected 400, got 204
  $: empty_body (expected {'message': 'Project could not be deleted. Subscriptions found'}, got {})
  $headers.x-amzn-errortype: missing (expected an error-type header, got None)
  Member: datazone-subscription-approved-then-revoked#task#20.
  Required message: fixed text "Project could not be deleted. Subscriptions found" - no variable parts.

Cause 2 - DeleteProject, expected 204, actual 404 (cluster of 1 step):
  status: expected 204, got 404
  Member: datazone-subscription-approved-then-revoked#teardown#24.
  AWS answers 204 with an empty body because the project still exists at teardown; the emulator 404s because Cause 1 already removed it.

Cause 3 - ListSubscriptions, expected 200, actual 200 (cluster of 1 step):
  $.items: poll: 1 item(s), not 0 after 40 attempt(s)
    expected: no items
    actual:   one subscription with status 'CANCELLED' still present (its id, domainId, project names and timestamps are per-run values and are not part of the requirement; the requirement is that the list drains to zero)
  Member: datazone-approved-subscription-cancel#teardown#23.

Cause 4 - UpdateAssetFilter, expected 400, actual 200 (cluster of 1 step):
  status: expected 400, got 200
  $.message: missing (expected 'Asset filter name is immutable.', got None)
  $headers.x-amzn-errortype: missing (expected an error-type header, got None)
  Member: datazone-asset-filter-update-and-list#task#12.
  Required message: fixed text "Asset filter name is immutable." - no variable parts.

Smithy cited (services/service-com-amazonaws-datazone-datazone): DeleteProject -> DELETE /v2/domains/{domainIdentifier}/projects/{identifier}, http code 204, empty output, @idempotent, skipDeletionCheck httpQuery member, errors ValidationException(400)/ResourceNotFoundException(404)/AccessDeniedException(403); UpdateAssetFilter -> PATCH .../assets/{assetIdentifier}/filters/{identifier}, http code 200, optional input name, required output name (FilterName, length 1-64, pattern ^[\\w -]+$), errors ValidationException(400)/ConflictException(409)/ResourceNotFoundException(404); ListSubscriptions -> GET /v2/domains/{domainIdentifier}/subscriptions, required output items -> Subscriptions. The retirement timing in Cause 3 is not modeled: recorded behavior only.

## Steps to Reproduce
1. git_clone the project repo and build/boot the emulator from the checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1: fixture datazone-subscription-approved-then-revoked, step task#20 (DeleteProject). The fixture creates a domain, producer and consumer projects, publishes an asset listing, requests and approves a subscription, revokes it, then deletes the consumer project WITHOUT skipDeletionCheck while subscriptions still reference it. The emulator answers 204 and deletes; AWS answers 400 with the fixed message "Project could not be deleted. Subscriptions found" and an x-amzn-errortype header.
4. Cause 2: same fixture, step teardown#24 (DeleteProject). Because step 3 already destroyed the project, the teardown delete answers 404 where the recording has 204 with an empty body.
5. Cause 3: fixture datazone-approved-subscription-cancel, step teardown#23 (ListSubscriptions). Drive the fixture through CreateSubscriptionRequest, approval and CancelSubscription, then poll ListSubscriptions during teardown: the emulator returns the same CANCELLED subscription on all 40 attempts, where AWS drains to zero items.
6. Cause 4: fixture datazone-asset-filter-update-and-list, step task#12 (UpdateAssetFilter). Create an asset with a filter, then PATCH the filter with a name different from its current name: the emulator answers 200 and applies the rename, where AWS answers 400 with the fixed message "Asset filter name is immutable." and an x-amzn-errortype header.
