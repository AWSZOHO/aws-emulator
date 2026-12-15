Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive
Issue-Key: lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive|run#11|Timeout|resp = sqs.receive_message(QueueUrl=result_url, MaxNumberOfMessages=10, WaitTimeSeconds=5)
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.pipes#Pipes com.amazonaws.sqs#AmazonSQS
Issue-Commit: 945950c7188f571231d1aca18016b65c3f061a00

# lambda__pipes__sqs: a CloudFormation-deployed AWS::Pipes::Pipe with template-declared FilterCriteria still delivers nothing to its Lambda target (1 cause)

> _Note: this issue was identified against the code base at commit `945950c7188f571231d1aca18016b65c3f061a00`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe

## Description
This issue has 1 cause; it must be closed before submitting.

Cause 1 of 1: a CloudFormation stack that wires SQS source queue -> AWS::Pipes::Pipe (SourceParameters.FilterCriteria declared in the template) -> AWS::Lambda::Function -> SQS result queue reaches no delivery at all. The matching source message never produces a Lambda invocation, so the filter differential the check grades (the matching body delivered, the non-matching body dropped) never reaches a verdict. Failing check: lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive.

AWS: Smithy (services/service-com-amazonaws-pipes-pipes/smithy-model/com-amazonaws-pipes-pipes.json) — com.amazonaws.pipes#CreatePipe, POST /v1/pipes/{Name}, 200, required Name (PipeName @length 1..64, pattern ^[\.\-_A-Za-z0-9]+$), Source (ArnOrUrl), Target (Arn) and RoleArn, plus optional SourceParameters -> PipeSourceParameters carrying FilterCriteria (Filters: FilterList, each Filter.Pattern an event pattern) and SqsQueueParameters (BatchSize); DescribePipe (GET /v1/pipes/{Name}, 200) reports CurrentState from PipeState and echoes SourceParameters. CloudFormation's AWS::Pipes::Pipe maps onto exactly those members (Source/SourceParameters are cfnMutability create-and-read), and a stack reaches CREATE_COMPLETE only once the pipe has stabilized into its DesiredState. The data plane itself is recorded behavior only (the model covers the control plane): a RUNNING pipe polls its SQS source with no client action; a record whose body spells a JSON document is matched against the pattern AS that document — which is exactly what a template pattern like {"body":{"type":["keep"]}} is written for; the admitted batch is handed to a Lambda target as ONE Invoke whose payload is the JSON array of SQS record envelopes (the function sees them as the array or under event['Records'], each with the source body verbatim under `body`); a record the filter drops is still consumed from the source queue and reaches neither enrichment nor target.

Emulator: the check never completes. Replay reports `[mismatch] lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive / Error: Check timed out after 60.0s`, with no frame captured. Nothing the forwarder function would have written ever appears on the result queue, so the seen-marker set stays empty: assertion "matching message was never delivered to the target" never gets a value and "non-matching message leaked past FilterCriteria" is vacuous. No error code and no non-2xx is produced anywhere — the control plane answers in this run (CloudFormation CreateStack/DescribeStacks, IAM, Lambda and SQS all serve; lambda__pipes__sqs passed 38/41, pipes 93/96) — so the divergence is the absent delivery, not a refusal.

Why: this is the ordinary IaC shape of an event pipeline — a queue, a filtered pipe, a function. A client deploying it gets CREATE_COMPLETE and a pipe reported RUNNING with the template's FilterCriteria echoed back, and then observes zero events forever. The silence is symmetric: an over-matching filter and a filter that drops everything look identical (empty result queue), so a filtered SQS -> Lambda pipeline cannot be validated against this emulator, and a suite grading "the non-matching message did not arrive" passes vacuously.

Fix: the pipes data plane and the hand-off that starts a poller for a pipe created by the AWS::Pipes::Pipe resource provider — the per-pipe poller, the SQS-source batch collection, the filter stage that must admit a record whose JSON body matches a structured `body` clause, and the one-Invoke-per-batch Lambda delivery (file and line citations under Traces/Evidence), plus the CreatePipe handler's poller hand-off, so a stack-created pipe polls, filters and delivers exactly as an API-created one does.

Related history, named because a reader will find it and because neither covers this check as filed: resolved issue 20261207T233744Z-lambda-pipes-sqs-a-cloudformation-deployed-aws-pipes--r5.md carries this same check id and was closed SERVED/NOT-REPRODUCIBLE, its resolution recording two router tests in which the template's keep-marked body did arrive and the drop-marked one did not; that resolution also records that no handler changed and asks a later reader to drive the sequence by hand before re-filing. Open issues 20261214T024310Z-pipes-sqs-a-running-pipe-whose-createpipe-filtercriteria.md (the direct-API form of the same filtered pipe, SQS target) and 20261103T175414Z-pipes-updatepipe-re-installing-filtercriteria-on-a-running.md (FilterCriteria installed by UpdatePipe) are the neighbouring causes; the two other lambda__pipes__sqs failures in this run are OWNED by open issues and are not part of this issue.

Caveat recorded for the fixer, not a requirement: this check runs a CloudFormation deploy with a 420 s budget and then an UNCONDITIONAL 90 s collection window, so the 60.0 s harness cap is reached inside the check's own waiting whatever the emulator does. Confirm by hand, or with the cap raised, whether the matching message is delivered at all before concluding; if it is, the only remaining divergence is latency, not non-delivery.

