Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pipes__sqs.pipe-filter-criteria-non-matching-not-delivered
Issue-Key: pipes__sqs.pipe-filter-criteria-non-matching-not-delivered|_collect#31|Timeout|resp = sqs.receive_message(
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.pipes#Pipes com.amazonaws.sqs#AmazonSQS
Issue-Commit: 55070da431af7da68e025b65f32086531755f461

# pipes__sqs: a RUNNING pipe whose CreatePipe FilterCriteria carries a structured `body` clause delivers nothing to its SQS target, so the filter negative never reaches a verdict

> _Note: this issue was identified against the code base at commit `55070da431af7da68e025b65f32086531755f461`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe

## Description
This issue has 1 cause; it must be closed before submitting.

Cause 1 of 1: an EventBridge Pipes pipe created directly through the API with an SQS source, an SQS target and SourceParameters.FilterCriteria whose single pattern is a structured clause on the record's `body` member admits NOTHING — the matching positive-control record never appears on the target queue — so the check's suppression negative (the non-matching record must never reach the target) and its envelope assertions are never evaluated. Failing check: pipes__sqs.pipe-filter-criteria-non-matching-not-delivered.

AWS: Smithy (services/service-com-amazonaws-pipes-pipes/smithy-model/com-amazonaws-pipes-pipes.json) — com.amazonaws.pipes#CreatePipe (POST /v1/pipes/{Name}, 200) takes required Name/Source/Target/RoleArn plus optional SourceParameters -> PipeSourceParameters carrying FilterCriteria (Filters: FilterList, @length 0..5, each Filter.Pattern a string holding an event pattern) and SqsQueueParameters (BatchSize); DescribePipe reports CurrentState from PipeState and reaches RUNNING for DesiredState RUNNING. The data plane itself is recorded behavior only (the model covers only the control plane): a RUNNING pipe polls its SQS source with no client action; a record whose body spells a JSON document is matched against the pattern AS that document, which is exactly what a pattern like {"body":{"kind":["wanted"]}} is written for; an admitted record is handed to the target wrapped in the SQS record envelope (keys attributes, awsRegion, body, eventSource, eventSourceARN, md5OfBody, md5OfMessageAttributes, messageAttributes, messageId, receiptHandle) with the source body verbatim as a string under `body`, eventSource "aws:sqs", eventSourceARN naming the SOURCE queue, the SOURCE message's messageId and md5OfBody, lowercase-keyed messageAttributes (dataType/stringValue), and attributes holding exactly ApproximateFirstReceiveTimestamp/ApproximateReceiveCount/SenderId/SentTimestamp; a record the filter drops is still consumed (deleted) from the source queue and reaches neither enrichment nor target.

Emulator: the check never completes. Replay reports `[mismatch] pipes__sqs.pipe-filter-criteria-non-matching-not-delivered / Error: Check timed out after 60.0s`, with no frame captured. CreatePipe is accepted and DescribePipe is polled for CurrentState==RUNNING, then two SendMessage calls put a non-matching body ({"kind":"unwanted",...}) and a matching body ({"kind":"wanted",...}) on the source queue; the target queue then yields nothing at all, so the positive-control assertion ("the matching record must reach the pipe target -- a pipe that never delivers at all would make the suppression assertion vacuous") never gets a value and every envelope assertion after it is unreached. The control plane answers in this run (pipes 93/96, pipes__sqs 14/15, SQS and IAM serve), so the divergence is the absent delivery, not a refusal: no error code and no non-2xx is produced anywhere.

Why: a client gets a pipe that CreatePipe accepted and DescribePipe reports as RUNNING with its FilterCriteria echoed back, and then observes zero events forever. The failure is silent in both directions: a filter that over-matches and a filter that drops everything look identical (empty target queue), so the emulator cannot be used to validate a filtered SQS->SQS pipeline, and a suite that grades "the non-matching record did not arrive" passes vacuously against an emulator that delivers nothing. The source queue also never drains, so the "filtered-out record was consumed" guarantee is lost with it.

