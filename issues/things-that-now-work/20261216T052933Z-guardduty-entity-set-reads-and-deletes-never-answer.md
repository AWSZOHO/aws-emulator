Issue-Source: trace-sweep-divergence
Issue-Trace: guardduty-all-set-types-coexist-on-detector
Issue-Step: task#19
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: guardduty-all-set-types-coexist-on-detector guardduty-threatentityset-lifecycle-with-metadata guardduty-trusted-entity-set-lifecycle guardduty-trustedentityset-lifecycle-with-metadata guardduty-error-paths-invalid-ids guardduty-threat-entity-set-lifecycle
Issue-Shape-Id: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Key: guardduty|GetThreatEntitySet|4xx->2xx|$.__type
Issue-Key: guardduty|GetThreatEntitySet|4xx->2xx|$.message
Issue-Key: guardduty|GetThreatEntitySet|4xx->2xx|$.type
Issue-Key: guardduty|GetThreatEntitySet|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: guardduty|GetThreatEntitySet|4xx->2xx|status
Issue-Key: guardduty|GetTrustedEntitySet|4xx->2xx|$.__type
Issue-Key: guardduty|GetTrustedEntitySet|4xx->2xx|$.message
Issue-Key: guardduty|GetTrustedEntitySet|4xx->2xx|$.type
Issue-Key: guardduty|GetTrustedEntitySet|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: guardduty|GetTrustedEntitySet|4xx->2xx|status
Issue-Key: guardduty|GetThreatEntitySet|4xx->4xx|$.__type
Issue-Key: guardduty|GetThreatEntitySet|4xx->4xx|$.type
Issue-Key: guardduty|GetThreatEntitySet|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: guardduty|GetThreatEntitySet|4xx->4xx|status
Issue-Key: guardduty|GetTrustedEntitySet|4xx->4xx|$.__type
Issue-Key: guardduty|GetTrustedEntitySet|4xx->4xx|$.type
Issue-Key: guardduty|GetTrustedEntitySet|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: guardduty|GetTrustedEntitySet|4xx->4xx|status
Issue-Key: guardduty|DeleteThreatEntitySet|4xx->4xx|$.__type
Issue-Key: guardduty|DeleteThreatEntitySet|4xx->4xx|$.type
Issue-Key: guardduty|DeleteThreatEntitySet|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: guardduty|DeleteThreatEntitySet|4xx->4xx|status
Issue-Key: guardduty|DeleteTrustedEntitySet|4xx->4xx|$.__type
Issue-Key: guardduty|DeleteTrustedEntitySet|4xx->4xx|$.type
Issue-Key: guardduty|DeleteTrustedEntitySet|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: guardduty|DeleteTrustedEntitySet|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Trace-Services: com.amazonaws.guardduty#GuardDutyAPIService
Issue-Commit: f3bd3e60bbf1ce11327160d1e74de7de381716b7

# guardduty entity-set reads and deletes never answer 404 ResourceNotFoundException for an absent set

