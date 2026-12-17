Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: comprehend__polly__translate.polly-rejects-neural-engine-for-standard-only-hindi-voice comprehend__polly__translate.polly-rejects-speech-marks-on-mp3-for-japanese-translation
Issue-Key: comprehend__polly__translate.polly-rejects-neural-engine-for-standard-only-hindi-voice|run#8|AssertionError|assert seen == "hi", f"{hindi!r} detected as {seen!r}, not 'hi'"
Issue-Key: comprehend__polly__translate.polly-rejects-speech-marks-on-mp3-for-japanese-translation|run#8|AssertionError|assert found == "ja", f"{japanese!r} detected as {found!r}"
Issue-Finder-Service: com.amazonaws.translate#AWSShineFrontendService_20170701
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127 com.amazonaws.polly#Parrot_v1 com.amazonaws.translate#AWSShineFrontendService_20170701
Issue-Commit: 7ffe7c883f89c9f2c60b2bbcf15e608ad7e76c74

# comprehend__polly__translate: TranslateText's canned "no translation model" notice is English for every target, so the Polly engine/speech-mark rejection chains never reach their refusal assertions

> _Note: this issue was identified against the code base at commit `7ffe7c883f89c9f2c60b2bbcf15e608ad7e76c74`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TranslateText

## Description
One net-new root cause behind both failing checks of this cross-service suite. It lives in Amazon Translate's TranslateText handler; the Comprehend and Polly calls behave correctly where they are reached (the chains never get that far).

Related open issue that does NOT cover this: `20261129T204240Z-translate-translatetext-does-not-translate-it-returns-a-canned.md` carries only the replay key `translate.translate-text-basic-round-trip`; neither check id below is carried by it, and neither is marked already-filed or owned in the replay report.

