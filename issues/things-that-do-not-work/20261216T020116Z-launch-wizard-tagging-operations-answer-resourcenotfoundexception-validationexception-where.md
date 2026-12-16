Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: launch-wizard.list-tags-for-resource-nonexistent-arn-not-found launch-wizard.tag-resource-exceeds-max-tags-rejected launch-wizard.untag-resource-exceeds-max-tagkeys-rejected
Issue-Shape-Id: com.amazonaws.launchwizard#LaunchWizard
Issue-Key: launch-wizard.list-tags-for-resource-nonexistent-arn-not-found|run#5|AssertionError|assert code == "NotFoundException", f"expected NotFoundException, got {code!r}"
Issue-Key: launch-wizard.tag-resource-exceeds-max-tags-rejected|run#6|AssertionError|assert code == "NotFoundException", f"expected NotFoundException, got {code!r}"
Issue-Key: launch-wizard.untag-resource-exceeds-max-tagkeys-rejected|run#6|AssertionError|assert code == "NotFoundException", f"expected NotFoundException, got {code!r}"
Issue-Finder-Service: com.amazonaws.launchwizard#LaunchWizard
Issue-Trace-Services: com.amazonaws.launchwizard#LaunchWizard
Issue-Commit: bd301f55bd1a48c69b07a284d4a1a934553971ab

# launch-wizard tagging operations answer ResourceNotFoundException/ValidationException where AWS answers NotFoundException "Resource was not found" / BadRequestException "Invalid input resource arn" (2 causes)

> _Note: this issue was identified against the code base at commit `bd301f55bd1a48c69b07a284d4a1a934553971ab`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
REOPENS 20261214T205337Z-launch-wizard-listtagsforresource-error-response.md: its fix left the call refused. That resolved issue re-pointed the three tagging operations' failure modes at the operations' MODELLED errors (ResourceNotFoundException / ValidationException); AWS answers these two failure modes through the shared tagging layer's own, unmodelled error classes, so the calls are still refused, now with a different code and message than AWS uses. This is the same root cause the still-open wire issue 20261215T195349Z-launchwizard-launch-wizard-tagging-operations-answer-the-wrong-not.md describes for the not-found arm; it is named here because that issue does not carry these behavioral check ids, and the ARN-parse arm below is not covered by it. The earlier static issue 20261214T083912Z-launch-wizard-tagresource-error-response.md argued the opposite (model-declared codes) and is what drove the regression; it should be closed as model-reasoning that the recordings contradict.

All three Launch Wizard resource-tagging operations (ListTagsForResource GET /tags/{resourceArn}, TagResource POST /tags/{resourceArn}, UntagResource DELETE /tags/{resourceArn}) are affected identically; the two causes below are the two refusal arms they share.

Cause 1 of 2: a well-formed deployment ARN that resolves no deployment is refused under the wrong error class and message, on all three tagging operations.
  AWS: recorded behavior only. Smithy (services/service-com-amazonaws-launchwizard-launchwizard/smithy-model/com-amazonaws-launchwizard-launchwizard.json) binds ListTagsForResource/TagResource/UntagResource to errors [InternalServerException 500, ResourceNotFoundException 404, ValidationException 400] and defines NO NotFoundException shape at all, so the model does not describe this case and the recording is the only authority. AWS answers HTTP 404 with error code NotFoundException and message "Resource was not found". That message is entirely FIXED text: it carries no variable part — no ARN, no deployment id, no limit — so it is reproduced verbatim and nothing from the request or state is spliced into it. The existence check runs FIRST, before any judgement of the tag map or tag-key list: a request carrying 201 tags (above the modelled Tags max of 200) against a nonexistent ARN still answers this not-found refusal, not a tag-count validation error, and so does the one-tag control against the same ARN.
  Emulator: HTTP 404 with error code ResourceNotFoundException and the deployment-lookup message constant state::DEPLOYMENT_NOT_FOUND_MESSAGE (recorded previously as "The specified deployment does not exist."). Replay: all three checks fail at `assert code == "NotFoundException"` with `got 'ResourceNotFoundException'`.
  Why: an SDK client dispatches on the error code / x-amzn-errortype. Against the emulator the refusal deserializes into the modelled ResourceNotFoundException variant, so a `catch ResourceNotFoundException` branch runs; against AWS the type is unmodelled and the SDK surfaces a generic unknown service error, so that branch never runs. Code written and tested against the emulator takes a different path in production, and any client logging or matching the message text sees different words.
  Fix: the not-found arm of each tagging operation's handler (and the shared state helper it calls) must raise the tagging layer's NotFoundException at 404 with the fixed message "Resource was not found", distinct from the deployment readers' ResourceNotFoundException. The three handlers currently inline the deployment-lookup error, so the fix belongs in one shared tagging not-found path.
  Traces: launch-wizard.list-tags-for-resource-nonexistent-arn-not-found, launch-wizard.tag-resource-exceeds-max-tags-rejected, launch-wizard.untag-resource-exceeds-max-tagkeys-rejected. Code: services/service-com-amazonaws-launchwizard-launchwizard/src/ops/list_tags_for_resource.rs:168-180 (ResourceNotFoundException + DEPLOYMENT_NOT_FOUND_MESSAGE), and the equivalent arms in src/ops/tag_resource.rs and src/ops/untag_resource.rs.

