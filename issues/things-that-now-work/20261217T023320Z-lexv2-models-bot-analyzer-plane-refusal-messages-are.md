Issue-Source: trace-sweep-divergence
Issue-Trace: lex-models-v2-bot-analyzer-recommendation-deletion
Issue-Step: task#13
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lex-models-v2-bot-analyzer-recommendation-deletion lex-models-v2-bot-analyzer-stop-lifecycle
Issue-Shape-Id: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Key: lexv2-models|StopBotAnalyzer|4xx->4xx|$.message
Issue-Key: lexv2-models|DeleteBotAnalyzerRecommendation|4xx->4xx|$.message
Issue-Key: lexv2-models|ListBotAnalyzerHistory|4xx->2xx|$.message
Issue-Key: lexv2-models|ListBotAnalyzerHistory|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: lexv2-models|ListBotAnalyzerHistory|4xx->2xx|status
Issue-Key: lexv2-models|StartBotAnalyzer|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Trace-Services: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Commit: 4b0bee0e311f30513a8a7fcd88f7e784d2be9ed0

# lexv2-models bot analyzer plane: refusal messages are emulator-authored and a required-locale refusal is not made

> _Note: this issue was identified against the code base at commit `4b0bee0e311f30513a8a7fcd88f7e784d2be9ed0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopBotAnalyzer

## Description
Four net-new causes on the lexv2-models bot-analyzer surface (StartBotAnalyzer / StopBotAnalyzer / ListBotAnalyzerHistory / DeleteBotAnalyzerRecommendation). In three of them the emulator picks the right HTTP status and error class but composes its own sentence instead of the one AWS words for that error class; in the fourth it serves a request AWS refuses outright. None of these is covered by an open issue (the nearest, 20261209T204622Z-lexv2-models-refusal-paths-accept-calls-aws-refuses.md and 20261215T092457Z-lexv2-models-tagging-plane-not-found-refusals-use.md, own the bot/alias/locale and tagging planes, not the bot-analyzer plane; neither carries a bot-analyzer replay key).

Cause 1 of 4: StopBotAnalyzer on an analysis that is not Processing answers the wrong message.
AWS: Smithy: StopBotAnalyzer PUT /bots/{botId}/botanalyzer/{botAnalyzerRequestId}/stop, success code 200, errors ValidationException (400) / ResourceNotFoundException (404) / ThrottlingException (429) / InternalServerException (500); BotAnalyzerStatus enum = [Processing, Available, Failed, Stopping, Stopped]. Recorded behavior: an analysis may only be stopped while it is Processing, and AWS refuses the rest with 400 ValidationException whose message is 'Can only stop analysis that is currently processing. Current status: <status>' — the fixed text is 'Can only stop analysis that is currently processing. Current status: ' and the only variable part is the analysis's current BotAnalyzerStatus value taken from emulator state (the recording shows 'Available'). It identifies the resource by nothing; no request id or bot name appears.
Emulator: same 400, but the message is 'Failed to stop resource with name Bot Analyzer Request ID <uuid> since it is in <status> status' — a generic resource-refusal template, not the bot-analyzer sentence, and it leaks the request id into a message AWS does not put it in.
Why: a client that keys on the refusal text (to distinguish 'already finished, nothing to stop' from a genuine not-found or a throttle, or to surface the current status to an operator) reads a sentence that contains neither the phrase it matches on nor the status in the position AWS puts it, so stop-then-poll logic and operator diagnostics both misread a completed analysis as an unknown failure.
Fix: the StopBotAnalyzer handler's state-guard refusal path — the status check must raise ValidationException with the bot-analyzer-specific message template rather than falling through to the shared 'Failed to stop resource with name ...' formatter.
Traces: lex-models-v2-bot-analyzer-recommendation-deletion#task#13 (also lex-models-v2-bot-analyzer-stop-lifecycle#task#14).

Cause 2 of 4: DeleteBotAnalyzerRecommendation's not-found message names the wrong resource kind.
AWS: Smithy: DeleteBotAnalyzerRecommendation DELETE /bots/{botId}/botanalyzer/{botAnalyzerRequestId}, success code 204, errors ValidationException (400) / ResourceNotFoundException (404) / ThrottlingException (429) / InternalServerException (500); ResourceNotFoundException doc: 'You asked to describe a resource that doesn't exist.' Recorded behavior: deleting a recommendation for an unknown request id answers 404 with 'Failed to retrieve resource with name Request ID <botAnalyzerRequestId> since it does not exist' — the fixed text is 'Failed to retrieve resource with name Request ID ' + ' since it does not exist', and the single variable part is the botAnalyzerRequestId taken from the request URI.
Emulator: same 404 and class, but the message is 'Failed to retrieve resource with name Bot Analyzer Request ID <uuid> since it does not exist' — the resource label is 'Bot Analyzer Request ID' where AWS writes 'Request ID'.
Why: the label is part of the fixed text, so any client, test or log scraper that matches AWS's sentence for this error fails to match, and a tool that parses the id out of the message by splitting on the label extracts the wrong token.
Fix: the DeleteBotAnalyzerRecommendation handler's not-found refusal — the resource label used when formatting the ResourceNotFoundException message.
Traces: lex-models-v2-bot-analyzer-recommendation-deletion#task#17.

Cause 3 of 4: ListBotAnalyzerHistory without localeId is served 200 instead of refused 400.
AWS: Smithy: ListBotAnalyzerHistory POST /bots/{botId}/botanalyzer/history, success code 200, errors ValidationException (400) / ResourceNotFoundException (404) / ThrottlingException (429) / InternalServerException (500); localeId is modelled OPTIONAL on ListBotAnalyzerHistoryRequest. Recorded behavior: AWS nevertheless requires it at the service level and refuses a request that omits it with 400 ValidationException, x-amzn-errortype set, message 'Locale ID is required' — fixed text in full, no variable part.
Emulator: answers 200 with a history list body, no message and no x-amzn-errortype header. The request AWS rejects is accepted and served.
Why: this is the worst of the four — a caller that forgot localeId gets a plausible-looking history page from the emulator and then a hard 400 against real AWS, so the defect is invisible until production. Code written and tested against the emulator ships a call AWS will not serve, and a caller cannot discover the service-level requirement that the model does not state.
Fix: ListBotAnalyzerHistory's input validation — add the service-level required-localeId guard ahead of the handler's state read, raising ValidationException.
Traces: lex-models-v2-bot-analyzer-recommendation-deletion#task#18.

Cause 4 of 4: StartBotAnalyzer for an unsupported locale uses a prose message instead of AWS's enum-constraint validation message.
AWS: Smithy: StartBotAnalyzer POST /bots/{botId}/botanalyzer, success code 202, errors ConflictException (409) / ValidationException (400) / ResourceNotFoundException (404) / ThrottlingException (429) / InternalServerException (500); localeId targets the unconstrained LocaleId string, so the restriction is service-level. Recorded behavior: a locale outside the bot-analyzer-supported set is refused 400 ValidationException with AWS's standard constraint-violation message "1 validation error detected: Value at 'localeId' failed to satisfy constraint: Member must satisfy enum value set: [en_AU, en_GB, en_IN, en_US, en_ZA]" — the fixed text is the '<n> validation error(s) detected: Value at '<member>' failed to satisfy constraint: Member must satisfy enum value set: [<values>]' template, whose variable parts are the error count, the offending member name ('localeId') and the accepted value list; the list itself is the service's supported-locale set, not a per-run value.
Emulator: same 400, but the message is 'The locale <localeId> is not supported for bot analyzer' — an emulator-authored sentence that follows none of AWS's validation-message grammar, names no member path and discloses none of the accepted values.
Why: callers and SDK-level helpers parse this canonical template to recover which member failed and which values are legal; against the emulator they get neither, so a client cannot tell the caller which locales to retry with, and parsers that expect the '... validation error(s) detected ...' prefix treat the refusal as an unrecognised error.
Fix: StartBotAnalyzer's localeId validation — emit the standard constraint-violation message with the member path and the supported-locale value set instead of a hand-written sentence.
Traces: lex-models-v2-bot-analyzer-stop-lifecycle#task#15.

## Evidence
Replay of trace set simparity-wire-aws-v1 (48 fixtures, 607 steps, 505 passed, score 83.2%); all four clusters below carry empty stub_path and empty owned_by, i.e. net-new.

Cause 1 — StopBotAnalyzer, fixture lex-models-v2-bot-analyzer-recommendation-deletion step task#13 (cluster also covers lex-models-v2-bot-analyzer-stop-lifecycle#task#14), status 400 expected and 400 got:
  expected $.message = 'Can only stop analysis that is currently processing. Current status: Available'
  actual   $.message = 'Failed to stop resource with name Bot Analyzer Request ID 0473ff09-4d5a-4a0f-993d-13b4bf784de1 since it is in Available status'

Cause 2 — DeleteBotAnalyzerRecommendation, fixture lex-models-v2-bot-analyzer-recommendation-deletion step task#17, status 404 expected and 404 got:
  expected $.message = 'Failed to retrieve resource with name Request ID 0473ff09-4d5a-4a0f-993d-13b4bf784de1 since it does not exist'
  actual   $.message = 'Failed to retrieve resource with name Bot Analyzer Request ID 0473ff09-4d5a-4a0f-993d-13b4bf784de1 since it does not exist'
  (the uuid is a per-run value; the diverging part is the fixed label 'Bot Analyzer Request ID' vs 'Request ID')

Cause 3 — ListBotAnalyzerHistory, fixture lex-models-v2-bot-analyzer-recommendation-deletion step task#18:
  expected status 400 with $.message = 'Locale ID is required' and x-amzn-errortype present
  actual   status 200, $.message missing, x-amzn-errortype missing

Cause 4 — StartBotAnalyzer, fixture lex-models-v2-bot-analyzer-stop-lifecycle step task#15, status 400 expected and 400 got:
  expected $.message = "1 validation error detected: Value at 'localeId' failed to satisfy constraint: Member must satisfy enum value set: [en_AU, en_GB, en_IN, en_US, en_ZA]"
  actual   $.message = 'The locale fr_FR is not supported for bot analyzer'

Model evidence (services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/smithy-model/com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2.json): StopBotAnalyzer PUT /bots/{botId}/botanalyzer/{botAnalyzerRequestId}/stop code 200; DeleteBotAnalyzerRecommendation DELETE /bots/{botId}/botanalyzer/{botAnalyzerRequestId} code 204; ListBotAnalyzerHistory POST /bots/{botId}/botanalyzer/history code 200 with localeId OPTIONAL; StartBotAnalyzer POST /bots/{botId}/botanalyzer code 202 with localeId targeting the unconstrained LocaleId string; all four bind ValidationException(400) and ResourceNotFoundException(404); BotAnalyzerStatus enum = [Processing, Available, Failed, Stopping, Stopped].

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1.
3. Cause 1: replay fixture lex-models-v2-bot-analyzer-recommendation-deletion to step task#13 — StartBotAnalyzer for a bot, let the analysis reach Available, then StopBotAnalyzer with that botId + botAnalyzerRequestId; compare $.message against 'Can only stop analysis that is currently processing. Current status: Available'. Same divergence at lex-models-v2-bot-analyzer-stop-lifecycle#task#14.
4. Cause 2: same fixture, step task#17 — DELETE /bots/{botId}/botanalyzer/{botAnalyzerRequestId} for a request id that does not exist; check the 404 message uses the label 'Request ID', not 'Bot Analyzer Request ID'.
5. Cause 3: same fixture, step task#18 — POST /bots/{botId}/botanalyzer/history with no localeId in the body; expect 400 ValidationException with x-amzn-errortype set and message 'Locale ID is required', observe 200 and a history body.
6. Cause 4: replay fixture lex-models-v2-bot-analyzer-stop-lifecycle to step task#15 — StartBotAnalyzer with localeId fr_FR; expect the 400 message "1 validation error detected: Value at 'localeId' failed to satisfy constraint: Member must satisfy enum value set: [en_AU, en_GB, en_IN, en_US, en_ZA]".
