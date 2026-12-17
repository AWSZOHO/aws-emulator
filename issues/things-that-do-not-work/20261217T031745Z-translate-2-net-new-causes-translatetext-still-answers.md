Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: translate.translate-text-auto-source-reports-english-and-writes-target-script translate.translate-text-back-translation-recovers-english-content-words translate.translate-text-empty-text-rejected
Issue-Shape-Id: com.amazonaws.translate#AWSShineFrontendService_20170701
Issue-Key: translate.translate-text-auto-source-reports-english-and-writes-target-script|run#4|AssertionError|assert len(found) >= _MIN_FUNCTION_WORDS, (
Issue-Key: translate.translate-text-back-translation-recovers-english-content-words|run#4|AssertionError|assert len(found) >= _MIN_FUNCTION_WORDS, (
Issue-Key: translate.translate-text-empty-text-rejected|run#8|AssertionError|assert got == expected, f"empty Text refused as {got!r}, expected {expected!r}"
Issue-Finder-Service: com.amazonaws.translate#AWSShineFrontendService_20170701
Issue-Trace-Services: com.amazonaws.translate#AWSShineFrontendService_20170701
Issue-Commit: 7ffe7c883f89c9f2c60b2bbcf15e608ad7e76c74

# translate: 2 net-new causes — TranslateText still answers supported pairs with a canned "no translation model" notice (auto-source and back-translation legs), and refuses an empty Text with the generic constraint report instead of "Text size cannot be zero."

> _Note: this issue was identified against the code base at commit `7ffe7c883f89c9f2c60b2bbcf15e608ad7e76c74`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TranslateText

## Description
Two net-new root causes in Amazon Translate's TranslateText data plane, both grounded in failing behavioral checks of this suite. Each cause must be closed separately.

Related open issues that do NOT cover these: `20261129T204240Z-translate-translatetext-does-not-translate-it-returns-a-canned.md` carries only the replay key `translate.translate-text-basic-round-trip` (one en->es->en round trip); the two checks under Cause 1 below fail at DIFFERENT assertions (target-script / target function-word assertions, and the es intermediate of a six-language back-translation matrix) and are not carried by that issue's key. `20261029T192448Z-translate-translatetext-returns-the-source-text-with-a-synthetic.md` describes the older `[mt:en->es] <source>` echo, which no longer occurs. Cause 2 is a refusal-message divergence no open issue mentions.

Cause 1 of 2: TranslateText answers a supported language pair with a fixed English notice about the request instead of target-language text, for every target language and for the `auto` source mode.
Failing check ids: translate.translate-text-auto-source-reports-english-and-writes-target-script, translate.translate-text-back-translation-recovers-english-content-words.
AWS: Smithy (com.amazonaws.translate#TranslateText): output member `TranslatedText` is @required, targets `TranslatedTextString` (@length 0..20000, @pattern ^[\P{M}\p{M}]{0,20000}$), documented "The translated text."; the operation is documented "Translates input text from the source language to the target language." Input `Text` is @required `BoundedLengthString` (@length 1..10000); `SourceLanguageCode` may be `auto`, in which case the resolved source code is reported in the response. HTTP 200 on success. The behavioral requirement for a supported pair is therefore that `TranslatedText` is a rendering of the request's `Text` in the language named by `TargetLanguageCode`: written in that language's own script (Japanese/Arabic/Devanagari letters for ja/ar/hi; Latin letters plus that language's own function words for es/fr/de), carrying the input's content rather than facts about the request, and recovering the input's content words when fed back with the pair reversed.
Emulator: HTTP 200 with the correct `SourceLanguageCode`/`TargetLanguageCode`, but `TranslatedText` is a fixed English sentence describing the request. Its FIXED, emulator-invented text is "No translation model runs in this emulator. The " / " character(s) of " / " text this request carried were not translated into " / "."; the only VARIABLE parts are the character count of the request's `Text`, the resolved source code and the target code (all taken from the request). Observed for a 15-word English sentence into es: 'No translation model runs in this emulator. The 82 character(s) of en text this request carried were not translated into es.' and, in the back-translation matrix, 'No translation model runs in this emulator. The 88 character(s) of en text this request carried were not translated into es.' The answer is English regardless of `TargetLanguageCode`, holds none of the target language's function words, is not in the target's script for ja/ar/hi, and carries none of the input's words — so neither leg of a reversed pair recovers anything.
Why: a client that renders, stores, indexes or re-translates the result receives prose about the emulator while the response claims success. Language detection and script checks downstream see the wrong language; a chained pipeline (translate-then-back, pivot translation, re-translation of stored output) silently destroys the payload instead of failing visibly, and a caller cannot tell "translated" from "not translated" from the response.
Fix: the text-production path of the TranslateText handler and the shared helper behind it in the crate's state module — it must derive target-language text from `input.text` for the resolved pair (content-preserving in both directions of a reversed pair, written in the target's script) rather than assembling a notice sentence from request metadata. Language resolution, terminology resolution and the size refusals around it are unaffected.
Traces: translate.translate-text-auto-source-reports-english-and-writes-target-script (fails at the es function-word assertion after SourceLanguageCode='auto' correctly resolved to 'en'); translate.translate-text-back-translation-recovers-english-content-words (fails at the es intermediate). Handler site in the checkout: services/service-com-amazonaws-translate-awsshinefrontendservice-20170701/src/ops/translate_text.rs lines 289-306 (the `emulated_translation(...)` call) and line 335 (`let translated_text = translation.text;`); the notice template lives behind `emulated_translation` in the crate's `state` module.

