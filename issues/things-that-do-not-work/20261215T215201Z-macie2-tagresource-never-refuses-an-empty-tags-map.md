Issue-Source: trace-sweep-divergence
Issue-Trace: macie2-tagging-request-validation
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: macie2-tagging-request-validation
Issue-Shape-Id: com.amazonaws.macie2#Macie2
Issue-Key: macie2|TagResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: macie2|TagResource|4xx->4xx|status
Issue-Related: 20261209T131901Z-macie2-request-validation-and-deserialization-errors-use-non.md
Issue-Finder-Service: com.amazonaws.macie2#Macie2
Issue-Trace-Services: com.amazonaws.macie2#Macie2
Issue-Commit: 1d98fbe1e6db24777f2d645d2e5a20487170bb3c

# macie2 TagResource never refuses an empty tags map: answers 404 NotFoundException instead of 400 "Invalid request input, expected non-empty tags map"

> _Note: this issue was identified against the code base at commit `1d98fbe1e6db24777f2d645d2e5a20487170bb3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
ONE cause, in the macie2 TagResource handler's request-validation order.

Cause 1 of 1: TagResource called with an EMPTY `tags` map is not refused as an invalid request at all; the handler goes straight to resolving `resourceArn` against the store and answers the tag-plane's not-found refusal instead (fixture macie2-tagging-request-validation, step task#2).

  AWS: Smithy: TagResource POST /tags/{resourceArn}, input member `resourceArn` (__string, @httpLabel, required) and `tags` (TagMap, jsonName `tags`, required/clientOptional); the operation models NO errors of its own (`errors: []`), so the refusal travels through the resource-tagging layer's own generic 400 class. The model expresses no non-empty constraint on TagMap, so the wording is recorded behavior only: AWS answers HTTP 400 with body member `message` = `Invalid request input, expected non-empty tags map`, and the response's `x-amzn-errortype` does NOT have the shape `NotFoundException`. That sentence is entirely FIXED text — it names no key, no ARN and no value, so it has no request-derived or state-derived variable part. The general rule it encodes: a `tags` map that is present but carries no entry is an invalid request input, and AWS decides that BEFORE it resolves `resourceArn` to a resource, so the empty-map refusal is returned whether or not the addressed resource exists.

  Emulator: HTTP 404 with body `$.message` = `Resource was not found` and header `x-amzn-errortype: NotFoundException`. The handler (`services/service-com-amazonaws-macie2-macie2/src/ops/tag_resource.rs`) parses the ARN, then does `state.resource_tags_mut(...)` and returns `Scaffolded::tagged_resource_not_found()` when nothing resolves; the only tag-map checking it does (`tag_violation`) runs AFTER that resolution and only bounds the MERGED set from above (at most 50 tags, key <= 128 chars, value <= 256 chars). There is no lower bound at all, so an empty map is never rejected, and on this path the request never even reaches the check.

  Why: a client gets the wrong status CLASS and the wrong error code for a malformed request. An SDK retry/branch policy that treats 404/NotFoundException as "the resource is gone, stop" and 400/invalid-input as "my call is wrong, fix the payload" takes the opposite branch against the emulator, and any caller matching on the message gets `Resource was not found` where AWS sends `Invalid request input, expected non-empty tags map`. It also masks the real defect: against AWS an empty-tags call on an EXISTING resource is refused 400, while the emulator would silently accept it as a no-op merge (the loop over `input.tags` iterates zero times and the write succeeds with 204).

  Fix: the TagResource operation handler's validation, ahead of ARN resolution — reject a present-but-empty `tags` map with the layer's 400 `Invalid request input, expected non-empty tags map` before `resource_tags_mut` is consulted, so the refusal does not depend on whether the addressed resource exists. The existing `tag_violation` helper bounds the set only from above and is reached too late to cover this.

  Traces: macie2-tagging-request-validation#task#2.

Related open issues, which do NOT cover this cause: `20261209T131901Z-macie2-request-validation-and-deserialization-errors-use-non.md` owns the macie2 message-wording causes including TagResource with `tags` ABSENT (that fixture's step task#1, the missing-required-property message) — a different step and a different condition from a present-but-empty map, and its replay key does not include task#2; `20261211T113206Z-macie2-never-validates-http-bound-request-members-malformed.md` covers HTTP-bound member validation, not body tag maps.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (29 steps: 19 passed, 9 mismatched, 1 blocked; score 65.5%).

macie2 / TagResource, fixture macie2-tagging-request-validation step task#2 (divergence_key `service=macie2|TagResource|status=400->404|keys=$.message,$headers.x-amzn-errortype,status`, verdict mismatch, affected_count 1):
  - status: expected 400, got 404
  - $.message: value_mismatch — expected 'Invalid request input, expected non-empty tags map', got 'Resource was not found'
  - $headers.x-amzn-errortype: shape_mismatch — expected '<shaped-not-asserted>', got 'NotFoundException'

This cluster carries no `stub_path` and no `owned_by`, i.e. no unimplemented-operation stub blocks it and no open issue carries its replay key.

Model evidence (services/service-com-amazonaws-macie2-macie2/smithy-model/com-amazonaws-macie2-macie2.json, via smithy_query operation=TagResource): input {resourceArn: __string, httpLabel, required; tags: TagMap, jsonName 'tags', clientOptional+required}, http {POST /tags/{resourceArn}, code 204}, errors: [] — no modeled error and no non-empty constraint on TagMap, so the 400 refusal and its sentence are the tagging layer's own, as recorded.

Code evidence: services/service-com-amazonaws-macie2-macie2/src/ops/tag_resource.rs lines 185-213 — ARN parse (185), region/state lock (189-190), `resource_tags_mut` miss -> `Scaffolded::tagged_resource_not_found()` (197-199), then the merge loop (205-207) and `tag_violation` (208-213); `tag_violation` (lines 230-255) tests only the upper bounds MAX_TAGS / MAX_TAG_KEY_CHARS / MAX_TAG_VALUE_CHARS, never an empty map.

## Steps to Reproduce
1. Clone this checkout, boot the emulator from it and replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
2. Observe fixture macie2-tagging-request-validation, step task#2: POST /tags/{resourceArn} against the macie2 endpoint with a well-formed macie2 ARN and a body whose `tags` member is present but empty ({"tags": {}}).
3. Expected (AWS): HTTP 400, body member `message` exactly 'Invalid request input, expected non-empty tags map', and no NotFoundException error type on the response.
4. Actual (emulator): HTTP 400 is never produced — the response is HTTP 404 with `message` = 'Resource was not found' and header `x-amzn-errortype: NotFoundException'.
5. Secondary check of the same gap: enable Macie, create a taggable macie2 resource, then POST /tags/<that resource's ARN> with {"tags": {}}. AWS refuses it 400 with the same sentence; the emulator returns 204 and writes nothing, confirming the empty-map check is absent rather than merely mis-ordered.
