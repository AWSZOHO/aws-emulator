Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pipes.tag-resource-invalid-key-validation-rejected pipes.untag-resource-malformed-key-validation-rejected
Issue-Shape-Id: com.amazonaws.pipes#Pipes
Issue-Key: pipes.tag-resource-invalid-key-validation-rejected|run#7|AssertionError|assert message == expected_message, f"unexpected TagResource message {message!r}"
Issue-Key: pipes.untag-resource-malformed-key-validation-rejected|run#8|AssertionError|assert message == expected_message, f"unexpected UntagResource message {message!r}"
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.pipes#Pipes
Issue-Commit: 0cc7b744120f04df8b38954cf081151f2e36d428

# pipes: 2 net-new causes — the TagResource and UntagResource tag-key-length BadRequestException refusals drop AWS's {"message": ...} document and return the bare validation sentence as Error.Message

> _Note: this issue was identified against the code base at commit `0cc7b744120f04df8b38954cf081151f2e36d428`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
Two distinct root causes in the EventBridge Pipes tagging surface, both grounded in failing behavioral checks of this run. They are bundled because they belong to the same service (`pipes`); they are independent and BOTH must be closed before submitting. In both the HTTP status (400) and the error code (BadRequestException) are already correct and the inner validation sentence is already worded correctly — the whole divergence is the framing of Error.Message.

=== Cause 1 of 2: TagResource tag-key-length refusal returns the bare sentence instead of AWS's {"message": ...} document ===
Failing check: pipes.tag-resource-invalid-key-validation-rejected

AWS: Smithy (services/service-com-amazonaws-pipes-pipes/smithy-model/com-amazonaws-pipes-pipes.json) models TagResource as POST /tags/{resourceArn}, input member tags -> TagMap (@length min 1 max 50) whose key targets TagKey, a string with @length(min 1, max 128); modeled client errors are ValidationException (400), NotFoundException (404), InternalException (500). The model does NOT model the code actually returned, so for the code and the body this is recorded behavior only: an over-long tag key is refused with HTTP 400, Error.Code = BadRequestException, and Error.Message is a one-member JSON object literal that nests the validation sentence under a "message" key, with the sentence's apostrophes backslash-escaped:
  {"message": "1 validation error detected: Value \'{<key>=<value>}\' at \'addedTags\' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"}
Fixed text of that message (the requirement): the `{"message": "` ... `"}` framing; the words "N validation error(s) detected: Value ", " at ", " failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"; and the \'-escaped apostrophes around the quoted value and the quoted member name. Variable parts taken from the request and the model: N is the count of violating entries; <key>=<value> is the offending map entry rendered in map form from the request's tags; 'addedTags' is the service-side input member name for TagResource's tags; the two bounds (128 and 1) are TagKey's @length bounds. No value from any single run (a particular key string, tag value, pipe name or ARN) is part of the template.

Emulator: status 400 and code BadRequestException are correct, but Error.Message is the inner sentence ONLY, unframed and with plain apostrophes: `1 validation error detected: Value '{<key>=<value>}' at 'addedTags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]`. The {"message": ...} document and the backslash-escaped apostrophes are absent.

Why: a client that surfaces, logs, parses or string-matches Error.Message gets a sentence where AWS sends a JSON object literal. Callers that JSON-decode the body's message member (or that match on the leading `{"message":`) get nothing to decode against the emulator, and any comparison of the refusal payload — the common pattern for asserting a specific tagging rejection — diverges. The refusal itself is correct, so the divergence surfaces only in the error-handling path, which is exactly the path this check exercises.

Fix: the validation/serialization component that words the Pipes tagging constraint refusal — the TagResource handler's pre-model tag-key length validation and the error serializer that frames its report into Error.Message. Note this serializer has flapped between the two framings: fixed issue 20261209T054530Z-pipes-tag-key-length-rejections-return-the-bare.md asked for exactly this direction (bare sentence -> JSON document) and is grounded in these same two check ids; its reversal was adopted by fixed issue 20261211T015124Z-pipes-2-net-new-causes-the-tagresource-tag.md (grounded in the sibling id pipes.tag-resource-invalid-key-rejected), and 20261207T002323Z / 20261207T094636Z touch the same code in both directions. Whichever framing is adopted must satisfy the two check ids named here; a fix that satisfies only the sibling id leaves these red.

Traces: pipes.tag-resource-invalid-key-validation-rejected (AssertionError "unexpected TagResource message", check_pipes_tag_resource_invalid_key_validation_rejected.py line 31).

=== Cause 2 of 2: UntagResource tag-key-length refusal returns the bare sentence instead of AWS's {"message": ...} document ===
Failing check: pipes.untag-resource-malformed-key-validation-rejected

AWS: Smithy models UntagResource as DELETE /tags/{resourceArn}, input member tagKeys -> TagKeyList (@length min 0 max 50) whose member targets TagKey (@length min 1 max 128); modeled client errors are ValidationException (400), NotFoundException (404), InternalException (500). Recorded behavior only for the code and the body: an over-long key in tagKeys is refused with HTTP 400, Error.Code = BadRequestException, and Error.Message is the JSON object literal
  {"message": "1 validation error detected: Value \'[<key>]\' at \'removedTagKeys\' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"}
