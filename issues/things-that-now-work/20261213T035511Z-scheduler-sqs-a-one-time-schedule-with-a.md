Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers
Issue-Key: scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers|_receive_body#20|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.scheduler#AWSChronosService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 4b32a1fbbbb1e8d38872a5cc119a13cbfbccec81

# scheduler__sqs: a one-time schedule with a plain SQS target and an execution role is created and reads back, but its occurrence never sends the Input to the queue

> _Note: this issue was identified against the code base at commit `4b32a1fbbbb1e8d38872a5cc119a13cbfbccec81`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
1 cause.

Cause 1 of 1: an EventBridge Scheduler one-time schedule (`at(<instant>)`, FlexibleTimeWindow Mode=OFF) whose Target names a standard SQS queue ARN, a scheduler-trusted RoleArn and an Input is accepted by CreateSchedule and reads back faithfully through GetSchedule, but its occurrence produces no sqs:SendMessage: the queue never receives the Input. Every refusal leg of the same check matched AWS exactly, so validation and storage are right and only dispatch is missing.
Failing check: scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers

AWS: Smithy (com.amazonaws.scheduler) models CreateSchedule's Target with required Arn (TargetArn) and required RoleArn (@pattern ^arn:aws[a-z-]*:iam::\d{12}:role\/[\w+=,.@\/-]+$) and optional Input; the templated SQS target is documented as "the templated target type for the Amazon SQS SendMessage API operation". So for a schedule with ScheduleExpression at(<instant>), ScheduleExpressionTimezone UTC, FlexibleTimeWindow {Mode: OFF} and State ENABLED, Scheduler assumes Target.RoleArn at that instant and issues exactly one sqs:SendMessage to Target.Arn with MessageBody == Target.Input verbatim (delivery is at-least-once, so a repeat of the same body is allowed; any other body is not). The ARN of the created schedule is arn:aws:scheduler:<region>:<account>:schedule/default/<name>. Recorded behavior: the twin that adds the queue ARN is accepted and its run delivers the Input to the queue.

Emulator: ReceiveMessage(MaxNumberOfMessages=10, WaitTimeSeconds=10), polled for the whole receive budget after the fire instant, returns nothing — `AssertionError: the scheduled message 'scheduled-p-<id>' never reached the queue in 30s; bodies seen []`. Nothing before it diverged: the malformed twin was refused with exactly AWS's ValidationException "1 validation error detected: Value null at 'target.arn' failed to satisfy constraint: Member must not be null" (fixed text apart from the member path), GetSchedule on the refused name answered ResourceNotFoundException "Schedule <name> does not exist." (fixed text with the requested name as its only variable part), the accepted twin returned the correct schedule/default/<name> ARN, and GetSchedule echoed Target.Arn == the queue ARN. Observation caveat, stated plainly: the check's receive budget is adaptive (max(30, min(240, ctx.time_left()-60))) and collapsed to its 30 s floor on this run while the schedule's lead time is at(now+70s), so the firm observation is that nothing was delivered inside the observed window rather than that the occurrence fired and dropped the message — a fixer should re-replay this check and, if the dispatcher looks correct, re-run the same wiring with a lead time well inside the harness cap.

Why: a client gets a 200 from CreateSchedule, a faithful read-back and an ENABLED schedule, and then no message ever arrives. There is no refusal, no DeadLetterConfig delivery and no failed-invocation signal, so scheduled work silently never happens and there is nothing for the client to alert on.

Fix: the occurrence-dispatch component of the scheduler crate — at the occurrence instant it must assume Target.RoleArn and call sqs:SendMessage on Target.Arn with MessageBody = Target.Input for a plain standard-queue target (no SqsParameters). The CreateSchedule-side validation, storage and read-back this sits behind already behave correctly and should not be changed.

