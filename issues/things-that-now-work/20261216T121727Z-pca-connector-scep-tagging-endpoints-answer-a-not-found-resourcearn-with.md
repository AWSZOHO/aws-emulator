Issue-Source: trace-sweep-divergence
Issue-Trace: pca-connector-scep-error-not-found-resources
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: pca-connector-scep-error-not-found-resources
Issue-Shape-Id: com.amazonaws.pcaconnectorscep#PcaConnectorScep
Issue-Key: pca-connector-scep|ListTagsForResource|4xx->4xx|status
Issue-Key: pca-connector-scep|TagResource|4xx->4xx|status
Issue-Key: pca-connector-scep|UntagResource|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.pcaconnectorscep#PcaConnectorScep
Issue-Trace-Services: com.amazonaws.pcaconnectorscep#PcaConnectorScep
Issue-Commit: 4c9c4e0cb14f266d1da6b908c417ced7f4897865

# Tagging endpoints answer a not-found ResourceArn with HTTP 404 instead of the recorded 400

> _Note: this issue was identified against the code base at commit `4c9c4e0cb14f266d1da6b908c417ced7f4897865`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
All three of Connector for SCEP's resource-tagging endpoints (they share the one route /tags/{ResourceArn}, by method) refuse a well-formed ARN that resolves to no connector or challenge with the resource-tagging layer's own not-found class, but carry it on the WRONG HTTP status: the emulator sends 404 where the recording shows 400. The status is a single shared constant, `TAG_NOT_FOUND_STATUS`, so one wrong value diverges all three operations; the wire error code and the fixed sentence of that class are NOT at issue (the replay reports `keys=status` only, i.e. only the status diverged) — only the status class is.

There are THREE causes in this bundle, one per tagging operation, all of them the same shared constant read by a different handler.

