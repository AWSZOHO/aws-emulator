Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: deadline.delete-fleet-retried-with-its-client-token-answers-as-the-first-delete
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline|DeleteFleet|ResourceNotFoundException
Issue-Finder-Service: com.amazonaws.deadline#Deadline
Issue-Trace-Services: com.amazonaws.deadline#Deadline
Issue-Commit: e2e201b53a6b34437484373e0bef44ff2a2a8349

# deadline DeleteFleet refuses an absent fleet with 404 instead of answering the first delete's 200, so a retried or repeated delete is not idempotent

> _Note: this issue was identified against the code base at commit `e2e201b53a6b34437484373e0bef44ff2a2a8349`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteFleet

## Description
REOPENS 20261030T150940Z-deadline-deletefleet-stub.md: its fix left the call refused.

One cause (Cause 1 of 1): DeleteFleet answers 404 ResourceNotFoundException whenever the farm no longer holds the named fleet, so every delete except the first — a retry under the ORIGINAL client token after the record aged out, a repeat under a FRESH client token, and a delete naming a fleet id that was never created — is refused where AWS answers the first delete's success.

AWS: Smithy: DeleteFleet is DELETE /2023-10-12/farms/{farmId}/fleets/{fleetId}, @idempotent, success code 200 with an EMPTY output shape (DeleteFleetResponse has no members); clientToken is an @idempotencyToken header (X-Amz-Client-Token, @length 1..64). Recorded behavior (this check): the first DeleteFleet of an ACTIVE fleet answers HTTP 200 with body {}; the SAME request resent with the same clientToken answers HTTP 200 {} again; a delete of the same, already-removed fleet under a NEW clientToken answers HTTP 200 {}; and a delete naming a fleet id that was never created at all answers HTTP 200 {}. ResourceNotFoundException is modeled (404) and is what GetFleet answers for the removed fleet — "Resource of type fleet with id <fleetId> does not exist." — but DeleteFleet itself does not refuse an absent fleet; only the farm in the path has to exist. Nothing else is removed: the farm's other fleet stays ACTIVE and keeps being listed.
Emulator: services/service-com-amazonaws-deadline-deadline/src/ops/delete_fleet.rs removes the fleet, and when the farm holds no such fleet it returns 200 ONLY if the request's client token was itself recorded against that exact fleet id (`store.remembered_resource(key) == Some(fleet_id)`); in every other case it falls through to `ResourceNotFoundException(not_found(RESOURCE_TYPE_FLEET, fleet_id))`. The replay shows exactly that refusal: botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the DeleteFleet operation: Resource of type fleet with id fleet-<32 hex> does not exist. The handler's own doc comment states the intended contract ("a retried delete answers the success the first one gave instead of a 404 for the fleet it already removed"), so the gap is the unconditional 404 on the absent-fleet path, not the token bookkeeping alone.
Why: a client that retries a delete — any SDK retry after a dropped response, any cleanup that deletes a fleet it may already have deleted, any teardown that deletes by a list it read earlier — gets a hard 404 instead of the 200 AWS repeats. Teardown code written against AWS (delete, then wait for GetFleet to 404) therefore fails against the emulator, and error handling keyed on "404 means I must not retry" is exercised on a call AWS never fails.
Fix: the DeleteFleet handler (services/service-com-amazonaws-deadline-deadline/src/ops/delete_fleet.rs) — once the farm resolves and no conflicting queue association blocks the delete, an absent fleet id must be a successful no-op (200, empty body), independent of whether a client token was sent or recognized; keep the existing farm-404 and the queue-association ConflictException ahead of it.
Traces: deadline.delete-fleet-retried-with-its-client-token-answers-as-the-first-delete.

## Evidence
Failing check deadline.delete-fleet-retried-with-its-client-token-answers-as-the-first-delete ([error], service heading '### deadline'):
  botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the DeleteFleet operation: Resource of type fleet with id fleet-ee426edb3f19fef62680ff1c9dc75c11 does not exist.
The check asserts, for a farm holding two ACTIVE customer-managed fleets:
  first   = DeleteFleet(farmId, fleetId, clientToken=T)                -> (200, {})
  retried = DeleteFleet(farmId, fleetId, clientToken=T)                -> == first
  later   = DeleteFleet(farmId, fleetId, clientToken=<fresh uuid>)     -> == first
  blind   = DeleteFleet(farmId, fleetId='fleet-'+<32 hex never created>) -> == first
and that GetFleet on the deleted fleet answers ResourceNotFoundException 'Resource of type fleet with id <fleetId> does not exist.' while the other fleet stays ACTIVE and listed. The emulator instead raises 404 ResourceNotFoundException from DeleteFleet for the absent fleet (the fleet id in the quoted message is this run's value; the requirement is the 200/empty-body answer, not that id).

## Steps to Reproduce
1. Boot the deadline emulator. CreateFarm, then CreateFleet twice (customer-managed, NO_SCALING) and wait for both fleets to read ACTIVE.
2. DeleteFleet(farmId, fleetId=A, clientToken=T) -> 200 {} (correct).
3. DeleteFleet(farmId, fleetId=A, clientToken=<a fresh uuid>) -> emulator answers 404 ResourceNotFoundException 'Resource of type fleet with id A does not exist.'; AWS answers 200 with an empty body.
4. DeleteFleet(farmId, fleetId='fleet-'+<32 hex that was never created>) -> emulator answers the same 404; AWS answers 200 with an empty body.
5. Confirm GetFleet(A) still answers 404 ResourceNotFoundException and that fleet B is still ACTIVE and listed by ListFleets.
6. Replay deadline.delete-fleet-retried-with-its-client-token-answers-as-the-first-delete to confirm the fix.
