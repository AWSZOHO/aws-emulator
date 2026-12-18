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
Issue-Commit: 2e3ecf198836dd9750776837ee0ccb2d23809b33

# launchwizard tagging operations refuse an unknown resource with ResourceNotFoundException instead of NotFoundException "Resource was not found"

> _Note: this issue was identified against the code base at commit `2e3ecf198836dd9750776837ee0ccb2d23809b33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
All three Launch Wizard resource-tagging operations (ListTagsForResource GET /tags/{resourceArn}, TagResource POST /tags/{resourceArn}, UntagResource DELETE /tags/{resourceArn}) refuse a well-formed but unresolvable deployment ARN under the wrong error class and with the wrong message. The HTTP status (404) is correct on all three; the error code carried in x-amzn-errortype and the body's $.message are not. 3 causes, one per operation, all sharing the same not-found arm.

Related open issue: 20261216T020116Z-launch-wizard-tagging-operations-answer-resourcenotfoundexception-validationexception-where.md describes the same root cause from the BEHAVIORAL corpus, but it carries only behavioral check ids (launch-wizard.list-tags-for-resource-nonexistent-arn-not-found and friends) and none of the wire replay keys below, so the wire corpus is not gated by it. Also related: 20261217T005851Z-launch-wizard-listtagsforresource-refuses-an-unparseable-resourcearn-with-validationexception-where.md (the ARN-PARSE arm, a different refusal — not this one).

Cause 1 of 3: ListTagsForResource on an unknown deployment ARN.
  AWS: recorded behavior only. Smithy (services/service-com-amazonaws-launchwizard-launchwizard/smithy-model/com-amazonaws-launchwizard-launchwizard.json, smithy_query query="operation") binds ListTagsForResource to errors [InternalServerException 500, ResourceNotFoundException 404, ValidationException 400] and declares NO NotFoundException shape at all, so the model does not describe this case and the recording is the sole authority. AWS answers HTTP 404 with x-amzn-errortype: NotFoundException and body message "Resource was not found". That message is ENTIRELY FIXED text: it has no variable part at all — no ARN, no deployment id, no limit, nothing spliced from the request or from state — so it is reproduced verbatim.
  Emulator: HTTP 404 (status agrees) with x-amzn-errortype: ResourceNotFoundException and message "The specified deployment does not exist." — the deployment-lookup message constant, whose only variable-looking part is in fact also fixed text.
  Why: an SDK client dispatches on the error code. Against the emulator the refusal deserializes into the MODELLED ResourceNotFoundException variant, so a `catch ResourceNotFoundException` branch runs; against AWS the code is unmodelled, so the SDK surfaces a generic unknown-service-error and that branch never runs. Code written and tested against the emulator takes a different path in production, and any client that matches or logs the message text reads different words.
  Fix: the not-found arm of the ListTagsForResource handler (and the shared state helper it calls for deployment lookup) must raise the tagging layer's NotFoundException at 404 with the fixed message "Resource was not found", kept distinct from the deployment readers' ResourceNotFoundException.
  Traces: launch-wizard-tag-operations-unknown-resource#task#1. Code: services/service-com-amazonaws-launchwizard-launchwizard/src/ops/list_tags_for_resource.rs (not-found arm, ResourceNotFoundException + state::DEPLOYMENT_NOT_FOUND_MESSAGE).

Cause 2 of 3: TagResource on an unknown deployment ARN.
  AWS: recorded behavior only; same model evidence — TagResource declares the same three errors and no NotFoundException. AWS answers HTTP 404, x-amzn-errortype: NotFoundException, message "Resource was not found" (wholly fixed text). Existence is judged BEFORE the tag map, so the tags payload never changes this refusal.
  Emulator: HTTP 404 with x-amzn-errortype: ResourceNotFoundException and message "The specified deployment does not exist."
  Why: identical to cause 1 — the client's error-type branch and any message match diverge between emulator and AWS for a write path.
  Fix: the not-found arm of the TagResource handler, routed through the same shared tagging not-found path as cause 1.
  Traces: launch-wizard-tag-operations-unknown-resource#task#2. Code: services/service-com-amazonaws-launchwizard-launchwizard/src/ops/tag_resource.rs (not-found arm).

Cause 3 of 3: UntagResource on an unknown deployment ARN.
  AWS: recorded behavior only; same model evidence for UntagResource. AWS answers HTTP 404, x-amzn-errortype: NotFoundException, message "Resource was not found" (wholly fixed text). Existence is judged before the tagKeys list.
  Emulator: HTTP 404 with x-amzn-errortype: ResourceNotFoundException and message "The specified deployment does not exist."
  Why: identical to causes 1 and 2, on the delete path.
  Fix: the not-found arm of the UntagResource handler, routed through the same shared tagging not-found path.
  Traces: launch-wizard-tag-operations-unknown-resource#task#3. Code: services/service-com-amazonaws-launchwizard-launchwizard/src/ops/untag_resource.rs (not-found arm).

All three causes are one shared defect: the tagging layer reuses the deployment-reader not-found error instead of the tagging layer's own unmodelled NotFoundException, so the single fix is one shared not-found path that all three handlers call.

## Evidence
Wire replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 33 steps, 23 passed, 10 mismatched). Three net-new mismatch clusters, none carrying stub_path or owned_by:

[mismatch] fixture launch-wizard-tag-operations-unknown-resource step task#1 — ListTagsForResource
  expected_status 404, actual_status 404
  $.message: value_mismatch (expected 'Resource was not found', got 'The specified deployment does not exist.')
  $headers.x-amzn-errortype: value_mismatch (expected 'NotFoundException', got 'ResourceNotFoundException')

[mismatch] fixture launch-wizard-tag-operations-unknown-resource step task#2 — TagResource
  expected_status 404, actual_status 404
  $.message: value_mismatch (expected 'Resource was not found', got 'The specified deployment does not exist.')
  $headers.x-amzn-errortype: value_mismatch (expected 'NotFoundException', got 'ResourceNotFoundException')

[mismatch] fixture launch-wizard-tag-operations-unknown-resource step task#3 — UntagResource
  expected_status 404, actual_status 404
  $.message: value_mismatch (expected 'Resource was not found', got 'The specified deployment does not exist.')
  $headers.x-amzn-errortype: value_mismatch (expected 'NotFoundException', got 'ResourceNotFoundException')

Expected vs actual, the same on all three operations:
  expected: HTTP 404, x-amzn-errortype 'NotFoundException', message 'Resource was not found' (fixed text, no request- or state-derived parts)
  actual:   HTTP 404, x-amzn-errortype 'ResourceNotFoundException', message 'The specified deployment does not exist.'

Model evidence (smithy_query query="operation", operation="ListTagsForResource,TagResource,UntagResource", model_path=services/service-com-amazonaws-launchwizard-launchwizard/smithy-model/com-amazonaws-launchwizard-launchwizard.json): each of the three binds errors [InternalServerException httpError 500, ResourceNotFoundException httpError 404, ValidationException httpError 400]; NotFoundException is not a shape in this model, so the recorded code is unmodelled and the recording is the only authority. Tags and TagKeyList are both @length(min 1, max 200); those bounds are never reached here because existence is judged first.

The HTTP status is right in every case — only the error-code classification and the message text diverge.

## Steps to Reproduce
1. Clone this checkout, boot the emulator from it, and replay fixture launch-wizard-tag-operations-unknown-resource (steps task#1, task#2, task#3) from trace set simparity-wire-aws-v1.
2. Or by hand against the launchwizard endpoint, using a deployment ARN that is well-formed but resolves no deployment (arn:aws:launchwizard:<region>:<account>:deployment/<fresh uuid4>):
   a. GET /tags/<arn>  -> ListTagsForResource
      observed: 404, x-amzn-errortype ResourceNotFoundException, message "The specified deployment does not exist."
      expected: 404, x-amzn-errortype NotFoundException, message "Resource was not found"
   b. POST /tags/<arn> with any valid tag map -> TagResource; same observed/expected pair.
   c. DELETE /tags/<arn>?tagKeys=<any key> -> UntagResource; same observed/expected pair.
3. Confirm the fix by re-replaying all three steps named in Issue-Trace/Issue-Step and Issue-Trace-Ids; each must report status 404 with errortype NotFoundException and the exact message "Resource was not found".
