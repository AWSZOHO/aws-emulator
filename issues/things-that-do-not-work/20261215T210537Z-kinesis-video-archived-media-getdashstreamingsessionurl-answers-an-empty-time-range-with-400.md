Issue-Source: trace-sweep-divergence
Issue-Trace: kinesisvideoarchivedmedia-get-dash-streaming-session-url-live-and-ondemand
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kinesisvideoarchivedmedia-get-dash-streaming-session-url-live-and-ondemand
Issue-Shape-Id: com.amazonaws.kinesisvideoarchivedmedia#AWSAcuityReader
Issue-Key: kinesis-video-archived-media|GetDASHStreamingSessionURL|4xx->4xx|$.Message
Issue-Key: kinesis-video-archived-media|GetDASHStreamingSessionURL|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: kinesis-video-archived-media|GetDASHStreamingSessionURL|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.kinesisvideoarchivedmedia#AWSAcuityReader
Issue-Trace-Services: com.amazonaws.kinesisvideoarchivedmedia#AWSAcuityReader
Issue-Commit: 2e70cf156e901c35cfe49b1597c06addbfcaf10e

# GetDASHStreamingSessionURL answers an empty time range with 400 InvalidArgumentException instead of 404 ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `2e70cf156e901c35cfe49b1597c06addbfcaf10e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDASHStreamingSessionURL

