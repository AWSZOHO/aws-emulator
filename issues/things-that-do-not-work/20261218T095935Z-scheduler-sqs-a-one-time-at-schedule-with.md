Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers
Issue-Key: scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers|_receive_body#20|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.scheduler#AWSChronosService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 0614b3d619b709f818fdff38a4dad06cd8227637

# scheduler__sqs: a one-time at() schedule with a plain SQS queue target and an execution role is created and reads back, but its occurrence never sends the Input to the queue

> _Note: this issue was identified against the code base at commit `0614b3d619b709f818fdff38a4dad06cd8227637`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
ONE net-new root cause, grounded in one failing behavioral check from simparity-behavioral-aws-v1. The check is reported under the `### scheduler__sqs` heading, is blocked by no unimplemented scaffold stub, and the replay reports it owned by no open issue.

Cause 1 of 1: an accepted one-time schedule whose Target is a plain standard SQS queue never delivers its Input at the occurrence.
Failing check id: scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers.

AWS: Smithy (services/service-com-amazonaws-scheduler-awschronosservice, com.amazonaws.scheduler#AWSChronosService) models CreateSchedule as POST /schedules/{Name} returning HTTP 200 with a required ScheduleArn; Name is required (@length 1-64, @pattern ^[0-9a-zA-Z-_.]+$), ScheduleExpression is required (@length 1-256), and Target and FlexibleTimeWindow are required. Its modelled errors are ValidationException(400), ConflictException(409), ResourceNotFoundException(404), ServiceQuotaExceededException(402), ThrottlingException(429) and InternalServerException(500). The model says nothing about invocation, so the delivery behaviour is recorded behaviour only: a schedule created with ScheduleExpression `at(<yyyy-MM-ddTHH:mm:ss>)`, ScheduleExpressionTimezone `UTC`, FlexibleTimeWindow {Mode: OFF}, and a Target naming a standard queue's ARN plus a RoleArn that grants sqs:SendMessage on exactly that queue, fires once at the named instant and the target queue receives a message whose Body is exactly the schedule's Target.Input. Delivery is at-least-once, so one or more copies of that same Input (and nothing else) is the requirement.

Emulator: the request is accepted — CreateSchedule returns 200 with ScheduleArn `arn:aws:scheduler:<region>:<account>:schedule/default/<name>` and GetSchedule reads Target.Arn back as the queue ARN (both of those assertions pass) — but the occurrence never produces anything. The check polls the target queue with ReceiveMessage(WaitTimeSeconds=10, MaxNumberOfMessages=10) for 30s past the fire instant and the assertion fails with `the scheduled message '<input>' never reached the queue in 30s; bodies seen []`: not a wrong body, not a late body, an empty queue. The negative half of the same check (a Target that carries RoleArn but no Arn must answer ValidationException `1 validation error detected: Value null at 'target.arn' failed to satisfy constraint: Member must not be null`, and must create nothing) PASSES, so the validation and the create/read/delete path are right and only the invocation is missing.

Why: a client relying on AWS's behaviour creates a schedule, sees a 200 and a real ScheduleArn, reads the target back intact, and then waits forever for a message that never arrives. Nothing in the API surface reports the failure, so a scheduled-job pipeline built against real AWS silently stalls against the emulator, and every positive control that uses an SQS target to prove a schedule fired becomes unobservable.

Fix: the Scheduler occurrence/invocation path — the component that evaluates due schedules and performs the target call for an SQS queue target (assume Target.RoleArn, SendMessage the Target.Input to Target.Arn), not the CreateSchedule handler's validation, which is already correct here.

Traces: scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers.

Related issues, neither of which covers this check: the open issue 20261216T220230Z-scheduler-sqs-6-causes-a-5-field-cron.md carries sibling non-delivery causes for a FIFO target and for a standard-queue target under its own replay keys (its Cause 2 and Cause 4), and this check's key is not among its Issue-Trace-Ids; the issue 20261213T035511Z-scheduler-sqs-a-one-time-schedule-with-a.md is RESOLVED/fixed and described exactly this one-time plain-SQS-target non-delivery, so its fix did not take for the at()/FlexibleTimeWindow OFF form this check exercises. Closing this one should leave those replays passing too.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 1997/2245 passed (89.0%), 199 mismatched, 49 errored, 0 skipped, bootstrap_signal false.

[mismatch] scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers
  check_scheduler__sqs_target_without_arn_refused_while_queue_arn_twin_delivers.py:171 in run
    seen = _receive_body(sqs, url, payload, budget_s=max(30.0, min(240.0, ctx.time_left() - 60)))
  check_scheduler__sqs_target_without_arn_refused_while_queue_arn_twin_delivers.py:116 in _receive_body
    AssertionError: the scheduled message 'scheduled-p-<id>' never reached the queue in 30s; bodies seen []

Assertions that PASSED before it, so they are not at issue:
  - the Target-without-Arn twin is refused with ('ValidationException', "1 validation error detected: Value null at 'target.arn' failed to satisfy constraint: Member must not be null");
  - GetSchedule on the refused name answers ResourceNotFoundException 'Schedule <name> does not exist.';
  - the accepted twin's ScheduleArn equals 'arn:aws:scheduler:<region>:<account>:schedule/default/<name>';
  - GetSchedule's stored Target.Arn equals the queue ARN.

EXPECTED (recorded behaviour only — no invocation behaviour is modelled): within the fire window the target queue yields at least one message whose Body is exactly the schedule's Target.Input, and no other body.
ACTUAL (emulator): the queue yields nothing at all — `bodies seen []` after 30s of long-poll receives past the fire instant.

The run's literal values — the queue name 'sim2real-xsvc-schq-<id>', the role name 'sim2real-xsvc-schr-<id>', the schedule name 'sim2real-xsvc-arn-<id>', the payload 'scheduled-p-<id>', the account 000000000000 and the region us-west-2 — are per-run state that only fill the template; the requirement is that the Input body arrives, whatever its value.

Model grounding — smithy_query query="operation" operation="CreateSchedule" on services/service-com-amazonaws-scheduler-awschronosservice/smithy-model/com-amazonaws-scheduler-awschronosservice.json: POST /schedules/{Name}, HTTP 200, output ScheduleArn required (@length 1-1224, @pattern ^arn:aws[a-z-]*:scheduler:[a-z0-9\-]+:\d{12}:schedule\/[0-9a-zA-Z-_.]+\/[0-9a-zA-Z-_.]+$); required input members Name, ScheduleExpression, Target, FlexibleTimeWindow; errors ValidationException(400), ConflictException(409), ResourceNotFoundException(404), ServiceQuotaExceededException(402), ThrottlingException(429), InternalServerException(500). Nothing in the model describes target invocation.

## Steps to Reproduce
1. git_clone the repo, build and boot the emulator from the checkout, then replay simparity-behavioral-aws-v1 (or run the single check scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers).
2. sqs CreateQueue(QueueName=<q>) and read QueueArn via GetQueueAttributes(AttributeNames=["QueueArn"]).
3. iam CreateRole(RoleName=<r>, AssumeRolePolicyDocument allowing sts:AssumeRole to Principal {"Service":"scheduler.amazonaws.com"} with Condition StringEquals aws:SourceAccount=<account>), then PutRolePolicy granting sqs:SendMessage on <q>'s ARN only.
4. Negative control (already passing, keep it passing): scheduler CreateSchedule(Name=<n>, ScheduleExpression="at(<now+70s, %Y-%m-%dT%H:%M:%S>)", ScheduleExpressionTimezone="UTC", FlexibleTimeWindow={"Mode":"OFF"}, Target={"RoleArn":<role arn>, "Input":<payload>}) with client-side parameter validation disabled — expect ValidationException "1 validation error detected: Value null at 'target.arn' failed to satisfy constraint: Member must not be null", and GetSchedule(Name=<n>) answering ResourceNotFoundException "Schedule <n> does not exist.".
5. Positive case: repeat the same CreateSchedule with Target={"Arn":<queue arn>, "RoleArn":<role arn>, "Input":<payload>} (retry while the fresh role is not yet assumable, i.e. while the refusal message is "The execution role you provide must allow AWS EventBridge Scheduler to assume the role."). Expect HTTP 200 and ScheduleArn arn:aws:scheduler:<region>:<account>:schedule/default/<n>; GetSchedule must read Target.Arn back as the queue ARN. Both hold today.
6. Poll sqs ReceiveMessage(QueueUrl=<q url>, MaxNumberOfMessages=10, WaitTimeSeconds=10) for at least 30s past the fire instant. Expected: at least one message whose Body equals <payload>, and no other body. Observed: no messages at all.
7. scheduler DeleteSchedule(Name=<n>) and confirm GetSchedule answers ResourceNotFoundException "Schedule <n> does not exist." (already passing).
8. Re-replay scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers and confirm it passes end to end; also re-replay the sibling non-delivery checks named by 20261216T220230Z-scheduler-sqs-6-causes-a-5-field-cron.md so the shared invocation path is confirmed for FIFO and standard targets.
