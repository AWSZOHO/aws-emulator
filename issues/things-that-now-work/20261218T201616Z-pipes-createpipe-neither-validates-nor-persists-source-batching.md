Issue-Source: trace-sweep-divergence
Issue-Trace: create-pipe-dynamodb-stream-batch-size-bounds
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-pipe-dynamodb-stream-batch-size-bounds create-pipe-ecs-placement-strategy-field-length-bounds pipes-create-pipe-batch-depends-on-count-bound pipes-create-pipe-ecs-ephemeral-storage-limit pipes-create-pipe-ecs-task-definition-arn-length-bound pipes-ecs-target-capacity-provider-name-length-bound pipes-ecs-target-placement-expression-length-bound pipes-ecs-target-placement-strategy-count-bound
Issue-Shape-Id: com.amazonaws.pipes#Pipes
Issue-Key: pipes|CreatePipe|4xx->2xx|$.__type
Issue-Key: pipes|CreatePipe|4xx->2xx|$.fieldList
Issue-Key: pipes|CreatePipe|4xx->2xx|$.message
Issue-Key: pipes|CreatePipe|4xx->2xx|status
Issue-Key: pipes|DescribePipe|4xx->2xx|$.__type
Issue-Key: pipes|DescribePipe|4xx->2xx|$.message
Issue-Key: pipes|DescribePipe|4xx->2xx|status
Issue-Key: pipes|CreatePipe|2xx->4xx|$.Arn
Issue-Key: pipes|CreatePipe|2xx->4xx|$.CreationTime
Issue-Key: pipes|CreatePipe|2xx->4xx|$.CurrentState
Issue-Key: pipes|CreatePipe|2xx->4xx|$.DesiredState
Issue-Key: pipes|CreatePipe|2xx->4xx|$.LastModifiedTime
Issue-Key: pipes|CreatePipe|2xx->4xx|$.Name
Issue-Key: pipes|CreatePipe|2xx->4xx|status
Issue-Key: pipes|DescribePipe|2xx->2xx|$.SourceParameters.DynamoDBStreamParameters.MaximumBatchingWindowInSeconds
Issue-Key: pipes|DescribePipe|2xx->2xx|$.SourceParameters.SqsQueueParameters.BatchSize
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.pipes#Pipes
Issue-Commit: a86e571a9ea25d6399787c00390cb1b93ed40e62

# pipes: CreatePipe neither validates nor persists source batching parameters

> _Note: this issue was identified against the code base at commit `a86e571a9ea25d6399787c00390cb1b93ed40e62`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe

## Description
Five root causes around one shared fault: CreatePipe does not apply the service's cross-field rule on the source batching parameters, and does not store the batching parameters it was given — so a configuration AWS refuses is accepted, and a configuration AWS accepts comes back changed. All five must be closed before this issue is submitted.