Hypothesis (the replay reached no assertion, so this is not confirmed by it): the filter stage drops the matching record because the pattern's structured `body` clause is judged not to fit the payload's format — services/service-com-amazonaws-pipes-pipes/src/state/data_plane.rs `admitted` (~line 2879) filtering through `FilterView::admits` (~line 2979) whose `format_fits` (~line 2991) gates a document-form clause via `event_pattern::reads_as` before any value is compared. A pipe whose poller never starts, or one that never leaves its initial state despite reporting RUNNING, would show the same outward signature.

Fix: the pipes data plane's SQS-source poll/filter/deliver path — services/service-com-amazonaws-pipes-pipes/src/state/data_plane.rs (`poll_pipe` for the per-pipe poller, the batch collection for the SQS source receive, `admitted`/`FilterView::admits`/`FilterView::format_fits` for the filter stage that must admit a record whose JSON body matches a structured `body` clause, and the SQS-target delivery that must emit the full record envelope) together with the CreatePipe handler's poller hand-off in services/service-com-amazonaws-pipes-pipes/src/ops/, so a filtered SQS->SQS pipe admits the matching record, delivers it as the envelope, and consumes the dropped one.

Related open issues, named because a reader will find them and because neither covers this check: 20261207T233744Z-lambda-pipes-sqs-a-cloudformation-deployed-aws-pipes--r5.md is the CloudFormation-deployed form of a filtered pipe (service lambda__pipes__sqs, Lambda target) and explicitly hypothesises that this direct-API form fails too; 20261103T175414Z-pipes-updatepipe-re-installing-filtercriteria-on-a-running.md is about FilterCriteria installed by UpdatePipe on an already-running pipe, not FilterCriteria supplied at CreatePipe.

Caveat recorded for the fixer, not a requirement: this check waits up to 240 s for CurrentState RUNNING, up to 240 s for the control record and then an unconditional 45 s collection window plus a 180 s source-drain poll, so the 60.0 s harness cap is reached inside the check's own waiting; confirm by hand, or with the cap raised, whether the matching record is ever delivered.

Traces: pipes__sqs.pipe-filter-criteria-non-matching-not-delivered.

## Evidence
Behavioral suite (simparity-behavioral-aws-v1): Total 182/189 passed (96.3%); Mismatched 7, Errored 0, Skipped 0, Unloadable 0. No bootstrap signal — the emulator was serving (pipes 93/96, pipes__sqs 14/15). Six of the seven failures are OWNED by open issues; this is the one surviving failure.

Failing check:
  [mismatch] pipes__sqs.pipe-filter-criteria-non-matching-not-delivered
  Error: Check timed out after 60.0s   (no frame reported)

Expected (the shape is the requirement; queue names, pipe names, message ids, MD5s, markers and timestamps are per-run values):
  1. CreateQueue src (VisibilityTimeout 60) and dst; create a role trusting pipes.amazonaws.com with sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes on src and sqs:SendMessage on dst.
  2. CreatePipe(Name=<pipe>, RoleArn=<role>, Source=<src arn>, Target=<dst arn>, SourceParameters={FilterCriteria:{Filters:[{Pattern:"{\"body\":{\"kind\":[\"wanted\"]}}"}]}, SqsQueueParameters:{BatchSize:10}}) -> 200; DescribePipe reaches CurrentState "RUNNING".
  3. SendMessage to src of a non-matching body {"kind":"unwanted","marker":"suppressed"} and a matching body {"kind":"wanted","marker":"control"}, each with MessageAttributes {probe: String}.
  4. The matching record arrives on dst as the SQS record envelope: keys exactly {attributes, awsRegion, body, eventSource, eventSourceARN, md5OfBody, md5OfMessageAttributes, messageAttributes, messageId, receiptHandle}; body == the source body verbatim as a string; messageId == the SOURCE SendMessage's MessageId; md5OfBody == that SendMessage's MD5OfMessageBody; md5OfMessageAttributes == its MD5OfMessageAttributes; eventSource == "aws:sqs"; eventSourceARN == the SOURCE queue arn; awsRegion == the request region; messageAttributes.probe.dataType == "String" and .stringValue == the sent value (lowercase keys); attributes == exactly {ApproximateFirstReceiveTimestamp, ApproximateReceiveCount, SenderId, SentTimestamp} with ApproximateReceiveCount the string "1"; the target message itself carries no MessageAttributes of its own.
  5. The non-matching record never appears on dst in any shape (neither its payload nor its messageId), and src drains to ApproximateNumberOfMessages "0" with ApproximateNumberOfMessagesNotVisible "0" (the dropped record is consumed).

