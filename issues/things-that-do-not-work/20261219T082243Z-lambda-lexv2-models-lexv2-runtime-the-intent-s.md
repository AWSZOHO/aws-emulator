Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__lexv2-models__lexv2-runtime.code-hook-elicited-slot-hands-the-next-step-back-to-the-function lambda__lexv2-models__lexv2-runtime.code-hook-event-names-dialog-then-fulfillment-source lambda__lexv2-models__lexv2-runtime.code-hook-runtime-hints-persist-into-session-state lambda__lexv2-models__lexv2-runtime.delegating-dialog-hook-is-shown-the-proposed-slot-elicitation lambda__lexv2-models__lexv2-runtime.dialog-hook-event-names-dialog-code-hook-as-its-source lambda__lexv2-models__lexv2-runtime.intent-dialog-code-hook-runs-on-each-turn-once-enabled lambda__lexv2-models__lexv2-runtime.unrecognized-confirmation-answer-retries-through-the-elicitation-code-hook
Issue-Key: lambda__lexv2-models__lexv2-runtime.code-hook-elicited-slot-hands-the-next-step-back-to-the-function|run#15|AssertionError|assert json.loads(after["sessionAttributes"]["log"]) == [
Issue-Key: lambda__lexv2-models__lexv2-runtime.code-hook-event-names-dialog-then-fulfillment-source|run#12|AssertionError|assert state["sessionAttributes"]["trail"] == (
Issue-Key: lambda__lexv2-models__lexv2-runtime.code-hook-runtime-hints-persist-into-session-state|run#10|AssertionError|assert json.loads(state["sessionAttributes"]["seen"]) == [None, hints, hints], (
Issue-Key: lambda__lexv2-models__lexv2-runtime.delegating-dialog-hook-is-shown-the-proposed-slot-elicitation|run#19|AssertionError|assert attrs2 == {"calls": "2", "call1": "DialogCodeHook/ElicitSlot:Nights",
Issue-Key: lambda__lexv2-models__lexv2-runtime.dialog-hook-event-names-dialog-code-hook-as-its-source|run#12|AssertionError|assert trail == ["DialogCodeHook", "DialogCodeHook", "FulfillmentCodeHook"], (
Issue-Key: lambda__lexv2-models__lexv2-runtime.intent-dialog-code-hook-runs-on-each-turn-once-enabled|run#11|AssertionError|assert attrs == {"hookRuns": "2", "source": "DialogCodeHook", "sizeSeen": "large"}, (
Issue-Key: lambda__lexv2-models__lexv2-runtime.unrecognized-confirmation-answer-retries-through-the-elicitation-code-hook|run#15|AssertionError|assert asked == ("ConfirmIntent", None, plain * 2, "None"), (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2 com.amazonaws.lexruntimev2#AWSDeepSenseRunTimeServiceApi2_0
Issue-Commit: 39c6c33ab6f1a7c36812924e2efa6f0ce75350c8

# lambda__lexv2-models__lexv2-runtime: the intent's dialog code hook is invoked twice on the turn that fills a slot, so every hook trail carries one extra DialogCodeHook call

