Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: comprehend__polly__transcribe__translate.comprehend-rejects-syntax-in-detected-hindi-of-transcript comprehend__polly__transcribe__translate.french-speech-round-trip-keeps-language-codes-and-content-words comprehend__polly__transcribe__translate.german-speech-round-trip-keeps-language-codes-and-content-words comprehend__polly__transcribe__translate.hindi-speech-round-trip-keeps-language-codes-and-content-words comprehend__polly__transcribe__translate.japanese-speech-round-trip-keeps-language-codes-and-content-words comprehend__polly__transcribe__translate.spanish-speech-round-trip-keeps-language-codes-and-content-words comprehend__polly__transcribe__translate.translate-accepts-transcription-locale-and-reports-two-letter-code
Issue-Key: comprehend__polly__transcribe__translate.comprehend-rejects-syntax-in-detected-hindi-of-transcript|run#13|AssertionError|assert _dominant_code(comprehend, hindi) == TEXT_CODE, (
Issue-Key: comprehend__polly__transcribe__translate.french-speech-round-trip-keeps-language-codes-and-content-words|run#16|AssertionError|assert detected == TEXT_CODE, (
Issue-Key: comprehend__polly__transcribe__translate.german-speech-round-trip-keeps-language-codes-and-content-words|run#16|AssertionError|assert detected == TEXT_CODE, (
Issue-Key: comprehend__polly__transcribe__translate.hindi-speech-round-trip-keeps-language-codes-and-content-words|run#16|AssertionError|assert detected == TEXT_CODE, (
Issue-Key: comprehend__polly__transcribe__translate.japanese-speech-round-trip-keeps-language-codes-and-content-words|run#16|AssertionError|assert detected == TEXT_CODE, (
Issue-Key: comprehend__polly__transcribe__translate.spanish-speech-round-trip-keeps-language-codes-and-content-words|run#16|AssertionError|assert detected == TEXT_CODE, (
Issue-Key: translate|TranslateText|UnsupportedLanguagePairException
Issue-Finder-Service: com.amazonaws.translate#AWSShineFrontendService_20170701
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127 com.amazonaws.polly#Parrot_v1 com.amazonaws.transcribe#Transcribe com.amazonaws.translate#AWSShineFrontendService_20170701
Issue-Commit: 7ffe7c883f89c9f2c60b2bbcf15e608ad7e76c74

# comprehend__polly__transcribe__translate: 2 net-new causes — TranslateText's canned "no translation model" notice breaks every speech-translation chain, and locale-form language codes (es-ES, de-DE, fr-FR, ja-JP, hi-IN) are refused with UnsupportedLanguagePairException

> _Note: this issue was identified against the code base at commit `7ffe7c883f89c9f2c60b2bbcf15e608ad7e76c74`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TranslateText

## Description
Two net-new root causes behind all seven failing checks of this cross-service suite. Both live in Amazon Translate's TranslateText handler; the Comprehend, Polly, Transcribe and S3 calls in these chains behave correctly where they are reached. Each cause must be closed separately.

Related open issue that does NOT cover these: `20261129T204240Z-translate-translatetext-does-not-translate-it-returns-a-canned.md` carries only the replay key `translate.translate-text-basic-round-trip`; none of the seven check ids below are carried by it, and Cause 2 (locale-form codes refused) is a refusal no open issue mentions.

