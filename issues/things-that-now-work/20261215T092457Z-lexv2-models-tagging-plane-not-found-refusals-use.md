Issue-Source: trace-sweep-divergence
Issue-Trace: bot-tag-set-listing
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bot-tag-set-listing lex-models-v2-bot-tag-edits-and-test-alias-tags lex-models-v2-bot-tag-set-edits-and-default-alias lexv2-bot-tag-merge-and-removal lexv2-models-bot-tag-merge-and-key-removal
Issue-Shape-Id: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Key: lexv2-models|ListTagsForResource|4xx->4xx|$.message
Issue-Key: lexv2-models|TagResource|4xx->2xx|$
Issue-Key: lexv2-models|TagResource|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: lexv2-models|TagResource|4xx->2xx|status
Issue-Key: lexv2-models|TagResource|4xx->4xx|$.message
Issue-Key: lexv2-models|UntagResource|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Trace-Services: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Commit: 3450cc345cbb12fac5701ff1131d25dce9315547

# lexv2-models tagging plane: not-found refusals use the wrong sentence and a system-tag write AWS refuses is accepted

> _Note: this issue was identified against the code base at commit `3450cc345cbb12fac5701ff1131d25dce9315547`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
Four independent root causes on the lexmodelsv2 tagging plane (/tags/{resourceARN}: ListTagsForResource, TagResource, UntagResource). Three of them emit the service's generic read-failure sentence where AWS has a distinct, tagging-specific not-found sentence; the fourth accepts a reserved system-tag write that AWS refuses outright. The happy paths work in the same fixtures (tags are set, merged, listed and removed), so only these judgement/wording branches diverge.

Cause 1 of 4: ListTagsForResource on an ARN whose resource does not exist refuses with the generic retrieve sentence instead of the tagging sentence.
AWS: Smithy lexmodelsv2 ListTagsForResource is GET /tags/{resourceARN}, success code 200, resourceARN @httpLabel @required @length 1..1011, output tags (TagMap @length 0..200); modeled errors ResourceNotFoundException (404), ValidationException (400), ThrottlingException (429), InternalServerException (500). When the ARN names a Lex resource that does not exist, the recorded response is HTTP 404 ResourceNotFoundException with the message "Cannot perform tagging operation on resource since it does not exist" — the entire sentence is fixed text, it has NO variable part (neither the ARN nor the resource type is interpolated).
Emulator: the status (404) and the error class (ResourceNotFoundException) are right, but the message is the service's generic read sentence "Failed to retrieve resource since it does not exist" — the one the describe/read paths use.
Why: the two sentences are different error classes to a caller. AWS's tagging sentence says the tagging call could not be performed because its target is gone; the generic one is what a Describe of a missing resource says. A client (or an SDK waiter/cleanup loop) that matches the tagging sentence to decide "the resource is already gone, stop untagging" never recognises the refusal and treats it as an unexpected read failure.
Fix: the not-found branch of the ListTagsForResource handler in the lexmodelsv2 crate's tagging ops — emit the tagging-specific fixed sentence rather than reusing the shared read-failure message helper.
Traces: bot-tag-set-listing#task#9 (representative; cluster of 6, also #task#12, lex-models-v2-bot-tag-edits-and-test-alias-tags#task#11, lex-models-v2-bot-tag-set-edits-and-default-alias#task#10, lexv2-bot-tag-merge-and-removal#task#10, lexv2-models-bot-tag-merge-and-key-removal#task#13).