> _Note: this issue was identified against the code base at commit `39c6c33ab6f1a7c36812924e2efa6f0ce75350c8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RecognizeText

## Description
Cause 1 of 1: a Lex V2 conversation turn that fills a slot invokes the intent's dialog code hook Lambda TWICE instead of once.

AWS: on a RecognizeText turn, Lex V2 invokes the intent's dialog code hook exactly ONCE per turn when DialogCodeHook is enabled. The function is handed the event with invocationSource 'DialogCodeHook', returns a dialogAction directive (Delegate / ElicitSlot / Close), and Lex applies that directive and ends the turn — it does not call the hook again within the same turn. When the intent is then ready to be fulfilled, Lex invokes the hook once more with invocationSource 'FulfillmentCodeHook'. So across an initial turn plus the turn that supplies the missing slot, a function that appends its invocationSource to a session attribute records exactly ['DialogCodeHook', 'DialogCodeHook', 'FulfillmentCodeHook'] — one dialog call per turn, then one fulfillment call. (recorded behavior only: the Smithy model describes the event/response shapes of the code hook but not how many times per turn Lex invokes it, so the once-per-turn rule is a service rule the recordings pin.)

Emulator: on the turn that fills the slot the dialog code hook runs twice, back to back, with the same invocationSource 'DialogCodeHook'. Every one of the seven failing checks sees exactly one extra DialogCodeHook invocation appended to the trail it accumulates in session attributes; nothing else about the events differs (the second and third calls carry identical payloads, and the proposed dialogAction on the extra call is the same 'none'/no-proposal shape as the legitimate one). Concretely, the trail is 'DialogCodeHook,DialogCodeHook,DialogCodeHook,FulfillmentCodeHook' where AWS gives 'DialogCodeHook,DialogCodeHook,FulfillmentCodeHook'; a per-turn counter reads 3 where AWS gives 2; a runtimeHints log reads [null, hints, hints, hints] where AWS gives [null, hints, hints]; an elicitation log reads ["DialogCodeHook||ElicitSlot:Speed", "DialogCodeHook|Speed|ElicitSlot:Wrap", "DialogCodeHook|Speed|ElicitSlot:Wrap"] where AWS gives the first two entries only.

Why: a dialog code hook is ordinary customer code that is allowed to have effects — it writes session attributes, counts turns, charges, logs, calls other services. Running it twice per turn doubles those effects, makes any turn counter the bot keeps wrong by one, and makes an idempotency assumption that holds on AWS (one dialog invocation per user utterance) false. It also makes directive handling unobservable: a hook that returns ElicitSlot sees its own proposal fed back to it a second time in the same turn, which AWS never does.

Fix: the lexv2-runtime turn pipeline that drives the dialog code hook — the RecognizeText/RecognizeUtterance handler must invoke the dialog code hook once per turn and then apply the returned dialogAction, rather than re-entering the hook after applying it (the extra invocation looks like a second pass over the same turn once slot state has been updated).

Traces: lambda__lexv2-models__lexv2-runtime.code-hook-elicited-slot-hands-the-next-step-back-to-the-function, lambda__lexv2-models__lexv2-runtime.code-hook-event-names-dialog-then-fulfillment-source, lambda__lexv2-models__lexv2-runtime.code-hook-runtime-hints-persist-into-session-state, lambda__lexv2-models__lexv2-runtime.delegating-dialog-hook-is-shown-the-proposed-slot-elicitation, lambda__lexv2-models__lexv2-runtime.dialog-hook-event-names-dialog-code-hook-as-its-source, lambda__lexv2-models__lexv2-runtime.intent-dialog-code-hook-runs-on-each-turn-once-enabled, lambda__lexv2-models__lexv2-runtime.unrecognized-confirmation-answer-retries-through-the-elicitation-code-hook.

## Evidence
All seven failures are the same off-by-one in the number of DialogCodeHook invocations; the emulator answered 200 on every RecognizeText call, so this is a behavioral divergence, not a refusal.

1. code-hook-event-names-dialog-then-fulfillment-source: AssertionError: after the slot answer the trail is 'DialogCodeHook,DialogCodeHook,DialogCodeHook,FulfillmentCodeHook', expected a second DialogCodeHook then one FulfillmentCodeHook.
2. dialog-hook-event-names-dialog-code-hook-as-its-source: AssertionError: after the slot was filled the function recorded sources ['DialogCodeHook', 'DialogCodeHook', 'DialogCodeHook', 'FulfillmentCodeHook']; expected ['DialogCodeHook', 'DialogCodeHook', 'FulfillmentCodeHook'].
3. intent-dialog-code-hook-runs-on-each-turn-once-enabled: AssertionError: after the slot turn the hook recorded {'source': 'DialogCodeHook', 'hookRuns': '3', 'sizeSeen': 'large'}, expected hookRuns '2' (a second DialogCodeHook run that saw CupSize 'large').
4. delegating-dialog-hook-is-shown-the-proposed-slot-elicitation: AssertionError: after the slot was filled the hook recorded {'calls': '3', 'call1': 'DialogCodeHook/ElicitSlot:Nights', 'call2': 'DialogCodeHook/none', 'call3': 'DialogCodeHook/none'}, expected calls '2' with a single second DialogCodeHook call carrying no proposal.
5. code-hook-elicited-slot-hands-the-next-step-back-to-the-function: AssertionError: the hook events logged '["DialogCodeHook||ElicitSlot:Speed", "DialogCodeHook|Speed|ElicitSlot:Wrap", "DialogCodeHook|Speed|ElicitSlot:Wrap"]', expected Lex to propose eliciting Wrap once Speed was captured (two entries, the last not repeated).
6. code-hook-runtime-hints-persist-into-session-state: AssertionError: the hook events carried runtimeHints '[null, {slotHints...}, {slotHints...}, {slotHints...}]' (four entries), expected [None, hints, hints] — none on the first turn and the stored hints on the dialog and fulfillment events after.
7. unrecognized-confirmation-answer-retries-through-the-elicitation-code-hook: AssertionError: filling the slot gave ('ConfirmIntent', None, '<DialogCodeHook:-><DialogCodeHook:-><DialogCodeHook:->', 'None'), expected the labelled call to appear twice, not three times.

## Steps to Reproduce
1. Build and boot the emulator from this checkout; point lexv2-models, lexv2-runtime and lambda clients at it.
2. Create a Lambda function whose handler appends event['invocationSource'] (and event['proposedNextState']['dialogAction']) to the session attribute it returns, then echoes back {'dialogAction': {'type': 'Delegate'}}.
3. Build a bot with one intent that has a required slot, enable the intent's dialog code hook (DialogCodeHookSetting Enabled=true) and the fulfillment code hook, attach the function as the bot alias code hook, and build the bot locale.
4. RecognizeText the intent utterance without the slot value (turn 1), then RecognizeText the slot value (turn 2).
5. Read the accumulated session attribute: AWS records exactly one DialogCodeHook entry per turn followed by one FulfillmentCodeHook entry ('DialogCodeHook', 'DialogCodeHook', 'FulfillmentCodeHook'); the emulator records an extra DialogCodeHook entry for turn 2.
6. Repeat with a hook that returns ElicitSlot, and with runtimeHints set in sessionState, to see the same extra invocation duplicate the last logged entry.
