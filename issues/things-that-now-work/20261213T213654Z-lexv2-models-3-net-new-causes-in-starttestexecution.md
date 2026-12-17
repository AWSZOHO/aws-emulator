Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lexv2-models.start-test-execution-rejects-a-locale-the-target-bot-lacks lexv2-models.start-test-execution-rejects-a-target-bot-that-does-not-exist lexv2-models.start-test-execution-rejects-a-target-without-a-bot-alias-target lexv2-models.start-test-execution-rejects-an-alias-id-the-target-bot-lacks lexv2-models.start-test-execution-rejects-an-audio-run-of-a-text-test-set
Issue-Shape-Id: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Key: lexv2-models.start-test-execution-rejects-a-locale-the-target-bot-lacks|run#7|AssertionError|assert (code, form) == ("ValidationException",
Issue-Key: lexv2-models.start-test-execution-rejects-a-target-bot-that-does-not-exist|run#12|AssertionError|assert (code, form) == ("ValidationException",
Issue-Key: lexv2-models.start-test-execution-rejects-a-target-without-a-bot-alias-target|run#9|AssertionError|assert (code, form) == ("ValidationException",
Issue-Key: lexv2-models.start-test-execution-rejects-an-alias-id-the-target-bot-lacks|run#11|AssertionError|assert (code, form) == ("ValidationException",
Issue-Key: lexv2-models.start-test-execution-rejects-an-audio-run-of-a-text-test-set|_refusal#5|AssertionError|raise AssertionError(f"the request was accepted: {answer!r}")
Issue-Finder-Service: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Trace-Services: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Commit: 634cb7afa8c0f62bdc369eb28255e6d26c0c8e21

# lexv2-models: 3 net-new causes in StartTestExecution refusal fidelity — the target-not-found and missing-botAliasTarget messages are emulator-authored, and an Audio run of a Text test set is accepted with HTTP 202

> _Note: this issue was identified against the code base at commit `634cb7afa8c0f62bdc369eb28255e6d26c0c8e21`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartTestExecution

## Description
StartTestExecution is now implemented (services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/src/ops/start_test_execution.rs is no longer the 501 scaffold), so its refusal CLASSES are now reachable and are observably wrong. Three net-new root causes, all in that one handler. Note for context: the open issue 20261210T003448Z-lexv2-models-5-net-new-causes-in-the.md recorded these same refusal contracts while the operation still answered 501 NotImplemented; the suite no longer credits it with the replay keys of the five checks below (the failures are now wrong-message/accepted-call assertions, not the 501 assertion), so the divergences are re-grounded here against the implemented handler. This is NOT a reopen of a fixed issue — no fixed issue claims StartTestExecution.

