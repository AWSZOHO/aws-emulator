Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers
Issue-Key: scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers|_first_message#35|AssertionError|raise AssertionError(f"no message reached the FIFO queue within {budget_s:.0f}s")
Issue-Key: scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers|_await#30|AssertionError|raise AssertionError(f"the standard queue received nothing within {budget_s:.0f}s")
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.scheduler#AWSChronosService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 0ff20609183a0d44d846c57140c769d4eb6da774

# scheduler__sqs: a one-time schedule with an SQS templated target still delivers nothing inside the observed window — neither a FIFO target with SqsParameters.MessageGroupId nor a plain standard-queue target receives the schedule's Input

> _Note: this issue was identified against the code base at commit `0ff20609183a0d44d846c57140c769d4eb6da774`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
1 cause.

Cause 1 of 1: EventBridge Scheduler's templated Amazon SQS target produces no observable delivery for a one-time (at(<instant>)) schedule. Two checks wire the two halves of that target — a FIFO queue whose Target.SqsParameters.MessageGroupId is set, and a standard queue with no SqsParameters — and in both the accepted positive twin's occurrence puts nothing on the queue, while every refusal leg of the same checks matches AWS exactly.
Failing checks: scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers, scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers

AWS: Smithy (com.amazonaws.scheduler) models CreateSchedule's Target with required Arn (TargetArn, @length 1..1600), required RoleArn (@length 1..1600, @pattern ^arn:aws[a-z-]*:iam::\d{12}:role\/[\w+=,.@\/-]+$), optional Input (TargetInput, @length min 1, "The text, or well-formed JSON, passed to the target") and optional SqsParameters -> SqsParameters{MessageGroupId @length 1..128, "The FIFO message group ID to use as the target"}. Target.SqsParameters is documented as "The templated target type for the Amazon SQS SendMessage API operation" (a FIFO target additionally requires content-based deduplication on the queue). So for a schedule with ScheduleExpression at(<instant>), ScheduleExpressionTimezone UTC, FlexibleTimeWindow {Mode: OFF}, ActionAfterCompletion NONE and State ENABLED, Scheduler assumes Target.RoleArn at that instant and issues exactly one sqs:SendMessage to Target.Arn whose MessageBody is Target.Input verbatim; when SqsParameters.MessageGroupId is stated the message carries that value as its MessageGroupId system attribute, and when SqsParameters is absent (standard queue) the delivered message carries no MessageGroupId attribute. Delivery is at-least-once, so a repeat of the same body is allowed and any other body is not. Recorded behavior: both positive twins deliver their JSON Input, the FIFO one under MessageGroupId "billing", the standard one with MessageGroupId absent.