Cause 2 of 2: a resourceArn whose deployment id is not UUID-shaped is refused under the wrong error class.
  AWS: recorded behavior only; the model again declares no BadRequestException shape for these operations. An ARN that the tagging layer cannot parse as a resource of this service is refused at the framework level with error code BadRequestException and message "Invalid input resource arn" — again wholly fixed text with no request-derived part. This is a DISTINCT code from the resource-lookup refusal of cause 1, which is the contrast the check asserts: ARN parsing fails before, and differently from, resource lookup.
  Emulator: the parse failure is refused with the modelled ValidationException (HTTP 400) carrying state::INVALID_RESOURCE_ARN_MESSAGE — the message text matches, the error code does not.
  Why: a client distinguishing a malformed-ARN programming error from a missing resource branches on the code; against the emulator both parse failures and tag-map validation failures arrive as ValidationException, collapsing a distinction AWS keeps.
  Fix: the ARN-parse arm of each tagging handler must raise the unmodelled BadRequestException at 400 with the same fixed message, rather than the modelled ValidationException (which stays correct for tag-map/tag-key constraint failures).
  Traces: launch-wizard.list-tags-for-resource-nonexistent-arn-not-found (second assertion of that check — it is reached only once cause 1 is fixed, so a fixer closing cause 1 alone sees this check still fail). Code: src/ops/list_tags_for_resource.rs:151-157, src/state.rs:1429-1439 (INVALID_RESOURCE_ARN_MESSAGE and its doc comment asserting the modelled ValidationException is the right channel), and the matching arms in tag_resource.rs / untag_resource.rs.

## Evidence
Behavioral replay, service launch-wizard, 16/19 passed; all 3 failures are these tagging checks and all fail on the same assertion:

[mismatch] launch-wizard.list-tags-for-resource-nonexistent-arn-not-found
  check_launch_wizard_list_tags_for_resource_nonexistent_arn_not_found.py:34
  assert code == "NotFoundException" -> AssertionError: expected NotFoundException, got 'ResourceNotFoundException'
  (call: lw.list_tags_for_resource(resourceArn="arn:aws:launchwizard:<region>:<account>:deployment/<fresh uuid4>"))
  later assertions in the same check, not yet reached: message == "Resource was not found"; then for an ARN whose deployment id is not UUID-shaped, code == "BadRequestException" and message == "Invalid input resource arn".

[mismatch] launch-wizard.tag-resource-exceeds-max-tags-rejected
  check_launch_wizard_tag_resource_exceeds_max_tags_rejected.py:34
  assert code == "NotFoundException" -> AssertionError: expected NotFoundException, got 'ResourceNotFoundException'
  (call: lw.tag_resource(resourceArn=<nonexistent uuid ARN>, tags={201 entries}); the one-tag control on the same ARN must answer identically.)

[mismatch] launch-wizard.untag-resource-exceeds-max-tagkeys-rejected
  check_launch_wizard_untag_resource_exceeds_max_tagkeys_rejected.py:35
  assert code == "NotFoundException" -> AssertionError: expected NotFoundException, got 'ResourceNotFoundException'
  (call: lw.untag_resource(resourceArn=<nonexistent uuid ARN>, tagKeys=[201 keys]); the one-key control must answer identically.)

Expected vs actual, per arm:
  nonexistent but parseable deployment ARN — expected 404 code NotFoundException, message "Resource was not found"; actual 404 code ResourceNotFoundException, message state::DEPLOYMENT_NOT_FOUND_MESSAGE.
  non-UUID deployment id in the ARN — expected 400 code BadRequestException, message "Invalid input resource arn"; actual 400 code ValidationException, message "Invalid input resource arn".

Model evidence (smithy_query query="operation", operation="ListTagsForResource,TagResource,UntagResource" on services/service-com-amazonaws-launchwizard-launchwizard/smithy-model/com-amazonaws-launchwizard-launchwizard.json): each of the three declares errors [InternalServerException 500, ResourceNotFoundException 404, ValidationException 400]; neither NotFoundException nor BadRequestException is a shape in this model, so both recorded codes are unmodelled and only the recordings establish them. Tags is @length(min 1, max 200) and TagKeyList likewise, which is the bound the 201-entry requests exceed — and which AWS never reaches because existence is judged first.

Code evidence (current checkout): src/ops/list_tags_for_resource.rs:151-157 raises ValidationException(INVALID_RESOURCE_ARN_MESSAGE) for an unparseable ARN and :168-180 raises ResourceNotFoundException(DEPLOYMENT_NOT_FOUND_MESSAGE) for an absent deployment; src/state.rs:1429-1439 documents the modelled-ValidationException choice. The same two arms exist in tag_resource.rs and untag_resource.rs.

Health control: ListWorkloads(maxResults=1) in the same check still succeeds, so the API channel itself is fine — only the tagging refusal classification diverges.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the three behavioral checks listed in trace_ids.
2. By hand against the launchwizard endpoint, with ACCOUNT from sts:GetCallerIdentity and a freshly generated UUID:
   a. GET /tags/arn:aws:launchwizard:<region>:<account>:deployment/<fresh-uuid4>  -> ListTagsForResource
      observed: 404, code ResourceNotFoundException, message "The specified deployment does not exist."
      expected: 404, code NotFoundException, message "Resource was not found"
   b. POST /tags/<same ARN> with a body of 201 tags, and again with a single tag -> TagResource
      both observed: 404 ResourceNotFoundException; both expected: 404 NotFoundException "Resource was not found" (existence is judged before the tag map).
   c. DELETE /tags/<same ARN>?tagKeys=... with 201 keys, and again with one key -> UntagResource
      same expected/observed pair as (b).
   d. GET /tags/arn:aws:launchwizard:<region>:<account>:deployment/sim2real0000000nosuch (non-UUID deployment id)
      observed: 400, code ValidationException, message "Invalid input resource arn"
      expected: 400, code BadRequestException, same message.
3. ListWorkloads(maxResults=1) continues to succeed throughout, confirming the divergence is confined to the tagging refusal classification.