Cause 1 of 2: the first leg of every speech-translation chain gets a fixed English notice instead of target-language text, so the chain's language-detection and content-word assertions can never hold.
Failing check ids: comprehend__polly__transcribe__translate.comprehend-rejects-syntax-in-detected-hindi-of-transcript, comprehend__polly__transcribe__translate.french-speech-round-trip-keeps-language-codes-and-content-words, comprehend__polly__transcribe__translate.german-speech-round-trip-keeps-language-codes-and-content-words, comprehend__polly__transcribe__translate.hindi-speech-round-trip-keeps-language-codes-and-content-words, comprehend__polly__transcribe__translate.japanese-speech-round-trip-keeps-language-codes-and-content-words, comprehend__polly__transcribe__translate.spanish-speech-round-trip-keeps-language-codes-and-content-words.
AWS: Smithy (com.amazonaws.translate#TranslateText): `TranslatedText` is @required `TranslatedTextString` (@length 0..20000), documented "The translated text."; the operation is documented "Translates input text from the source language to the target language." HTTP 200 on success for a supported pair. The chain requirement that follows: for `TranslateText(Text=<English sentence>, SourceLanguageCode='en', TargetLanguageCode=<fr|de|hi|ja|es>)`, `TranslatedText` is that sentence rendered in the named target language — so Comprehend DetectDominantLanguage on it ranks that target's code highest, Polly can speak it with a voice of that locale, and a reverse TranslateText recovers the source's content words.
Emulator: HTTP 200 with the correct codes, but `TranslatedText` is a fixed English sentence describing the request. Its FIXED text is "No translation model runs in this emulator. The " / " character(s) of " / " text this request carried were not translated into " / "."; the only VARIABLE parts are the character count of the request's `Text` and the resolved source and target codes, all taken from the request. Because the answer is English whatever the target, Comprehend correctly ranks it as 'en' and each chain fails its first post-translation assertion — e.g. "'No translation model runs in this emulator. The 40 character(s) of en text this request carried were not translated into fr.' was detected as 'en', not 'fr'" (identically for de, hi, ja, es, and for the Hindi-transcript check, which additionally needs the Hindi text to reach Comprehend DetectSyntax).
Why: a client that builds a translate -> synthesize -> transcribe -> back-translate pipeline on this emulator gets an English notice spoken by a target-locale voice, transcribed as English, and back-translated to another notice: the payload is destroyed at step one while every response reports success. No downstream stage can detect the loss, because the codes echoed in the response are the requested ones.
Fix: the text-production path of the TranslateText handler and the shared helper behind it in the translate crate's state module — it must derive target-language text from `input.text` for the resolved pair rather than assembling a notice sentence from request metadata. Nothing in Comprehend, Polly, Transcribe or S3 needs to change for these chains.
Traces: the six check ids above; each fails on the dominant-language assertion immediately after the forward TranslateText call. Handler site in the checkout: services/service-com-amazonaws-translate-awsshinefrontendservice-20170701/src/ops/translate_text.rs lines 289-306 (`emulated_translation(...)`) and line 335.

Cause 2 of 2: TranslateText refuses a region-qualified (locale) language code as an unsupported pair instead of accepting it and reporting the two-letter code.
Failing check id: comprehend__polly__transcribe__translate.translate-accepts-transcription-locale-and-reports-two-letter-code.
AWS: Smithy: `SourceLanguageCode`/`TargetLanguageCode` are @required `LanguageCodeString` with @length 2..5 — a bound that exists precisely because codes may be region-qualified; the model lists no enum of values. Recorded behavior only: AWS Translate accepts a speech locale as a language code and resolves it to the language, answering `TranslateText(Text=..., SourceLanguageCode='en', TargetLanguageCode='es-ES')` with HTTP 200, `SourceLanguageCode='en'` and `TargetLanguageCode='es'` — the response reports the two-letter code, not the locale that was sent. The same holds with the locale on the source side (`SourceLanguageCode='es-ES', TargetLanguageCode='en'` reports `'es' -> 'en'`), which is what lets a Transcribe job's reported `LanguageCode` (de-DE, fr-FR, ja-JP, hi-IN, es-ES) be passed straight into Translate. A refusal is only correct when the language pair itself is unsupported.
Emulator: the first such call is refused with HTTP 400 `UnsupportedLanguagePairException` and the message `Unsupported language pair: en to es-ES.` — fixed text "Unsupported language pair: " / " to " / "." with the two codes taken from the request. The emulator's supported-language test compares the request's code against two-letter codes only, so every locale form (es-ES, de-DE, fr-FR, ja-JP, hi-IN) is treated as an unknown language rather than normalized to its language.
Why: the documented AWS integration between Transcribe/Polly and Translate breaks: a caller that feeds a transcription job's `LanguageCode` into TranslateText — the normal way to translate a transcript — is refused outright with a 400 that says the pair is unsupported, when the pair (en<->es) is in fact supported. Clients cannot distinguish a genuinely unsupported pair from a code-format rejection, and a retry with the same (valid) input never succeeds.
Fix: the language resolution in the TranslateText handler — the source/target codes must be normalized to the language they name (the locale's primary subtag, where that language is supported) before the supported-pair test, and the RESOLVED two-letter codes must be what the response's `SourceLanguageCode`/`TargetLanguageCode` report. The same normalization belongs wherever the crate resolves language codes, so `auto` detection and the terminology language match agree with it.
Traces: comprehend__polly__transcribe__translate.translate-accepts-transcription-locale-and-reports-two-letter-code. Sites in the checkout: services/service-com-amazonaws-translate-awsshinefrontendservice-20170701/src/ops/translate_text.rs lines 249-269 (the `is_supported_language` / `unsupported_language_pair` test over the request's raw codes).

## Evidence
Replay of behavioral suite simparity-behavioral-aws-v1 against the emulator built from this checkout (comprehend__polly__transcribe__translate 0/7; bootstrap_signal=false, so the emulator was serving and answering — translate answered 21/28 of its own checks).

Cause 1 —
[mismatch] french-speech-round-trip-keeps-language-codes-and-content-words:
  AssertionError: input 0: 'No translation model runs in this emulator. The 40 character(s) of en text this request carried were not translated into fr.' was detected as 'en', not 'fr'
[mismatch] german-speech-round-trip-...: same string with '... into de.' detected as 'en', not 'de'
[mismatch] hindi-speech-round-trip-...: '... into hi.' detected as 'en', not 'hi'
[mismatch] japanese-speech-round-trip-...: '... into ja.' detected as 'en', not 'ja'
[mismatch] spanish-speech-round-trip-...: '... into es.' detected as 'en', not 'es'
[mismatch] comprehend-rejects-syntax-in-detected-hindi-of-transcript:
  AssertionError: input 0: 'No translation model runs in this emulator. The 64 character(s) of en text this request carried were not translated into hi.' not detected as hi
  Request in each: TranslateText(Text=<English sentence>, SourceLanguageCode='en', TargetLanguageCode=<fr|de|hi|ja|es>).
  Expected: HTTP 200 with the requested codes and TranslatedText in the target language, so Comprehend DetectDominantLanguage ranks that target's code first.
  Got: HTTP 200 with the requested codes and the canned English notice; DetectDominantLanguage correctly ranks it 'en'.
  The character counts (40, 64) and codes are this run's values filling the template, not part of the requirement.

Cause 2 —
[error] translate-accepts-transcription-locale-and-reports-two-letter-code:
  botocore.errorfactory.UnsupportedLanguagePairException: An error occurred (UnsupportedLanguagePairException) when calling the TranslateText operation: Unsupported language pair: en to es-ES.
  Request: TranslateText(Text='The old man reads a red book in the garden.', SourceLanguageCode='en', TargetLanguageCode='es-ES').
  Expected: HTTP 200 with SourceLanguageCode='en' and TargetLanguageCode='es' (the two-letter code for the locale sent), and likewise 'es' -> 'en' when the locale is given as SourceLanguageCode (the value a Transcribe job reports). The check repeats this for de-DE, fr-FR, ja-JP and hi-IN.
  Got: HTTP 400 UnsupportedLanguagePairException, message 'Unsupported language pair: en to es-ES.' — fixed text 'Unsupported language pair: ' / ' to ' / '.' around the request's own codes. The call never reaches the chain's Polly/Transcribe stages.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay behavioral suite simparity-behavioral-aws-v1 (run_behavioral_suite) and re-run the checks listed in trace_ids.
3. Cause 2 (fails first, as a hard error): call TranslateText(Text='The old man reads a red book in the garden.', SourceLanguageCode='en', TargetLanguageCode='es-ES'). Assert HTTP 200 with SourceLanguageCode=='en' and TargetLanguageCode=='es'. Observe HTTP 400 UnsupportedLanguagePairException 'Unsupported language pair: en to es-ES.'. Repeat with de-DE, fr-FR, ja-JP, hi-IN, and with the locale as SourceLanguageCode (e.g. SourceLanguageCode='es-ES', TargetLanguageCode='en' must report 'es' -> 'en').
4. Cause 1: call TranslateText(Text=<a short English sentence>, SourceLanguageCode='en', TargetLanguageCode='fr'), then Comprehend DetectDominantLanguage on the returned TranslatedText and assert the highest-scoring LanguageCode is 'fr'. Observe the canned English notice and a dominant language of 'en'. Repeat for de, hi, ja, es.
5. Full chain: feed that TranslatedText to Polly SynthesizeSpeech with a voice of the matching locale, store the mp3 in S3, run a Transcribe job for that locale, and back-translate the transcript to 'en' asserting the original's content words survive. Observe the payload was already lost at step 4.
