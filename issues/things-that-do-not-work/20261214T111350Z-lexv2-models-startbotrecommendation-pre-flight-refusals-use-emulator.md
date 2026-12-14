Issue-Source: trace-sweep-divergence
Issue-Trace: lex-models-v2-bot-recommendation-refusals
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lex-models-v2-bot-recommendation-refusals
Issue-Shape-Id: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Key: lexv2-models|StartBotRecommendation|4xx->4xx|$.message
Issue-Key: lexv2-models|StartBotRecommendation|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: lexv2-models|StartBotRecommendation|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Trace-Services: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Commit: 3b45891b75bcd9a6d9f88a17b18009a7360817e8

# lexv2-models StartBotRecommendation pre-flight refusals use emulator-authored wording and the wrong error class

> _Note: this issue was identified against the code base at commit `3b45891b75bcd9a6d9f88a17b18009a7360817e8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBotRecommendation

## Description
Two independent root causes in StartBotRecommendation's pre-flight checks: the locale-holds-a-custom-intent refusal is re-worded, and the unsupported-locale refusal is not implemented at all, so the request falls through to a generic not-found.

Cause 1 of 2: the refusal for a locale that holds an intent other than the built-in FallbackIntent carries an emulator-authored ValidationException message that also restates the rule differently.
AWS: Smithy lexmodelsv2 StartBotRecommendation is PUT /bots/{botId}/botversions/{botVersion}/botlocales/{localeId}/botrecommendations (success 202, required transcriptSourceSetting) and models ValidationException (400). A locale that contains any intent other than the built-in FallbackIntent cannot be used for an Automated Chatbot Designer run, and the service refuses with ValidationException and the sentence "Bot recommendation requests aren't supported when the locale contains an intent other than the FallbackIntent." — entirely fixed text, no request-derived or state-derived part. Nothing is started.
Emulator: the status (400) and error class are right, but the message reads "Bot recommendation requests aren't supported when the bot locale has custom intents or slot types." — different fixed text, which also changes the stated rule (it names slot types and "custom intents" rather than any intent other than the FallbackIntent).
Why: a client or operator tool that branches on, logs or surfaces the service's refusal sentence does not recognise the refusal, and the re-worded rule misleads the caller about what must be removed from the locale before retrying — it points at slot types, which are not what AWS refuses on.
Fix: the custom-intent pre-flight branch of the StartBotRecommendation handler in the lexmodelsv2 crate — emit the service's own fixed sentence.
Traces: lex-models-v2-bot-recommendation-refusals#task#9.

Cause 2 of 2: StartBotRecommendation in a locale where the feature is not offered is not refused as a validation error — the emulator answers 404 ResourceNotFoundException with a generic not-found sentence instead of 400 ValidationException naming the unsupported locale.
AWS: StartBotRecommendation models ValidationException (400) and ResourceNotFoundException (404) separately. Bot recommendation is only offered in a subset of locales; for a locale outside that subset the service refuses the request with ValidationException (400) and the message "StartBotRecommendation isn't supported in locale <localeId>." — fixed text with one variable part, the localeId taken from the request URI — and this locale check is answered as a validation failure, not as a missing resource.
Emulator: status 404 instead of 400, x-amzn-errortype ResourceNotFoundException instead of the modeled ValidationException, and $.message 'Failed to retrieve resource since it does not exist' instead of the sentence above — i.e. the locale-support check does not exist and the request falls through to the generic resource lookup.
Why: both the HTTP status and the error class are wrong, so a client's retry and error-handling split takes the wrong branch: a 404 ResourceNotFoundException reads as "the bot/locale is gone" and drives tear-down or re-create logic, where AWS is saying the request itself is invalid for this locale and the resources are intact. The generic sentence also hides which locale was rejected, so the caller cannot tell it merely needs to pick a supported locale.
Fix: the StartBotRecommendation handler's pre-flight validation in the lexmodelsv2 crate — check locale support before resource lookup and refuse with ValidationException (400) and the service's sentence, interpolating the request's localeId.
Traces: lex-models-v2-bot-recommendation-refusals#task#11.

Relation to open issues: 20261213T174226Z-lexv2-models-3-net-new-causes-on-the.md describes the same custom-intent wording from the behavioral suite, but it is a behavioral finding and carries no wire replay key for this fixture step, so the wire binding for Cause 1 is filed here; Cause 2 (the unsupported-locale refusal) appears in no open issue — 20261209T204622Z-lexv2-models-refusal-paths-accept-calls-aws-refuses.md covers DeleteBotAlias/CreateBotAlias/UpdateTestSet/CreateIntent/CreateSlot/UpdateBotLocale/DescribeImport and names no bot-recommendation operation.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up: true, 423/594 steps passed). The bot id and locale below are one run's variable parts.

Cause 1 — lex-models-v2-bot-recommendation-refusals#task#9, StartBotRecommendation [mismatch], status 400 both sides: "$.message: value_mismatch (expected \"Bot recommendation requests aren't supported when the locale contains an intent other than the FallbackIntent.\", got \"Bot recommendation requests aren't supported when the bot locale has custom intents or slot types.\")". Both sentences are entirely fixed text — neither carries a request- or state-derived value — so the divergence is purely the emulator's wording.

Cause 2 — lex-models-v2-bot-recommendation-refusals#task#11, StartBotRecommendation [mismatch]: "status: expected 400, got 404; $.message: value_mismatch (expected \"StartBotRecommendation isn't supported in locale en_GB.\", got 'Failed to retrieve resource since it does not exist'); $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')". In the expected sentence everything outside 'en_GB' is fixed text; 'en_GB' is the localeId from the request URI.

Smithy (services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/smithy-model/com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2.json): StartBotRecommendation PUT /bots/{botId}/botversions/{botVersion}/botlocales/{localeId}/botrecommendations code 202; input botId (Id @length 10..10 @pattern ^[0-9a-zA-Z]+$), botVersion (DraftBotVersion @pattern ^DRAFT$), localeId, required transcriptSourceSetting; errors ValidationException(400), PreconditionFailedException(412), ConflictException(409), ResourceNotFoundException(404), ServiceQuotaExceededException(402), ThrottlingException(429), InternalServerException(500).

## Steps to Reproduce
Common setup: CreateBot with a Lex-assumable role, wait Available; CreateBotLocale(botId, "DRAFT", "en_US", nluIntentConfidenceThreshold=0.4), wait NotBuilt.
Cause 1: CreateIntent(botId, "DRAFT", "en_US", intentName="CheckBalance", sampleUtterances=[{utterance:"what is my balance"}]); then StartBotRecommendation(botId, "DRAFT", "en_US", transcriptSourceSetting={s3BucketTranscriptSource:{s3BucketName:<bucket>, pathFormat:{objectPrefixes:["conversations"]}, transcriptFormat:"Lex"}}) -> expect 400 ValidationException with exactly "Bot recommendation requests aren't supported when the locale contains an intent other than the FallbackIntent." (emulator: same status/class, message "Bot recommendation requests aren't supported when the bot locale has custom intents or slot types.").
Cause 2: CreateBotLocale(botId, "DRAFT", "en_GB", ...) and then StartBotRecommendation(botId, "DRAFT", "en_GB", transcriptSourceSetting=<as above>) -> expect 400 with x-amzn-errortype ValidationException and the message "StartBotRecommendation isn't supported in locale en_GB." (emulator: 404 ResourceNotFoundException, 'Failed to retrieve resource since it does not exist').