Traces: lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive.

## Evidence
Behavioral suite (simparity-behavioral-aws-v1): Total 182/189 passed (96.3%); Mismatched 7, Errored 0, Skipped 0, Unloadable 0. No bootstrap signal — the emulator was serving (lambda__pipes__sqs 38/41, pipes 93/96, pipes__sqs 14/15). Six of the seven failures are OWNED by open issues; this is the one surviving failure.

Failing check:
  [mismatch] lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive
  Error: Check timed out after 60.0s   (no frame reported)

Expected (the shape is the requirement; stack/queue/function names, markers and timestamps are per-run values):
  1. CreateStack (Capabilities CAPABILITY_IAM/CAPABILITY_NAMED_IAM) of a template holding SourceQueue and ResultQueue (AWS::SQS::Queue), a Lambda execution role allowing sqs:SendMessage on ResultQueue plus logs:CreateLogGroup/CreateLogStream/PutLogEvents, ForwarderFunction (AWS::Lambda::Function, Runtime python3.12, Handler index.handler, Code.ZipFile, Environment.Variables.RESULT_QUEUE_URL = Ref ResultQueue), a pipe role trusting pipes.amazonaws.com with sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes on SourceQueue and lambda:InvokeFunction on the function, and a Pipe (AWS::Pipes::Pipe) with SourceParameters {SqsQueueParameters:{BatchSize:1}, FilterCriteria:{Filters:[{Pattern:"{\"body\":{\"type\":[\"keep\"]}}"}]}} and TargetParameters.LambdaFunctionParameters.InvocationType REQUEST_RESPONSE -> StackStatus CREATE_COMPLETE with Outputs SourceQueueUrl and ResultQueueUrl.
  2. SendMessage to SourceQueueUrl of a non-matching body {"type":"drop","marker":"<drop-marker>"} and a matching body {"type":"keep","marker":"<keep-marker>"}.
  3. The matching record is admitted, the pipe Invokes the Lambda target with the SQS record envelope(s), the handler forwards each record's `body` to the result queue, and <keep-marker> appears on ResultQueueUrl.
  4. Over the same window <drop-marker> never appears on ResultQueueUrl, and the source queue drains (the dropped record is consumed).

Actual: the result queue yields nothing over the whole run. The check is killed at the 60.0 s cap with an empty seen-marker set, so assertion 3 never gets a value and assertion 4 is vacuous; the source queue is never observed to drain. No modeled error is returned and no non-2xx status is produced — the stack provisions and the pipe is accepted — so the divergence is entirely the absent delivery.

Code corroboration (hypothesis; the replay reached no assertion): services/service-com-amazonaws-pipes-pipes/src/state/data_plane.rs — `poll_pipe` (~line 496) is the per-pipe poller that must be running at all for a stack-created pipe, `admitted` (~line 2879) with `FilterView::admits` (~line 2979) and `format_fits` (~line 2991, via event_pattern::reads_as ~line 2999) is the filter stage that decides whether a structured `body` clause fits a JSON SQS body before any value is compared, and `deliver_batch` (~line 3394) is the Lambda invocation path that must receive the admitted batch as one payload; the CreatePipe handler's poller hand-off lives under services/service-com-amazonaws-pipes-pipes/src/ops/.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite (run_behavioral_suite). Observe lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive failing with "Check timed out after 60.0s".
2. By hand, or with the harness cap raised above the check's own 420 s deploy budget and unconditional 90 s collection window: CreateStack with Capabilities CAPABILITY_IAM/CAPABILITY_NAMED_IAM for a template containing SourceQueue and ResultQueue (AWS::SQS::Queue), a Lambda execution role allowing sqs:SendMessage on ResultQueue plus logs:*, a python3.12 ForwarderFunction whose handler sends each record's `body` to RESULT_QUEUE_URL, a pipe role trusting pipes.amazonaws.com with sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes on SourceQueue and lambda:InvokeFunction on the function, and an AWS::Pipes::Pipe wiring SourceQueue -> the function with SourceParameters.SqsQueueParameters.BatchSize 1 and SourceParameters.FilterCriteria Pattern {"body":{"type":["keep"]}}.
3. Poll DescribeStacks until StackStatus is CREATE_COMPLETE and read Outputs SourceQueueUrl/ResultQueueUrl. Confirm DescribePipe on the created pipe reports CurrentState == "RUNNING" and echoes the template's FilterCriteria.
4. SendMessage {"type":"drop","marker":"<drop>"} and then {"type":"keep","marker":"<keep>"} to SourceQueueUrl.
5. Long-poll ResultQueueUrl with ReceiveMessage(MaxNumberOfMessages=10, WaitTimeSeconds=5), deleting what you read. The keep-marker MUST appear (the matching record was admitted and the Lambda target invoked). If nothing ever arrives, the deployed pipe delivers nothing — that is the defect.
6. Keep collecting over the same window: the drop-marker must never appear, and the source queue must drain to ApproximateNumberOfMessages "0" (the dropped record is consumed).
7. Re-replay lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive to confirm the fix.