Cause 1 of 3 — a `target` that resolves to no bot/alias/locale is refused with an emulator-authored sentence instead of AWS's.
AWS: Smithy: StartTestExecution input `target` (TestExecutionTarget, required) -> `botAliasTarget` (BotAliasTestExecutionTarget) carrying botId (Id, len 10..10, pattern ^[0-9a-zA-Z]+$), botAliasId and localeId; modeled errors include ValidationException (httpError 400); success is HTTP 202. Recorded behavior for a target whose bot, alias or locale does not resolve is HTTP 400 `ValidationException` with the message 'Bot with botId=<botId>, botAliasId=<botAliasId>, and locale=<localeId> was not found'. Fixed text: 'Bot with botId=', ', botAliasId=', ', and locale=', ' was not found'. Variable parts: the three identifiers copied verbatim from target.botAliasTarget in the request (the suite masks them, so the per-run ids and the particular localeId — en_GB or en_US in the recordings — only fill the template and are not part of it). The same template is answered for all three lookup failures the checks exercise: a bot id no bot holds, an alias id the bot never issued, and a locale the bot's aliased version does not have.
Emulator: HTTP 400 and the right code (`ValidationException`), but the message reads 'Bot alias with botId <botId> and botAliasId <botAliasId> and localeId <localeId> does not exist.' — a different sentence (different fixed text, different separators, 'localeId' instead of 'locale', a trailing period).
Why: a client that matches or parses the refusal text to decide which of the three identifiers to correct (Lex's target message is the only place that is reported) sees text that matches nothing AWS emits; log/alarm patterns and tests written against AWS's wording do not fire.
Fix: the StartTestExecution handler's target-resolution refusal (`target_not_valid` in start_test_execution.rs, which calls crate::state::named_resource_missing with TEST_EXECUTION_TARGET_LABEL) — the message template for a non-resolving test-execution target belongs to this operation and must be the AWS sentence above.
Traces: lexv2-models.start-test-execution-rejects-a-locale-the-target-bot-lacks, lexv2-models.start-test-execution-rejects-a-target-bot-that-does-not-exist, lexv2-models.start-test-execution-rejects-an-alias-id-the-target-bot-lacks, lexv2-models.start-test-execution-rejects-a-target-without-a-bot-alias-target (its first assertion).

Cause 2 of 3 — a `target` carrying no botAliasTarget member is refused with an emulator-authored sentence.
AWS: Smithy: TestExecutionTarget's only member `botAliasTarget` is NOT required at the shape level, so target={} passes modeled constraint validation and the operation itself refuses it. Recorded behavior: HTTP 400 `ValidationException` with the message 'BotAliasTarget was not provided in input for StartTestExecution' — entirely fixed text, with no part taken from the request or from state.
Emulator: start_test_execution.rs refuses the same request as ValidationException but with the sentence 'target must carry botAliasTarget: a test set execution names the bot alias it is run against'. The replaying check stopped at its earlier assertion (cause 1) before reaching this call, so this message was not observed on the wire in this replay; it is the handler's only path for a missing member and the check cannot pass until it is AWS's sentence.
Why: a client that omits the member gets a sentence no AWS client or test recognizes, so the missing-member diagnosis cannot be matched programmatically.
Fix: the StartTestExecution handler's input validation (the `input.target.bot_alias_target` guard in start_test_execution.rs), before any target resolution.
Traces: lexv2-models.start-test-execution-rejects-a-target-without-a-bot-alias-target.

Cause 3 of 3 — an Audio run of a Text test set is ACCEPTED (HTTP 202) instead of refused.
AWS: Smithy: `testExecutionModality` (TestExecutionModality enum, Text | Audio) is optional on the request; a test set imported through testSetImportResourceSpecification with modality Text reports modality Text. Recorded behavior for testExecutionModality=Audio against a Text test set with an otherwise valid, built target is HTTP 400 `ValidationException` with the message "Test-Set '<testSetName>' supports test execution only in text mode, but requested test-execution was for audio". Fixed text: "Test-Set '" and "' supports test execution only in text mode, but requested test-execution was for audio"; the single variable part is the NAME of the test set the request's testSetId resolves to, read from state. The test set is unchanged afterwards (status Ready, modality Text).
Emulator: the request is accepted — HTTP 202 with a minted testExecutionId, creationDateTime, testSetId, target, apiMode NonStreaming and testExecutionModality 'Audio' — and a run is spawned. The handler validates the modality value against the enum but never cross-checks it against the stored test set's `modality`.
Why: a client gets a test execution id for a run AWS would never have started, and must poll an execution that cannot produce meaningful results, instead of getting the synchronous input error that tells it the test set is text-only.
Fix: the StartTestExecution handler's modality cross-check (start_test_execution.rs, where the settled test set is read and its status checked) against the stored test set's modality in the service state (src/state test-set records).
Traces: lexv2-models.start-test-execution-rejects-an-audio-run-of-a-text-test-set.

## Evidence
Suite: simparity-behavioral-aws-v1, service heading '### lexv2-models'. All five checks are net-new in this replay: none is marked ALREADY FILED and none is marked OWNED by an open issue.

Cause 1 — lexv2-models.start-test-execution-rejects-a-locale-the-target-bot-lacks [mismatch]
  expected: ('ValidationException', 'Bot with botId={botId}, botAliasId=TSTALIASID, and locale=en_GB was not found')
  actual:   ('ValidationException', 'Bot alias with botId {botId} and botAliasId TSTALIASID and localeId en_GB does not exist.')
  harness: AssertionError: a target locale the bot lacks gave code 'ValidationException' and message 'Bot alias with botId {botId} and botAliasId TSTALIASID and localeId en_GB does not exist.'

Cause 1 — lexv2-models.start-test-execution-rejects-a-target-bot-that-does-not-exist [mismatch]
  expected: ('ValidationException', 'Bot with botId={botId}, botAliasId=TSTALIASID, and locale=en_US was not found')
  actual:   ('ValidationException', 'Bot alias with botId {botId} and botAliasId TSTALIASID and localeId en_US does not exist.')
  (the same check's earlier step, an unknown testSetId with the same target -> ('ResourceNotFoundException', 'Failed to retrieve resource since it does not exist'), passed)

Cause 1 — lexv2-models.start-test-execution-rejects-an-alias-id-the-target-bot-lacks [mismatch]
  expected: ('ValidationException', 'Bot with botId={botId}, botAliasId={botAliasId}, and locale=en_US was not found')
  actual:   ('ValidationException', 'Bot alias with botId {botId} and botAliasId {botAliasId} and localeId en_US does not exist.')

Causes 1 and 2 — lexv2-models.start-test-execution-rejects-a-target-without-a-bot-alias-target [mismatch]
  expected (member present, unknown bot): ('ValidationException', 'Bot with botId={botId}, botAliasId=TSTALIASID, and locale=en_US was not found')
  actual:   ('ValidationException', 'Bot alias with botId {botId} and botAliasId TSTALIASID and localeId en_US does not exist.')
  expected (target={}): ('ValidationException', 'BotAliasTarget was not provided in input for StartTestExecution') — not reached in this replay; the handler's only missing-member path answers 'target must carry botAliasTarget: a test set execution names the bot alias it is run against' (services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/src/ops/start_test_execution.rs, lines 180-186).

Cause 3 — lexv2-models.start-test-execution-rejects-an-audio-run-of-a-text-test-set [mismatch]
  expected: ('ValidationException', "Test-Set '{testSetName}' supports test execution only in text mode, but requested test-execution was for audio") at HTTP 400, test set still (Ready, Text)
  actual:   HTTP 202 accepted: {'testExecutionId': <10-char id>, 'creationDateTime': <ts>, 'testSetId': <set>, 'target': {'botAliasTarget': {'botId': <bot>, 'botAliasId': 'TSTALIASID', 'localeId': 'en_US'}}, 'apiMode': 'NonStreaming', 'testExecutionModality': 'Audio'}
  harness: AssertionError: the request was accepted: {...}

Handler citations (current checkout): the target refusal is built by `target_not_valid` at start_test_execution.rs lines 341-350 via crate::state::named_resource_missing(TEST_EXECUTION_TARGET_LABEL, ...); the missing-member refusal is at lines 180-186; the enum-only modality check is at lines 197-204 and no comparison against the stored test set's modality exists anywhere in the handler (lines 215-235 read the settled test set and check only its status).

## Steps to Reproduce
Setup (shared by all three causes), against the emulator's lexv2-models endpoint:
1. Create an S3 bucket holding a two-row test-set CSV and a Lex-trusted IAM role that can read/write it.
2. CreateUploadUrl, then StartImport with a testSetImportResourceSpecification (modality Text, that role ARN, the CSV as importInputLocation); poll DescribeImport to Completed and DescribeTestSet to (Ready, Text). Note the test set's id and name.
3. CreateBot, wait Available; CreateBotLocale en_US on DRAFT, wait NotBuilt; CreateIntent twice with sample utterances; BuildBotLocale and wait Built.

Cause 1:
4a. StartTestExecution(testSetId=<set>, apiMode='NonStreaming', testExecutionModality='Text', target={botAliasTarget:{botId:<the built bot>, botAliasId:'TSTALIASID', localeId:'en_GB'}}) — expect HTTP 400 ValidationException 'Bot with botId=<bot>, botAliasId=TSTALIASID, and locale=en_GB was not found'; observe the 'Bot alias with botId ... does not exist.' sentence.
4b. Same call with botId set to a ten-alphanumeric id no bot holds and localeId 'en_US' — expect the same template with that botId; observe the emulator sentence.
4c. Same call against the built bot with botAliasId set to a ten-alphanumeric alias id the bot never issued and localeId 'en_US' — expect the same template naming that alias id (DescribeBotAlias(botId=<bot>, botAliasId='TSTALIASID') must still resolve to botVersion DRAFT); observe the emulator sentence.

Cause 2:
5. StartTestExecution(testSetId=<set>, apiMode='NonStreaming', testExecutionModality='Text', target={}) — expect HTTP 400 ValidationException 'BotAliasTarget was not provided in input for StartTestExecution'; observe 'target must carry botAliasTarget: a test set execution names the bot alias it is run against'. Afterwards DescribeTestSet must still read Ready.

Cause 3:
6. StartTestExecution(testSetId=<the Text set>, apiMode='NonStreaming', testExecutionModality='Audio', target={botAliasTarget:{botId:<the built bot>, botAliasId:'TSTALIASID', localeId:'en_US'}}) — expect HTTP 400 ValidationException "Test-Set '<test set name>' supports test execution only in text mode, but requested test-execution was for audio"; observe HTTP 202 with a minted testExecutionId. Afterwards DescribeTestSet must read (Ready, Text).
