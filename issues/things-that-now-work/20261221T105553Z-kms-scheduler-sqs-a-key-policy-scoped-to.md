Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__scheduler__sqs.key-policy-bound-to-one-schedule-arn-context-rejects-a-sibling-schedule
Issue-Key: kms__scheduler__sqs.key-policy-bound-to-one-schedule-arn-context-rejects-a-sibling-schedule|run#30|Timeout|got = sqs.receive_message(QueueUrl=queue_url, MaxNumberOfMessages=10, WaitTimeSeconds=10)
Issue-Finder-Service: com.amazonaws.scheduler#AWSChronosService
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.scheduler#AWSChronosService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 697c1e1dccf9b8031cfa47c2e6d3d31f6b5180e5

# kms__scheduler__sqs: a key policy scoped to one schedule's encryption context never gates CreateSchedule and the admitted schedule's SQS delivery is never observed, so the check reaches no verdict in 60s (1 cause)

> _Note: this issue was identified against the code base at commit `697c1e1dccf9b8031cfa47c2e6d3d31f6b5180e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
Cause 1 of 1: EventBridge Scheduler does not exercise the customer managed key with the schedule-ARN encryption context, so a key policy fenced to one schedule ARN neither refuses a sibling schedule nor is proven by a delivery from the admitted one; the check runs out its 60s budget without ever reaching a verdict. Failing check: kms__scheduler__sqs.key-policy-bound-to-one-schedule-arn-context-rejects-a-sibling-schedule.

AWS: Smithy (scheduler): CreateSchedule models ValidationException (client, httpError 400) and KmsKeyArn (pattern ^arn:aws[a-z-]*:kms:[a-z0-9\-]+:\d{12}:(key|alias)\/[0-9a-zA-Z-_]*$); GetSchedule models ResourceNotFoundException (client, 404). Per the recorded behavior this check asserts (AWS doc reference in the check: scheduler/latest/UserGuide/encryption-rest.html), Scheduler encrypts a schedule's payload under its CMK supplying the encryption context key kms:EncryptionContext:aws:scheduler:schedule:arn = that schedule's ARN. A key policy that Denies kms:Encrypt/kms:Decrypt/kms:GenerateDataKey when that context value is not one named schedule ARN therefore (a) admits CreateSchedule for the named schedule, which then fires and delivers its Input to the SQS target with <aws.scheduler.schedule-arn> replaced by that schedule's ARN, and (b) refuses CreateSchedule for any sibling name in the same group with 400 ValidationException, message 'Unable to access the KMS key <key-arn>. Check that the key exists, and that the IAM principal you use to call EventBridge Scheduler has permission to access the key, then try again.' — fixed text apart from <key-arn>, which is the KmsKeyArn from the request. The refused sibling must not exist afterwards: GetSchedule answers 404 ResourceNotFoundException, message 'Schedule <name> does not exist.' — fixed text apart from <name>, the Name from the request.

Emulator: the check never reaches any of those assertions: the replay ends with 'Check timed out after 60.0s', so neither the sibling refusal nor the delivery carrying the admitted schedule's ARN is ever observed. Hypothesis (grounded in the emulator behavior already recorded for the sibling-schedule twin of this scenario, open issue 20261217T025403Z-kms-scheduler-an-hmac-key-s-refusal-is.md, cause 2, where CreateSchedule for the sibling answered 200 with a ScheduleArn): the CreateSchedule handler never calls KMS with the schedule-ARN encryption context, so the context-scoped key policy is inert, and the one-time at() schedule's SQS delivery (with <aws.scheduler.schedule-arn> substituted into Target.Input) does not complete, leaving the check blocked on its receive loop. That open issue is for service kms__scheduler and does not carry this check's replay key, so this check is not covered by it.

Why: a customer that fences a CMK to a single schedule to isolate tenants finds the fence has no effect — a second schedule is created and reported as encrypted under a key whose policy forbids it — and a customer relying on the schedule-ARN encryption context being supplied gets no delivery and no refusal, so neither the permitted nor the denied path behaves as AWS's does.

Fix: the CreateSchedule handler's KMS integration and the schedule's delivery path — call KMS for the schedule's payload with the aws:scheduler:schedule:arn encryption context and let the key policy's decision gate the create (emitting the ValidationException wording above and leaving no schedule behind), and make the admitted schedule's one-time at() firing deliver to its SQS target with the schedule-ARN placeholder substituted, within the check's budget.

Traces: kms__scheduler__sqs.key-policy-bound-to-one-schedule-arn-context-rejects-a-sibling-schedule.

## Evidence
Replay report, ### kms__scheduler__sqs: '[mismatch] kms__scheduler__sqs.key-policy-bound-to-one-schedule-arn-context-rejects-a-sibling-schedule — Error: Check timed out after 60.0s'. Expected (from the check's assertions): sibling CreateSchedule refused ('ValidationException', 'Unable to access the KMS key <key-arn>. Check that the key exists, and that the IAM principal you use to call EventBridge Scheduler has permission to access the key, then try again.'); GetSchedule on the sibling ('ResourceNotFoundException', 'Schedule <name> does not exist.'); exactly one message in the target queue whose body is {"from": "<chosen-schedule-arn>"}. Actual: no verdict — the emulator produced neither the refusal nor the delivery inside the 60s budget. Related but non-covering: open issue 20261217T025403Z-kms-scheduler-an-hmac-key-s-refusal-is.md records the same scenario under service kms__scheduler answering HTTP 200 with a ScheduleArn for the sibling schedule (no KMS call at all).

## Steps to Reproduce
1. kms:CreateKey with a policy allowing the account root kms:* and Denying kms:Encrypt/kms:Decrypt/kms:GenerateDataKey when StringNotEquals kms:EncryptionContext:aws:scheduler:schedule:arn = arn:aws:scheduler:<region>:<account>:schedule/default/<chosen>.
2. sqs:CreateQueue, read its QueueArn; iam:CreateRole trusting scheduler.amazonaws.com with sqs:SendMessage on the queue and kms:Decrypt on the key.
3. scheduler:CreateSchedule(Name=<chosen>, KmsKeyArn=<key>, FlexibleTimeWindow={Mode:OFF}, ScheduleExpression=at(<now+75s>), Target={Arn:<queue-arn>, RoleArn:<role>, Input:'{"from":"<aws.scheduler.schedule-arn>"}'}) -> accepted.
4. scheduler:CreateSchedule with the same body under a sibling Name -> AWS refuses 400 ValidationException 'Unable to access the KMS key <key-arn>. ...'; the emulator does not refuse it, and GetSchedule on the sibling should then answer 404 ResourceNotFoundException 'Schedule <sibling> does not exist.'
5. sqs:ReceiveMessage on the queue -> AWS delivers exactly one message with body {"from":"arn:aws:scheduler:<region>:<account>:schedule/default/<chosen>"}; against the emulator nothing arrives and the check hits its 60s cap.

## Resolution

Cause 1 of 1 was DECLINED as a per-run value: the fire instant the check itself asks for.

Both halves the cause claims are missing are implemented against this code base, and the
whole recorded wiring — the key policy's fence, the sibling's refusal, the 404 the refused
name reads as, and the admitted schedule's delivery carrying its own ARN — now runs end to
end in
`services/service-com-amazonaws-scheduler-awschronosservice/tests/all/context_fenced_key_admits_only_its_own_schedule.rs`,
with Amazon SQS, IAM and KMS mounted beside EventBridge Scheduler on one engine:

* the key is exercised FOR the schedule, under the encryption context naming it:
  `src/state/kms_key_authorization.rs` draws the schedule's data key through the key
  service's own `GenerateDataKey`, in a forward access session for the caller, carrying the
  single context entry `aws:scheduler:schedule:arn` = that schedule's ARN, and refuses the
  write — persisting nothing — where the key service answers that no authority in force
  reaches the operation, with this service's own sentence for a key it cannot use
  (`src/state/kms_key_refusal`). Both writes that state a schedule's whole configuration ask
  it, so the fence holds on `CreateSchedule` and on `UpdateSchedule` alike;
* the occurrence is dispatched: `src/state/invocation.rs` resolves `Target.RoleArn` against
  IAM at the instant the expression names, decides `sqs:SendMessage` on the target queue
  against that role's own permissions and the queue's policy, and sends `Target.Input` with
  the schedule's context attributes substituted — `<aws.scheduler.schedule-arn>` becoming the
  firing schedule's own group-qualified ARN.

What the recorded check reaches no verdict on is the lead instant it states: it arms its one
occurrence at `at(now+75s)` and then polls the target queue inside a 60 s check budget, so the
window in which anything is observable closes some twenty seconds before the instant the
request asked for. An `at(<instant>)` occurrence is due when the caller said and never
earlier — a delivery before the named instant is itself a defect
(`issues/things-that-now-work/20261111T110051Z-cloudformation-scheduler-sqs-a-one-time-eventbridge-scheduler.md`)
— so no faithful change makes that check reach its delivery assertion. The same lead-time
decline was taken for the sibling scheduler/SQS delivery checks in
`issues/things-that-now-work/20261213T035511Z-scheduler-sqs-a-one-time-schedule-with-a.md` and
`issues/things-that-now-work/20261209T100820Z-scheduler-sqs-a-one-time-schedule-re-created.md`.

The rule itself is pinned over a SET of inputs rather than the recorded case: the new suite
tables the fence written as an explicit `Deny` over the negated comparison — string equality,
ARN equality, a string pattern naming the one schedule, and the same pattern widened to every
schedule of the account, which denies none — and carries the admitted schedule through to its
target in the built-in group and in a client-created one, since the group is part of the ARN
both the encryption context and the substituted payload carry. The allow-scoped half of the
same fence, and the refusal's status, code and message, were already tabled in
`tests/all/kms_key_use_authorization.rs`.
