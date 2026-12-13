Issue-Source: trace-sweep-divergence
Issue-Trace: slot-and-slot-type-updates-persist
Issue-Step: task#11
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: slot-and-slot-type-updates-persist
Issue-Shape-Id: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Key: lexv2-models|UpdateSlot|2xx->2xx|$.valueElicitationSetting.promptSpecification.promptAttemptsSpecification.Initial.allowInterrupt
Issue-Key: lexv2-models|UpdateSlot|2xx->2xx|$.valueElicitationSetting.promptSpecification.promptAttemptsSpecification.Retry1.allowInterrupt
Issue-Finder-Service: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Trace-Services: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Commit: 4255ade0b3a3dc6268cb318328df54b96cc69118

# lexv2-models UpdateSlot response overrides submitted promptAttemptsSpecification allowInterrupt with true

> _Note: this issue was identified against the code base at commit `4255ade0b3a3dc6268cb318328df54b96cc69118`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateSlot

## Description
One cause, from one divergence cluster on the UpdateSlot response body. The step answered the expected 200, so the divergence is entirely in the serialized body.

Cause 1 of 1: UpdateSlot echoes promptAttemptsSpecification.<attempt>.allowInterrupt as true even when the request set it false.
AWS: Smithy (services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/smithy-model/com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2.json) PromptSpecification has required messageGroups (@length 1..5) and maxRetries (@range 0..5), optional allowInterrupt (BoxedBoolean) and optional promptAttemptsSpecification (PromptAttemptsSpecificationMap, keyed by attempt: Initial, Retry1, ...). PromptAttemptSpecification = {allowInterrupt: BoxedBoolean "Indicates whether the user can interrupt a speech prompt attempt from the bot", allowedInputTypes required, audioAndDTMFInputSpecification, textInputSpecification}. UpdateSlot replaces the slot definition and returns the stored valueElicitationSetting, so a request that sets allowInterrupt false on an attempt is echoed with false for that attempt; the member is only defaulted when the request omits it.
Emulator: the UpdateSlot 200 body comes back with allowInterrupt true for every attempt key present in the request (Initial and Retry1 in the recording), i.e. the handler substitutes its own default in place of the submitted per-attempt value.
Why: barge-in is reported as enabled on prompt attempts the author explicitly made non-interruptible. A client that updates a slot and reads the response back sees a setting it did not send, a read-modify-write loop re-submits true, and at runtime callers can talk over prompts that must be heard.
Fix: the UpdateSlot handler / its valueElicitationSetting serializer in the lexmodelsv2 crate - carry the submitted promptAttemptsSpecification entries (including allowInterrupt) into stored state and echo them, defaulting only when the member is absent.
Traces: slot-and-slot-type-updates-persist#task#11 (UpdateSlot).

Relation to open issues: the open issue 20261209T204622Z-lexv2-models-slot-and-slot-type-writes-do.md covers the same override on CreateSlot and DescribeSlot (its Issue-Key list carries lexv2-models|CreateSlot|...Initial.allowInterrupt, |CreateSlot|...Retry1.allowInterrupt, |DescribeSlot|...Initial.allowInterrupt, |DescribeSlot|...Retry1.allowInterrupt) but carries NO UpdateSlot replay key, so the UpdateSlot response path is not covered by it and is filed here.

## Evidence
Replay of simparity-wire-aws-v1, fixture slot-and-slot-type-updates-persist, step task#11, operation UpdateSlot. Status matched: expected 200, got 200. Body divergence (divergence_key service=lexv2-models|UpdateSlot|status=200->200|keys=$.valueElicitationSetting.promptSpecification.promptAttemptsSpecification.Initial.allowInterrupt,$.valueElicitationSetting.promptSpecification.promptAttemptsSpecification.Retry1.allowInterrupt):
  "$.valueElicitationSetting.promptSpecification.promptAttemptsSpecification.Initial.allowInterrupt: value_mismatch (expected False, got True)"
  "$.valueElicitationSetting.promptSpecification.promptAttemptsSpecification.Retry1.allowInterrupt: value_mismatch (expected False, got True)"
The UpdateSlot request sent allowInterrupt false for both attempt keys. The attempt key names (Initial, Retry1) are whichever keys the request's promptAttemptsSpecification map carries; the requirement is that each echoed entry's allowInterrupt equals the submitted value, not these two particular keys. Slot ids, names and timestamps in the recording are per-run values and are not part of the requirement.

## Steps to Reproduce
1. CreateBot / CreateBotLocale / CreateIntent, then CreateSlotType and CreateSlot for the locale (as in fixture slot-and-slot-type-updates-persist).
2. Call UpdateSlot(botId, botVersion=DRAFT, localeId, intentId, slotId, slotName, slotTypeId, valueElicitationSetting={slotConstraint, promptSpecification={messageGroups=[...], maxRetries=N, promptAttemptsSpecification={"Initial": {allowInterrupt: false, allowedInputTypes: {allowAudioInput: true, allowDTMFInput: true}}, "Retry1": {allowInterrupt: false, allowedInputTypes: {...}}}}}).
3. Expected (AWS): 200 whose valueElicitationSetting.promptSpecification.promptAttemptsSpecification.Initial.allowInterrupt and .Retry1.allowInterrupt are both false, matching the request.
4. Actual (emulator): 200 with both attempts reported allowInterrupt true.