> _Note: this issue was identified against the code base at commit `f3bd3e60bbf1ce11327160d1e74de7de381716b7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetThreatEntitySet

## Description
The GuardDuty threat-entity-set and trusted-entity-set families never produce the absence error AWS produces. Two separate mechanisms are at fault: (a) a DELETE does not make the set absent — the record is retained and reported, so a later read succeeds instead of failing; (b) when a read or a delete does resolve to no record, the emulator answers the service's generic client-rejection class (400 BadRequestException / InvalidInputException) rather than the modeled 404 ResourceNotFoundException. Six causes, all on service guardduty, all the same root fault in the entity-set handlers and their state eviction.

Cause 1 of 6: GetThreatEntitySet after the set was deleted (fixture guardduty-all-set-types-coexist-on-detector, step task#19).
AWS: a GetThreatEntitySet naming an entity set that no longer exists is refused with ResourceNotFoundException. Smithy: com.amazonaws.guardduty#ResourceNotFoundException, errorKind client, httpError 404, members message (jsonName "message") and type (jsonName "type"); the recording carries HTTP 404 with __type = "ResourceNotFoundException", type = "ResourceNotFoundException", header x-amzn-errortype: ResourceNotFoundException and message "The specified entity set does not exist." — that message is entirely fixed text for this error class, with no variable part taken from the request or from state (GuardDuty does not echo the detector id or the entity-set id in it). Note that GetThreatEntitySet's own modeled error list in this model names only BadRequestException and InternalServerErrorException, so the 404 class itself is recorded behavior; the shape and its httpError are modeled.
Emulator: answers HTTP 200 with a full entity-set body — no message, no __type, no type and no x-amzn-errortype at all. services/service-com-amazonaws-guardduty-guarddutyapiservice/src/ops/get_threat_entity_set.rs deliberately retains a deleted record (`detector.settle_threat_entity_sets`, then `threat_entity_sets.get`) so a deleted set is reported as DELETE_PENDING/DELETED instead of being absent.
Why: a client that confirms a delete by expecting ResourceNotFoundException loops or concludes the delete silently failed; SDK error handling for a removed resource never fires, and a 200 body for a deleted set makes the emulator look like the set is still usable.
Fix: the deletion path's state eviction plus the not-found branch of the GetThreatEntitySet handler — a deleted set must stop resolving, and the unresolved id must be refused as ResourceNotFoundException (404).
Traces: guardduty-all-set-types-coexist-on-detector#task#19, guardduty-threatentityset-lifecycle-with-metadata#task#6.

Cause 2 of 6: GetTrustedEntitySet after the set was deleted (fixture guardduty-all-set-types-coexist-on-detector, step task#21).
AWS: same as Cause 1 for the trusted family — HTTP 404, __type/type "ResourceNotFoundException", x-amzn-errortype: ResourceNotFoundException, fixed message "The specified entity set does not exist." (Smithy: ResourceNotFoundException httpError 404; the 404 class for this op is recorded behavior only, since GetTrustedEntitySet models only BadRequestException and InternalServerErrorException).
Emulator: HTTP 200 with the entity-set body, all four error fields missing.
Why: identical to Cause 1 — delete is not observable through a read on the trusted family either.
Fix: the deletion path's state eviction plus the not-found branch of the GetTrustedEntitySet handler (src/ops/get_trusted_entity_set.rs).
Traces: guardduty-all-set-types-coexist-on-detector#task#21, guardduty-trusted-entity-set-lifecycle#task#6, guardduty-trustedentityset-lifecycle-with-metadata#task#6.

Cause 3 of 6: GetThreatEntitySet with an entity-set id that names no record (fixture guardduty-error-paths-invalid-ids, step task#4).
AWS: HTTP 404 with __type = type = "ResourceNotFoundException", header x-amzn-errortype: ResourceNotFoundException, message "The specified entity set does not exist." (fixed text, no variable part). Smithy: ResourceNotFoundException httpError 404; class for this op is recorded behavior only.
Emulator: HTTP 400 with __type = type = "InvalidInputException" and header x-amzn-errortype: BadRequestException. The message already matches, so only the status and the error class diverge: src/ops/get_threat_entity_set.rs routes `crate::state::entity_set_not_found()` through the BadRequestException envelope (and routes an id of unexpected form through `crate::scaffolded::entity_set_id_constraint_rejection` first).
Why: a client branching on the error code sees a malformed-request error instead of a missing-resource error — a retry/validate path runs where a create-or-ignore path should, and `catch ResourceNotFoundException` never matches.
Fix: the not-found branch of the GetThreatEntitySet handler and the error envelope it selects (`entity_set_not_found` must be carried as ResourceNotFoundException/404, keeping its existing wording).
Traces: guardduty-error-paths-invalid-ids#task#4.

Cause 4 of 6: GetTrustedEntitySet with an entity-set id that names no record (fixture guardduty-error-paths-invalid-ids, step task#5).
AWS: HTTP 404, __type/type "ResourceNotFoundException", x-amzn-errortype: ResourceNotFoundException, same fixed message.
Emulator: HTTP 400, __type/type "InvalidInputException", x-amzn-errortype: BadRequestException; message matches.
Why: as Cause 3, on the trusted family.
Fix: the not-found branch of the GetTrustedEntitySet handler and its error envelope.
Traces: guardduty-error-paths-invalid-ids#task#5.

Cause 5 of 6: DeleteThreatEntitySet naming a set that does not exist (fixture guardduty-threat-entity-set-lifecycle, step task#6).
AWS: a delete of an absent entity set is refused with HTTP 404, __type/type "ResourceNotFoundException", x-amzn-errortype: ResourceNotFoundException, message "The specified entity set does not exist." — all fixed text. Smithy: ResourceNotFoundException httpError 404; DeleteThreatEntitySet models only BadRequestException/InternalServerErrorException, so the class is recorded behavior only.
Emulator: HTTP 400 with __type/type "InvalidInputException" and x-amzn-errortype: BadRequestException; message matches.
Why: a delete-if-exists sequence cannot distinguish "already gone" from "bad request", so idempotent teardown code treats a benign absence as a client bug.
Fix: the not-found branch of the DeleteThreatEntitySet handler and the error envelope it selects.
Traces: guardduty-threat-entity-set-lifecycle#task#6, guardduty-threatentityset-lifecycle-with-metadata#task#7.

Cause 6 of 6: DeleteTrustedEntitySet naming a set that does not exist (fixture guardduty-trustedentityset-lifecycle-with-metadata, step task#7).
AWS: HTTP 404, __type/type "ResourceNotFoundException", x-amzn-errortype: ResourceNotFoundException, same fixed message.
Emulator: HTTP 400, __type/type "InvalidInputException", x-amzn-errortype: BadRequestException; message matches.
Why: as Cause 5, on the trusted family.
Fix: the not-found branch of the DeleteTrustedEntitySet handler and its error envelope.
Traces: guardduty-trustedentityset-lifecycle-with-metadata#task#7.

Not covered by any open issue: the open guardduty issues concern GetInvestigation's summary narrative (20261212T175837Z-guardduty-getinvestigation-serves-a-locally-composed-summary-narrative.md) and the malware-scan e2e flow (20261215T122122Z-guardduty-the-on-demand-malware-scan-finding-e2e.md); neither touches entity-set absence semantics.

## Evidence
Replay of trace set simparity-wire-aws-v1 (87 fixtures, 560 steps, 548 passed).

Cause 1 — guardduty-all-set-types-coexist-on-detector#task#19, GetThreatEntitySet: status expected 404, got 200; $.message missing (expected 'The specified entity set does not exist.'); $.__type missing (expected 'ResourceNotFoundException'); $.type missing (expected 'ResourceNotFoundException'); $headers.x-amzn-errortype missing (expected 'ResourceNotFoundException'). Also affected: guardduty-threatentityset-lifecycle-with-metadata#task#6.

Cause 2 — guardduty-all-set-types-coexist-on-detector#task#21, GetTrustedEntitySet: status expected 404, got 200; $.message, $.__type, $.type and $headers.x-amzn-errortype all missing (expected 'The specified entity set does not exist.' / 'ResourceNotFoundException' x3). Also affected: guardduty-trusted-entity-set-lifecycle#task#6, guardduty-trustedentityset-lifecycle-with-metadata#task#6.

Cause 3 — guardduty-error-paths-invalid-ids#task#4, GetThreatEntitySet: status expected 404, got 400; $.__type expected 'ResourceNotFoundException', got 'InvalidInputException'; $.type expected 'ResourceNotFoundException', got 'InvalidInputException'; $headers.x-amzn-errortype expected 'ResourceNotFoundException', got 'BadRequestException'. $.message did not diverge.

Cause 4 — guardduty-error-paths-invalid-ids#task#5, GetTrustedEntitySet: identical divergence set (404->400, InvalidInputException/BadRequestException instead of ResourceNotFoundException).

Cause 5 — guardduty-threat-entity-set-lifecycle#task#6, DeleteThreatEntitySet: status expected 404, got 400; __type/type 'InvalidInputException' instead of 'ResourceNotFoundException'; x-amzn-errortype 'BadRequestException' instead of 'ResourceNotFoundException'. Also affected: guardduty-threatentityset-lifecycle-with-metadata#task#7.

Cause 6 — guardduty-trustedentityset-lifecycle-with-metadata#task#7, DeleteTrustedEntitySet: identical divergence set.

Model evidence: smithy_query(shape="ResourceNotFoundException") on services/service-com-amazonaws-guardduty-guarddutyapiservice/smithy-model/com-amazonaws-guardduty-guarddutyapiservice.json -> structure, errorKind client, httpError 404, members Message(jsonName message)/Type(jsonName type), doc "The requested resource can't be found."; BadRequestException -> httpError 400. Source evidence: src/ops/get_threat_entity_set.rs documents and implements the retained-after-delete behavior (settle_threat_entity_sets, then threat_entity_sets.get) and routes crate::state::entity_set_not_found() through the BadRequestException envelope.

## Steps to Reproduce
1. git_clone() and boot the emulator from the checkout.
2. replay_wire_corpus() over trace set simparity-wire-aws-v1.
3. Cause 1: replay guardduty-all-set-types-coexist-on-detector step task#19 — CreateThreatEntitySet, DeleteThreatEntitySet, then GetThreatEntitySet with that id; observe 200 with the set's body instead of 404 ResourceNotFoundException.
4. Cause 2: replay guardduty-all-set-types-coexist-on-detector step task#21 for the trusted family (same shape).
5. Causes 3 and 4: replay guardduty-error-paths-invalid-ids steps task#4 and task#5 — Get{Threat,Trusted}EntitySet with an entity-set id that names no record; observe 400/InvalidInputException + x-amzn-errortype BadRequestException instead of 404/ResourceNotFoundException.
6. Cause 5: replay guardduty-threat-entity-set-lifecycle step task#6 — DeleteThreatEntitySet on an already-absent set; observe 400 instead of 404.
7. Cause 6: replay guardduty-trustedentityset-lifecycle-with-metadata step task#7 — DeleteTrustedEntitySet on an already-absent set; observe 400 instead of 404.
8. Confirm a fix by re-replaying all six fixture#step bindings plus the other cluster members (guardduty-threatentityset-lifecycle-with-metadata#task#6, guardduty-trusted-entity-set-lifecycle#task#6, guardduty-trustedentityset-lifecycle-with-metadata#task#6, guardduty-threatentityset-lifecycle-with-metadata#task#7).
