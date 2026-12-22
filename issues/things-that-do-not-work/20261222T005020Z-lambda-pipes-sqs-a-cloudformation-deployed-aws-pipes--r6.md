Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive
Issue-Key: lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive|run#11|Timeout|resp = sqs.receive_message(QueueUrl=result_url, MaxNumberOfMessages=10, WaitTimeSeconds=5)
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.pipes#Pipes com.amazonaws.sqs#AmazonSQS
Issue-Commit: 7f660e72ecd6a021ac1de2e01364182c56e5aa98

# lambda__pipes__sqs: a CloudFormation-deployed AWS::Pipes::Pipe with template-declared FilterCriteria still relays nothing to its Lambda target

> _Note: this issue was identified against the code base at commit `7f660e72ecd6a021ac1de2e01364182c56e5aa98`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe

## Description
One net-new root cause (Cause 1 of 1) in the EventBridge Pipes data plane as reached through CloudFormation.

Cause 1 of 1: a pipe declared in a CloudFormation template with SourceParameters.FilterCriteria and a Lambda target moves no records at all — the matching SQS message never reaches the target, so the check reaches no verdict. Failing check id: lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive.

AWS: Smithy (services/service-com-amazonaws-pipes-pipes/smithy-model/com-amazonaws-pipes-pipes.json): CreatePipe takes PipeSourceParameters.FilterCriteria -> FilterCriteria{Filters: FilterList @length(min 0, max 5)} of Filter{Pattern: EventPattern @length(min 0, max 4096), @sensitive}, and PipeSourceSqsQueueParameters{BatchSize @range(1..10000), MaximumBatchingWindowInSeconds @range(0..300)}; TargetParameters.LambdaFunctionParameters carries InvocationType. The model says nothing about delivery itself, so for the data-plane behaviour this is recorded behavior only: a stack containing AWS::SQS::Queue (source and result), an AWS::Lambda::Function that forwards each record's `body` to the result queue, an AWS::IAM::Role for Pipes scoped to sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes on the source plus lambda:InvokeFunction on the function, and an AWS::Pipes::Pipe with SourceParameters={'SqsQueueParameters':{'BatchSize':1},'FilterCriteria':{'Filters':[{'Pattern':'{"body":{"type":["keep"]}}'}]}} reaches CREATE_COMPLETE and then relays only the message whose body matches the pattern to the Lambda target, deleting the non-matching message from the source queue without invoking the target. Both the create and the SQS sends succeed (HTTP 200, no error code) in the recording; the divergence is purely that nothing is ever delivered.

Emulator: the stack reaches CREATE_COMPLETE and both sqs:SendMessage calls are accepted, but no body ever appears on the result queue. The replay ends as `Error: Check timed out after 60.0s` while still inside `resp = sqs.receive_message(QueueUrl=result_url, MaxNumberOfMessages=10, WaitTimeSeconds=5)`, so neither `assert marker_keep in seen_markers` ('matching message was never delivered to the target') nor `assert marker_drop not in seen_markers` is ever evaluated. No error code, no StateReason and no log record explains the silence anywhere in the surface.

Why: a client that deploys a filtered SQS -> Pipe -> Lambda chain by CloudFormation gets a stack that reports success and a pipe that reports a healthy state while moving zero records. Nothing is refused, so the client has no signal at all: messages pile up on (or vanish from) the source queue and the target is never invoked. Filter correctness is equally unobservable — a pipe that delivers nothing passes no positive leg, so a wrong FilterCriteria implementation cannot be distinguished from a dead poller.

Fix: the pipe poller/delivery path in the Pipes service for a pipe created through the CloudFormation AWS::Pipes::Pipe resource, and its FilterCriteria evaluation against the SQS record envelope (the `body` member of the relayed record), together with the SQS source consumption/delete behaviour for non-matching records.

