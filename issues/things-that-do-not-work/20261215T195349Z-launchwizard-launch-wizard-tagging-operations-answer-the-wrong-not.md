Issue-Source: trace-sweep-divergence
Issue-Trace: launch-wizard-tag-operations-unknown-resource
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: launch-wizard-tag-operations-unknown-resource
Issue-Shape-Id: com.amazonaws.launchwizard#LaunchWizard
Issue-Key: launchwizard|ListTagsForResource|4xx->4xx|$.message
Issue-Key: launchwizard|ListTagsForResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: launchwizard|TagResource|4xx->4xx|$.message
Issue-Key: launchwizard|TagResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: launchwizard|UntagResource|4xx->4xx|$.message
Issue-Key: launchwizard|UntagResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.launchwizard#LaunchWizard
Issue-Trace-Services: com.amazonaws.launchwizard#LaunchWizard
Issue-Commit: cbc07e05d72ff6acd76ee32847f259ce393ba69e

# Launch Wizard tagging operations answer the wrong not-found error class and message

> _Note: this issue was identified against the code base at commit `cbc07e05d72ff6acd76ee32847f259ce393ba69e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
All three Launch Wizard resource-tagging operations (`ListTagsForResource`, `TagResource`, `UntagResource`) reject a well-formed resource ARN that resolves no deployment with the service's own deployment-lookup failure instead of the failure AWS's tagging layer returns for these three operations. The HTTP status (404) is right; the error TYPE header and the message are both wrong, on every one of the three operations. 3 causes, one per operation, all with the same root cause.

Cause 1 of 3: ListTagsForResource on an unknown resource ARN (fixture launch-wizard-tag-operations-unknown-resource, step task#1).
  AWS: recorded behavior only. The Smithy model (com.amazonaws.launchwizard#ListTagsForResource) declares only InternalServerException/ResourceNotFoundException/ValidationException and defines no NotFoundException shape at all, so the model does not describe this case; the recording is the only authority. The recorded response is HTTP 404 with header `x-amzn-errortype: NotFoundException` and body `{"message":"Resource was not found"}`. The whole message is FIXED text — it carries no variable part (no ARN, no deployment id, no limit), so it is reproduced exactly as written. Hypothesis: the tagging operations of this service are served by the shared AWS tagging layer, which raises its own NotFoundException rather than the service's modeled ResourceNotFoundException.
  Emulator: HTTP 404 with `x-amzn-errortype: ResourceNotFoundException` and message `The specified deployment does not exist.`
  Why: an SDK client dispatches on the errortype header. Against the emulator the failure deserializes into the modeled ResourceNotFoundException variant and a `catch ResourceNotFoundException` branch runs; against AWS the type is unmodeled, so the SDK surfaces a generic/unknown service error and that branch never runs. Code written and tested against the emulator takes a different path in production, and any client that asserts on the message text sees different words.
  Fix: the not-found arm of this operation's handler — it must raise the tagging layer's NotFoundException with the fixed message `Resource was not found`, not the service's deployment-lookup error. The tagging operations need their own not-found error distinct from the deployment readers'.
  Traces: launch-wizard-tag-operations-unknown-resource#task#1. Handler arm: services/service-com-amazonaws-launchwizard-launchwizard/src/ops/list_tags_for_resource.rs:168-180.

Cause 2 of 3: TagResource on an unknown resource ARN (fixture launch-wizard-tag-operations-unknown-resource, step task#2).
  AWS: recorded behavior only; the model declares ResourceNotFoundException (404) for TagResource and no NotFoundException shape. The recorded response is HTTP 404, `x-amzn-errortype: NotFoundException`, body message `Resource was not found` — entirely fixed text, no request- or state-derived part.
  Emulator: HTTP 404, `x-amzn-errortype: ResourceNotFoundException`, message `The specified deployment does not exist.`
  Why: same as cause 1 — a client's not-found handling for a tag write is selected by a type the emulator never emits, and the message a client logs or matches on differs.
  Fix: the not-found arm of this operation's handler, which resolves the deployment before judging the tag map.
  Traces: launch-wizard-tag-operations-unknown-resource#task#2. Handler arm: services/service-com-amazonaws-launchwizard-launchwizard/src/ops/tag_resource.rs:198-210.

Cause 3 of 3: UntagResource on an unknown resource ARN (fixture launch-wizard-tag-operations-unknown-resource, step task#3).
  AWS: recorded behavior only; the model declares ResourceNotFoundException (404) for UntagResource and no NotFoundException shape. The recorded response is HTTP 404, `x-amzn-errortype: NotFoundException`, body message `Resource was not found` — all fixed text.
  Emulator: HTTP 404, `x-amzn-errortype: ResourceNotFoundException`, message `The specified deployment does not exist.`
  Why: same as causes 1 and 2; an idempotent untag against a vanished resource is classified under a type AWS does not use here.
  Fix: the not-found arm of this operation's handler.
  Traces: launch-wizard-tag-operations-unknown-resource#task#3.

No open issue covers any of these (no launchwizard issues are filed). The three handlers each hard-code the deployment-lookup message constant, so the fix belongs in a single tagging not-found path shared by all three rather than three independent edits.

## Evidence
Replay of fixture `launch-wizard-tag-operations-unknown-resource` (trace set simparity-wire-aws-v1), 3 mismatched steps, all status 404 -> 404 with diverging error identity:

step task#1 (ListTagsForResource):
  expected $headers.x-amzn-errortype = 'NotFoundException'; actual 'ResourceNotFoundException'
  expected $.message = 'Resource was not found'; actual 'The specified deployment does not exist.'
step task#2 (TagResource):
  expected $headers.x-amzn-errortype = 'NotFoundException'; actual 'ResourceNotFoundException'
  expected $.message = 'Resource was not found'; actual 'The specified deployment does not exist.'
step task#3 (UntagResource):
  expected $headers.x-amzn-errortype = 'NotFoundException'; actual 'ResourceNotFoundException'
  expected $.message = 'Resource was not found'; actual 'The specified deployment does not exist.'

Model evidence (smithy_query on services/service-com-amazonaws-launchwizard-launchwizard/smithy-model/com-amazonaws-launchwizard-launchwizard.json):
  ListTagsForResource GET /tags/{resourceArn}, TagResource POST /tags/{resourceArn}, UntagResource DELETE /tags/{resourceArn}; each errors = [InternalServerException 500, ResourceNotFoundException 404, ValidationException 400].
  shape NotFoundException: not found in the model (did_you_mean ResourceNotFoundException) — so the recorded wire type is unmodeled and only the recording establishes it.

Code evidence: list_tags_for_resource.rs:168-180 and tag_resource.rs:198-210 both return ResourceNotFoundException with state::DEPLOYMENT_NOT_FOUND_MESSAGE; untag_resource.rs does the same.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture `launch-wizard-tag-operations-unknown-resource` (steps task#1, task#2, task#3).
2. Equivalently, by hand against the launchwizard endpoint, using a syntactically valid deployment ARN whose deployment id does not exist in state:
   a. GET /tags/{resourceArn}            -> ListTagsForResource
   b. POST /tags/{resourceArn} with a body of one tag -> TagResource
   c. DELETE /tags/{resourceArn}?tagKeys=<key>        -> UntagResource
3. Each answers 404 with header x-amzn-errortype: ResourceNotFoundException and body message 'The specified deployment does not exist.'
4. Expected on all three: 404 with header x-amzn-errortype: NotFoundException and body message 'Resource was not found'.