Cause 1 of 3: ListTagsForResource on an ARN that names no resource (fixture pca-connector-scep-error-not-found-resources, step task#6).
  AWS: recorded behavior only. The Smithy model declares no 404-only contract for this case — `ListTagsForResource` models `ResourceNotFoundException` (httpError 404, members Message/ResourceId/ResourceType) plus the service-common `ValidationException` (httpError 400) and `BadRequestException` (httpError 400) — and the recorded response is NOT the modelled `ResourceNotFoundException` at all but the tagging layer's own refusal class. The recording's status for that refusal is HTTP 400. Its error code and message are the fixed text the emulator already sends (`NotFoundException`, with the fixed sentence "Resource was not found" under the single lower-case `message` member, naming no value of the request), which is why neither diverged. Smithy: smithy_query digest of com.amazonaws.pcaconnectorscep#PcaConnectorScep (ListTagsForResource GET /tags/{ResourceArn}, errors [ResourceNotFoundException]); smithy_query shape ResourceNotFoundException/ValidationException/BadRequestException.
  Emulator: answers HTTP 404. The not-found refusal is built by `crate::state::TaggingError::not_found()` -> `service_common::tagging_refusal::TaggingRefusal::not_found()` -> the `TAG_NOT_FOUND` class, whose `http_status` is the constant `TAG_NOT_FOUND_STATUS = 404`. That constant's own doc comment derives 404 by reasoning ("an ARN the layer parsed and resolved to NO resource is a missing resource, which is the not-found status class") rather than from the recording, and the recording contradicts it.
  Why: a client branching on the HTTP status class sees a 404 where AWS gives a 400. 4xx handling is not uniform in the SDKs or in user code — a 404 is commonly treated as "absent, poll again / treat as deleted" while a 400 is "your request was rejected" — so idempotent delete-then-untag flows, waiters and error-class dispatch take the wrong branch against the emulator and the right one against AWS. Code-based branching still works, which is exactly what makes the status divergence easy to ship and hard to notice.
  Fix: the shared tagging-refusal class definition, i.e. the status carried by the layer's not-found class, not the three handlers that lift it. The handlers are already correct in CHOOSING that class.
  Traces: pca-connector-scep-error-not-found-resources#task#6.

Cause 2 of 3: TagResource on an ARN that names no resource (fixture pca-connector-scep-error-not-found-resources, step task#7).
  AWS: recorded behavior only, same class and same status as Cause 1 — HTTP 400 for the tagging layer's not-found refusal. `TagResource` is POST /tags/{ResourceArn} with modelled success 204 and modelled errors [ResourceNotFoundException] plus the common ones; the refusal recorded here is again the layer's own class, with the same fixed sentence and code, at 400.
  Emulator: answers HTTP 404, from the same `TAG_NOT_FOUND` class reached through `TagResourceError::not_found()` after the store lookup misses.
  Why: as Cause 1 — a write that is refused with the wrong status class, so a caller that distinguishes "request rejected" from "resource gone" mis-dispatches on a tag write.
  Fix: the same shared class as Cause 1; no change to this handler's choice of refusal.
  Traces: pca-connector-scep-error-not-found-resources#task#7.

Cause 3 of 3: UntagResource on an ARN that names no resource (fixture pca-connector-scep-error-not-found-resources, step task#8).
  AWS: recorded behavior only, same class and same status — HTTP 400. `UntagResource` is DELETE /tags/{ResourceArn} with modelled success 204 and modelled errors [ResourceNotFoundException] plus the common ones; the recorded refusal is the layer's own not-found class at 400.
  Emulator: answers HTTP 404, same shared constant.
  Why: as above, and worst here: removing tags from an already-deleted resource is the classic cleanup path, where a 404 is routinely swallowed as success while a 400 is surfaced — so the emulator and AWS disagree about whether the cleanup failed.
  Fix: the same shared class as Cause 1.
  Traces: pca-connector-scep-error-not-found-resources#task#8.

Note on scope: the status is defined once for every service this tagging layer fronts, so the fix is a change to that one shared value plus its doc comment (which currently states the 404 rationale as a rule). The divergence is only OBSERVED for pca-connector-scep in this corpus; sibling services fronted by the same layer are not in evidence here and must not be assumed to differ.

None of the three open pca-connector-scep issues covers this: 20261214T095851Z (ResourceNotFoundException.ResourceType from the creates), 20261214T185907Z (ARN re-splitting in state.rs) and 20261215T132313Z (ValidationException.Reason on the creates' not-ACTIVE precondition) are all about the service's own modelled errors on the create paths, not about the status the tagging layer's not-found class carries.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 16 steps, 13 passed, 3 mismatched, score 81.2%). Three mismatch clusters, all in fixture pca-connector-scep-error-not-found-resources, service pca-connector-scep, each with stub_path="" and owned_by=[] (so none is already filed):

  1. step task#6, ListTagsForResource -- divergence_key service=pca-connector-scep|ListTagsForResource|status=400->404|keys=status; detail "status: expected 400, got 404" (expected_status 400, actual_status 404).
  2. step task#7, TagResource -- divergence_key service=pca-connector-scep|TagResource|status=400->404|keys=status; detail "status: expected 400, got 404".
  3. step task#8, UntagResource -- divergence_key service=pca-connector-scep|UntagResource|status=400->404|keys=status; detail "status: expected 400, got 404".

Expected (recorded AWS): HTTP 400, carrying the resource-tagging layer's not-found refusal -- wire error code `NotFoundException` with the fixed sentence "Resource was not found" as the single lower-case `message` member. Fixed text: the whole sentence; variable parts: none -- the sentence names neither the ARN presented nor the resource kind, so nothing of the request or of emulator state is interpolated into it.

Actual (emulator): the same code and the same sentence, but HTTP 404. Only `keys=status` diverged, so code and message are already right and the status alone is wrong.

Source of the wrong value, in this checkout:
  - services/common/src/tagging_refusal.rs:58 -- `pub const TAG_NOT_FOUND_STATUS: u16 = 404;` (lines 54-57 justify the 404 by reasoning about status classes, not from a recording), consumed at lines 143-149 by `pub static TAG_NOT_FOUND` and returned by `TaggingRefusal::http_status()` at lines 216-218.
  - services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/state/tagging_refusal.rs:37,42-45,71-73 -- this service re-exports that class and `TaggingError::not_found()` wraps it; `http_status()` at lines 139-144 delegates straight to it.
  - services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/ops/tag_resource.rs:230-232,309-311 -- the handler returns `TaggingError::not_found()` when `store.taggable_mut(&region, &resource_arn)` misses (the ListTagsForResource and UntagResource handlers reach the same refusal the same way).

For contrast, the layer's sibling class is already on 400: services/common/src/tagging_refusal.rs:62-71 (`BadRequestException` / "Invalid input resource arn: bad syntax" / `TAG_BAD_REQUEST_STATUS = 400`), so a malformed ARN and an unresolvable one are recorded on the same status and differ only in code and sentence.

## Steps to Reproduce
1. Boot the emulator built from this checkout with pca-connector-scep mounted (the replay harness reports /__admin/health 200 and the data listener accepting).
2. Replay fixture `pca-connector-scep-error-not-found-resources`, steps task#6, task#7 and task#8 -- each addresses the shared tagging route /tags/{ResourceArn} with a well-formed Connector for SCEP resource ARN that the store holds no connector or challenge under:
     - task#6: GET  /tags/{ResourceArn}                (ListTagsForResource)
     - task#7: POST /tags/{ResourceArn} with a Tags map (TagResource)
     - task#8: DELETE /tags/{ResourceArn}?tagKeys=...   (UntagResource)
3. Observe the response status on each: the emulator answers 404 with `NotFoundException` / "Resource was not found"; the recording answers 400 with that same code and sentence.
4. Equivalently, without the corpus: create nothing, then call any of the three operations with an ARN of the form the service publishes for a connector or a challenge in the signed Region, and read the status.
5. After the fix, re-replay the three steps named in Issue-Step and trace_ids -- all three must be exercised, since each operation reaches the shared refusal through its own handler.