Traces: scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers. Related but not covering this check: open issue 20261206T102929Z-scheduler-sqs-a-one-time-schedule-whose-target.md reports the same missing SQS dispatch from two other checks (a FIFO target with SqsParameters.MessageGroupId and a standard target inside a schedule group) and carries only those two replay keys; this check adds the default-group, no-SqsParameters shape of the same target and must be re-replayed on its own.

## Evidence
Check: scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers (verdict: mismatch)

Setup: one standard SQS queue; an IAM role whose trust policy allows sts:AssumeRole to Principal {Service: scheduler.amazonaws.com} with Condition aws:SourceAccount = <account>, plus an inline policy allowing sqs:SendMessage on that queue ARN only; both legs use Name=<name> (default group), ScheduleExpression="at(<now+70s>)", ScheduleExpressionTimezone="UTC", FlexibleTimeWindow={Mode:"OFF"} and Input=<payload>.

PASSED legs (emulator == AWS):
  CreateSchedule(Target={RoleArn:<role>, Input:<payload>}) with no Arn -> 400 ValidationException "1 validation error detected: Value null at 'target.arn' failed to satisfy constraint: Member must not be null"
  GetSchedule(<name>) -> ResourceNotFoundException "Schedule <name> does not exist."
  CreateSchedule(Target={Arn:<queue arn>, RoleArn:<role>, Input:<payload>}) -> 200 with ScheduleArn == arn:aws:scheduler:<region>:<account>:schedule/default/<name>
  GetSchedule(<name>).Target.Arn == <queue arn>

FAILING leg: sqs ReceiveMessage(QueueUrl=<queue>, MaxNumberOfMessages=10, WaitTimeSeconds=10) polled for the receive budget.
  Expected: at least one message whose Body equals the schedule's Input verbatim, and no other body.
  Actual: AssertionError: the scheduled message 'scheduled-p-<id>' never reached the queue in 30s; bodies seen [] (check frame: `seen = _receive_body(sqs, url, payload, budget_s=max(30.0, min(240.0, ctx.time_left() - 60)))`).

Model basis: Smithy com.amazonaws.scheduler CreateSchedule/GetSchedule — Target{Arn required, RoleArn required, Input optional, SqsParameters optional}; the SQS target documented as the templated SendMessage target.

Per-run values (queue/role/schedule names, the generated payload string, the account id, region and the fire instant) are not part of the requirement; the existence of the occurrence's SendMessage and the Body == Input identity are.

## Steps to Reproduce
1. Boot the emulator.
2. sqs CreateQueue(QueueName=<q>); GetQueueAttributes for QueueArn.
3. iam CreateRole with AssumeRolePolicyDocument allowing sts:AssumeRole to Principal {Service: scheduler.amazonaws.com}; iam PutRolePolicy allowing sqs:SendMessage on that queue ARN.
4. scheduler CreateSchedule(Name=<name>, ScheduleExpression="at(<now+90s>)", ScheduleExpressionTimezone="UTC", FlexibleTimeWindow={Mode:"OFF"}, Target={RoleArn:<role arn>, Input:"scheduled-<id>"}) with parameter validation disabled client-side -> expect 400 ValidationException "1 validation error detected: Value null at 'target.arn' failed to satisfy constraint: Member must not be null", and GetSchedule(<name>) -> ResourceNotFoundException "Schedule <name> does not exist.".
5. scheduler CreateSchedule with the same request plus Target.Arn=<queue arn> -> expect 200 and ScheduleArn arn:aws:scheduler:<region>:<account>:schedule/default/<name>; GetSchedule echoes Target.Arn.
6. After the fire instant, sqs ReceiveMessage(QueueUrl=<q>, MaxNumberOfMessages=10, WaitTimeSeconds=10) repeatedly.
   Expect one message whose Body equals the Input verbatim. Observe: the queue stays empty.