Cause 2 of 4: TagResource on an ARN whose resource does not exist refuses with the same wrong sentence.
AWS: Smithy lexmodelsv2 TagResource is POST /tags/{resourceARN}, success code 200 with an empty body, resourceARN @httpLabel @required and tags (TagMap) @required; modeled errors ResourceNotFoundException (404), ValidationException (400), ThrottlingException (429), InternalServerException (500). Tagging a resource that does not exist is refused with 404 ResourceNotFoundException and the same wholly fixed sentence "Cannot perform tagging operation on resource since it does not exist".
Emulator: 404 ResourceNotFoundException with "Failed to retrieve resource since it does not exist".
Why: as in Cause 1 — a provisioning client that tags a resource it believes it just created cannot tell AWS's "tagging target does not exist" from an unrelated read failure, so retry/rollback logic keyed on the service's sentence takes the wrong branch.
Fix: the not-found branch of the TagResource handler in the lexmodelsv2 crate's tagging ops (it shares the message helper with Causes 1 and 3).
Traces: lexv2-bot-tag-merge-and-removal#task#11 (cluster of 2, also lexv2-models-bot-tag-merge-and-key-removal#task#9).

Cause 3 of 4: UntagResource on an ARN whose resource does not exist refuses with the same wrong sentence.
AWS: Smithy lexmodelsv2 UntagResource is DELETE /tags/{resourceARN}, success code 200 with an empty body, tagKeys (TagKeyList) @httpQuery "tagKeys" @required; modeled errors ResourceNotFoundException (404), ValidationException (400), ThrottlingException (429), InternalServerException (500). Removing tags from a resource that does not exist is refused with 404 ResourceNotFoundException and the fixed sentence "Cannot perform tagging operation on resource since it does not exist".
Emulator: 404 ResourceNotFoundException with "Failed to retrieve resource since it does not exist".
Why: as above; this is the sentence a tear-down path sees most often, and it is the one that tells the caller untagging is moot because the resource is gone.
Fix: the not-found branch of the UntagResource handler in the lexmodelsv2 crate's tagging ops.
Traces: lexv2-models-bot-tag-merge-and-key-removal#task#10.

Cause 4 of 4: TagResource accepts a write to a reserved system tag that AWS refuses with HTTP 400.
AWS: recorded behavior only for this rule — the Smithy model states nothing about reserved tag keys (TagKey is a plain string @length 1..128 with no @pattern, TagMap @length 0..200), so the constraint is service behavior, not a modeled one. The recording shows AWS refusing the TagResource call with HTTP 400 and the body {"message": "Caller is an end user and not allowed to mutate system tags"}; the wire error type was not asserted by the fixture, and the modeled 400 error on this operation is ValidationException. The whole sentence is fixed text with no variable part. Hypothesis: the trigger is a key in AWS's reserved system-tag namespace (the "aws:"-prefixed keys AWS manages itself) appearing in the request's tags map; the recording establishes the refusal and its status/message, not the exact predicate.
Emulator: the call is accepted — HTTP 200 with an empty JSON body {}, no $.message and no x-amzn-errortype header — so the reserved key is written into the resource's tag map and subsequently listed.
Why: system tags are AWS-managed metadata; allowing a caller to mint or overwrite them means an emulator-backed test can create tag state no real account can, and conversely a client whose guard rails depend on AWS rejecting the reserved namespace (so it can fall back to a customer-namespaced key) never sees the 400 and ships a tag set that a real account refuses.
Fix: TagResource's request validation in the lexmodelsv2 crate — reject a reserved system-tag key before mutating state, answering the modeled 400 client error with the fixed sentence above.
Traces: lexv2-bot-tag-merge-and-removal#task#9.

Relation to open issues: none of the four is covered. 20261209T204622Z-lexv2-models-refusal-paths-accept-calls-aws-refuses.md owns the CreateBotAlias/DeleteBotAlias/CreateIntent/CreateSlot/UpdateBotLocale/DescribeImport/UpdateTestSet refusal clusters in this same replay and names no tagging operation; 20261209T132124Z-lexv2-models-5-net-new-causes-listtagsforresource-and.md (resolved) described ListTagsForResource as a 501 scaffold stub — it now answers, and answers with the wrong sentence, which is a different defect; 20261213T130543Z and the other tag issues in the listing belong to other services.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up: true, /__admin/health 200; 469/594 steps passed, score 79.0%). ARNs, bot ids, tag keys and names below are one run's variable parts filling the templates, not requirements.