Fixed text: the `{"message": "` ... `"}` framing, "N validation error(s) detected: Value ", " at ", " failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]", and the \'-escaped apostrophes. Variable parts from the request/model: N; <key> rendered in LIST form (square brackets, since the violating member sits in a list, not a map); 'removedTagKeys' is the service-side input member name for UntagResource's tagKeys; the bounds 128 and 1 are TagKey's @length bounds. Note the constraint clause differs from Cause 1 ("Member must satisfy constraint" for the list member vs "Map keys must satisfy constraint" for the map key) and so does the rendering of the value — they are two separate wordings, not one shared string.

Emulator: status 400 and code BadRequestException are correct, but Error.Message is the inner sentence only: `1 validation error detected: Value '[<key>]' at 'removedTagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]` — no JSON document, plain apostrophes.

Why: same client impact as Cause 1 on the untag path; a caller that decodes or matches the refusal document cannot distinguish or parse the emulator's reply, while status and code look right.

Fix: the UntagResource handler's tag-key validation and the same tagging error serializer that frames the report into Error.Message; it must frame the removedTagKeys report the same way as the addedTags one while keeping the list-form value rendering and the "Member must satisfy constraint" clause distinct.

Traces: pipes.untag-resource-malformed-key-validation-rejected (AssertionError "unexpected UntagResource message", check_pipes_untag_resource_malformed_key_validation_rejected.py line 33).

## Evidence
Cause 1 — check pipes.tag-resource-invalid-key-validation-rejected. Setup: SQS source queue + SQS target queue + a role trusted by pipes.amazonaws.com; CreatePipe(..., DesiredState=STOPPED) settled to CurrentState=STOPPED. Call: TagResource(resourceArn=<pipe arn>, tags={"k"*200: "v"}).
  Error.Code expected BadRequestException — MATCHED.
  Error.Message expected (JSON object literal, apostrophes backslash-escaped):
    {"message": "1 validation error detected: Value \'{kkkk…(200 k's)=v}\' at \'addedTags\' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"}
  Error.Message actual (bare sentence, plain apostrophes, no framing):
    1 validation error detected: Value '{kkkk…(200 k's)=v}' at 'addedTags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]
  -> AssertionError: unexpected TagResource message (check_pipes_tag_resource_invalid_key_validation_rejected.py line 31). The sentence, the member name 'addedTags', the constraint clause and both bounds are already correct; the divergence is the missing {"message": ...} wrapper and the un-escaped apostrophes. The later legs (oversized key absent from ListTagsForResource; a well-formed tag env=good still accepted) were never reached.

Cause 2 — check pipes.untag-resource-malformed-key-validation-rejected. Same pipe setup, with tag env=keep-me applied first. Call: UntagResource(resourceArn=<pipe arn>, tagKeys=["k"*200]).
  Error.Code expected BadRequestException — MATCHED.
  Error.Message expected:
    {"message": "1 validation error detected: Value \'[kkkk…(200 k's)]\' at \'removedTagKeys\' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"}
  Error.Message actual:
    1 validation error detected: Value '[kkkk…(200 k's)]' at 'removedTagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]
  -> AssertionError: unexpected UntagResource message (check_pipes_untag_resource_malformed_key_validation_rejected.py line 33). The subsequent legs (env=keep-me untouched by the rejected call; UntagResource with the real key removing it) were never reached.

The 200-character key is only this run's filler for "a key longer than TagKey's 128-character maximum"; the requirement is the message template, not that literal string.

## Steps to Reproduce
Shared setup: create an SQS source queue and an SQS target queue; create an IAM role trusted by pipes.amazonaws.com with sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes/SendMessage; CreatePipe(Name=<name>, Source=<source queue arn>, SourceParameters={SqsQueueParameters:{BatchSize:1}}, Target=<target queue arn>, RoleArn=<role arn>, DesiredState=STOPPED) and poll DescribePipe until CurrentState=STOPPED. Keep the returned Arn.

Cause 1:
1. TagResource(resourceArn=<pipe arn>, tags={<a key longer than 128 chars>: "v"}).
2. Observe the ClientError: Error.Code is BadRequestException (correct) but Error.Message is the bare validation sentence instead of the JSON object literal {"message": "1 validation error detected: Value \'{<key>=v}\' at \'addedTags\' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"}.
3. ListTagsForResource(resourceArn=<pipe arn>) — the oversized key must be absent; TagResource(resourceArn=<pipe arn>, tags={"env": "good"}) must still succeed and show up.
4. Replay check pipes.tag-resource-invalid-key-validation-rejected to confirm.

Cause 2:
1. TagResource(resourceArn=<pipe arn>, tags={"env": "keep-me"}).
2. UntagResource(resourceArn=<pipe arn>, tagKeys=[<a key longer than 128 chars>]).
3. Observe the ClientError: Error.Code is BadRequestException (correct) but Error.Message is the bare sentence instead of {"message": "1 validation error detected: Value \'[<key>]\' at \'removedTagKeys\' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"}.
4. ListTagsForResource — env=keep-me must be untouched; UntagResource(resourceArn=<pipe arn>, tagKeys=["env"]) must then remove it.
5. Replay check pipes.untag-resource-malformed-key-validation-rejected to confirm.
