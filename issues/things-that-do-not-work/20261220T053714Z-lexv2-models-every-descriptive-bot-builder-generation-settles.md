Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lexv2-models.descriptive-bot-builder-generation-settles-and-is-listed
Issue-Shape-Id: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Key: lexv2-models.descriptive-bot-builder-generation-settles-and-is-listed|_poll#20|AssertionError|raise AssertionError(f"{what} did not reach its terminal state within {budget_s:.0f}s: {value!r}")
Issue-Finder-Service: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Trace-Services: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Commit: e124e678cad51bffe60ed16971de3996aef13069

# lexv2-models: every descriptive-bot-builder generation settles at generationStatus 'Failed' with an emulator-authored failureReason and never serves generatedBotLocaleUrl, so StartBotResourceGeneration can never complete

> _Note: this issue was identified against the code base at commit `e124e678cad51bffe60ed16971de3996aef13069`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBotResourceGeneration

## Description
Cause 1 of 1: a descriptive bot builder generation started on a locale whose generativeAISettings.buildtimeSettings.descriptiveBotBuilder is enabled never reaches 'Complete' — the emulator deliberately settles it at 'Failed' and states so in failureReasons, so the generated bot-locale definition is never produced or served.

AWS:      Smithy (com.amazonaws.lexmodelsv2): StartBotResourceGeneration (PUT /bots/{botId}/botversions/{botVersion}/botlocales/{localeId}/startgeneration, 202) takes generationInputPrompt (@length 100..2000) and returns generationId/botId/botVersion/localeId/generationStatus/creationDateTime; GenerationStatus is the enum [Failed, Complete, InProgress]. DescribeBotResourceGeneration returns generationStatus, generationInputPrompt, failureReasons, generatedBotLocaleUrl (PresignedS3Url @length 1..1024), modelArn, creationDateTime, lastUpdatedDateTime; ListBotResourceGenerations lists the locale's generations with their status. Recorded behavior: a generation started with a well-formed prompt on an enabled locale whose bot role may invoke the configured Bedrock foundation model goes InProgress and then settles 'Complete', with NO failureReasons, and generatedBotLocaleUrl is a URL that serves a ZIP archive containing an entry for the locale; the locale then lists exactly that one generation with status 'Complete'. 'Failed' with failureReasons is AWS's outcome for a generation the model could not fulfil, not for every valid prompt.
Emulator:  the generation is created (StartBotResourceGeneration answers with a well-formed 10-char generationId and echoes the ids, and DescribeBotResourceGeneration answers 200 with the prompt, modelArn and both timestamps), but within seconds generationStatus becomes 'Failed' and failureReasons carries the emulator's own sentence: "The descriptive bot builder did not generate a bot locale configuration for this prompt: this emulator runs no foundation model for it." No generatedBotLocaleUrl is ever set, so the check times out waiting for 'Complete' (900 s) and never reaches the archive read or the ListBotResourceGenerations assertion. The sentence is emulator-authored text AWS never emits, and 'Failed' is the wrong terminal status for a valid prompt.
Why:       the whole descriptive-bot-builder path is unreachable: a client that starts a generation, polls to 'Complete' and downloads generatedBotLocaleUrl to review or import the generated intents/slots can never get past the poll, and one that branches on 'Failed' gets a failure for an input AWS accepts. Any tooling that surfaces failureReasons shows users a sentence about the emulator rather than an AWS diagnosis.
Fix:       the StartBotResourceGeneration / DescribeBotResourceGeneration handlers and the generation state in the lexmodelsv2 service (services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2) — drive a started generation InProgress -> Complete, synthesize a bot-locale definition archive for the prompt, publish it under generatedBotLocaleUrl, leave failureReasons unset on a Complete generation, and reserve 'Failed' + failureReasons for the inputs AWS actually fails.
           Related, does not cover this: the open 20261214T033248Z-lex-models-v2-describebotresourcegeneration-stub.md was filed when DescribeBotResourceGeneration was a 501 scaffold stub — it now answers 200, and this failure is about the status it reports, not about the stub. The open 20261213T174226Z-lexv2-models-3-net-new-causes-on-the.md covers StartBotRecommendation always ending Failed — a different operation and a different generation pipeline. The resolved lexv2-models export issues (CreateExport/DescribeExport settling every job at Failed) are the same anti-pattern on another surface and may show the fixer the shape of the fix, but cover nothing here.
Traces:    lexv2-models.descriptive-bot-builder-generation-settles-and-is-listed.

## Evidence
Check lexv2-models.descriptive-bot-builder-generation-settles-and-is-listed, line 174 (_poll for generationStatus == 'Complete'): AssertionError: generation EFXPDD5YP9 did not reach its terminal state within 900s: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'botId': 'IV0AYTRP35', 'botVersion': 'DRAFT', 'localeId': 'en_US', 'generationId': 'EFXPDD5YP9', 'failureReasons': ['The descriptive bot builder did not generate a bot locale configuration for this prompt: this emulator runs no foundation model for it.'], 'generationStatus': 'Failed', 'generationInputPrompt': '<the check's prompt, echoed correctly>', 'creationDateTime': ..., 'modelArn': 'arn:aws:bedrock:us-west-2::foundation-model/amazon.nova-lite-v1:0', 'lastUpdatedDateTime': ...}.

Expected: generationStatus 'Complete', no failureReasons, and a generatedBotLocaleUrl that answers 200 with a ZIP naming an en_US entry, after which ListBotResourceGenerations reports {<generationId>: 'Complete'}. Everything before the poll passed: the fresh locale listed no generations, StartBotResourceGeneration returned a 10-char alphanumeric generationId and echoed botId/'DRAFT'/'en_US' with a startable status, and DescribeBotResourceGeneration echoes the ids, the prompt, the modelArn and ordered timestamps.

The ids ('EFXPDD5YP9', 'IV0AYTRP35'), the model id and the prompt text are this replay's values filling the template; the requirements are the terminal generationStatus 'Complete', the absence of failureReasons on it, and a served generatedBotLocaleUrl.

## Steps to Reproduce
1. Build and boot the emulator from this checkout; point iam and lexv2-models clients at it.
2. Create an IAM role assumable by lexv2.amazonaws.com with an inline policy allowing bedrock:InvokeModel on arn:aws:bedrock:<region>::foundation-model/amazon.nova-lite-v1:0, and a Lex V2 bot from it (wait for botStatus 'Available').
3. CreateBotLocale for DRAFT/en_US with generativeAISettings.buildtimeSettings.descriptiveBotBuilder = {enabled: true, bedrockModelSpecification: {modelArn: <that model ARN>}}; wait for botLocaleStatus 'NotBuilt'.
4. ListBotResourceGenerations — empty, as expected.
5. StartBotResourceGeneration with a >=100-character prompt describing the bot (e.g. ordering food by item id/quantity/size, order status, cancellation).
6. Poll DescribeBotResourceGeneration: within seconds generationStatus is 'Failed' with failureReasons ['The descriptive bot builder did not generate a bot locale configuration for this prompt: this emulator runs no foundation model for it.'] and no generatedBotLocaleUrl, instead of settling 'Complete' with a downloadable generated locale archive.
7. Re-replay the check id in trace_ids.
