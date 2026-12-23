Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__mq__scheduler.update-schedule-to-read-only-mq-target-rejected-keeps-original-target
Issue-Key: iam__mq__scheduler.update-schedule-to-read-only-mq-target-rejected-keeps-original-target|run#21|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.scheduler#AWSChronosService
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.mq#mq com.amazonaws.scheduler#AWSChronosService
Issue-Commit: 8a36f247744e85a16e325ba920d064f53ba4fff4

# iam__mq__scheduler: a kept one-time at() schedule with the universal aws-sdk:mq:createTags target never fires, so the MQ configuration is never tagged and the check reaches no verdict

> _Note: this issue was identified against the code base at commit `8a36f247744e85a16e325ba920d064f53ba4fff4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateSchedule

## Description
One net-new behavioral root cause, grounded in the single failing check of the simparity-behavioral-aws-v1 replay (iam__mq__scheduler 1/2, 1 failed).

Cause 1 of 1 — an accepted one-time at() schedule whose Target.Arn is the universal target arn:aws:scheduler:::aws-sdk:mq:createTags never invokes that target, so mq:CreateTags is never called on the configuration and the check is killed by the harness with no verdict (failing check id: iam__mq__scheduler.update-schedule-to-read-only-mq-target-rejected-keeps-original-target).

AWS: Smithy com.amazonaws.scheduler#UpdateSchedule, PUT /schedules/{Name}, success 200 {ScheduleArn}; required members ScheduleExpression, Target and FlexibleTimeWindow; Name @length(min 1, max 64) @pattern ^[0-9a-zA-Z-_.]+$; modeled errors ValidationException (400), ConflictException (409), ResourceNotFoundException (404), ServiceQuotaExceededException (402), ThrottlingException (429), InternalServerException (500). The refusal of a read-only universal target and the invocation side are recorded behavior only: (a) UpdateSchedule that repoints a schedule at a universal target naming a read-only operation is refused 400 ValidationException with the message "Invalid RequestJson provided. Reason <operation> API is not supported." — fixed text "Invalid RequestJson provided. Reason " + " API is not supported.", variable part the target operation name taken from Target.Arn (here the mq operation listConfigurations) — and the refused update changes nothing, so GetSchedule still reports the original Target.Arn, the original Target.Input and the original ScheduleExpression; (b) the surviving ENABLED schedule, created with ScheduleExpression at(<yyyy-mm-ddThh:mm:ss>), ScheduleExpressionTimezone UTC and FlexibleTimeWindow {Mode: OFF}, fires exactly once at that instant, assumes Target.RoleArn and calls the universal target operation arn:aws:scheduler:::aws-sdk:mq:createTags with Target.Input as the request body, so mq:ListTags on the configuration ARN thereafter returns the tag key/value that Input carries alongside the creation-time tags.

Emulator: the check never reaches any of its assertions' failure paths and is terminated — "Error: Check timed out after 60.0s". Every assertion the check makes before its terminal wait (the ValidationException code and message of the refused UpdateSchedule, and the three GetSchedule assertions that the refused update left Target.Arn, Target.Input and ScheduleExpression untouched) raises immediately on failure, so none of them tripped; the only unbounded wait in the check is its closing poll of mq ListTags for the marker tag the kept aws-sdk:mq:createTags schedule must write, which the emulator never produces within the harness budget. Hypothesis: the schedule is accepted and reported but its universal-target occurrence is never dispatched, the same failure family as open issues 20261219T231344Z-batch-scheduler-an-accepted-one-time-at-schedule.md (aws-sdk:batch:tagResource never fires), 20261219T173602Z-scheduler-sqs-an-accepted-one-time-at-schedule.md and 20261209T223752Z-iam-sagemaker-scheduler-sts-a-minimum-privilege-one.md; none of those covers this check, which carries its own replay key and exercises the mq universal target plus the read-only-operation refusal of UpdateSchedule. A second possibility the timeout cannot exclude is that the emulator never makes the newly created scheduler-trusted role assumable, so CreateSchedule stays in the check's bounded ValidationException("...cannot assume...") retry loop; either way nothing the schedule should do is observable.

Why: a client that uses EventBridge Scheduler to drive Amazon MQ API calls gets nothing done and gets no error to react to — the schedule is reported as existing and ENABLED, the refused repoint correctly leaves it alone, yet mq:CreateTags is never invoked, so scheduled tagging/remediation of MQ configurations silently no-ops and no client can distinguish "kept and will fire" from "kept and dead".

Fix: the scheduler crate's invocation engine — the timer that must make a one-time at() occurrence due and the universal-target (arn:aws:scheduler:::aws-sdk:<service>:<operation>) dispatcher that must assume Target.RoleArn and call the named mq operation with Target.Input as its body — and, if the role is the blocker instead, the IAM role-assumability path that CreateSchedule validates Target.RoleArn against. UpdateSchedule's own validation and the no-op-on-refusal semantics are not implicated by the evidence.

Traces: iam__mq__scheduler.update-schedule-to-read-only-mq-target-rejected-keeps-original-target.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1) against this checkout; iam__mq__scheduler 1/2 (50%), 1 failed.

Expected: after the UpdateSchedule to arn:aws:scheduler:::aws-sdk:mq:listConfigurations is refused 400 ValidationException "Invalid RequestJson provided. Reason listConfigurations API is not supported." and GetSchedule still shows Target.Arn arn:aws:scheduler:::aws-sdk:mq:createTags with its original Input, the kept schedule fires at its at() instant and mq list-tags --resource-arn <configuration arn> returns the marker tag key written by that Input ({"scheduled-marker": "<marker>"}) in addition to the creation-time tag — the check allows 200 s for it.

Actual: [mismatch] iam__mq__scheduler.update-schedule-to-read-only-mq-target-rejected-keeps-original-target — Error: Check timed out after 60.0s. No AssertionError was raised, so the refusal assertion (code/message), and the three post-refusal GetSchedule assertions on Target.Arn, Target.Input and ScheduleExpression, were not the failure; the run was still inside the closing `while` that polls mq.list_tags(ResourceArn=cfg_arn) for Tags["scheduled-marker"] == marker when the harness killed it, i.e. the universal mq:createTags target had produced no tag.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. mq create-configuration --engine-type ACTIVEMQ --name <cfg> --tags sim2real=true; note Id and Arn.
3. iam create-role --role-name <r> --assume-role-policy-document '{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"scheduler.amazonaws.com"},"Action":"sts:AssumeRole"}]}' and iam put-role-policy allowing only mq:CreateTags on that configuration ARN.
4. scheduler create-schedule --name <s> --schedule-expression "at(<now+75s>)" --schedule-expression-timezone UTC --flexible-time-window Mode=OFF --target '{"Arn":"arn:aws:scheduler:::aws-sdk:mq:createTags","RoleArn":"<role arn>","Input":"{\"ResourceArn\":\"<cfg arn>\",\"Tags\":{\"scheduled-marker\":\"<marker>\"}}"}' — note whether this needs retries because the role is reported un-assumable.
5. scheduler update-schedule --name <s> with the same shape but Target.Arn arn:aws:scheduler:::aws-sdk:mq:listConfigurations and Input '{"MaxResults":5}' -> expect 400 ValidationException "Invalid RequestJson provided. Reason listConfigurations API is not supported.".
6. scheduler get-schedule --name <s> -> Target.Arn, Target.Input and ScheduleExpression must be unchanged.
7. Poll mq list-tags --resource-arn <cfg arn> -> the scheduled-marker key never appears; AWS adds it once the kept schedule fires.
8. Re-replay the check id in trace_ids.

## Resolution

Cause 1 of 1 was DECLINED as a per-run value: the fire instant the check's own request asks
for.

Neither half of the hypothesis holds against the code base.

The occurrence dispatch for a universal `aws-sdk:<service>:<operation>` target IS implemented,
in `services/service-com-amazonaws-scheduler-awschronosservice/src/state/invocation.rs` (the
invocation clock and `perform`) over `src/state/universal_target.rs` (`universal_call`): it
assumes `Target.RoleArn`, decides the access request the invoked operation publishes over the
resource its own request names, and makes the call in process with `Target.Input` as that
operation's request, reporting a failure through the retry policy and `Target.DeadLetterConfig`.
The call is SIGNED with the emulator's own credential, so it is served on an emulator that
verifies request signatures as well as on one that does not — which
`tests/all/signed_universal_target_invocation.rs` now pins, over a router with request
authentication ON, for a REST service's tag write and an RPC service's.

Nor is the execution role the blocker: a role written by `iam:CreateRole` plus
`iam:PutRolePolicy` is assumable at once, so the `CreateSchedule` of that same suite is served
on its first attempt and no retry loop burns the check's budget.

What the recorded check reaches no verdict on is the lead instant it states: it arms its one
occurrence at `at(now+75s)` while the per-check cap is 60 s, so the instant the request asked
for falls past the whole window in which anything is observable. An `at(<instant>)` occurrence
is due when the caller said and never earlier, so no faithful change makes that check reach its
closing assertion — the same measurement the sibling resolutions
`issues/things-that-now-work/20261218T095935Z-scheduler-sqs-a-one-time-at-schedule-with.md` and
`issues/things-that-now-work/20261206T105849Z-iam-mq-scheduler-after-the-now-correctly-refused.md`
record for this family.

The rule the check's last leg states is pinned by
`tests/all/refused_write_keeps_the_universal_target_firing.rs` (a table over the class of refused
writes, each asserting the refusal's status, code and message and then the occurrence's own
effect in the called service), by `tests/all/universal_target_broker_invocation.rs`, and now by
`tests/all/signed_universal_target_invocation.rs` for the signed front door.
