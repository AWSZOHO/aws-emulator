Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__scheduler.universal-lambda-invoke-request-response-rejected lambda__scheduler.universal-invoke-role-scoped-to-alias-unqualified-invoke-denied-to-dead-letter
Issue-Key: lambda__scheduler.universal-lambda-invoke-request-response-rejected|_refusal#18|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: lambda__scheduler.universal-invoke-role-scoped-to-alias-unqualified-invoke-denied-to-dead-letter|_drain_until#27|AssertionError|raise AssertionError(f"{what} not seen in {budget_s}s; received {[m['Body'] for m in got]!r}")
Issue-Finder-Service: com.amazonaws.scheduler#AWSChronosService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.scheduler#AWSChronosService
Issue-Commit: 8c51e8625d8880c2e9c63109ee2eba8eda305a6f

# lambda__scheduler: 2 net-new causes on the universal aws-sdk:lambda:invoke target — an InvocationType of RequestResponse is accepted instead of refused, and the target neither invokes the function nor dead-letters the denied attempt

> _Note: this issue was identified against the code base at commit `8c51e8625d8880c2e9c63109ee2eba8eda305a6f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
Two distinct root causes on EventBridge Scheduler's universal target `arn:aws:scheduler:::aws-sdk:lambda:invoke`, each grounded in a failing check of simparity-behavioral-aws-v1. Both must be closed before this issue is submitted. Neither check is marked ALREADY FILED or OWNED by the replay report.

Cause 1 of 2: a universal lambda:invoke target whose Input asks for a SYNCHRONOUS InvocationType is accepted instead of refused.
AWS: Scheduler invokes a universal target asynchronously, so the only InvocationType it will carry in a lambda:invoke request is `Event`; an Input naming `RequestResponse` is refused by CreateSchedule with HTTP 400 ValidationException whose message is the RequestJson class — it opens with the fixed text `Invalid RequestJson provided.`, names the synchronous mode in its body, and ends with the fixed text `InvocationType parameter with value Event to invoke Lambda asynchronously.` — and nothing is created: the following GetSchedule answers HTTP 404 ResourceNotFoundException on the not-found template `Schedule ` + the name + ` does not exist.` The identical request with `"InvocationType": "Event"` is accepted and its Input round-trips through GetSchedule unchanged. (Recorded behaviour; Smithy constrains only Target.Arn/Target.Input and states ValidationException httpError 400.)
Emulator: the RequestResponse request is ACCEPTED — HTTP 200 with a ScheduleArn — so the universal-target Input is not validated against the invocation modes Scheduler supports.
Why: the caller is handed a ScheduleArn for a schedule whose every occurrence must fail, and learns nothing at create time; a test asserting the refusal inverts (200 where a 400 is required). This is the same validation gap class as the resolved issue 20261120T131354Z-scheduler-8-net-new-behavioral-causes-three-requests.md Cause 6 (a read-only universal API accepted), but that issue's rule is about the API named in the ARN, not the InvocationType inside Input, and it carries neither of these keys.
Fix: universal-target Input validation on the Scheduler write path (the validation chain of the CreateSchedule handler and the identical chain in UpdateSchedule) — for the aws-sdk:lambda:invoke action, refuse an InvocationType other than `Event` with the `Invalid RequestJson provided. ... InvocationType parameter with value Event to invoke Lambda asynchronously.` message.
Traces: lambda__scheduler.universal-lambda-invoke-request-response-rejected.

Cause 2 of 2: a universal lambda:invoke occurrence neither invokes the function nor dead-letters a denied attempt.
AWS: at the occurrence Scheduler assumes Target.RoleArn and calls lambda:Invoke with the FunctionName the Input names. With an execution role scoped to an ALIAS ARN only, two schedules on the same universal target diverge: the one whose Input names the alias-qualified FunctionName invokes the function (the invocation runs against the published version behind the alias, which the function reports back), while the one naming the UNQUALIFIED function ARN is denied and written to Target.DeadLetterConfig.Arn as a record whose message attributes carry SCHEDULE_ARN = that schedule's ARN (and only that schedule's), ERROR_CODE `AccessDeniedException` and ERROR_MESSAGE on the IAM denial template: fixed text `User: ` + the assumed-role session ARN of the execution role (`arn:<partition>:sts::<account>:assumed-role/<role name>/<session name minted per invocation>`) + ` is not authorized to perform: lambda:InvokeFunction on resource: ` + the unqualified function ARN + ` because no identity-based policy allows the lambda:InvokeFunction action`. The denied invocation never reaches the function, and widening the role's Resource list to include the unqualified ARN makes it start arriving.
Emulator: NOTHING is delivered — the alias-qualified invocation never reaches the function within the 300 s budget (`the alias-qualified invocation not seen in 300.0s; received []`), so neither the permitted leg nor the denied leg's dead-letter record is ever produced. The universal lambda:invoke target is not delivering at this occurrence at all.
Why: a scheduled asynchronous Lambda invocation — Scheduler's most common universal target — silently does nothing, and since the failure is not dead-lettered either, the client gets no signal anywhere: no invocation, no error, no DLQ record, and no way to tell "not due yet" from "denied". Related, NOT a duplicate: the resolved issue 20261109T141116Z-iam-lambda-logs-scheduler-sqs-scheduler-universal-target-arn-aws-scheduler-aws-sdk.md reported this target never invoking the function for a different check and under another heading; other lambda__scheduler checks of this run pass, so the regression here is confined to this flow (an alias-qualified FunctionName in the Input and the alias-scoped execution role) and must be re-replayed on this key.
Fix: the Scheduler occurrence delivery path for the aws-sdk:lambda:invoke universal target — resolve the Input's FunctionName (including an alias-qualified ARN) and invoke it under the assumed Target.RoleArn, and route an authorization failure through the dead-letter publication path with SCHEDULE_ARN/ERROR_CODE/ERROR_MESSAGE on the denial template above, so the alias-scoped grant admits the qualified call and denies the unqualified one.
Traces: lambda__scheduler.universal-invoke-role-scoped-to-alias-unqualified-invoke-denied-to-dead-letter.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator: service lambda__scheduler 31/34 (91%) with 3 failures; the two clustered here are marked neither ALREADY FILED nor OWNED (the third, the five-field cron, is filed separately as a reopen).

Cause 1 — lambda__scheduler.universal-lambda-invoke-request-response-rejected (check line 210)
  control (asserted OK): CreateSchedule(Name=<control>, State='DISABLED', ScheduleExpression='at(2099-01-01T00:00:00)', FlexibleTimeWindow={'Mode':'OFF'}, Target={'Arn': 'arn:aws:scheduler:::aws-sdk:lambda:invoke', 'RoleArn': <role allowed lambda:InvokeFunction on the function>, 'Input': json({'FunctionName': <function arn>, 'InvocationType': 'Event', 'Payload': '{}'})}) is accepted and its Input round-trips.
  expected: the identical request with 'InvocationType': 'RequestResponse' -> (code, HTTP status) == ('ValidationException', 400) with a message starting 'Invalid RequestJson provided.', containing 'Synchronous', and ending 'InvocationType parameter with value Event to invoke Lambda asynchronously.'; then GetSchedule -> ('ResourceNotFoundException', 404) with a message starting 'Schedule ' and ending ' does not exist.'
  actual:   AssertionError: expected the call to be refused, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'ScheduleArn': 'arn:aws:scheduler:<region>:<account>:schedule/default/<name>'}

Cause 2 — lambda__scheduler.universal-invoke-role-scoped-to-alias-unqualified-invoke-denied-to-dead-letter (check lines 187/91)
  setup: a function, a published version and an alias over it; an execution role trusting scheduler.amazonaws.com whose inline policy allows lambda:InvokeFunction on the ALIAS ARN only, plus sqs:SendMessage on the DLQ. Two rate(1 minute) schedules on Target.Arn 'arn:aws:scheduler:::aws-sdk:lambda:invoke' with RetryPolicy {MaximumRetryAttempts: 0} and DeadLetterConfig {Arn: <dlq>}: one Input names the alias-qualified FunctionName, the other the unqualified function ARN. Both CreateSchedule calls are accepted and their ARNs match the expected shape.
  expected: the alias-qualified schedule's invocation reaches the function (the function reports the published version behind the alias); the unqualified one never reaches the function and produces dead-letter records whose SCHEDULE_ARN set is exactly {that schedule's ARN} with ERROR_CODE 'AccessDeniedException' and ERROR_MESSAGE 'User: arn:<partition>:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: lambda:InvokeFunction on resource: <function arn> because no identity-based policy allows the lambda:InvokeFunction action'; after the role's Resource list is widened to include the unqualified ARN the unqualified invocation starts arriving.
  actual:   AssertionError: the alias-qualified invocation not seen in 300.0s; received [] — the sink queue received nothing at all, so the denied leg's dead letter was never reachable either.

Function/alias/role/queue names, the published version number, the schedule ARNs and the per-invocation session name are per-run values; the requirements are the 400 ValidationException with the RequestJson message frame, and the fact of delivery plus the dead-letter attribute set and denial template.

## Steps to Reproduce
Common setup: a Lambda function (plus, for Cause 2, PublishVersion and CreateAlias over it) and an IAM role trusting scheduler.amazonaws.com; retry CreateSchedule while it answers the 'must allow AWS EventBridge Scheduler to assume the role' ValidationException.

Cause 1
1. CreateSchedule(Name=<control>, State='DISABLED', ScheduleExpression='at(2099-01-01T00:00:00)', FlexibleTimeWindow={'Mode':'OFF'}, Target={'Arn':'arn:aws:scheduler:::aws-sdk:lambda:invoke','RoleArn':<role>,'Input':'{"FunctionName":"<function arn>","InvocationType":"Event","Payload":"{}"}'}) — accepted; GetSchedule must round-trip the Input.
2. Repeat with "InvocationType":"RequestResponse" — returns 200 with a ScheduleArn; it must be HTTP 400 ValidationException whose message starts 'Invalid RequestJson provided.', names the synchronous mode, and ends 'InvocationType parameter with value Event to invoke Lambda asynchronously.'
3. GetSchedule on that name must answer HTTP 404 ResourceNotFoundException 'Schedule <name> does not exist.'

Cause 2
1. PublishVersion + CreateAlias('blue') on the function. Create an execution role whose inline policy allows lambda:InvokeFunction on the ALIAS ARN only, plus sqs:SendMessage on a dead-letter queue.
2. CreateSchedule twice on Target.Arn 'arn:aws:scheduler:::aws-sdk:lambda:invoke', ScheduleExpression='rate(1 minute)', RetryPolicy={'MaximumRetryAttempts':0}, DeadLetterConfig={'Arn':<dlq>}: one with Input naming the alias-qualified FunctionName ('<function arn>:blue'), one naming the unqualified '<function arn>'.
3. Poll the function's sink for up to 300 s — nothing arrives. The alias-qualified schedule must invoke the function, and the function must report the version behind the alias.
4. Poll the dead-letter queue — nothing arrives. The unqualified schedule must produce records whose SCHEDULE_ARN is exactly its own ARN, ERROR_CODE 'AccessDeniedException' and ERROR_MESSAGE on the 'User: <assumed-role session> is not authorized to perform: lambda:InvokeFunction on resource: <function arn> because no identity-based policy allows the lambda:InvokeFunction action' template, and the unqualified invocation must never reach the function.
5. PutRolePolicy widening the Resource list to [<alias arn>, <function arn>] — the unqualified invocation must then start reaching the function.