Cause 1 — bot-tag-set-listing#task#9, ListTagsForResource [mismatch], expected status 404 / actual 404, cluster of 6: "$.message: value_mismatch (expected 'Cannot perform tagging operation on resource since it does not exist', got 'Failed to retrieve resource since it does not exist')". Divergence key: service=lexv2-models|ListTagsForResource|status=404->404|keys=$.message. Other members: bot-tag-set-listing#task#12, lex-models-v2-bot-tag-edits-and-test-alias-tags#task#11, lex-models-v2-bot-tag-set-edits-and-default-alias#task#10, lexv2-bot-tag-merge-and-removal#task#10, lexv2-models-bot-tag-merge-and-key-removal#task#13.

Cause 2 — lexv2-bot-tag-merge-and-removal#task#11, TagResource [mismatch], expected status 404 / actual 404, cluster of 2 (also lexv2-models-bot-tag-merge-and-key-removal#task#9): "$.message: value_mismatch (expected 'Cannot perform tagging operation on resource since it does not exist', got 'Failed to retrieve resource since it does not exist')". Divergence key: service=lexv2-models|TagResource|status=404->404|keys=$.message.

Cause 3 — lexv2-models-bot-tag-merge-and-key-removal#task#10, UntagResource [mismatch], expected status 404 / actual 404: "$.message: value_mismatch (expected 'Cannot perform tagging operation on resource since it does not exist', got 'Failed to retrieve resource since it does not exist')". Divergence key: service=lexv2-models|UntagResource|status=404->404|keys=$.message.

Cause 4 — lexv2-bot-tag-merge-and-removal#task#9, TagResource [mismatch], expected status 400 / actual 200: "status: expected 400, got 200; $: empty_body (expected {'message': 'Caller is an end user and not allowed to mutate system tags'}, got {}); $headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)". Divergence key: service=lexv2-models|TagResource|status=400->200|keys=$,$headers.x-amzn-errortype,status. The whole message is fixed text.

Smithy (services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/smithy-model/com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2.json): ListTagsForResource GET /tags/{resourceARN} code 200, output tags: TagMap (@length 0..200), errors ResourceNotFoundException(404)/ValidationException(400)/ThrottlingException(429)/InternalServerException(500); TagResource POST /tags/{resourceARN} code 200, tags @required; UntagResource DELETE /tags/{resourceARN} code 200, tagKeys @httpQuery "tagKeys" @required; TagKey string @length 1..128 with NO @pattern (so the reserved-namespace rule of Cause 4 is unmodeled service behavior); ResourceNotFoundException httpError 404, ValidationException httpError 400, both carrying a single `message` member.

## Steps to Reproduce
Cause 1: pick an ARN of the form arn:aws:lex:<region>:<account>:bot/<10-char id> for a bot that was never created (or that was created and then deleted until DescribeBot answers ResourceNotFoundException), then ListTagsForResource(resourceARN=<that arn>) -> expect HTTP 404 ResourceNotFoundException with message exactly "Cannot perform tagging operation on resource since it does not exist" (emulator: 404 with "Failed to retrieve resource since it does not exist").

Cause 2: TagResource(resourceARN=<the same nonexistent bot ARN>, tags={"owner": "team"}) -> expect 404 ResourceNotFoundException with the same "Cannot perform tagging operation on resource since it does not exist" sentence (emulator: the generic "Failed to retrieve resource since it does not exist").

Cause 3: UntagResource(resourceARN=<the same nonexistent bot ARN>, tagKeys=["owner"]) -> expect 404 ResourceNotFoundException with the same sentence (emulator: the generic one).

Cause 4: CreateBot and wait until DescribeBot reports Available; then TagResource(resourceARN="arn:aws:lex:<region>:<account>:bot/<botId>", tags={<a reserved system tag key, e.g. an "aws:"-prefixed key>: "<value>"}) -> expect HTTP 400 with body {"message": "Caller is an end user and not allowed to mutate system tags"} and the tag NOT present in a following ListTagsForResource (emulator: 200 with {} and the key stored).
