Issue-Source: trace-sweep-divergence
Issue-Trace: kinesisvideoarchivedmedia-hls-session-url-fragment-selector-rules
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kinesisvideoarchivedmedia-hls-session-url-fragment-selector-rules
Issue-Shape-Id: com.amazonaws.kinesisvideoarchivedmedia#AWSAcuityReader
Issue-Key: kinesis-video-archived-media|GetHLSStreamingSessionURL|4xx->4xx|$.Message
Issue-Key: kinesis-video-archived-media|GetHLSStreamingSessionURL|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: kinesis-video-archived-media|GetHLSStreamingSessionURL|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.kinesisvideoarchivedmedia#AWSAcuityReader
Issue-Trace-Services: com.amazonaws.kinesisvideoarchivedmedia#AWSAcuityReader
Issue-Commit: dfd82880979f1173c0889545cc4435c99a8cfc31

# GetHLSStreamingSessionURL answers an out-of-retention end timestamp with 404 ResourceNotFoundException instead of 400 with the retention-period message

> _Note: this issue was identified against the code base at commit `dfd82880979f1173c0889545cc4435c99a8cfc31`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetHLSStreamingSessionURL

## Description
Cause 1 of 1: a GetHLSStreamingSessionURL request whose HLSFragmentSelector timestamp range ends outside the stream's data-retention window is refused as a missing resource (404 ResourceNotFoundException) instead of being rejected as an unusable parameter with HTTP 400 and the retention-period message (fixture kinesisvideoarchivedmedia-hls-session-url-fragment-selector-rules, step task#5).

AWS: Smithy model com-amazonaws-kinesisvideoarchivedmedia-awsacuityreader, GetHLSStreamingSessionURL (POST /getHLSStreamingSessionURL) models both InvalidArgumentException (client, httpError 400 - "A specified parameter exceeds its restrictions, is not supported, or can't be used.") and ResourceNotFoundException (client, httpError 404). The model scopes 404 narrowly: ResourceNotFoundException's documentation says GetHLSStreamingSessionURL and GetDASHStreamingSessionURL throw it "if a session with a PlaybackMode of ON_DEMAND or LIVE_REPLAY is requested for a stream that has no fragments within the requested time range, or if a session with a PlaybackMode of LIVE is requested for a stream that has no fragments within the last 30 seconds" - i.e. a selector that resolves to an empty fragment set inside a range the stream could still serve. HLSTimestampRange$EndTimestamp additionally carries its own request-validity rules (it must be later than StartTimestamp, within 24 hours of it, and in the past for SERVER_TIMESTAMP selectors), so an end timestamp that cannot be served at all is a parameter fault rather than an empty result. For an end timestamp that lies outside what the stream retains, the recorded AWS response is HTTP 400 with the body message "End timestamp <EndTimestamp> is outside of the stream retention period." In that message the sentence frame "End timestamp " ... " is outside of the stream retention period." is the fixed text of the error class and the single variable part is the requested HLSFragmentSelector.TimestampRange.EndTimestamp rendered in epoch milliseconds, taken from the request (the recording's 1797432692000 is that run's request value, not part of the requirement). The recording asserts the status and the message; it does not pin x-amzn-errortype (the step expects a shaped-not-asserted value there), so the 400 error class is not nailed down by the recording. Hypothesis: the class is InvalidArgumentException, the only modeled 400 on this operation whose documented meaning ("a specified parameter ... can't be used") covers an unusable EndTimestamp - NoDataRetentionException is the distinct case of a stream with retention disabled altogether.

Emulator: the same request is answered HTTP 404 with x-amzn-errortype: ResourceNotFoundException and the body message "No fragments found in the stream for the streaming request." (replay detail: status: expected 400, got 404; $.Message value_mismatch; $headers.x-amzn-errortype shape_mismatch). The emulator collapses two distinct conditions into one: it treats "the requested end timestamp lies beyond the retention window" as the ordinary empty-fragment-set outcome and serves the no-fragments 404, so the retention-period diagnostic never reaches the client on the HLS path. Note the open issue 20261215T210537Z-kinesis-video-archived-media-getdashstreamingsessionurl-answers-an-empty-time-range-with-400 reports the inverse mapping on GetDASHStreamingSessionURL (an empty time range answered 400 with the retention-period prose where AWS answers 404 no-fragments); it is filed against a different operation and does not cover this step. Hypothesis: a shared fragment-selector/retention code path now routes every out-of-range selector to the no-fragments 404 branch, which is correct for the DASH empty-range case but wrong for the HLS out-of-retention case recorded here. The other open kinesis-video-archived-media issue, 20261129T042222Z (GetImages timestamp rounding), is unrelated.

