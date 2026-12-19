Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers
Issue-Key: scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers|_receive_body#20|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.scheduler#AWSChronosService
Issue-Trace-Services: com.amazonaws.scheduler#AWSChronosService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 30761eab92fabab3e307731e777817cda2f3d588

# scheduler__sqs: an accepted one-time at() schedule with a plain SQS queue target still never delivers its Input to the queue

> _Note: this issue was identified against the code base at commit `30761eab92fabab3e307731e777817cda2f3d588`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
ONE net-new root cause, grounded in the single failing behavioral check of this replay that is neither blocked by an unimplemented scaffold stub nor owned by an open issue.

Cause 1 of 1: a one-time `at(...)` schedule whose Target names a standard SQS queue ARN plus an execution role is accepted and reads back correctly, but the occurrence never performs the SendMessage, so the queue stays empty.
Failing check id: scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers.

AWS: Smithy (services/service-com-amazonaws-scheduler-awschronosservice, com.amazonaws.scheduler#AWSChronosService) models CreateSchedule as POST /schedules/{Name} -> HTTP 200 with required ScheduleArn (@length 1-1224, @pattern ^arn:aws[a-z-]*:scheduler:[a-z0-9\-]+:\d{12}:schedule\/[0-9a-zA-Z-_.]+\/[0-9a-zA-Z-_.]+$); required input members Name (@length 1-64, @pattern ^[0-9a-zA-Z-_.]+$), ScheduleExpression (@length 1-256), Target and FlexibleTimeWindow; modelled errors ValidationException(400), ConflictException(409), ResourceNotFoundException(404), ServiceQuotaExceededException(402), ThrottlingException(429), InternalServerException(500). The model describes no invocation behavior, so delivery is recorded behavior only: a schedule created with ScheduleExpression `at(<yyyy-MM-ddTHH:mm:ss>)`, ScheduleExpressionTimezone `UTC`, FlexibleTimeWindow {Mode: OFF} and a Target carrying the standard queue's ARN plus a RoleArn granting sqs:SendMessage on exactly that queue fires once and the target queue receives at least one message whose Body is exactly the schedule's Target.Input (delivery is at-least-once, so repeats of that same Input are allowed and nothing else is).

Emulator: the create path is correct — CreateSchedule returns 200 with ScheduleArn arn:aws:scheduler:<region>:<account>:schedule/default/<name>, GetSchedule reads Target.Arn back as the queue ARN, the negative twin (a Target carrying RoleArn but no Arn) is refused with ValidationException "1 validation error detected: Value null at 'target.arn' failed to satisfy constraint: Member must not be null" and creates nothing, and DeleteSchedule/GetSchedule answer ResourceNotFoundException "Schedule <name> does not exist." — all of those assertions pass. What fails is the occurrence: polling the target queue with ReceiveMessage(MaxNumberOfMessages=10, WaitTimeSeconds=10) over the whole observation window yields NOTHING — `the scheduled message '<input>' never reached the queue in 30s; bodies seen []`. Not a wrong body, not a late body: an empty queue.

Why: a client relying on AWS's behavior creates a schedule, gets a 200 and a well-formed ScheduleArn, reads the target back intact, and then waits forever for a message that never arrives; nothing on the API surface reports the failure, so a scheduled-job pipeline silently stalls and every positive control that proves a schedule fired via an SQS target becomes unobservable.

Fix: the Scheduler occurrence/invocation path — the component that opens a schedule's series, notices a due one-time occurrence and performs the target call for a standard SQS queue target (assume Target.RoleArn, SendMessage of Target.Input to Target.Arn). Not the CreateSchedule handler's validation, which is already correct for this request, and not the create/read/delete state, which already round-trips.

Related issues, none of which covers this check: the open issue 20261216T220230Z-scheduler-sqs-6-causes-a-5-field-cron.md carries sibling non-delivery causes under its OWN replay keys (Cause 2, a FIFO target with SqsParameters.MessageGroupId; Cause 4, a standard-queue target) and this check's key is not among its Issue-Trace-Ids, so the same invocation path is likely shared. The resolved issue 20261218T095935Z-scheduler-sqs-a-one-time-at-schedule-with.md carries exactly this check id and replay key and its Resolution claims the hole in src/state/invocation.rs (Invocations::take_due opening a schedule's series at the instant of the first reading rather than at the write) was closed; the check still fails with `bodies seen []` on this checkout, so either that fix did not land here or it does not cover this form. A resolved issue does not cover a live failure, so it is filed again here rather than re-opened; the earlier resolved issues 20261213T035511Z-scheduler-sqs-a-one-time-schedule-with-a.md and 20261209T100820Z-scheduler-sqs-a-one-time-schedule-re-created.md described the same non-delivery.

Note on the observation window, so the fixer does not chase a phantom: the check's receive budget is max(30, min(240, ctx.time_left()-60)) seconds and the fire instant is now+70s, so in a time-pressed run the budget collapses to its 30s floor. The REQUIREMENT remains that the Input reaches the queue at (never before) the named instant; a delivery made before the instant the caller asked for is itself a defect (see the resolved 20261111T110051Z-cloudformation-scheduler-sqs-a-one-time-eventbridge-scheduler.md). Fix the missing invocation, not the clock.