Cause 1 of 1: TranslateText answers a supported pair with a fixed English notice about the request instead of target-language text, so the translated text these chains feed to Comprehend is detected as English rather than the requested target, and the Polly refusal and synthesis assertions downstream are never exercised.
Failing check ids: comprehend__polly__translate.polly-rejects-neural-engine-for-standard-only-hindi-voice, comprehend__polly__translate.polly-rejects-speech-marks-on-mp3-for-japanese-translation.
AWS: Smithy (com.amazonaws.translate#TranslateText): `TranslatedText` is @required `TranslatedTextString` (@length 0..20000), documented "The translated text."; the operation is documented "Translates input text from the source language to the target language." HTTP 200 on success for a supported pair. The requirement these chains rest on: `TranslateText(Text=<English sentence>, SourceLanguageCode='en', TargetLanguageCode='hi'|'ja')` returns that sentence rendered in Hindi/Japanese, so Comprehend DetectDominantLanguage ranks 'hi'/'ja' highest and the text can be handed to Polly as speech input for that locale.
Emulator: HTTP 200 with the correct `SourceLanguageCode`/`TargetLanguageCode`, but `TranslatedText` is a fixed English sentence describing the request. Its FIXED text is "No translation model runs in this emulator. The " / " character(s) of " / " text this request carried were not translated into " / "."; the only VARIABLE parts are the character count of the request's `Text` and the resolved source and target codes, all taken from the request. Because it is English whatever the target, Comprehend correctly ranks it 'en' and both checks stop at their dominant-language assertion, before reaching Polly DescribeVoices, the standard-only-voice-on-neural refusal (`ValidationException`, "This voice does not support the selected engine: neural") and the mp3-with-speech-marks refusal.
Why: a client translating text for speech synthesis gets an English notice back with a 200 and the requested target code, then synthesizes and bills it as target-language speech. Beyond the lost payload, the defect masks the rest of the Polly contract from any consumer of this emulator: the engine- and output-format refusals these chains exist to exercise are unreachable, so a client cannot tell whether they are implemented at all.
Fix: the text-production path of the TranslateText handler and the shared helper behind it in the translate crate's state module — it must derive target-language text from `input.text` for the resolved pair rather than assembling a notice sentence from request metadata. Nothing in Comprehend or Polly needs to change for these chains; once a real target-language string is returned, the Polly assertions become reachable and may reveal further divergences to be filed separately.
Traces: comprehend__polly__translate.polly-rejects-neural-engine-for-standard-only-hindi-voice (fails at the 'hi' dominant-language assertion), comprehend__polly__translate.polly-rejects-speech-marks-on-mp3-for-japanese-translation (fails at the 'ja' one). Handler site in the checkout: services/service-com-amazonaws-translate-awsshinefrontendservice-20170701/src/ops/translate_text.rs lines 289-306 (the `emulated_translation(...)` call) and line 335 (`let translated_text = translation.text;`); the notice template lives behind `emulated_translation` in the crate's `state` module.

## Evidence
Replay of behavioral suite simparity-behavioral-aws-v1 against the emulator built from this checkout (comprehend__polly__translate 0/2; bootstrap_signal=false, so the emulator was serving and answering).

[mismatch] comprehend__polly__translate.polly-rejects-neural-engine-for-standard-only-hindi-voice:
  AssertionError: 'No translation model runs in this emulator. The 53 character(s) of en text this request carried were not translated into hi.' detected as 'en', not 'hi'
  Request: TranslateText(Text='The old bridge crosses a wide river near the village.', SourceLanguageCode='en', TargetLanguageCode='hi'), then Comprehend DetectDominantLanguage on TranslatedText.
  Expected: HTTP 200, TargetLanguageCode='hi', TranslatedText in Devanagari Hindi, dominant language 'hi'.
  Got: HTTP 200 with TargetLanguageCode='hi' but the canned English notice above; dominant language 'en'.
  Unreached as a result: DescribeVoices(LanguageCode='hi-IN', Engine='neural'|'standard'), the assertion that Aditi lists for standard only, the SynthesizeSpeech refusal ('ValidationException', 'This voice does not support the selected engine: neural'), and the standard-engine mp3 synthesis with RequestCharacters == len(text).

[mismatch] comprehend__polly__translate.polly-rejects-speech-marks-on-mp3-for-japanese-translation:
  AssertionError: 'No translation model runs in this emulator. The 54 character(s) of en text this request carried were not translated into ja.' detected as 'en'
  Request: TranslateText(Text=<English sentence>, SourceLanguageCode='en', TargetLanguageCode='ja').
  Expected: TranslatedText in Japanese script, dominant language 'ja'.
  Got: the same canned English notice; dominant language 'en'. The mp3-plus-speech-marks refusal the check exists to assert is never reached.

The character counts (53, 54) and codes are this run's values filling the template; the requirement is the general behavior (target-language output), not these strings.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay behavioral suite simparity-behavioral-aws-v1 (run_behavioral_suite) and re-run the checks listed in trace_ids.
3. Call TranslateText(Text='The old bridge crosses a wide river near the village.', SourceLanguageCode='en', TargetLanguageCode='hi'). Assert HTTP 200, TargetLanguageCode=='hi', and that Comprehend DetectDominantLanguage(Text=TranslatedText) ranks 'hi' highest. Observe TranslatedText is the canned English notice and the dominant language is 'en'.
4. Repeat with TargetLanguageCode='ja' and assert the dominant language is 'ja'; observe 'en' again.
5. With a real target-language string, continue the chain: Polly DescribeVoices for hi-IN on both engines, SynthesizeSpeech with a standard-only voice on Engine='neural' (expect ValidationException 'This voice does not support the selected engine: neural'), then the same voice on Engine='standard' (expect audio/mpeg audio with RequestCharacters equal to the text length); and for ja, SynthesizeSpeech with SpeechMarkTypes on OutputFormat='mp3' (expect the documented refusal). These stages are unreachable until step 3 returns target-language text.
