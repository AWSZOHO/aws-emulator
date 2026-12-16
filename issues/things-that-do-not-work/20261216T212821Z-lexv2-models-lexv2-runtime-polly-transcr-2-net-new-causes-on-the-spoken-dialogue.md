Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lexv2-models__lexv2-runtime__polly__transcribe-streaming.spoken-shake-order-fills-flavor-and-speaks-a-reply-transcribe-recovers lexv2-models__lexv2-runtime__polly__transcribe-streaming.spoken-shake-order-with-an-unsupported-reply-format-is-rejected
Issue-Key: lexv2-models__lexv2-runtime__polly__transcribe-streaming.spoken-shake-order-fills-flavor-and-speaks-a-reply-transcribe-recovers|_transcribe#26|WebSocketBadStatusException|ws = websocket.create_connection(
Issue-Key: lexv2-models__lexv2-runtime__polly__transcribe-streaming.spoken-shake-order-with-an-unsupported-reply-format-is-rejected|_refusal#7|AssertionError|raise AssertionError("the call succeeded, expected a refusal")
Issue-Finder-Service: com.amazonaws.lexruntimev2#AWSDeepSenseRunTimeServiceApi2_0
Issue-Trace-Services: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2 com.amazonaws.lexruntimev2#AWSDeepSenseRunTimeServiceApi2_0 com.amazonaws.polly#Parrot_v1 com.amazonaws.transcribestreaming#Transcribe
Issue-Commit: c9be3d780b9df37e3d8a472c0456aca8079a49f4

# 2 net-new causes on the spoken-dialogue path: the Transcribe streaming WebSocket upgrade is refused 403 AccessDenied as a cross-site browser request, and RecognizeUtterance accepts an unsupported responseContentType instead of refusing it

