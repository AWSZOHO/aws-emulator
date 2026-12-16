Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: chime-sdk-media-pipelines__kinesis.call-analytics-configuration-extra-queue-sink-rejected chime-sdk-media-pipelines__kinesis.call-analytics-configuration-without-stream-sink-rejected chime-sdk-media-pipelines__kinesis.call-analytics-pipeline-single-channel-audio-rejected chime-sdk-media-pipelines__kinesis.insights-configuration-deleted-stream-sink-rejected
Issue-Key: chime-sdk-media-pipelines__kinesis.call-analytics-configuration-extra-queue-sink-rejected|_refused#14|AssertionError|raise AssertionError(f"the request was expected to be refused, but it returned {answer!r}")
Issue-Key: chime-sdk-media-pipelines__kinesis.call-analytics-configuration-without-stream-sink-rejected|_refused#11|AssertionError|raise AssertionError(f"the request was expected to be refused, but it returned {answer!r}")
Issue-Key: chime-sdk-media-pipelines__kinesis.call-analytics-pipeline-single-channel-audio-rejected|_refused#12|AssertionError|raise AssertionError(f"the request was expected to be refused, but it returned {answer!r}")
Issue-Key: chime-sdk-media-pipelines__kinesis.insights-configuration-deleted-stream-sink-rejected|_refused#13|AssertionError|raise AssertionError(f"the request was expected to be refused, but it returned {answer!r}")
Issue-Finder-Service: com.amazonaws.chimesdkmediapipelines#ChimeSDKMediaPipelinesService
Issue-Trace-Services: com.amazonaws.chimesdkmediapipelines#ChimeSDKMediaPipelinesService com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: d58ebddc301eb56615a7263737d074c9314eb30a

# Media-insights create paths admit every element/source combination: 4 missing refusals (sink set not permitted, required sink missing, single-channel Call Analytics source, sink naming a deleted Kinesis stream)

