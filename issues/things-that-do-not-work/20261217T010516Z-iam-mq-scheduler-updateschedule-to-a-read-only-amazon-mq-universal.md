Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__mq__scheduler.update-schedule-to-read-only-mq-target-rejected-keeps-original-target
Issue-Key: iam__mq__scheduler.update-schedule-to-read-only-mq-target-rejected-keeps-original-target|run#21|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.mq#mq com.amazonaws.scheduler#AWSChronosService
Issue-Commit: 083a48e06356866d50ffb75c8202cbaa7f700ff0

# UpdateSchedule to a read-only Amazon MQ universal target never resolves, so the original target is never shown to be kept

> _Note: this issue was identified against the code base at commit `083a48e06356866d50ffb75c8202cbaa7f700ff0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateSchedule

## Description
Cause 1 of 1: an UpdateSchedule that retargets a schedule at an Amazon MQ universal target the execution role may only read never produces its outcome.
AWS: UpdateSchedule with a universal target whose action the schedule's execution role cannot perform is refused with HTTP 400 and a `ValidationException` naming the target/role problem (fixed text per that error class; the target ARN and role ARN come from the request), and GetSchedule still reports the schedule's original target — the rejected update does not partially apply. Smithy (scheduler): UpdateSchedule models ValidationException, ConflictException and ResourceNotFoundException; the universal-target rule's wording is recorded behavior only.
Emulator: the check never reaches a verdict — its process is killed at the suite's 60s budget (`Error: Check timed out after 60.0s`), so neither the refusal nor the preservation of the original target is produced.
Why: a client that updates a schedule's universal target and then reads it back hangs instead of receiving either the refusal AWS gives or the unchanged schedule.
Fix: the scheduler UpdateSchedule handler's universal-target validation path and the Amazon MQ target resolution it depends on.
Traces: iam__mq__scheduler.update-schedule-to-read-only-mq-target-rejected-keeps-original-target.

## Evidence
Expected (AWS): HTTP 400 `ValidationException` for the read-only MQ universal target, with GetSchedule still reporting the original target.
Actual (emulator): `Error: Check timed out after 60.0s` — no refusal and no read-back is ever produced.

## Steps to Reproduce
1. Create an Amazon MQ broker and a Scheduler schedule with a working universal target and an execution role.
2. Call UpdateSchedule to point the schedule at an MQ universal target action the execution role may only read.
3. Observe that the call neither returns the ValidationException nor leaves an observable schedule state within the window.