Actual: dst yields nothing over the whole run. The check is killed at the 60.0 s cap before the positive control arrives, so assertion 4 never gets a value and assertion 5 is vacuous; src is never observed to drain. No modeled error is returned and no non-2xx status is produced — CreatePipe and DescribePipe both succeed and the pipe reports RUNNING — so the divergence is entirely the absent delivery.

Code corroboration (hypothesis only, the replay reached no assertion): services/service-com-amazonaws-pipes-pipes/src/state/data_plane.rs — `admitted` at line 2879 filters the polled batch through `FilterView::admits` (line 2979), which calls `format_fits` (line 2991) FIRST, so a pattern whose `body` clause is read as the wrong ClauseForm (`event_pattern::reads_as`, line 2999) drops the record before any value is compared; `poll_pipe` (~line 496) is the per-pipe poller that must be running at all.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite (run_behavioral_suite). Observe pipes__sqs.pipe-filter-criteria-non-matching-not-delivered failing with "Check timed out after 60.0s".
2. By hand (or with the harness cap raised above the check's own 240 s/240 s/45 s/180 s waits): CreateQueue a source queue with Attributes VisibilityTimeout=60 and a target queue; read both QueueArn values with GetQueueAttributes.
3. CreateRole with a trust policy for pipes.amazonaws.com and an inline policy allowing sqs:ReceiveMessage/sqs:DeleteMessage/sqs:GetQueueAttributes on the source arn and sqs:SendMessage on the target arn.
4. CreatePipe(Name=<pipe>, RoleArn=<role arn>, Source=<source arn>, Target=<target arn>, SourceParameters={"FilterCriteria":{"Filters":[{"Pattern":"{\"body\":{\"kind\":[\"wanted\"]}}"}]},"SqsQueueParameters":{"BatchSize":10}}). Poll DescribePipe until CurrentState == "RUNNING".
5. SendMessage to the source queue: body {"kind":"unwanted","marker":"suppressed"} with MessageAttributes {probe: {DataType: String, StringValue: attr-bad}}, then body {"kind":"wanted","marker":"control"} with MessageAttributes {probe: {DataType: String, StringValue: attr-good}}. Keep both SendMessage responses (MessageId, MD5OfMessageBody, MD5OfMessageAttributes).
6. Long-poll the target queue with ReceiveMessage(MaxNumberOfMessages=10, WaitTimeSeconds=5, MessageAttributeNames=["All"]). The matching record MUST arrive — if nothing ever arrives, the filtered pipe delivers nothing and this is the defect.
7. When it arrives, assert the envelope shape and identity listed in Evidence step 4 (key set, verbatim body string, source messageId/md5OfBody/md5OfMessageAttributes, eventSource aws:sqs, eventSourceARN = SOURCE queue, lowercase messageAttributes keys, the four system attributes with ApproximateReceiveCount "1", and no MessageAttributes on the target message itself).
8. Keep collecting over the same window: the suppressed body and the suppressed record's MessageId must never appear at the target, and GetQueueAttributes on the source must reach ApproximateNumberOfMessages "0" and ApproximateNumberOfMessagesNotVisible "0".
9. Re-replay pipes__sqs.pipe-filter-criteria-non-matching-not-delivered to confirm the fix.
