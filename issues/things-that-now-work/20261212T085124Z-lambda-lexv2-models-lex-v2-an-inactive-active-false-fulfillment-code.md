Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__lexv2-models.inactive-fulfillment-code-hook-does-not-invoke-the-function-until-made-active
Issue-Key: lambda__lexv2-models.inactive-fulfillment-code-hook-does-not-invoke-the-function-until-made-active|run#13|AssertionError|assert said == [], (
Issue-Finder-Service: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Commit: 9ae98e2e63135a328e159c195e147031a1abaf83

# Lex V2: an inactive (active=false) fulfillment code hook still plays the post-fulfillment successResponse, so the turn answers a message AWS never sends

> _Note: this issue was identified against the code base at commit `9ae98e2e63135a328e159c195e147031a1abaf83`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RecognizeText

## Description
1 net-new cause on the Lex V2 fulfillment path of this heading.

Cause 1 of 1: an intent whose fulfillmentCodeHook is enabled=true but active=false correctly skips the Lambda function and correctly leaves the intent ReadyForFulfillment, but the emulator still plays the hook's postFulfillmentStatusSpecification.successResponse message on that turn. AWS sends no message at all.

AWS:      Smithy (lexmodelsv2) FulfillmentCodeHookSettings.active (BoxedBoolean): "Determines whether the fulfillment code hook is used. When `active` is false, the code hook doesn't run." FulfillmentCodeHookSettings.postFulfillmentStatusSpecification: "Provides settings for messages sent to the user for after the Lambda fulfillment function completes." Those post-fulfillment responses (successResponse / failureResponse / timeoutResponse) are therefore conditioned on the function having run and reached one of those outcomes. With active=false the hook never runs and never completes, so there is no post-fulfillment status at all: AWS returns the intent in state `ReadyForFulfillment` with dialogAction Close, no sessionAttributes written by the function, and an EMPTY `messages` list on the RecognizeText response (HTTP 200; this is not a refusal, so there is no error code or message involved). Recorded behavior confirms this: the recording's inactive turn returns no messages. Reference: Lex V2 'Attaching a Lambda function to a bot alias' / lambda-attach-api, which distinguishes an enabled-but-inactive hook (configured, not run) from a disabled one.

Emulator: the inactive turn returns `messages` containing the intent's configured post-fulfillment successResponse text — in the replay, ['We have your request.'] — where [] is due. The surrounding assertions already pass on the emulator: the turn ends on the right intent with state `ReadyForFulfillment`, and no `ranFor` session attribute is written, so the function genuinely was not invoked. The defect is only that the post-fulfillment success response is emitted for a hook that never ran. ('We have your request.' is the check's own configured successResponse text, i.e. a value from the bot configuration, not part of the requirement; the requirement is that the messages list is empty.)

Why:      A client cannot distinguish "fulfillment deferred, nothing said" from "fulfillment succeeded". A bot that temporarily switches a hook to active=false (the documented way to stage/suspend a code hook without unconfiguring it) suddenly starts telling users their request was handled while nothing handled it, and a client that keys off the presence of a message to decide whether to hand off to its own fulfillment skips that hand-off. The intent state says ReadyForFulfillment while the text says done — mutually contradictory output.

Fix:      the lexv2-runtime dialog engine's fulfillment step — gate the postFulfillmentStatusSpecification response emission on the code hook having actually run and completed. When fulfillmentCodeHook.active is false, skip the function AND the post-fulfillment responses, returning the turn with an empty messages list.

Traces:   lambda__lexv2-models.inactive-fulfillment-code-hook-does-not-invoke-the-function-until-made-active.

Related, does not cover this: the open 20261209T095639Z-lambda-lexv2-models-lexv2-runtime-lex-v2-a-disabled-fulfillment-code-hook-plays.md covers the OPPOSITE condition (enabled=false, where AWS does take the success path and the emulator plays nothing). It does not carry this check's replay key and never mentions `active`. The two look like one swapped condition and a fixer should read them together, but they are separate causes: here the hook is enabled and inactive and must stay silent.

## Evidence
Check lambda__lexv2-models.inactive-fulfillment-code-hook-does-not-invoke-the-function-until-made-active, mismatch at line 244 of the check:

  assert said == [], (
      f"the inactive turn answered {said!r}, expected no message"
  )
  AssertionError: the inactive turn answered ['We have your request.'], expected no message

Expected (AWS): RecognizeText on an intent with fulfillmentCodeHook {enabled: true, active: false, postFulfillmentStatusSpecification.successResponse: <configured text>} returns HTTP 200 with sessionState.intent.state == 'ReadyForFulfillment', sessionState.dialogAction.type == 'Close', no session attribute written by the function, and messages == [].
Actual (emulator): same intent/state and no function invocation (the `ranFor` attribute is absent, and the active twin intent on the same bot/alias does reach the function and answers 'handled <IntentName>', so the wiring is proven), but messages == [<the configured successResponse text>].

Fixed text vs values: the requirement is the EMPTY messages list. The text 'We have your request.' is the check's own configured postFulfillmentStatusSpecification.successResponse value, and the intent names (OpenAccount / CloseAccount), bot ids, alias ids and session ids in the replay are per-run values, not part of the requirement.

The check then flips the same intent to active=true via UpdateIntent + BuildBotLocale and requires the function to run and answer 'handled <IntentName>'; that later leg was never reached because of this assertion.

## Steps to Reproduce
1. Create an IAM role assumable by lambda.amazonaws.com and a python3.13 Lambda function whose handler writes a session attribute (e.g. ranFor=<intent name>) and returns sessionState.dialogAction Close with intent state Fulfilled plus one message 'handled <intent name>'.
2. Create an IAM role assumable by lexv2.amazonaws.com; CreateBot, CreateBotLocale (en_US, nluIntentConfidenceThreshold 0.4).
3. CreateIntent twice with distinct sample utterances: intent A with fulfillmentCodeHook {enabled: true, active: true, postFulfillmentStatusSpecification.successResponse: 'We have your request.'}; intent B identical but active: false.
4. BuildBotLocale and wait for Built. lambda:AddPermission for principal lexv2.amazonaws.com on the DRAFT test bot-alias ARN, then UpdateBotAlias with botAliasLocaleSettings[en_US] = {enabled: true, codeHookSpecification.lambdaCodeHook naming the function}; wait for the alias to be Available.
5. DescribeIntent on intent B and confirm fulfillmentCodeHook enabled/active read back true/false.
6. RecognizeText in a fresh session with an utterance of intent A: the function runs (ranFor set, message 'handled A') — this passes.
7. RecognizeText in a fresh session with an utterance of intent B: the emulator returns messages ['We have your request.'] with intent state ReadyForFulfillment; AWS returns messages [] with intent state ReadyForFulfillment.
Then re-replay lambda__lexv2-models.inactive-fulfillment-code-hook-does-not-invoke-the-function-until-made-active.