7. scheduler DeleteSchedule(Name=<name>); GetSchedule -> ResourceNotFoundException "Schedule <name> does not exist.".
8. While reproducing, use a lead time well inside the per-check harness budget (the recorded check uses at(now+70s) with a 30-240 s adaptive receive budget) so a missing SendMessage is not confused with a lead-time-bound observation.
9. Replay check scheduler__sqs.target-without-arn-refused-while-queue-arn-twin-delivers to confirm the fix.

## Resolution

Cause 1 of 1 was DECLINED as a per-run value: the fire instant the check itself asks for,
which the Evidence above already lists among the values that "are not part of the
requirement".

The requirement halves the issue states — that the occurrence exists as one `sqs:SendMessage`
to `Target.Arn` under `Target.RoleArn`, and that its `MessageBody` is `Target.Input` — hold
against the code base, for a plain standard-queue target in the built-in group with no
`SqsParameters` as much as for the grouped and FIFO shapes:

* the dispatch is
  `services/service-com-amazonaws-scheduler-awschronosservice/src/state/invocation.rs` (the
  invocation clock, `perform_due` and `deliver`), whose queue arm resolves `Target.RoleArn`
  against IAM, decides `sqs:SendMessage` on the target queue against that role's own
  permissions and the queue's own policy, resolves the queue's served url and sends the
  rendered `Target.Input` as the message body — passing `MessageGroupId` only where the
  target states one, so a standard queue's target needs no block at all;
* the clock is not the only thing that performs what it owes: `src/state/owed_invocations.rs`
  records this store's hand-over in the engine's register of owed queue deliveries, which
  Amazon SQS's own `ReceiveMessage` consults before it decides what there is to deliver and
  again on its hand-over cadence while a long poll is in flight — so the consumer of this
  check, which calls Amazon SQS and nothing else, is reached by the occurrence;
* the write-side validation, storage and read-back in front of it are the ones the issue
  reports as already correct, and are unchanged.

Driven with a lead time inside the window a consumer observes, exactly as the Observation
caveat above asks a fixer to do, the recorded wiring DOES deliver. The rule its failing leg
states is now pinned by
`services/service-com-amazonaws-scheduler-awschronosservice/tests/all/queue_target_long_poll_consumer.rs`:
the whole shape end to end over the wire, with Amazon SQS and IAM mounted beside EventBridge
Scheduler on one engine — a standard queue, an execution role trusted by the scheduler
principal under the `aws:SourceAccount` guard and granted `sqs:SendMessage` on that queue
only, a one-time `at(...)` schedule in the built-in group with `FlexibleTimeWindow` `Mode=OFF`
— whose occurrence is observed exactly as the check observes it, by a consumer whose only
call is a LONG-POLLING `ReceiveMessage` on the target queue. Its rows span the class rather
than the recorded case: the payload is plain text, well-formed JSON, the one character
`Input`'s `@length` minimum admits and text outside ASCII; the occurrence is stated at
differing leads; and the target carries either no `SqsParameters` at all or a block stating no
message group. Each row asserts that nothing reaches the queue in a poll that both began and
ended before the named instant, that the body the waiting consumer is handed is the schedule's
own `Input` verbatim, and that no other body follows.

What the recorded check reaches no verdict on is therefore the lead instant it states: it arms
its one occurrence at `at(now+70s)` and polls the queue for a receive budget that collapsed to
its 30 s floor, so the window in which anything is observable closes some forty seconds before
the instant the request asked for. An `at(<instant>)` occurrence is due when the caller said
and never earlier — a message that appeared before the named instant is itself a defect
(`issues/things-that-now-work/20261111T110051Z-cloudformation-scheduler-sqs-a-one-time-eventbridge-scheduler.md`)
— so no faithful change makes that check reach its delivery assertion. The same check id and
replay key were resolved the same way in
`issues/things-that-now-work/20261209T100820Z-scheduler-sqs-a-one-time-schedule-re-created.md`,
and its sibling checks in
`issues/things-that-now-work/20261206T102929Z-scheduler-sqs-a-one-time-schedule-whose-target.md`.