Cause 1 of 5: the BatchSize / MaximumBatchingWindowInSeconds cross-field rule is not enforced.
AWS: Smithy PipeSourceDynamoDBStreamParameters.BatchSize targets LimitMax10000 (@range 1..10000) and MaximumBatchingWindowInSeconds targets MaximumBatchingWindowInSeconds (@range 0..300), so each member passes the model independently; the cross-field rule is recorded behavior only. A CreatePipe whose DynamoDB-stream source sets BatchSize above the default of 100 while leaving MaximumBatchingWindowInSeconds unset (or 0) is refused with HTTP 400 ValidationException carrying fieldList `[{"name": "MaximumBatchingWindowInSeconds", "message": "Value should be set to at least 1 when BatchSize is greater than the default 100 value."}]` and message as the compact envelope `{"ValidationErrorFields":[{"Name":"MaximumBatchingWindowInSeconds","Message":"Value should be set to at least 1 when BatchSize is greater than the default 100 value."}]}` — all fixed text (the 100 is the service's default batch size, not a request value).
Emulator: answers HTTP 200 and creates the pipe; no __type, no message, no fieldList.
Why: a client is told a batch configuration AWS would never run has been created, so its stream consumer is sized differently from anything AWS would allow and the misconfiguration is only discovered when nothing batches.
Fix: CreatePipe's source-parameter validation (the DynamoDB/Kinesis stream batching rule), with the refusal serialized through the ValidationException fieldList path.
Traces: create-pipe-dynamodb-stream-batch-size-bounds#task#9.

Cause 2 of 5: the refused pipe is left behind, so the follow-up DescribePipe finds it.
AWS: DescribePipe models NotFoundException (404). A CreatePipe refused as in Cause 1 creates nothing, so the immediately following DescribePipe for that name answers HTTP 404 NotFoundException with the message `Pipe <name> does not exist.` — fixed text `Pipe ` and ` does not exist.`, with <name> taken from the request.
Emulator: answers HTTP 200 and describes a pipe, because the refusal in Cause 1 never happened and the invalid pipe was committed to state.
Why: a client that checks whether a failed create left a partial resource behind is told the resource exists, and its cleanup/retry logic diverges from AWS.
Fix: CreatePipe's state write must stay behind the validation gate — a refused create must not commit. (Closing Cause 1 is necessary but the atomicity of the write is the thing to verify here.)
Traces: create-pipe-dynamodb-stream-batch-size-bounds#task#10.

Cause 3 of 5: the retry with a valid configuration is refused as a conflict.
AWS: CreatePipe models ConflictException (409) for a name already in use. After the refusal in Cause 1 the name is free, so re-creating it with a valid batching configuration answers HTTP 200 with Arn `arn:aws:pipes:<region>:<account>:pipe/<name>`, Name <name>, CurrentState `CREATING`, DesiredState `STOPPED`, and CreationTime/LastModifiedTime timestamps.
Emulator: answers HTTP 409 — the pipe the refused create wrongly committed now blocks the valid one.
Why: the standard refuse-then-correct-then-retry loop cannot complete: the corrected request is permanently blocked by a resource that should never have existed.
Fix: same component as Cause 2 — the CreatePipe handler's state commit; the name must not be reserved by a refused create.
Traces: create-pipe-dynamodb-stream-batch-size-bounds#task#11.

Cause 4 of 5: DescribePipe omits MaximumBatchingWindowInSeconds from the stored source parameters.
AWS: Smithy DescribePipe.SourceParameters targets PipeSourceParameters, whose DynamoDBStreamParameters.MaximumBatchingWindowInSeconds is part of the stored configuration. A pipe created with that member set is described with the member present and equal to the value supplied at create time.
Emulator: answers HTTP 200 but the member is absent from $.SourceParameters.DynamoDBStreamParameters.
Why: a client reading its own configuration back — to diff desired against actual, or to build an UpdatePipe body from the current state — sees the batching window as unset and either re-sends a default or drops the setting on the next update.
Fix: the pipes state model and the DescribePipe serializer for PipeSourceDynamoDBStreamParameters — the member must be stored at create time and emitted when set. Related to, but not covered by, the open issue 20261217T085433Z-pipes-updatepipe-stores-empty-values-instead-of-clearing.md, which is about UpdatePipe's merge/clear semantics rather than CreatePipe dropping this member.
Traces: create-pipe-dynamodb-stream-batch-size-bounds#task#12.

Cause 5 of 5: the SQS source BatchSize supplied at create time is replaced by a default.
AWS: Smithy PipeSourceSqsQueueParameters.BatchSize targets LimitMax10000 (@range 1..10000) and is the stored configuration member. A pipe created with SqsQueueParameters.BatchSize set is described with exactly that value; no default is substituted for an explicitly supplied member.
Emulator: DescribePipe reports $.SourceParameters.SqsQueueParameters.BatchSize as the service default 10 for a pipe created with BatchSize 1 — the supplied value is discarded and the default written in its place.
Why: the pipe runs with a batch size the client never asked for, and a read-modify-write of the configuration silently widens the batch on every round trip.
Fix: CreatePipe's source-parameter handling for SqsQueueParameters — the default must only fill an ABSENT member, never overwrite a supplied one.
Traces: create-pipe-ecs-placement-strategy-field-length-bounds#task#10, plus pipes-create-pipe-batch-depends-on-count-bound#task#5, pipes-create-pipe-ecs-ephemeral-storage-limit#task#9, pipes-create-pipe-ecs-task-definition-arn-length-bound#task#6, pipes-ecs-target-capacity-provider-name-length-bound#task#11, pipes-ecs-target-placement-expression-length-bound#task#7, pipes-ecs-target-placement-strategy-count-bound#task#11 in the same cluster.

## Evidence
Cause 1 — CreatePipe, DynamoDB-stream source with BatchSize above 100 and no batching window: expected HTTP 400, $.__type 'ValidationException', $.fieldList [{'name': 'MaximumBatchingWindowInSeconds', 'message': 'Value should be set to at least 1 when BatchSize is greater than the default 100 value.'}] and $.message '{"ValidationErrorFields":[{"Name":"MaximumBatchingWindowInSeconds","Message":"Value should be set to at least 1 when BatchSize is greater than the default 100 value."}]}'; got HTTP 200 with none of those members.
Cause 2 — the following DescribePipe: expected HTTP 404, $.__type 'NotFoundException', $.message 'Pipe <name> does not exist.'; got HTTP 200.
Cause 3 — the corrected CreatePipe retry: expected HTTP 200 with Arn 'arn:aws:pipes:<region>:<account>:pipe/<name>', Name <name>, CurrentState 'CREATING', DesiredState 'STOPPED' and both timestamps; got HTTP 409 with none of those members.
Cause 4 — DescribePipe on the created pipe: expected $.SourceParameters.DynamoDBStreamParameters.MaximumBatchingWindowInSeconds == the value supplied at create (1 in the recording); got the member missing.
Cause 5 — DescribePipe on an SQS-sourced pipe created with BatchSize 1: expected $.SourceParameters.SqsQueueParameters.BatchSize == 1; got 10, the service default. Reproduced across 7 fixture steps.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Cause 1: CreatePipe with SourceParameters.DynamoDBStreamParameters {StartingPosition:'LATEST', BatchSize: >100} and no MaximumBatchingWindowInSeconds; expect 400 ValidationException with the fieldList above.
3. Cause 2: immediately DescribePipe that name; expect 404 NotFoundException 'Pipe <name> does not exist.'.
4. Cause 3: CreatePipe the same name again with MaximumBatchingWindowInSeconds set to 1; expect 200 CurrentState CREATING, not 409.
5. Cause 4: DescribePipe that pipe and check SourceParameters.DynamoDBStreamParameters.MaximumBatchingWindowInSeconds is present and equals 1.
6. Cause 5: CreatePipe with SourceParameters.SqsQueueParameters.BatchSize=1, then DescribePipe and check the value is still 1.
7. Re-replay fixture create-pipe-dynamodb-stream-batch-size-bounds step task#9 plus every fixture#step in trace_ids.
