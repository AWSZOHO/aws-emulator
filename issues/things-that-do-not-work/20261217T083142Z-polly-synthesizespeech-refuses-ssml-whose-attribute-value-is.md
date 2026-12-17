Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: polly.ssml-break-longer-than-ten-seconds-is-capped-at-ten-seconds polly.prosody-rate-below-twenty-percent-is-raised-to-twenty-percent
Issue-Shape-Id: com.amazonaws.polly#Parrot_v1
Issue-Key: polly|SynthesizeSpeech|InvalidSsmlException
Issue-Finder-Service: com.amazonaws.polly#Parrot_v1
Issue-Trace-Services: com.amazonaws.polly#Parrot_v1
Issue-Commit: 43c32ac38ea1c0ffd39e2c4c65cd556907c216e2

# Polly SynthesizeSpeech refuses SSML whose attribute value is outside the documented range instead of clamping it to the bound (2 causes: <break time> over 10 s, <prosody rate> under 20%)

> _Note: this issue was identified against the code base at commit `43c32ac38ea1c0ffd39e2c4c65cd556907c216e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SynthesizeSpeech

## Description
REOPENS 20261024T153321Z-polly-synthesizespeech-validation.md: its fix left the call refused.

That issue asked SynthesizeSpeech to refuse SSML outside Polly's published tag vocabulary, and listed `<break time="30s"/>` and an out-of-domain `prosody rate` among the cases to refuse. The fix implemented the vocabulary table in `services/service-com-amazonaws-polly-parrot-v1/src/ops/synthesize_speech.rs` (`mod ssml`), but it turned the documented *ranges* of two attributes into *admission* checks. Polly's SSML attribute ranges are rendering bounds, not admission bounds: a value outside the range is accepted and rendered at the nearest bound. The emulator now answers HTTP 400 `InvalidSsmlException` "Invalid SSML request" for SSML real Polly synthesizes, which is the mirror image of the originally filed defect and breaks the two timing checks below.

Cause 1 of 2: `<break time>` longer than the 10 s maximum is refused instead of rendered as a 10 s pause.
Failing check: polly.ssml-break-longer-than-ten-seconds-is-capped-at-ten-seconds
- AWS: Smithy: SynthesizeSpeech models `InvalidSsmlException` (client error, httpError 400) for SSML whose syntax/tags/values are wrong. The break-tag documentation (https://docs.aws.amazon.com/polly/latest/dg/break-tag.html) publishes a maximum pause of 10 s; a request asking for longer is synthesized with the pause clamped to 10 s, HTTP 200, `Content-Type` for the requested `OutputFormat` and `x-amzn-RequestCharacters` counted as usual. Recorded behavior (behavioral check): `<speak>Hold on a moment.<break time="11s"/> Here it is.</speak>` and the same with `time="20000ms"` both return audio no longer than the 10 s-break rendering, i.e. they are accepted and capped, not refused.
- Emulator: HTTP 400 `InvalidSsmlException`, message "Invalid SSML request" (botocore: `An error occurred (InvalidSsmlException) when calling the SynthesizeSpeech operation: Invalid SSML request`). The status, the error code and that message are the whole response; nothing is synthesized. In the message, "Invalid SSML request" is fixed text with no variable part — the defect is that it is produced at all for this document, not its wording.
- Why: a client whose prompts contain a long pause (hold music cues, dictation gaps, templated silence) is told its SSML is invalid and gets no audio, while the same request against AWS returns speech with a 10 s pause. Template-validation suites run against the emulator reject SSML AWS accepts, so the emulator cannot be used to qualify SSML, and a retry loop keyed on `InvalidSsmlException` never recovers.
- Fix: the SSML value-domain check in the SynthesizeSpeech handler's validation, and the audio-duration model in its renderer: `<break time>` over the cap must pass validation and be rendered as a 10 s pause rather than map to `InvalidSsmlException`.

Cause 2 of 2: an unsigned `<prosody rate>` percentage below the 20% minimum is refused instead of spoken at 20%.
Failing check: polly.prosody-rate-below-twenty-percent-is-raised-to-twenty-percent
- AWS: Smithy: SynthesizeSpeech models `InvalidSsmlException` (client error, httpError 400). The prosody-tag documentation (https://docs.aws.amazon.com/polly/latest/dg/prosody-tag.html) documents `rate` as a percentage from 20% to 200% (plus the keywords x-slow…x-fast); a lower percentage is spoken at the 20% floor, not refused. Recorded behavior (behavioral check): `rate="19%"` and `rate="5%"` render the same duration as `rate="20%"`, which itself renders more than twice as long as `rate="100%"` — so the request is accepted with HTTP 200 and the rate is raised to the floor.
- Emulator: HTTP 400 `InvalidSsmlException`, message "Invalid SSML request", for `<speak><prosody rate="19%">…</prosody></speak>`. "Invalid SSML request" is fixed text with no variable part. (`Domain::KeywordsOrPercent { min_percent }` treats the 20% floor as an acceptance predicate, so every unsigned percentage under the floor is rejected; signed percentages are exempted, which confirms the floor is being read as admission rather than as a rendering bound.)
- Why: a client that slows speech for accessibility or for a dictation prompt gets no audio at all and a validation error the live service never returns; conversely a client that only tests against AWS cannot reproduce the emulator's refusal, so the two environments disagree on whether a prompt is usable.
- Fix: the same SSML value-domain check in the SynthesizeSpeech handler's validation plus the renderer's rate handling: an unsigned `rate` percentage below the minimum must be accepted and rendered at 20%.

Both causes share one root: range bounds published for rendering (`MAX_BREAK_MS`, `MIN_RATE_PERCENT` and the `Domain::Duration`/`Domain::KeywordsOrPercent` predicates that consume them) are consulted as admission predicates. Unknown element names and genuinely unparsable values (e.g. `rate="supersonic"`) must keep returning `InvalidSsmlException`; a well-formed value that merely exceeds a published bound must not.

Traces: services/service-com-amazonaws-polly-parrot-v1/src/ops/synthesize_speech.rs lines 393-398 (`Domain::Duration { max_ms }`), 407-434 (`Domain::accepts`, where `max_ms` and `min_percent` gate acceptance), 528-533 (`MAX_BREAK_MS`, `MIN_RATE_PERCENT`), 545-556 (`break`/`time`) and 580-589 (`prosody`/`rate`).

## Evidence
Check polly.ssml-break-longer-than-ten-seconds-is-capped-at-ten-seconds (verdict: error)
  Request: synthesize_speech(Text='<speak>Hold on a moment.<break time="9s"/> Here it is.</speak>' (then 10s, 11s, 20000ms), TextType='ssml', OutputFormat='pcm', SampleRate='16000', VoiceId='Joanna', Engine='standard')
  Expected (AWS): HTTP 200 with a pcm AudioStream; the 11s and 20000ms renderings add less past the 10s rendering than the 10s rendering adds past the 9s one (the pause is capped at 10 s).
  Actual (emulator): botocore.errorfactory.InvalidSsmlException: An error occurred (InvalidSsmlException) when calling the SynthesizeSpeech operation: Invalid SSML request  -> HTTP 400, code InvalidSsmlException, message "Invalid SSML request".

Check polly.prosody-rate-below-twenty-percent-is-raised-to-twenty-percent (verdict: error)
  Request: synthesize_speech(Text='<speak><prosody rate="20%">Each word is drawn out for the listener.</prosody></speak>' (then 100%, 19%, 5%), TextType='ssml', OutputFormat='pcm', SampleRate='16000', VoiceId='Joanna', Engine='standard')
  Expected (AWS): HTTP 200 for every rate; 19% and 5% render the same duration as 20%, and 20% renders over twice as long as 100%.
  Actual (emulator): botocore.errorfactory.InvalidSsmlException: An error occurred (InvalidSsmlException) when calling the SynthesizeSpeech operation: Invalid SSML request  -> HTTP 400, code InvalidSsmlException, message "Invalid SSML request".

Model: smithy_query(operation="SynthesizeSpeech") — errors include InvalidSsmlException (errorKind client, httpError 400); http POST /v1/speech, success code 200; output AudioStream (streaming blob, httpPayload), ContentType, RequestCharacters.

Code: services/service-com-amazonaws-polly-parrot-v1/src/ops/synthesize_speech.rs — `Domain::accepts` returns false for `Duration` values above `max_ms` (MAX_BREAK_MS = 10_000.0) and for unsigned percentages below `min_percent` (MIN_RATE_PERCENT = 20.0); that false is mapped to InvalidSsmlException by the handler's SSML validation.

## Steps to Reproduce
1. Boot the emulator and point a botocore `polly` client at it.
2. Cause 1: polly.synthesize_speech(Text='<speak>Hold on a moment.<break time="11s"/> Here it is.</speak>', TextType='ssml', OutputFormat='pcm', SampleRate='16000', VoiceId='Joanna', Engine='standard'). Observe HTTP 400 InvalidSsmlException "Invalid SSML request". Real Polly answers HTTP 200 with pcm audio whose pause is 10 s. Repeat with time="20000ms" for the same refusal; time="9s" and time="10s" are accepted, which isolates the cap as the trigger.
3. Cause 2: polly.synthesize_speech(Text='<speak><prosody rate="19%">Each word is drawn out for the listener.</prosody></speak>', TextType='ssml', OutputFormat='pcm', SampleRate='16000', VoiceId='Joanna', Engine='standard'). Observe HTTP 400 InvalidSsmlException "Invalid SSML request". Real Polly answers HTTP 200 and speaks at the 20% floor. Repeat with rate="5%" for the same refusal; rate="20%" and rate="-80%" (signed) are accepted, which isolates the unsigned-below-floor case.
4. Confirm the regression boundary: unknown elements ('<speak><bogus>hi</bogus></speak>') and unparsable values ('<speak><prosody rate="supersonic">hi</prosody></speak>') must still answer 400 InvalidSsmlException after the fix.
5. Re-replay polly.ssml-break-longer-than-ten-seconds-is-capped-at-ten-seconds and polly.prosody-rate-below-twenty-percent-is-raised-to-twenty-percent; both must pass, which also requires the renderer to reflect the clamped pause/rate in the audio duration.