> _Note: this issue was identified against the code base at commit `c9be3d780b9df37e3d8a472c0456aca8079a49f4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartStreamTranscription

## Description
Two net-new root causes, both on the spoken-dialogue path. They are independent and must both be closed.

=== Cause 1 of 2: the Transcribe streaming WebSocket upgrade is refused 403 AccessDenied ===

AWS: Transcribe streaming exposes StartStreamTranscription as a WebSocket API at GET /stream-transcription-websocket, authenticated by a SigV4 *query-string* presign (X-Amz-Algorithm/Credential/Date/Expires/SignedHeaders/Signature) over the transcribe signing name, with language-code, media-encoding and sample-rate carried as query parameters (Smithy: transcribe-streaming StartStreamTranscription; AudioStream/TranscriptResultStream are eventstream members, so the transport is the WebSocket/eventstream framing, not a JSON body). For the handshake itself: recorded behavior only — the recording shows the presigned GET upgrading to a WebSocket (HTTP 101), accepting application/vnd.amazon.eventstream AudioEvent frames and answering TranscriptEvent frames before closing. AWS authenticates that request from its presigned signature alone; a presigned WebSocket URL is the documented way a browser page reaches this API, so the presence of an Origin header is not grounds for refusal.

Emulator: the upgrade never completes. The handshake is answered 403 Forbidden with x-amzn-errortype: AccessDenied and body {"__type":"AccessDenied","message":"Requests a browser sends from another site are refused"}. The refusal is the emulator's own cross-site/Origin guard firing on a correctly presigned request: the WebSocket client sends an Origin header on every connection, as every WebSocket client does, and the guard reads that as a cross-site browser request and rejects it before the signature is even considered. Nothing about the request is cross-site — it is a signed server-side call to the address the emulator is reached on.

Why: no client can use Transcribe streaming at all against this emulator. Every WebSocket library sends Origin, so the entire streaming-transcription surface is unreachable: a caller gets AccessDenied, a code that in AWS means its credentials or policy are wrong, and will go chase IAM instead of a transport guard. Any end-to-end voice pipeline that transcribes audio — including the Lex/Polly spoken-dialogue flows this suite exercises — stops at the first handshake.

Fix: the cross-site/Origin guard in the emulator's request-admission middleware, before the Transcribe streaming WebSocket upgrade handler. An Origin header must not by itself refuse a SigV4-presigned WebSocket upgrade; the upgrade must be admitted and authenticated from its query-string signature so the handler can answer 101 and begin eventstream framing.

Traces: check lexv2-models__lexv2-runtime__polly__transcribe-streaming.spoken-shake-order-fills-flavor-and-speaks-a-reply-transcribe-recovers.

=== Cause 2 of 2: RecognizeUtterance accepts a responseContentType it cannot serve ===

AWS: RecognizeUtterance takes responseContentType as the Response-Content-Type header (Smithy: lexv2-runtime RecognizeUtterance.responseContentType -> NonEmptyString, httpHeader "Response-Content-Type", @length min 1; modeled errors include ValidationException at HTTP 400). A value naming a reply format Lex cannot synthesize is refused rather than answered: the recording shows HTTP 400 with error code ValidationException and the message "Unsupported accept header audio/flac". Fixed text of that message: "Unsupported accept header "; variable part: the responseContentType value copied verbatim from the request header. The refusal also starts no session — a GetSession for that sessionId afterwards answers ResourceNotFoundException with "The session for user <sessionId> doesn\u2019t exist or has expired." (fixed text around the sessionId taken from the request, with a U+2019 right single quotation mark, not an ASCII apostrophe).

Emulator: the call succeeds. RecognizeUtterance with requestContentType audio/lpcm and responseContentType "audio/flac" returns 200 instead of raising; the check reports "the call succeeded, expected a refusal". No ValidationException is produced at all, so the emulator either ignores responseContentType or silently substitutes a format it can serve, and it starts a session for a turn AWS never accepted.

Why: a client negotiating a reply format gets no signal that its requested format was not honoured. It reads back audio in some other encoding and feeds it to a decoder that fails far from the cause, or worse treats whatever bytes came back as the format it asked for. Negative-path code that expects ValidationException for an unsupported accept header never fires, and the session the refused turn should not have created is left behind, so a subsequent GetSession finds a session AWS would report as non-existent.

Fix: responseContentType validation in the RecognizeUtterance handler (services/service-com-amazonaws-lexruntimev2-awsdeepsenseruntimeserviceapi2-0/src/ops/recognize_utterance.rs) — reject an unserveable value with ValidationException/HTTP 400 and the message above before any session state is written, so the turn leaves no session behind.

Traces: check lexv2-models__lexv2-runtime__polly__transcribe-streaming.spoken-shake-order-with-an-unsupported-reply-format-is-rejected.

## Evidence
Cause 1 — check lexv2-models__lexv2-runtime__polly__transcribe-streaming.spoken-shake-order-fills-flavor-and-speaks-a-reply-transcribe-recovers [error]

  websocket._exceptions.WebSocketBadStatusException: Handshake status 403 Forbidden
  -+-+- {'content-type': 'application/json', 'x-amzn-errortype': 'AccessDenied',
         'content-length': '92'}
  -+-+- {"__type":"AccessDenied","message":"Requests a browser sends from another site are refused"}

  Expected (AWS): GET /stream-transcription-websocket?language-code=en-US&media-encoding=pcm&sample-rate=16000
  presigned with SigV4Query (service name "transcribe", expires 300) upgrades to a WebSocket —
  HTTP 101 — then accepts AudioEvent eventstream frames and answers TranscriptEvent frames.
  Actual (emulator): HTTP 403, errortype AccessDenied, before the presigned signature is evaluated;
  the only thing that distinguishes the request is the Origin header every WebSocket client sends.

Cause 2 — check lexv2-models__lexv2-runtime__polly__transcribe-streaming.spoken-shake-order-with-an-unsupported-reply-format-is-rejected [mismatch]

  AssertionError at check line 262 (raised from line 374): "the call succeeded, expected a refusal"

  Call: RecognizeUtterance(botId, botAliasId, localeId=en_US, sessionId,
        requestContentType="audio/lpcm; sample-rate=8000; sample-size-bits=16; channel-count=1; is-big-endian=false",
        responseContentType="audio/flac", inputStream=<8 kHz PCM>)

  Expected (AWS): HTTP 400, Error.Code "ValidationException",
                  Error.Message "Unsupported accept header audio/flac"
                  (fixed text "Unsupported accept header " + the requested responseContentType),
                  and no session created — GetSession then answers ResourceNotFoundException
                  "The session for user <sessionId> doesn\u2019t exist or has expired."
  Actual (emulator): HTTP 200, a normal turn response, no error raised.

## Steps to Reproduce
Cause 1 (Transcribe streaming WebSocket upgrade):
1. Build a SigV4 query presign for GET https://<emulator>/stream-transcription-websocket?language-code=en-US&media-encoding=pcm&sample-rate=16000 using signing name "transcribe" and the run's credentials (expires 300).
2. Open it with any WebSocket client (e.g. websocket-client's create_connection), which sends an Origin header by default.
3. Observe the handshake answered HTTP 403 with x-amzn-errortype AccessDenied and body {"__type":"AccessDenied","message":"Requests a browser sends from another site are refused"} instead of HTTP 101.

Cause 2 (RecognizeUtterance unsupported responseContentType):
1. lexv2-models: CreateBot, CreateBotLocale en_US with voiceSettings, CreateSlotType ShakeFlavor (chocolate/vanilla/strawberry), CreateIntent OrderShake with a Required Flavor slot and a closing response, BuildBotLocale, wait for "Built"; take the DRAFT test alias.
2. lexv2-runtime: RecognizeUtterance against that bot/alias with a fresh sessionId, requestContentType "audio/lpcm; sample-rate=8000; sample-size-bits=16; channel-count=1; is-big-endian=false", responseContentType "audio/flac", and any 8 kHz 16-bit PCM inputStream.
3. Observe the call returns 200 instead of raising ValidationException "Unsupported accept header audio/flac".
4. Call GetSession for the same botId/botAliasId/localeId/sessionId and observe a session exists, where AWS reports ResourceNotFoundException because the refused turn started none.
