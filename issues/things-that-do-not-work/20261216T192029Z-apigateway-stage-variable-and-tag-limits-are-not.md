Issue-Source: trace-sweep-divergence
Issue-Trace: apigatewayv2-http-stage-100-variables-accepted-101-refused
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigatewayv2-http-stage-100-variables-accepted-101-refused apigatewayv2-http-stage-50-tags-accepted-51-refused-on-create-and-tag-resource apigatewayv2-http-stage-variable-name-64-chars-accepted-65-refused apigatewayv2-http-stage-variable-name-value-and-count-limits apigatewayv2-http-stage-variable-value-512-chars-accepted-513-refused
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigateway|CreateStage|4xx->2xx|$.message
Issue-Key: apigateway|CreateStage|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: apigateway|CreateStage|4xx->2xx|status
Issue-Key: apigateway|GetStage|4xx->2xx|$.message
Issue-Key: apigateway|GetStage|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: apigateway|GetStage|4xx->2xx|status
Issue-Key: apigateway|TagResource|4xx->2xx|$
Issue-Key: apigateway|TagResource|4xx->2xx|$headers.content-length
Issue-Key: apigateway|TagResource|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: apigateway|TagResource|4xx->2xx|status
Issue-Key: apigateway|GetTags|2xx->2xx|$.tags.team-50
Issue-Key: apigateway|GetStages|2xx->2xx|$.items[*]
Issue-Key: apigateway|UpdateStage|4xx->2xx|$.message
Issue-Key: apigateway|UpdateStage|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: apigateway|UpdateStage|4xx->2xx|status
Issue-Key: apigateway|GetStage|2xx->2xx|$.stageVariables.target
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: cfa1fbcd4a08f417dd8f60cc3b0897aad458f307

# apigateway stage variable and tag limits are not enforced, so over-limit values are stored (7 causes)

> _Note: this issue was identified against the code base at commit `cfa1fbcd4a08f417dd8f60cc3b0897aad458f307`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStage

## Description
The ApiGatewayV2 stage and tag handlers do not enforce the service quotas AWS enforces on stage variables and on the resultant tag set, so requests AWS refuses with 400 succeed and the over-limit values are persisted and served back. Seven causes.

Cause 1 of 7: CreateStage accepts more stage variables than the per-stage limit.
AWS: recorded behavior — a stage with 100 stage variables is accepted, and the 101st makes CreateStage answer 400 BadRequestException with message 'Too many stage variables defined.  Limit is 100.' (fixed text in full; the only variable part is the limit, which is 100) and an x-amzn-errortype response header.
Emulator: answers 201 and creates the stage.
Why: a client gets a stage that exceeds the quota; code that relies on the refusal to cap configuration growth never sees it, and the stage it then operates on could not exist on AWS.
Fix: CreateStage's stageVariables validation (count bound) in the apigatewayv2 operation handler.
Traces: apigatewayv2-http-stage-100-variables-accepted-101-refused#task#4.

Cause 2 of 7: GetStage serves the stage that the refused create should never have produced.
AWS: 404 NotFoundException with message 'Invalid stage identifier specified' (fixed text; no variable part) plus x-amzn-errortype.
Emulator: answers 200 with the stage body.
Why: the probe for 'was the over-limit stage rejected?' answers the wrong way round.
Fix: resolved with cause 1 (the stage must not be in state); same cluster covers the 50-tag, 64-char-name and 512-char-value fixtures.
Traces: apigatewayv2-http-stage-100-variables-accepted-101-refused#task#5.

Cause 3 of 7: TagResource lets the resultant tag set exceed 50 user tags.
AWS: when the request would take the resource past 50 user tags, TagResource answers 400 BadRequestException with body {'message': 'The resultant tag set must not have more than 50 user tags.'} (fixed text in full) and sets content-length and x-amzn-errortype.
Emulator: answers 204 with an empty body and applies the tag.
Why: a client can push a resource past the tag quota and never learns it; quota-handling code is dead.
Fix: TagResource's validation (resultant-tag-set bound) and the shared tag state for apigatewayv2 resources.
Traces: apigatewayv2-http-stage-50-tags-accepted-51-refused-on-create-and-tag-resource#task#6.