Why: a client relying on AWS's behavior branches on the status and error class. HTTP 400 with "End timestamp <value> is outside of the stream retention period." tells a player or operator that the request itself named a window the stream can never serve - the fix is to clamp the requested window to the retention period, not to retry. The emulator's 404 ResourceNotFoundException instead reads as "the stream currently has nothing in that window", the documented recoverable case, so client code polls, widens the window, or falls back to LIVE and waits for fragments that by definition will never appear for an aged-out range; worse, SDK error handling that distinguishes "stream/resource missing" from "bad parameter" reports a non-existent stream to the operator. Tests and runbooks asserting the documented 400 plus the retention-period message fail against the emulator, and the message carrying the offending EndTimestamp - the only value that tells a caller what to correct - is lost.

Fix: in the kinesis-video-archived-media (kinesisvideoarchivedmedia / awsacuityreader) crate, in the GetHLSStreamingSessionURL handler's HLSFragmentSelector time-range handling, where the retention-window comparison and the fragment lookup meet. The retention check must stay a distinct outcome from the empty-fragment-set outcome: when the requested EndTimestamp falls outside the stream's retention window, the handler must answer HTTP 400 with the message frame "End timestamp <requested EndTimestamp in epoch ms> is outside of the stream retention period." (variable part interpolated from the request), and reserve ResourceNotFoundException/404 with "No fragments found in the stream for the streaming request." for a range inside retention that resolves to no fragments (or no fragments in the last 30 seconds under LIVE). Whatever shared helper serves both the HLS and DASH session-URL paths must keep the two conditions separate per operation rather than mapping both onto one error.

Traces: kinesisvideoarchivedmedia-hls-session-url-fragment-selector-rules#task#5.

## Evidence
Replay step kinesisvideoarchivedmedia-hls-session-url-fragment-selector-rules#task#5, verdict mismatch, divergence_key service=kinesis-video-archived-media|GetHLSStreamingSessionURL|status=400->404|keys=$.Message,$headers.x-amzn-errortype,status

Expected (recorded AWS response):
  HTTP 400
  $.Message: "End timestamp 1797432692000 is outside of the stream retention period."  (fixed frame "End timestamp <EndTimestamp> is outside of the stream retention period."; 1797432692000 is this run's requested EndTimestamp in epoch ms)
  x-amzn-errortype: shape asserted only, value not pinned by the recording

Actual (emulator):
  HTTP 404
  x-amzn-errortype: ResourceNotFoundException
  $.Message: "No fragments found in the stream for the streaming request."

Replay detail verbatim:
  status: expected 400, got 404
  $.Message: value_mismatch (expected 'End timestamp 1797432692000 is outside of the stream retention period.', got 'No fragments found in the stream for the streaming request.')
  $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')

Model citation: Smithy GetHLSStreamingSessionURL errors include InvalidArgumentException (client, httpError 400), NoDataRetentionException (client, httpError 400) and ResourceNotFoundException (client, httpError 404); ResourceNotFoundException's documentation limits it to a stream with no fragments within the requested time range (ON_DEMAND / LIVE_REPLAY) or within the last 30 seconds (LIVE). HLSTimestampRange$EndTimestamp documents its own validity rules (later than StartTimestamp, within 24 hours of it, in the past for SERVER_TIMESTAMP).

Affected cluster members (1): kinesisvideoarchivedmedia-hls-session-url-fragment-selector-rules#task#5

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from it.
2. Replay the wire corpus (replay_wire_corpus) for trace set simparity-wire-aws-v1.
3. Fixture kinesisvideoarchivedmedia-hls-session-url-fragment-selector-rules exercises GetHLSStreamingSessionURL's fragment-selector rules against a stream with data retention; step task#5 requests a session whose HLSFragmentSelector timestamp range ends outside the stream's retention window.
4. Observe the emulator answers HTTP 404 with x-amzn-errortype: ResourceNotFoundException and Message "No fragments found in the stream for the streaming request.".
5. AWS answers HTTP 400 with Message "End timestamp <requested EndTimestamp in epoch ms> is outside of the stream retention period.".
6. Re-replay kinesisvideoarchivedmedia-hls-session-url-fragment-selector-rules#task#5 to confirm a fix.