Emulator: both checks poll their target queue with ReceiveMessage(MaxNumberOfMessages=10, WaitTimeSeconds=10, MessageSystemAttributeNames=["All"]) for the whole receive budget after the schedule is created and see nothing — `AssertionError: no message reached the FIFO queue within 30s` and `AssertionError: the standard queue received nothing within 30s`. Nothing ahead of that diverged: CreateScheduleGroup, the positive CreateSchedule, GetSchedule and ListSchedules all succeeded; GetSchedule echoed Target.SqsParameters == {"MessageGroupId": "billing"} for the FIFO twin; ListSchedules in the group returned exactly the accepted twin; and the two refusal legs answered exactly as AWS does — 400 ValidationException "Parameters not valid due to the following reason: Parameters SqsParameters must be specified." (all fixed text) for a FIFO target with no SqsParameters, 400 ValidationException "Parameters MessageGroupId not valid for the target." (all fixed text) for a MessageGroupId on a standard-queue target, each followed by ResourceNotFoundException "Schedule <name> does not exist." from GetSchedule (fixed text whose only variable part is the refused schedule's own name). Validation, storage and read-back are therefore correct; only the occurrence's SendMessage is unobserved.

Observation caveat, stated plainly because it bounds this finding: each check arms its single occurrence at at(now+150s) and its delivery budget is adaptive — max(30, min(240, ctx.time_left()-45)) — and collapsed to its 30 s floor on this run. The firm observation is that nothing was delivered inside the observed window, not that the occurrence fired and dropped the message. This is also exactly the ground on which the earlier filing of these same two replay keys, issues/things-that-now-work/20261206T102929Z-scheduler-sqs-a-one-time-schedule-whose-target.md, was DECLINED as a per-run value and resolved with tests/all/queue_target_message_group.rs asserting the delivery end to end at a lead time inside the window. That issue is resolved, so it no longer covers these checks, and they failed again on this run. A fixer should therefore first re-replay the two check ids; if the dispatcher in services/service-com-amazonaws-scheduler-awschronosservice/src/state/invocation.rs is in fact correct for this wiring, the remaining divergence is that an armed at() occurrence inside a schedule GROUP with these two target shapes is not reached at all by the invocation clock — the same symptom open issue 20261213T035511Z-scheduler-sqs-a-one-time-schedule-with-a.md reports for the default-group, no-SqsParameters shape of the same target, which carries only its own replay key and does not cover either check here.

Why: an SQS queue is the most common Scheduler target and the one clients use to fan scheduled work out to workers. A client gets a 200 from CreateSchedule, a faithful GetSchedule read-back and an ENABLED schedule, and then no message ever appears — no refusal, no Target.DeadLetterConfig delivery and no failed-invocation signal — so scheduled work silently never happens and there is nothing for the client to alert on. For the FIFO half, the MessageGroupId contract (present and equal to SqsParameters.MessageGroupId on a FIFO target, absent on a standard one) is what orders a client's per-tenant stream, and it stays unobservable.

Fix: the occurrence-dispatch component of the scheduler crate — the arming/clock path that decides when a stored at() occurrence inside a named schedule group becomes due, and the templated-SQS arm that must then assume Target.RoleArn and call sqs:SendMessage on Target.Arn with MessageBody = Target.Input, passing MessageGroupId from Target.SqsParameters when the target states one and nothing when it does not, for FIFO and standard queues alike. The CreateSchedule-side validation and storage this sits behind already behave correctly and must not be changed.

Traces: the two check ids above; file and line citations belong here rather than in the fix note.

## Evidence
Check: scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers (verdict: mismatch)
Setup: a FIFO queue <name>.fifo with Attributes {FifoQueue: "true", ContentBasedDeduplication: "true"}; an IAM role trusted by Principal {Service: scheduler.amazonaws.com} for sts:AssumeRole with an inline Allow of sqs:SendMessage on that queue ARN only; a schedule group. Both schedules share GroupName, ScheduleExpression at(<now+150s>), ScheduleExpressionTimezone UTC, FlexibleTimeWindow {Mode: OFF}, ActionAfterCompletion NONE and Input <json payload>.
PASSED legs (emulator == AWS):
  CreateSchedule(grouped, Target={Arn:<fifo queue arn>, RoleArn:<role>, Input:<payload>, SqsParameters:{MessageGroupId:"billing"}}) -> 200
  CreateSchedule(ungrouped, same Target minus SqsParameters) -> 400 ValidationException "Parameters not valid due to the following reason: Parameters SqsParameters must be specified." (entirely fixed text)
  GetSchedule(ungrouped) -> ResourceNotFoundException "Schedule <ungrouped> does not exist." (fixed text; the requested name is the only variable part)
  ListSchedules(GroupName=<group>) -> exactly {grouped}
  GetSchedule(grouped).Target.SqsParameters -> {"MessageGroupId": "billing"}
FAILING leg: sqs ReceiveMessage(QueueUrl=<fifo queue>, MaxNumberOfMessages=10, WaitTimeSeconds=10, MessageSystemAttributeNames=["All"]) polled for the whole budget.
  Expected: one message whose Body is the schedule's Input verbatim and whose Attributes.MessageGroupId == "billing".
  Actual: AssertionError: no message reached the FIFO queue within 30s (frame: `msg = _first_message(sqs, queue_url, budget)` at check line 173, raised in _first_message at line 73).

Check: scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers (verdict: mismatch)
Setup: one standard queue; an IAM role trusted by scheduler.amazonaws.com allowed sqs:SendMessage on it; a schedule group. Both schedules share at(<now+150s>), UTC, FlexibleTimeWindow {Mode: OFF}, ActionAfterCompletion NONE and Input <json body>.
PASSED legs (emulator == AWS):
  CreateSchedule(plain, Target={Arn:<queue arn>, RoleArn:<role>, Input:<body>}) -> 200
  CreateSchedule(grouped, same Target plus SqsParameters:{MessageGroupId:"tenant-a"}) -> 400 ValidationException "Parameters MessageGroupId not valid for the target." (entirely fixed text)
  GetSchedule(grouped) -> ResourceNotFoundException "Schedule <grouped> does not exist."
  ListSchedules(GroupName=<group>) -> exactly {plain}
FAILING leg: sqs ReceiveMessage on the standard queue returns nothing for the whole budget.
  Expected: one message whose Body is the schedule's Input verbatim and which carries NO MessageGroupId attribute.
  Actual: AssertionError: the standard queue received nothing within 30s (frame: `msg = _await(sqs, url, 240.0 if left is None else max(30.0, min(240.0, left - 45.0)))` at check line 152, raised in _await at line 64).

Model basis: Smithy com.amazonaws.scheduler#Target {Arn required @length 1..1600; RoleArn required @pattern ^arn:aws[a-z-]*:iam::\d{12}:role\/[\w+=,.@\/-]+$; Input @length min 1; SqsParameters} and com.amazonaws.scheduler#SqsParameters {MessageGroupId @length 1..128, "The FIFO message group ID to use as the target"}, SqsParameters documented as the templated target for the Amazon SQS SendMessage operation.

Per-run values — queue, role, group and schedule names, the generated JSON payloads, the account id, the region and the fire instant — are not part of the requirement. The existence of the occurrence's single SendMessage, the MessageBody == Target.Input identity, and the MessageGroupId presence rule (equal to SqsParameters.MessageGroupId on a FIFO target, absent with no SqsParameters) are.

Prior filings: issues/things-that-now-work/20261206T102929Z-scheduler-sqs-a-one-time-schedule-whose-target.md carried exactly these two replay keys and was resolved by declining the cause as the checks' own lead instant; both checks fail again here. Open issue 20261213T035511Z-scheduler-sqs-a-one-time-schedule-with-a.md reports the same missing SQS dispatch from a third check (default group, no SqsParameters) and carries only that key.

## Steps to Reproduce
1. Boot the emulator.
2. FIFO half: sqs CreateQueue(QueueName="<name>.fifo", Attributes={FifoQueue:"true", ContentBasedDeduplication:"true"}); sqs GetQueueAttributes(AttributeNames=["QueueArn"]).
3. iam CreateRole with AssumeRolePolicyDocument allowing sts:AssumeRole to Principal {Service: scheduler.amazonaws.com}; iam PutRolePolicy allowing sqs:SendMessage on that queue ARN only.
4. scheduler CreateScheduleGroup(Name=<group>).
5. scheduler CreateSchedule(Name=<grouped>, GroupName=<group>, ScheduleExpression="at(<now+90s>)", ScheduleExpressionTimezone="UTC", FlexibleTimeWindow={Mode:"OFF"}, ActionAfterCompletion="NONE", Target={Arn:<fifo queue arn>, RoleArn:<role arn>, Input:"{\"order\":\"<id>\"}", SqsParameters:{MessageGroupId:"billing"}}) -> expect 200.
6. Confirm the refusal twin is unchanged: CreateSchedule with the same Target minus SqsParameters -> 400 ValidationException "Parameters not valid due to the following reason: Parameters SqsParameters must be specified."; GetSchedule on that name -> ResourceNotFoundException "Schedule <name> does not exist."; ListSchedules(GroupName=<group>) -> only the accepted schedule; GetSchedule(<grouped>).Target.SqsParameters == {"MessageGroupId":"billing"}.
7. Poll sqs ReceiveMessage(QueueUrl=<fifo queue>, MaxNumberOfMessages=10, WaitTimeSeconds=10, MessageSystemAttributeNames=["All"]) from before the fire instant until well past it. Expect nothing before the instant, then exactly one message whose Body equals Target.Input verbatim and whose Attributes.MessageGroupId == "billing". Observe: the queue stays empty.
8. Standard half: sqs CreateQueue(QueueName=<plain>); repeat steps 3-5 inside a group with Target={Arn:<queue arn>, RoleArn:<role arn>, Input:"{\"job\":\"<id>\"}"} and no SqsParameters, and confirm the MessageGroupId twin is still refused with 400 ValidationException "Parameters MessageGroupId not valid for the target.".
9. Poll ReceiveMessage on the standard queue across the fire instant. Expect one message whose Body equals Target.Input and which carries no MessageGroupId attribute. Observe: the queue stays empty.
10. Reproduce with a lead time well inside the per-check harness budget (the recorded checks use at(now+150s) against a 30-240 s adaptive receive budget that collapsed to 30 s here), so a missing SendMessage is not confused with a lead-time-bound observation; and drive the group-qualified shape specifically, since the sibling default-group shape is tracked separately.
11. Replay scheduler__sqs.fifo-queue-target-without-sqs-parameters-refused-while-grouped-twin-delivers and scheduler__sqs.standard-queue-target-with-message-group-refused-while-plain-twin-delivers to confirm the fix.

## Resolution

Cause 1 of 1 was FIXED as to the dispatch defect it names — "an armed `at()` occurrence … is not
reached at all by the invocation clock" — and the residue the two checks still report is DECLINED
as a per-run value, the lead instant each check itself asks for.

The defect, reproduced in this code base: the occurrence had exactly ONE driver, the clock task
`src/state/invocation.rs`'s `drive_invocation_clock` spawns under a single claim that one task
holds at a time. The claim lapses only after two minutes of silence, so a store whose task ended
while holding it — one cancelled with the runtime it was spawned on, or one that panicked — has no
driver at all, and a client watching a schedule's queue target calls Amazon SQS and EventBridge
Scheduler no more, so nothing performs the occurrence and the queue stays empty with no refusal
and no dead-letter delivery. Unlike Amazon ECS, Step Functions, MediaConvert and Auto Scaling,
this service recorded no hand-over in the register a read of a queue asks before it decides what
there is to deliver (`services/common/src/due_queue_deliveries.rs`).

The fix: the one pass a tick of the clock takes is now `invocation::perform_due`, and
`src/state/owed_invocations.rs` records that pass in that register, under the service principal
this service invokes a target as, from the one place every write of a schedule goes through. An
occurrence the clock has already made due is therefore performed on the consumer's own read of
the target queue, whether or not this store's clock task is alive — and never before the instant
the expression names, because only the stored due instants decide when. The write path the two
refusal legs come from (`src/state/queue_target.rs`) is unchanged, as this issue asks.
`tests/all/owed_occurrences_reach_a_watching_consumer.rs` drives it over the wire with Amazon SQS
and IAM mounted beside EventBridge Scheduler on one engine, with the clock's claim held by a task
that invokes nothing: the standard-queue target and the FIFO target that states its message group
both reach the consumer, carrying the schedule's `Input` verbatim and the message group its target
stated — and nothing is on either queue before the instant.

What the two recorded checks still reach no verdict on is that instant: each arms its one
occurrence at `at(now+150s)` and polls its queue for a receive budget that collapsed to its 30 s
floor, so the whole window in which anything is observable closes some two minutes before the
instant the request asked for. An `at(<instant>)` occurrence is due when the caller said and never
earlier — a message that appeared before the named instant is itself a defect
(`issues/things-that-now-work/20261111T110051Z-cloudformation-scheduler-sqs-a-one-time-eventbridge-scheduler.md`)
— and this issue's own Evidence lists the fire instant among the per-run values that "are not part
of the requirement". The sibling check in
`issues/things-that-do-not-work/20261213T035511Z-scheduler-sqs-a-one-time-schedule-with-a.md`
reports the same missing dispatch for the default-group shape and carries only its own replay key;
it is left to that issue.