Cause 4 of 7: GetTags returns the 51st tag that AWS never stored.
AWS: the tag map contains only the 50 tags from the accepted call.
Emulator: $.tags carries the extra key written by cause 3.
Fix: resolved with cause 3.
Traces: apigatewayv2-http-stage-50-tags-accepted-51-refused-on-create-and-tag-resource#task#7.

Cause 5 of 7: UpdateStage accepts a stage variable value longer than the 512-character service limit.
AWS: recorded behavior — a 512-character stage variable value is accepted and a 513-character one makes UpdateStage answer 400 BadRequestException with message "The stage variable value '<value>' is too long.  The maximum length is 512." — the fixed text is "The stage variable value '" ... "' is too long.  The maximum length is 512." and the variable part is the offending value taken from the request. (Smithy types the member only as StringWithLengthBetween0And2048, so the 512 bound is recorded behavior.)
Emulator: answers 200 and applies the update.
Why: a client's over-long value is silently accepted and later rejected by AWS.
Fix: UpdateStage's stageVariables validation (value length bound).
Traces: apigatewayv2-http-stage-variable-value-512-chars-accepted-513-refused#task#6.

Cause 6 of 7: GetStage serves the over-long value, having overwritten the valid one.
AWS: the stage variable still holds the 512-character value from the accepted update.
Emulator: serves the 513-character value written by cause 5.
Fix: resolved with cause 5.
Traces: apigatewayv2-http-stage-variable-value-512-chars-accepted-513-refused#task#7.

Cause 7 of 7: GetStages lists stages built from requests AWS refuses.
AWS: only the stages created by accepted calls appear in $.items, in the recorded order.
Emulator: $.items carries additional stages whose stage variable names exceed the 64-character name limit and whose values exceed the 512-character value limit, and the item that should be present is displaced.
Why: a client enumerating stages sees configuration AWS would never hold.
Fix: the stage-variable name/value validation shared by CreateStage/UpdateStage, plus the stage state the list reads.
Traces: apigatewayv2-http-stage-variable-name-value-and-count-limits#task#9.

## Evidence
Cause 1: expected status 400 with $.message 'Too many stage variables defined.  Limit is 100.' and an x-amzn-errortype header; got 201 with neither. Cluster also covers apigatewayv2-http-stage-50-tags-accepted-51-refused-on-create-and-tag-resource#task#4, apigatewayv2-http-stage-variable-name-64-chars-accepted-65-refused#task#4, apigatewayv2-http-stage-variable-name-value-and-count-limits#task#4/#task#5/#task#8 and apigatewayv2-http-stage-variable-value-512-chars-accepted-513-refused#task#4.
Cause 2: expected 404 with $.message 'Invalid stage identifier specified'; got 200.
Cause 3: expected 400 with body {'message': 'The resultant tag set must not have more than 50 user tags.'} plus content-length and x-amzn-errortype; got 204 with an empty body and no such headers.
Cause 4: $.tags carries an extra key ('team-50' -> 'owner50' in the recording) that AWS does not hold.
Cause 5: expected 400 with $.message "The stage variable value '<513-char value>' is too long.  The maximum length is 512." and x-amzn-errortype; got 200.
Cause 6: $.stageVariables.<name> expected the 512-character value, got the 513-character value.
Cause 7: GetStages $.items[1] expected the 'longvars' stage, got 'longname' (a stage created from an over-long variable name), and $.items[2]/$.items[4] are extra stages created from over-limit values.

## Steps to Reproduce
1. Replay apigatewayv2-http-stage-100-variables-accepted-101-refused task#4 (CreateStage with 101 stage variables) and task#5 (GetStage on it): 201 then 200 instead of 400 then 404.
2. Replay apigatewayv2-http-stage-50-tags-accepted-51-refused-on-create-and-tag-resource task#6 (TagResource taking the set to 51 user tags) and task#7 (GetTags): 204 then a 51-key map instead of 400 then a 50-key map.
3. Replay apigatewayv2-http-stage-variable-value-512-chars-accepted-513-refused task#6 (UpdateStage with a 513-character value) and task#7 (GetStage): 200 and the over-long value stored instead of 400 and the 512-character value retained.
4. Replay apigatewayv2-http-stage-variable-name-value-and-count-limits task#9 (GetStages): the list contains stages created from over-limit names and values.