Traces: scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 323/365 passed (88.5%), 39 mismatched, 3 errored, 0 skipped, bootstrap_signal false. Service heading `### scheduler__sqs`: 6/13 passed, 7 failed — six of those seven are marked OWNED by open issues; this one is not.

[mismatch] scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers
  check_scheduler__sqs_target_without_arn_refused_while_queue_arn_twin_delivers.py:171 in run
    seen = _receive_body(sqs, url, payload, budget_s=max(30.0, min(240.0, ctx.time_left() - 60)))
  check_scheduler__sqs_target_without_arn_refused_while_queue_arn_twin_delivers.py:116 in _receive_body
    AssertionError: the scheduled message 'scheduled-p-<id>' never reached the queue in 30s; bodies seen []

EXPECTED (recorded behavior only; the Smithy model describes no invocation): within the fire window the target queue yields at least one message whose Body is exactly the schedule's Target.Input, and no other body.
ACTUAL (emulator): the queue yields nothing at all — `bodies seen []` after long-poll receives covering the window.

Assertions that PASSED before the failure, so they are not at issue:
  - the Target-without-Arn twin is refused with ('ValidationException', "1 validation error detected: Value null at 'target.arn' failed to satisfy constraint: Member must not be null") — fixed text, with the member path 'target.arn' taken from the request shape;
  - GetSchedule on the refused name answers ResourceNotFoundException with 'Schedule <name> does not exist.' — fixed frame 'Schedule ' + ' does not exist.', the name taken from the request;
  - the accepted twin's ScheduleArn equals arn:aws:scheduler:<region>:<account>:schedule/default/<name>;
  - GetSchedule's stored Target.Arn equals the queue ARN.

The run's literal values — queue name 'sim2real-xsvc-schq-<id>', role name 'sim2real-xsvc-schr-<id>', schedule name 'sim2real-xsvc-arn-<id>', payload 'scheduled-p-<id>', account and region — are per-run state that only fill the template; the requirement is that the Target.Input body arrives, whatever its value.

Model grounding — smithy_query query="operation" operation="CreateSchedule" on services/service-com-amazonaws-scheduler-awschronosservice/smithy-model/com-amazonaws-scheduler-awschronosservice.json: POST /schedules/{Name}, HTTP 200, output ScheduleArn required; required input Name, ScheduleExpression, Target, FlexibleTimeWindow; errors ValidationException(400), ConflictException(409), ResourceNotFoundException(404), ServiceQuotaExceededException(402), ThrottlingException(429), InternalServerException(500).

## Steps to Reproduce
1. git_clone the repo, build and boot the emulator from the checkout, then replay simparity-behavioral-aws-v1 (or just the check scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers).
2. sqs CreateQueue(QueueName=<q>), then GetQueueAttributes(QueueUrl=<q url>, AttributeNames=["QueueArn"]) for its ARN.
3. iam CreateRole(RoleName=<r>) with a trust policy allowing sts:AssumeRole to Principal {"Service":"scheduler.amazonaws.com"} under Condition StringEquals aws:SourceAccount=<account>, then PutRolePolicy granting sqs:SendMessage on <q>'s ARN only.
4. Negative control (already passing — keep it passing): with client-side parameter validation disabled, scheduler CreateSchedule(Name=<n>, ScheduleExpression="at(<now+70s as %Y-%m-%dT%H:%M:%S>)", ScheduleExpressionTimezone="UTC", FlexibleTimeWindow={"Mode":"OFF"}, Target={"RoleArn":<role arn>, "Input":<payload>}) must answer ValidationException "1 validation error detected: Value null at 'target.arn' failed to satisfy constraint: Member must not be null", and GetSchedule(Name=<n>) must answer ResourceNotFoundException "Schedule <n> does not exist.".
5. Positive case: repeat the same CreateSchedule with Target={"Arn":<queue arn>, "RoleArn":<role arn>, "Input":<payload>}, retrying while the fresh role is not yet assumable (refusal message "The execution role you provide must allow AWS EventBridge Scheduler to assume the role."). Expect HTTP 200 with ScheduleArn arn:aws:scheduler:<region>:<account>:schedule/default/<n>, and GetSchedule reading Target.Arn back as the queue ARN — both hold today.
6. Poll sqs ReceiveMessage(QueueUrl=<q url>, MaxNumberOfMessages=10, WaitTimeSeconds=10) across the occurrence's instant. EXPECTED: at least one message whose Body equals <payload>, and no other body. OBSERVED: no messages at all (`bodies seen []`).
7. scheduler DeleteSchedule(Name=<n>) and confirm GetSchedule answers ResourceNotFoundException "Schedule <n> does not exist." (already passing).
8. Re-replay scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers end to end, and also re-replay the sibling non-delivery checks named by the open issue 20261216T220230Z-scheduler-sqs-6-causes-a-5-field-cron.md to confirm the shared invocation path for FIFO and standard targets.