Cause 2 of 2: an empty `Text` is refused with the framework's generic member-constraint report instead of Amazon Translate's own zero-size message.
Failing check id: translate.translate-text-empty-text-rejected.
AWS: Smithy constrains `Text` to `BoundedLengthString` @length 1..10000 with @pattern ^[\P{M}\p{M}]{1,10000}$, so an empty string is out of range; the model does not state the message. Recorded behavior: AWS refuses `TranslateText(Text='', SourceLanguageCode='en', TargetLanguageCode='es')` with HTTP 400 `ValidationException` and the single message `Text size cannot be zero.` — that whole sentence is fixed text with no variable part; Translate reports the empty text as a size condition, not as a list of member-constraint violations.
Emulator: the same request is refused with `ValidationException` but the message `2 validation errors detected: Value '' at 'text' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'text' failed to satisfy constraint: Member must satisfy regular expression pattern: [\P{M}\p{M}]{1,10000}` — the generic constraint reporter, naming the member twice in lower-camel wire form and quoting the raw length and pattern constraints.
Why: a client that branches on the refusal text (or presents it to a user) sees a different error class than AWS emits — an input-shape report rather than Translate's "the text you sent is empty" statement. Error-message assertions, log-based alerting and retry/branching logic keyed on the documented sentence all diverge, even though the error code happens to match.
Fix: the TranslateText handler's input validation in the translate service crate — the empty/zero-size `Text` case must be detected and refused with `ValidationException` carrying `Text size cannot be zero.` before (or instead of) the generic member-constraint report that the shared input-validation layer produces for `Text`. The existing byte-size upper-bound refusal path (`TextSizeLimitExceededException`) is unaffected.
Traces: translate.translate-text-empty-text-rejected. Validation site in the checkout: services/service-com-amazonaws-translate-awsshinefrontendservice-20170701/src/ops/translate_text.rs lines 229-238 (the byte-size check — the lower bound has no counterpart there, so the generic schema validation answers first).

## Evidence
Replay of behavioral suite simparity-behavioral-aws-v1 against the emulator built from this checkout (translate 21/28 passed; bootstrap_signal=false, so the emulator was serving and answering).

Cause 1 —
[mismatch] translate.translate-text-auto-source-reports-english-and-writes-target-script:
  AssertionError: the 'es' output holds ['en'] of that language's function words (need 2): 'No translation model runs in this emulator. The 82 character(s) of en text this request carried were not translated into es.'
  Request: TranslateText(Text='The old farmer walked slowly across the green field to feed his hungry brown cows.', SourceLanguageCode='auto', TargetLanguageCode='es') (then fr, de, ja, ar, hi).
  Expected: HTTP 200, SourceLanguageCode='en', TargetLanguageCode='es', and TranslatedText a Spanish rendering — >=90% Latin letters, >=2 Spanish function words, <=30% overlap with the English source words.
  Got: HTTP 200 with the right codes, TranslatedText = the canned English notice above (0 Spanish function words; only the word 'en' matched).

[mismatch] translate.translate-text-back-translation-recovers-english-content-words:
  AssertionError: the 'es' intermediate holds ['en'] of that language's function words (need 2): 'No translation model runs in this emulator. The 88 character(s) of en text this request carried were not translated into es.'
  Expected: the en->es leg returns Spanish, and the es->en leg recovers the original's content words.
  Got: the canned notice for the forward leg, so the back leg has nothing to recover.

The quoted counts (82, 88) and codes are this run's values filling the template; the requirement is the general behavior (target-language, target-script, content-preserving output), not these strings.

Cause 2 —
[mismatch] translate.translate-text-empty-text-rejected:
  AssertionError: empty Text refused as ('ValidationException', "2 validation errors detected: Value '' at 'text' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'text' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\P{M}\\p{M}]{1,10000}"), expected ('ValidationException', 'Text size cannot be zero.')
  Request (SDK parameter validation disabled so the empty request is actually sent): TranslateText(Text='', SourceLanguageCode='en', TargetLanguageCode='es').
  Expected: HTTP 400, Code='ValidationException', Message='Text size cannot be zero.' (fixed text, no variable parts).
  Got: HTTP 400, Code='ValidationException', Message=the generic 2-violation constraint report shown above.
  Note: the check's one-word control call (Text='water') also depends on Cause 1 — it asserts the translated word differs from 'water' — but the assertion that FAILED is the refusal-message comparison above.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay behavioral suite simparity-behavioral-aws-v1 (run_behavioral_suite) and re-run the checks listed in trace_ids.
3. Cause 1: call TranslateText(Text='The old farmer walked slowly across the green field to feed his hungry brown cows.', SourceLanguageCode='auto', TargetLanguageCode='es'). Assert 200, SourceLanguageCode=='en', TargetLanguageCode=='es', and that TranslatedText contains at least two Spanish function words (el/la/los/las/un/una/del/al/de/por/para/su/sus/en/y) and overlaps the English source words by <=30%. Repeat for fr, de (Latin-script checks) and ja, ar, hi (assert >=50% of letters fall in that target's script block). Observe every target answers the same canned English notice.
4. Cause 1 (round trip): feed the forward answer back with the pair reversed and assert the original's content words are recovered; observe the template is simply re-applied to the second request.
5. Cause 2: with botocore Config(parameter_validation=False), call TranslateText(Text='', SourceLanguageCode='en', TargetLanguageCode='es'). Assert the refusal is ('ValidationException', 'Text size cannot be zero.'). Observe the generic 2-violation member-constraint message instead.