Related already-filed work, named rather than relied on: the resolved issue 20261220T104110Z-lambda-pipes-sqs-createpipe-s-wrong-target-parameter.md carried this same check's replay key for its Cause 2 and is marked fixed, yet the check still reaches no verdict, so the delivery gap it described is not closed. The open issues 20261212T034911Z-lambda-pipes-sqs-the-under-permissioned-pipe-negative--r2.md (the stack's positive-control pipe delivers nothing) and 20261217T153253Z-pipes-sqs-a-pipe-created-with-sourceparameters-filtercriteria.md (an API-created filtered pipe never relays to an SQS target) describe neighbouring symptoms but neither carries this check's replay key, so neither covers it.

Caveat recorded honestly: this check's collection loop is a fixed 90-second window that does not break early, so it exceeds the 60-second replay budget on its own. The timeout therefore proves only that the verdict is never reached, not by itself where the gap is; the divergence to fix is the absence of any delivery to the result queue, which should be observable well inside the budget once the poller relays.

## Evidence
Check: lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive [mismatch]

Expected (AWS, recorded): after CREATE_COMPLETE, sending {"type":"drop","marker":<drop-marker>} and {"type":"keep","marker":<keep-marker>} to the stack's SourceQueue results in the keep body being forwarded by the Lambda target onto the stack's ResultQueue, and the drop body never appearing there. (The two marker strings are per-run values generated by ctx.unique_name, not part of the requirement.)

Actual (emulator): nothing is ever received from ResultQueue.
  Error: Check timed out after 60.0s
  (killed inside: resp = sqs.receive_message(QueueUrl=result_url, MaxNumberOfMessages=10, WaitTimeSeconds=5))
Neither assertion in the check body was reached:
  assert marker_keep in seen_markers, "matching message was never delivered to the target"
  assert marker_drop not in seen_markers, "non-matching message leaked past FilterCriteria"

No divergence in status code or error code: cloudformation:CreateStack, describe_stacks (CREATE_COMPLETE) and both sqs:SendMessage calls all succeed. The divergence is the absence of the relayed record.

## Steps to Reproduce
1. cloudformation:CreateStack with a template containing:
   - AWS::SQS::Queue "SourceQueue" and AWS::SQS::Queue "ResultQueue";
   - AWS::IAM::Role "LambdaExecRole" trusting lambda.amazonaws.com, allowing sqs:SendMessage on ResultQueue and logs:CreateLogGroup/CreateLogStream/PutLogEvents on *;
   - AWS::Lambda::Function "ForwarderFunction" (Runtime python3.12, Handler index.handler, Timeout 30, inline ZipFile) that sends each record's `body` to the queue named by env RESULT_QUEUE_URL;
   - AWS::IAM::Role "PipeRole" trusting pipes.amazonaws.com, allowing sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes on SourceQueue and lambda:InvokeFunction on ForwarderFunction;
   - AWS::Pipes::Pipe with RoleArn=PipeRole, Source=SourceQueue.Arn, SourceParameters={'SqsQueueParameters':{'BatchSize':1},'FilterCriteria':{'Filters':[{'Pattern':'{"body": {"type": ["keep"]}}'}]}}, Target=ForwarderFunction.Arn, TargetParameters={'LambdaFunctionParameters':{'InvocationType':'REQUEST_RESPONSE'}};
   - Outputs SourceQueueUrl and ResultQueueUrl.
   Capabilities: CAPABILITY_IAM, CAPABILITY_NAMED_IAM.
2. Poll describe_stacks until CREATE_COMPLETE and read the two output URLs.
3. sqs:SendMessage to SourceQueueUrl with body {"type":"drop","marker":"<drop>"} and then {"type":"keep","marker":"<keep>"}.
4. Repeatedly sqs:ReceiveMessage on ResultQueueUrl (MaxNumberOfMessages=10, WaitTimeSeconds=5).
   Expected: the "keep" body arrives; the "drop" body never does.
   Actual: nothing arrives at all; the poll runs until the check is killed at its budget.
