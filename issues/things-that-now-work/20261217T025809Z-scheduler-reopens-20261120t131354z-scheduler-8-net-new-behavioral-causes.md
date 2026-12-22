Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: scheduler.cron-field-count-outside-five-or-six-rejected
Issue-Shape-Id: com.amazonaws.scheduler#AWSChronosService
Issue-Key: scheduler|CreateSchedule|ValidationException
Issue-Finder-Service: com.amazonaws.scheduler#AWSChronosService
Issue-Trace-Services: com.amazonaws.scheduler#AWSChronosService
Issue-Commit: 8c51e8625d8880c2e9c63109ee2eba8eda305a6f

# REOPENS 20261120T131354Z-scheduler-8-net-new-behavioral-causes-three-requests.md: its fix left CreateSchedule refusing a legal five-field cron() expression with ValidationException "Invalid Schedule Expression"

> _Note: this issue was identified against the code base at commit `8c51e8625d8880c2e9c63109ee2eba8eda305a6f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
REOPENS 20261120T141116Z/20261120T131354Z-scheduler-8-net-new-behavioral-causes-three-requests.md: its fix left the call refused. That issue's Cause 1 tightened the cron validation in the Scheduler schedule-expression parser (the cross-field day rule, so that `cron(0 12 L * 3#2 *)` is refused); the parser now also refuses a cron() with FIVE fields, which AWS accepts, so a legal expression that previously worked is rejected. This is not a new defect class — it is the same validator, now over-strict in the opposite direction.

Cause 1 of 1: a five-field cron() expression — the form without the optional Year — is refused by CreateSchedule.
AWS: ScheduleExpression's cron() form takes five fields (minutes hours day-of-month month day-of-week) plus an OPTIONAL sixth, Year, so BOTH `cron(15 9 ? * MON *)` and `cron(15 9 ? * MON)` are accepted and round-trip through GetSchedule byte-for-byte as submitted; only a field count outside five-or-six is refused, with HTTP 400 ValidationException whose message is fixed text `Invalid Schedule Expression ` + the ScheduleExpression the request carried + `.` (Smithy: CreateSchedule.ScheduleExpression required, @length 1..256, ValidationException httpError 400; the field-count rule is the schedule-types documentation plus recorded behaviour). A refused expression creates nothing: the following GetSchedule answers ResourceNotFoundException `Schedule ` + the name + ` does not exist.`
Emulator: the six-field form is accepted, but `cron(15 9 ? * MON)` is refused with HTTP 400 ValidationException `Invalid Schedule Expression cron(15 9 ? * MON).` — the check errors out on that unexpected exception before it can even reach the genuinely-invalid seven-field (`cron(15 9 ? * MON * *)`) and four-field (`cron(15 9 ? *)`) cases it was there to assert. The refusal message itself is the right template; the fault is that a legal expression takes it.
Why: the five-field form is the form most Scheduler documentation, console examples and migrated CloudWatch Events rules use. A client submitting it cannot create a schedule at all — a hard, total failure on a valid request — and the negative control (seven fields) becomes indistinguishable from the positive one, so nothing a caller does can tell a typo from a supported form.
Fix: the cron field-count rule in the Scheduler schedule-expression parser reached from the CreateSchedule (and UpdateSchedule) handler — accept five fields and six fields, refusing only counts outside that range, without reintroducing the regression that issue's Cause 1 closed (an expression stating BOTH day fields must still be refused).
Traces: scheduler.cron-field-count-outside-five-or-six-rejected.

The open issue 20261216T220230Z-scheduler-sqs-6-causes-a-5-field-cron.md reports the identical root cause for `cron(* * * * ?)` under the scheduler__sqs heading. It carries only the scheduler__sqs replay keys — the replay report does NOT mark this check as owned by it — so this check must be re-replayed here, and the two will very likely close together.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator: service scheduler 201/210 (96%) with 9 failures; this check is reported as an [error], not a mismatch, because the unexpected refusal escapes as a botocore exception.

scheduler.cron-field-count-outside-five-or-six-rejected
  accepted-case expressions: 'cron(15 9 ? * MON *)' (six fields, with Year) and 'cron(15 9 ? * MON)' (five fields, no Year) — each created as Name=<n>, State='DISABLED', FlexibleTimeWindow={'Mode':'OFF'}, Target={'Arn': <queue arn>, 'RoleArn': <role allowed sqs:SendMessage on it>}, and each expected to read back from GetSchedule with ScheduleExpression byte-identical to what was sent.
  refused-case expressions (never reached): 'cron(15 9 ? * MON * *)' and 'cron(15 9 ? *)', each expected ('ValidationException', 'Invalid Schedule Expression <expression>.') followed by GetSchedule -> ('ResourceNotFoundException', 'Schedule <name> does not exist.').
  actual: botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the CreateSchedule operation: Invalid Schedule Expression cron(15 9 ? * MON).

The same over-strict rule shows up with a different expression under another heading: lambda__scheduler.cron-seven-field-expression-rejected-while-five-and-six-field-crons-invoke-lambda errors with 'Invalid Schedule Expression cron(42 2 17 12 ?).' (also five fields). Schedule names, queue ARNs and the hour/minute values are per-run; the requirement is that a five-field cron() is accepted and stored verbatim.

## Steps to Reproduce
1. Boot the emulator. Create an SQS queue and an IAM role trusting scheduler.amazonaws.com with an inline policy allowing sqs:SendMessage on that queue (retry CreateSchedule while it answers the 'must allow AWS EventBridge Scheduler to assume the role' ValidationException).
2. CreateSchedule(Name=<a>, ScheduleExpression='cron(15 9 ? * MON *)', State='DISABLED', FlexibleTimeWindow={'Mode':'OFF'}, Target={'Arn': <queue arn>, 'RoleArn': <role arn>}) — accepted today; GetSchedule(Name=<a>) must echo the expression unchanged.
3. CreateSchedule(Name=<b>, ScheduleExpression='cron(15 9 ? * MON)', same otherwise) — observe HTTP 400 ValidationException 'Invalid Schedule Expression cron(15 9 ? * MON).'; it must be ACCEPTED and GetSchedule(Name=<b>) must echo 'cron(15 9 ? * MON)' unchanged.
4. CreateSchedule with 'cron(15 9 ? * MON * *)' (seven fields) and with 'cron(15 9 ? *)' (four fields) must each be refused with ValidationException 'Invalid Schedule Expression <expression>.', and GetSchedule on those names must answer ResourceNotFoundException 'Schedule <name> does not exist.'
5. Regression guard for the reopened issue: 'cron(0 12 L * 3#2 *)' (both day fields stated) must still be refused, while 'cron(0 12 L * ? *)', 'cron(0 12 ? * L *)', 'cron(0 12 3W * ? *)' and 'cron(0 12 ? * 3#2 *)' must still be accepted.
6. ListSchedules(NamePrefix=...) must list every accepted schedule from steps 2-3.
