Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__scheduler.cron-seven-field-expression-rejected-while-five-and-six-field-crons-invoke-lambda
Issue-Key: lambda__scheduler|CreateSchedule|ValidationException
Issue-Finder-Service: com.amazonaws.scheduler#AWSChronosService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.scheduler#AWSChronosService
Issue-Commit: 8c51e8625d8880c2e9c63109ee2eba8eda305a6f

# REOPENS 20261120T131354Z-scheduler-8-net-new-behavioral-causes-three-requests.md (lambda__scheduler): its fix left CreateSchedule refusing a legal five-field cron() expression with ValidationException "Invalid Schedule Expression"

> _Note: this issue was identified against the code base at commit `8c51e8625d8880c2e9c63109ee2eba8eda305a6f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
REOPENS 20261120T131354Z-scheduler-8-net-new-behavioral-causes-three-requests.md: its fix left the call refused. That issue's Cause 1 tightened the Scheduler cron validator (the cross-field day rule) and the validator now also refuses a cron() with FIVE fields, a form AWS accepts.

Cause 1 of 1: CreateSchedule refuses a five-field cron() expression, so a Lambda-target schedule built on the five-field form cannot be created at all.
AWS: ScheduleExpression's cron() form takes five fields (minutes hours day-of-month month day-of-week) plus an OPTIONAL sixth, Year. A five-field cron such as `cron(42 2 17 12 ?)` and its six-field twin are both accepted, stored verbatim and fire; only a field count outside five-or-six is refused, with HTTP 400 ValidationException whose message is fixed text `Invalid Schedule Expression ` + the ScheduleExpression the request carried + `.` (Smithy: CreateSchedule.ScheduleExpression required, @length 1..256, ValidationException httpError 400; the field-count rule is the schedule-types documentation plus recorded behaviour). The refused seven-field expression creates nothing, while the five- and six-field schedules each invoke the target Lambda at their occurrence.
Emulator: `cron(42 2 17 12 ?)` is refused with HTTP 400 ValidationException `Invalid Schedule Expression cron(42 2 17 12 ?).`, which escapes the check as an unhandled botocore exception before the seven-field negative case or any Lambda invocation can be observed. The message template itself is correct; the fault is that a legal expression takes it.
Why: the five-field form is what most Scheduler documentation and migrated CloudWatch Events rules use, so a client submitting it cannot create the schedule at all; and because the legal and illegal forms are now refused identically, nothing a caller sees distinguishes a typo from a supported form.
Fix: the cron field-count rule in the Scheduler schedule-expression parser reached from the CreateSchedule (and UpdateSchedule) handler — accept five and six fields, refuse only counts outside that range, while keeping the both-day-fields refusal that the reopened issue's Cause 1 introduced.
Traces: lambda__scheduler.cron-seven-field-expression-rejected-while-five-and-six-field-crons-invoke-lambda.

The same root cause is reported for other expressions under two other headings: open 20261216T220230Z-scheduler-sqs-6-causes-a-5-field-cron.md (Cause 1, `cron(* * * * ?)`, scheduler__sqs keys only) and the scheduler-heading check scheduler.cron-field-count-outside-five-or-six-rejected, filed alongside this one. The replay report marks this check neither ALREADY FILED nor OWNED, so it must be re-replayed here.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator: service lambda__scheduler 31/34 (91%) with 3 failures; this one is reported as an [error] because the unexpected refusal escapes as a botocore exception.

lambda__scheduler.cron-seven-field-expression-rejected-while-five-and-six-field-crons-invoke-lambda
  setup: a Lambda function and an execution role trusting scheduler.amazonaws.com allowed lambda:InvokeFunction on it; three schedules — a five-field cron, its six-field twin and a seven-field form.
  expected: the five- and six-field crons are accepted, round-trip through GetSchedule unchanged and each invokes the function at its occurrence; only the seven-field expression is refused with ValidationException 'Invalid Schedule Expression <expression>.' and creates nothing.
  actual:   botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the CreateSchedule operation: Invalid Schedule Expression cron(42 2 17 12 ?).

The sibling check under the scheduler heading fails the same way with a different five-field expression: 'Invalid Schedule Expression cron(15 9 ? * MON).' The day/month/hour values and function names are per-run; the requirement is that a five-field cron() is accepted and stored verbatim.

## Steps to Reproduce
1. Boot the emulator. Create a Lambda function and an IAM role trusting scheduler.amazonaws.com with an inline policy allowing lambda:InvokeFunction on it (retry CreateSchedule while it answers the 'must allow AWS EventBridge Scheduler to assume the role' ValidationException).
2. CreateSchedule(ScheduleExpression='cron(42 2 17 12 ?)' — five fields, FlexibleTimeWindow={'Mode':'OFF'}, Target={'Arn': <function arn>, 'RoleArn': <role arn>}) — observe HTTP 400 ValidationException 'Invalid Schedule Expression cron(42 2 17 12 ?).'; it must be ACCEPTED, GetSchedule must echo the expression unchanged, and the occurrence must invoke the function.
3. CreateSchedule with the six-field twin ('cron(42 2 17 12 ? <year>)') — accepted today; it must stay accepted and also invoke the function.
4. CreateSchedule with the seven-field form must be refused with ValidationException 'Invalid Schedule Expression <expression>.' and GetSchedule on that name must answer ResourceNotFoundException 'Schedule <name> does not exist.'
5. Regression guard for the reopened issue: 'cron(0 12 L * 3#2 *)' must still be refused while each single-wildcard control ('cron(0 12 L * ? *)', 'cron(0 12 ? * L *)', 'cron(0 12 3W * ? *)', 'cron(0 12 ? * 3#2 *)') stays accepted.
