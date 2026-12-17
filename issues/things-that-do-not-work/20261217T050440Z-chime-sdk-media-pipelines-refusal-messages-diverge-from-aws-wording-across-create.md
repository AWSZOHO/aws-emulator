Issue-Source: trace-sweep-divergence
Issue-Trace: chime-sdk-media-pipelines-create-media-concatenation-pipeline-composited-video-state-enum
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: chime-sdk-media-pipelines-create-media-concatenation-pipeline-composited-video-state-enum chime-sdk-media-pipelines-create-media-pipeline-kinesis-video-stream-pool-retention-below-zero chime-sdk-media-pipelines-create-media-stream-pipeline-unknown-sources-and-bounds-rejected chime-sdk-media-pipelines-tag-operations-unknown-media-pipeline-arn-rejected
Issue-Shape-Id: com.amazonaws.chimesdkmediapipelines#ChimeSDKMediaPipelinesService
Issue-Key: chime-sdk-media-pipelines|CreateMediaConcatenationPipeline|4xx->4xx|$.Message
Issue-Key: chime-sdk-media-pipelines|CreateMediaPipelineKinesisVideoStreamPool|4xx->4xx|$.message
Issue-Key: chime-sdk-media-pipelines|CreateMediaStreamPipeline|4xx->4xx|$.message
Issue-Key: chime-sdk-media-pipelines|TagResource|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.chimesdkmediapipelines#ChimeSDKMediaPipelinesService
Issue-Trace-Services: com.amazonaws.chimesdkmediapipelines#ChimeSDKMediaPipelinesService
Issue-Commit: bcc04f465da6b910f7949164c85499e0c6c65b1f

# Refusal messages diverge from AWS wording across create and tag validation