> _Note: this issue was identified against the code base at commit `d58ebddc301eb56615a7263737d074c9314eb30a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMediaInsightsPipelineConfiguration

## Description
Four independent root causes on the media-insights create paths, every one of them a refusal AWS performs and the emulator does not. A fixer must close ALL FOUR before submitting. (Shared symptom: the emulator never validates the Elements list as a SET, nor resolves a sink ARN against the target service, so every one of these requests returns 201.)

Cause 1 of 4: a Call Analytics configuration with a Kinesis data stream sink AND an SQS queue sink is accepted although no voice-analytics processor feeds the queue.
  AWS: Smithy: CreateMediaInsightsPipelineConfiguration POST /media-insights-pipeline-configurations, Elements @required (MediaInsightsPipelineConfigurationElements), modelled errors include BadRequestException (httpError 400). AWS documents which sinks a given processor set permits (call-analytics-processor-and-output-destinations): an SqsQueueSink is permitted only when a VoiceAnalyticsProcessor is present. Recorded behavior: HTTP 400, Error.Code "BadRequestException", Error.Message "One or more sinks are not permitted with the current processor configuration" — the whole message is fixed text for this error class, carrying no request value — and the configuration is NOT stored (it never appears in ListMediaInsightsPipelineConfigurations). The same Elements list with a VoiceAnalyticsProcessor added IS accepted.
  Emulator: HTTP 201 with the full MediaInsightsPipelineConfiguration (all three elements echoed back). The check's _refused helper raises "the request was expected to be refused, but it returned ...".
  Why: a client that depends on AWS to reject an unroutable insights topology gets a configuration that AWS would never have created and that cannot deliver to its queue sink; the 400 the client handles never arrives, and the bad configuration is then listed and startable.
  Fix: the CreateMediaInsightsPipelineConfiguration handler's validation — validate the Elements list as a whole (processor set vs sink set) before storing, returning BadRequestException 400 for a sink the processor set does not permit.
  Traces: check chime-sdk-media-pipelines__kinesis.call-analytics-configuration-extra-queue-sink-rejected.

Cause 2 of 4: a Call Analytics configuration whose only sink is an SQS queue — with no Kinesis data stream sink at all — is accepted.
  AWS: same operation and modelled errors as above. An AmazonTranscribeCallAnalyticsProcessor requires a KinesisDataStreamSink. Recorded behavior: HTTP 400, Error.Code "BadRequestException", Error.Message "One or more required sinks are missing" (whole message fixed text), the configuration is not stored, and a following GetMediaInsightsPipelineConfiguration by that name answers HTTP 404 Error.Code "NotFoundException", Error.Message "Unable to find the requested identifier" (also fixed text). The same name with [analytics, stream_sink] is then accepted and reads back.
  Emulator: HTTP 201 with the stored configuration (Elements: AmazonTranscribeCallAnalyticsProcessor + SqsQueueSink only).
  Why: a client gets a configuration with nowhere to put the transcript insights AWS requires a stream sink for; worse, the name is now taken by a configuration AWS would not have created, so the client's follow-up create of the correct configuration collides.
  Fix: the same Elements-set validation in the CreateMediaInsightsPipelineConfiguration handler — assert the processor set's REQUIRED sinks are present, returning BadRequestException 400 "One or more required sinks are missing" and storing nothing.
  Traces: check chime-sdk-media-pipelines__kinesis.call-analytics-configuration-without-stream-sink-rejected.

Cause 3 of 4: CreateMediaInsightsPipeline accepts a single-channel Kinesis Video source against a Call Analytics configuration.
  AWS: Smithy: CreateMediaInsightsPipeline POST /media-insights-pipelines, KinesisVideoStreamSourceRuntimeConfiguration.Streams[].StreamChannelDefinition.NumberOfChannels @required @range min 1 max 2; modelled errors include BadRequestException (httpError 400). NumberOfChannels=1 is in range for the shape, so this is an operation-level rule, not a shape constraint: a configuration whose processor is AmazonTranscribeCallAnalyticsProcessor needs two-channel audio. Recorded behavior: HTTP 400, Error.Code "BadRequestException", Error.Message "PipelineConfiguration with TranscribeCallAnalyticsProcessor only supports two-channel audio input" (whole message fixed text). The same request with NumberOfChannels=2 and CUSTOMER/AGENT channel definitions is accepted and reads back with that layout.
  Emulator: HTTP 201 with a MediaInsightsPipeline in Status "Initializing" whose StreamChannelDefinition is NumberOfChannels 1, ChannelDefinitions [{ChannelId 0, ParticipantRole CUSTOMER}].
  Why: the client gets a running pipeline that AWS would have refused, and a later assertion that only the two-channel pipeline runs from the configuration sees two. A client validating its channel layout against the service learns nothing.
  Fix: the CreateMediaInsightsPipeline handler's validation — cross-check the referenced configuration's processor set against the source's StreamChannelDefinition.NumberOfChannels and refuse with BadRequestException 400 when a Call Analytics processor is paired with a one-channel source.
  Traces: check chime-sdk-media-pipelines__kinesis.call-analytics-pipeline-single-channel-audio-rejected.

Cause 4 of 4: a KinesisDataStreamSink whose InsightsTarget names a DELETED Kinesis stream is accepted.
  AWS: Smithy: KinesisDataStreamSinkConfiguration.InsightsTarget targets Arn (@length 1..1024, @pattern "^arn[\\/\\:\\-\\_\\.a-zA-Z0-9]+$"); CreateMediaInsightsPipelineConfiguration models NotFoundException (httpError 404). AWS resolves the sink target at create time. Recorded behavior: HTTP 404, Error.Code "NotFoundException", Error.Message "Unable to find the requested identifier" (whole message fixed text — it does NOT name the ARN), and the configuration is not stored, so reading it back by name also answers NotFoundException "Unable to find the requested identifier". A sink naming a live stream is accepted and reads back with that target.
  Emulator: HTTP 201 with the stored configuration, Elements naming the deleted stream's ARN as its KinesisDataStreamSink InsightsTarget. The stream had been deleted and the kinesis stream_not_exists waiter had already confirmed its absence, so the target genuinely did not resolve.
  Why: a client that depends on create-time sink validation gets a configuration bound to a non-existent stream — AWS fails fast at create, the emulator fails never, so the client only discovers the dead sink (if at all) once insights silently go nowhere. It is also a cross-service state divergence: chime-sdk-media-pipelines does not consult kinesis state at all.
  Fix: the CreateMediaInsightsPipelineConfiguration handler's validation — resolve each sink element's InsightsTarget against the owning service's state (kinesis streams for KinesisDataStreamSink) and return NotFoundException 404 when it is absent, storing nothing.
  Traces: check chime-sdk-media-pipelines__kinesis.insights-configuration-deleted-stream-sink-rejected.

## Evidence
All four checks are listed by the suite under '### chime-sdk-media-pipelines__kinesis' and all four fail in the same shape: the helper `_refused(...)` raises because a call expected to fail returned 2xx.

Cause 1 — call-analytics-configuration-extra-queue-sink-rejected (check line 183):
  expected: ('BadRequestException', 'One or more sinks are not permitted with the current processor configuration')
  actual: HTTP 201, MediaInsightsPipelineConfiguration with Elements [AmazonTranscribeCallAnalyticsProcessor, KinesisDataStreamSink, SqsQueueSink] stored and returned. AssertionError: "the request was expected to be refused, but it returned {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'MediaInsightsPipelineConfiguration': {...}}".

Cause 2 — call-analytics-configuration-without-stream-sink-rejected (check line 177):
  expected: ('BadRequestException', 'One or more required sinks are missing'), then ('NotFoundException', 'Unable to find the requested identifier') on the read-back.
  actual: HTTP 201, MediaInsightsPipelineConfiguration with Elements [AmazonTranscribeCallAnalyticsProcessor, SqsQueueSink] stored and returned.

Cause 3 — call-analytics-pipeline-single-channel-audio-rejected (check line 206):
  expected: ('BadRequestException', 'PipelineConfiguration with TranscribeCallAnalyticsProcessor only supports two-channel audio input')
  actual: HTTP 201, MediaInsightsPipeline Status 'Initializing', StreamChannelDefinition {'NumberOfChannels': 1, 'ChannelDefinitions': [{'ChannelId': 0, 'ParticipantRole': 'CUSTOMER'}]}.

Cause 4 — insights-configuration-deleted-stream-sink-rejected (check line 150):
  setup: kinesis.delete_stream(<stream>) followed by the stream_not_exists waiter (confirmed gone).
  expected: ('NotFoundException', 'Unable to find the requested identifier') at HTTP 404, configuration not stored.
  actual: HTTP 201 with Elements [AmazonTranscribeProcessor, KinesisDataStreamSink{InsightsTarget: <deleted stream arn>}] stored and returned.

(The configuration names, ids, role ARNs, timestamps and account/region in the recorded responses are per-run values, not requirements.)

## Steps to Reproduce
1. git_clone, then run_behavioral_suite against the built emulator.
2. Cause 1: create a Kinesis data stream, an SQS queue and a pipeline role; CreateMediaInsightsPipelineConfiguration with Elements=[AmazonTranscribeCallAnalyticsProcessor, KinesisDataStreamSink, SqsQueueSink] and no VoiceAnalyticsProcessor. Expect BadRequestException 400 'One or more sinks are not permitted with the current processor configuration'; the emulator returns 201.
3. Cause 2: CreateMediaInsightsPipelineConfiguration with Elements=[AmazonTranscribeCallAnalyticsProcessor, SqsQueueSink] (no KinesisDataStreamSink). Expect BadRequestException 400 'One or more required sinks are missing' and GetMediaInsightsPipelineConfiguration by that name to answer NotFoundException 404; the emulator returns 201.
4. Cause 3: create a configuration whose processor is AmazonTranscribeCallAnalyticsProcessor, then CreateMediaInsightsPipeline with KinesisVideoStreamSourceRuntimeConfiguration.Streams[0].StreamChannelDefinition = {NumberOfChannels: 1, ChannelDefinitions: [{ChannelId: 0, ParticipantRole: CUSTOMER}]}. Expect BadRequestException 400 'PipelineConfiguration with TranscribeCallAnalyticsProcessor only supports two-channel audio input'; the emulator returns 201 with a pipeline in Initializing.
5. Cause 4: create two Kinesis streams, delete one and wait for stream_not_exists, then CreateMediaInsightsPipelineConfiguration with a KinesisDataStreamSink whose InsightsTarget is the deleted stream's ARN. Expect NotFoundException 404 'Unable to find the requested identifier' and nothing stored; the emulator returns 201.