## Description
Cause 1 of 1: a DASH streaming session requested over a time range that contains no fragments is refused as a malformed argument instead of as a missing resource (fixture kinesisvideoarchivedmedia-get-dash-streaming-session-url-live-and-ondemand, step task#6).

AWS: Smithy model com-amazonaws-kinesisvideoarchivedmedia-awsacuityreader, GetDASHStreamingSessionURL (POST /getDASHStreamingSessionURL) models ResourceNotFoundException with httpError 404, and its documentation states the rule exactly: "GetHLSStreamingSessionURL and GetDASHStreamingSessionURL throw this error if a session with a PlaybackMode of ON_DEMAND or LIVE_REPLAY is requested for a stream that has no fragments within the requested time range, or if a session with a PlaybackMode of LIVE is requested for a stream that has no fragments within the last 30 seconds." So when the stream exists but the selected DASHFragmentSelector range yields no fragments — including a range that falls wholly outside what the stream still retains — the modeled outcome is HTTP 404 with error code ResourceNotFoundException and, per the recorded response, the message "No fragments found in the stream for the streaming request." That message is entirely fixed text for this error class: it interpolates nothing from the request or from state. The recording also shows AWS tagging the response with the Coral-qualified header x-amzn-errortype: ResourceNotFoundException:https://kinesisvideo.amazonaws.com/doc/2017-09-30/ — the bare error code followed by the service's documentation namespace, where only the error code varies by error class.

Emulator: the same request is answered HTTP 400 with x-amzn-errortype: InvalidArgumentException (bare code, no namespace qualifier) and the body message "End timestamp 1797368663000 is outside of the stream retention period." In that message the sentence frame "End timestamp <value> is outside of the stream retention period." is emulator-authored prose and the embedded epoch-millisecond value is taken from the request's DASHFragmentSelector timestamp range; neither the frame nor the error class appears anywhere in AWS's model or in the recording. The emulator is treating "requested end timestamp lies beyond the retention window" as an input-validation failure that rejects the call, rather than as the ordinary case of a selector that simply matches no fragments. InvalidArgumentException IS modeled on this operation (httpError 400), so the refusal looks plausible to a client while being the wrong class for this condition.

Why: a client relying on AWS's behavior branches on the error class. ResourceNotFoundException/404 tells a player "this stream has nothing to play for that window" — the documented, expected, recoverable outcome that makes a viewer widen or shift the window, poll for fragments, or fall back to LIVE. InvalidArgumentException/400 tells it "your request is malformed", which SDK retry policies and player error handlers treat as a non-retryable programming error: the session is abandoned, the operator is shown a client-bug diagnostic, and the real condition (an aged-out or empty retention window) is never surfaced. Any test or runbook that asserts the documented 404 for an out-of-retention playback window fails against the emulator, and code that catches ResourceNotFoundException to implement that fallback never runs.

Fix: in the kinesis-video-archived-media (kinesisvideoarchivedmedia / awsacuityreader) crate, in the GetDASHStreamingSessionURL handler's fragment-selector/time-range handling. The retention-window comparison currently lives in the operation's input validation and short-circuits with InvalidArgumentException; it belongs in the fragment lookup, which must resolve the selected range against stored fragments and, when the resolved fragment set is empty for an ON_DEMAND / LIVE_REPLAY range (or for the last 30 seconds under LIVE), raise ResourceNotFoundException with HTTP 404 and the fixed message "No fragments found in the stream for the streaming request.". The error serializer for this service must also emit x-amzn-errortype as the error code qualified with the service documentation namespace, as the recording shows, rather than the bare code. Note that the open issue 20261215T195408Z-kinesis-video-signaling-x-amzn-errortype-carries-a-coral-namespace-suffix covers the inverse defect on kinesis-video-signaling (a suffix emitted where AWS emits none) and does not cover this operation or this service; the open kinesis-video-archived-media issue 20261129T042222Z (GetImages timestamp rounding) is unrelated.

Traces: kinesisvideoarchivedmedia-get-dash-streaming-session-url-live-and-ondemand#task#6.

## Evidence
Replay step kinesisvideoarchivedmedia-get-dash-streaming-session-url-live-and-ondemand#task#6, verdict mismatch, divergence_key service=kinesis-video-archived-media|GetDASHStreamingSessionURL|status=404->400|keys=$.Message,$headers.x-amzn-errortype,status

Expected (recorded AWS response):
  HTTP 404
  x-amzn-errortype: ResourceNotFoundException:https://kinesisvideo.amazonaws.com/doc/2017-09-30/
  $.Message: "No fragments found in the stream for the streaming request."

Actual (emulator):
  HTTP 400
  x-amzn-errortype: InvalidArgumentException
  $.Message: "End timestamp 1797368663000 is outside of the stream retention period."

Replay detail verbatim:
  status: expected 404, got 400
  $.Message: value_mismatch (expected 'No fragments found in the stream for the streaming request.', got 'End timestamp 1797368663000 is outside of the stream retention period.')
  $headers.x-amzn-errortype: shape_mismatch (expected 'ResourceNotFoundException:https://kinesisvideo.amazonaws.com/doc/2017-09-30/', got 'InvalidArgumentException')

Model citation: Smithy GetDASHStreamingSessionURL errors include ResourceNotFoundException (client, httpError 404) and InvalidArgumentException (client, httpError 400); ResourceNotFoundException documentation specifies it is the error thrown when an ON_DEMAND/LIVE_REPLAY session is requested for a stream with no fragments in the requested time range.

Affected cluster members (1): kinesisvideoarchivedmedia-get-dash-streaming-session-url-live-and-ondemand#task#6

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from it.
2. Replay the wire corpus (replay_wire_corpus) for trace set simparity-wire-aws-v1.
3. Fixture kinesisvideoarchivedmedia-get-dash-streaming-session-url-live-and-ondemand drives GetDASHStreamingSessionURL for both LIVE and ON_DEMAND playback modes against a stream with data retention; step task#6 requests an ON_DEMAND session whose DASHFragmentSelector time range contains no fragments (the range falls outside what the stream retains).
4. Observe the emulator answers HTTP 400 with x-amzn-errortype: InvalidArgumentException and Message "End timestamp <requested end epoch ms> is outside of the stream retention period.".
5. AWS answers HTTP 404 with x-amzn-errortype: ResourceNotFoundException:https://kinesisvideo.amazonaws.com/doc/2017-09-30/ and Message "No fragments found in the stream for the streaming request.".
6. Re-replay kinesisvideoarchivedmedia-get-dash-streaming-session-url-live-and-ondemand#task#6 to confirm a fix.