> _Note: this issue was identified against the code base at commit `bcc04f465da6b910f7949164c85499e0c6c65b1f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMediaConcatenationPipeline

## Description
Four net-new wire divergences in chime-sdk-media-pipelines, all of one kind: the emulator takes the RIGHT decision (400, right error shape) but renders the refusal text differently from AWS. An error message is part of the contract, so each of these is a defect a client that matches on message text sees. FOUR causes, all four must be closed.

Cause 1 of 4 — CreateMediaConcatenationPipeline, sink bucket that is not a usable S3 destination.
AWS: recorded behavior only (Smithy: CreateMediaConcatenationPipeline.Sinks -> ConcatenationSink.S3BucketSinkConfiguration.Destination @pattern ^arn[\/\:\-\_\.a-zA-Z0-9]+$; errors include BadRequestException @httpError 400 with members Code (ErrorCode enum) / Message / RequestId; the model states no message text). The recorded response is 400 BadRequestException with $.Code = 'BadRequest' and $.Message = 'The specified bucket is not valid' — the whole message is fixed text, it interpolates nothing from the request.
Emulator: 400 BadRequestException with $.Message = 'The specified bucket does not exist'.
Why: AWS words this refusal as the destination being *not valid* for a concatenation sink, not as a missing bucket; a client (or a diff of the two) that keys on the AWS message never matches, and the reworded text wrongly tells an operator the bucket is merely absent rather than unusable.
Fix: the CreateMediaConcatenationPipeline handler's sink validation, where the S3 destination refusal message is constructed.
Traces: chime-sdk-media-pipelines-create-media-concatenation-pipeline-composited-video-state-enum#task#3.

Cause 2 of 4 — CreateMediaPipelineKinesisVideoStreamPool, PoolName that violates its pattern: the rendered regex carries a trailing '$' AWS does not emit.
AWS: Smithy: CreateMediaPipelineKinesisVideoStreamPool.PoolName -> KinesisVideoStreamPoolName @pattern ^[0-9a-zA-Z._-]+$ , @length 1..128, required. The recorded response is 400 with the framework validation body ($.message, lowercase): fixed text "1 validation error detected: Value '<value>' at '<memberName>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>", where <value> is the rejected PoolName from the request, <memberName> is the lowerCamel wire member name ('poolName'), and <pattern> is rendered as ^[0-9a-zA-Z._-]+ — i.e. without the pattern's terminating '$' anchor.
Emulator: same message but the pattern is rendered as ^[0-9a-zA-Z._-]+$ , with the trailing '$' included.
Why: the message the emulator serves is one character longer than AWS's for every pattern-constrained member whose regex is '$'-anchored, so any client, snapshot test or log scrape comparing the validation text diverges on every such member across the service, not just on PoolName.
Fix: the shared validation-message renderer that formats the @pattern constraint clause (it must emit the pattern as AWS does, dropping the terminating anchor), not this one handler.
Traces: chime-sdk-media-pipelines-create-media-pipeline-kinesis-video-stream-pool-retention-below-zero#task#2.

Cause 3 of 4 — CreateMediaStreamPipeline, Sinks longer than its bound: the offending value is dropped from the validation message.
AWS: Smithy: CreateMediaStreamPipeline.Sinks -> MediaStreamSinkList @length min 1 max 2, required. The recorded 400 validation body ($.message) is "1 validation error detected: Value '<value>' at 'sinks' failed to satisfy constraint: Member must have length less than or equal to 2" — fixed text around a '<value>' slot that AWS fills with the rejected collection itself, rendered as the Java-style element list '[MediaStreamSink(sinkArn=..., sinkType=..., reservedStreamCapacity=..., mediaStreamType=...), ...]' built from the request's own sinks.
Emulator: "1 validation error detected: Value at 'sinks' failed to satisfy constraint: Member must have length less than or equal to 2" — the "Value '<value>'" slot is omitted entirely, leaving the ungrammatical "Value at 'sinks'".
Why: the client loses the part of the message that says WHICH value was rejected, and the text no longer matches AWS's for any list/map member, so message-matching clients break on every collection constraint in the service.
Fix: the shared validation-message renderer's value-rendering path for list/map (non-scalar) members — it currently emits nothing for them instead of rendering the collection.
Traces: chime-sdk-media-pipelines-create-media-stream-pipeline-unknown-sources-and-bounds-rejected#task#5.

Cause 4 of 4 — TagResource with an empty Tags list: the same omission on the tags member.
AWS: Smithy: TagResource.Tags -> TagList @length min 1 max 200, required. The recorded 400 validation body ($.message) is "1 validation error detected: Value '<value>' at 'tags' failed to satisfy constraint: Member must have length greater than or equal to 1", with '<value>' filled from the request's own tags collection — here the empty list, rendered '[]'.
Emulator: "1 validation error detected: Value at 'tags' failed to satisfy constraint: Member must have length greater than or equal to 1" — the "Value '<value>'" slot is again omitted.
Why: same as cause 3 — the refused value is missing from the message, so the text diverges from AWS for every collection-valued member, including the tagging API every resource shares.
Fix: the same shared validation-message renderer as cause 3; confirm it on the tags path as well, since this fixture exercises TagResource rather than a create.
Traces: chime-sdk-media-pipelines-tag-operations-unknown-media-pipeline-arn-rejected#task#4.

Not covered by any open issue: the two open chime-sdk-media-pipelines issues ('chime-sdk-media-pipelines control plane: 3 missing refusals/wrong refusal text ...' and 'Media-insights create paths admit every element/source combination ...') are behavioral findings on other operations and carry no replay key for these steps.

## Evidence
Replay of trace set simparity-wire-aws-v1 (13 fixtures, 55 steps, 43 passed, score 78.2%).

Cause 1 — fixture chime-sdk-media-pipelines-create-media-concatenation-pipeline-composited-video-state-enum step task#3, CreateMediaConcatenationPipeline: status 400 expected, 400 actual (correct); $.Message value_mismatch — expected 'The specified bucket is not valid', actual 'The specified bucket does not exist'.

Cause 2 — fixture chime-sdk-media-pipelines-create-media-pipeline-kinesis-video-stream-pool-retention-below-zero step task#2, CreateMediaPipelineKinesisVideoStreamPool: status 400/400; $.message value_mismatch — expected "... at 'poolName' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[0-9a-zA-Z._-]+", actual the same string with a trailing '$' appended to the pattern.

Cause 3 — fixture chime-sdk-media-pipelines-create-media-stream-pipeline-unknown-sources-and-bounds-rejected step task#5, CreateMediaStreamPipeline: status 400/400; $.message value_mismatch — expected "1 validation error detected: Value '[MediaStreamSink(sinkArn=..., sinkType=KinesisVideoStreamPool, reservedStreamCapacity=1, mediaStreamType=IndividualAudio), ...]' at 'sinks' failed to satisfy constraint: Member must have length less than or equal to 2", actual "1 validation error detected: Value at 'sinks' failed to satisfy constraint: Member must have length less than or equal to 2" (the arn/name values shown in the recording are that run's generated ids, not part of the requirement).

Cause 4 — fixture chime-sdk-media-pipelines-tag-operations-unknown-media-pipeline-arn-rejected step task#4, TagResource: status 400/400; $.message value_mismatch — expected "1 validation error detected: Value '[]' at 'tags' failed to satisfy constraint: Member must have length greater than or equal to 1", actual the same with "Value " and no value.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: POST /sdk-media-concatenation-pipelines with a ConcatenationSink whose S3BucketSinkConfiguration.Destination is not a usable bucket destination; compare $.Message against 'The specified bucket is not valid'.
3. Cause 2: POST /media-pipeline-kinesis-video-stream-pools with PoolName containing a character outside [0-9a-zA-Z._-] (e.g. a trailing '!'); compare the rendered pattern in $.message — it must end at '+' with no '$'.
4. Cause 3: POST /sdk-media-stream-pipelines with 3 Sinks; compare $.message — it must contain "Value '[MediaStreamSink(...), ...]' at 'sinks'".
5. Cause 4: POST /tags?operation=tag-resource with Tags: []; compare $.message — it must contain "Value '[]' at 'tags'".
6. All four steps return the correct status and error shape; only the message text diverges.
