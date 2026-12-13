Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__logs.delete-alarms-naming-two-log-alarms-rejected-and-both-queries-survive
Issue-Key: cloudwatch__logs.delete-alarms-naming-two-log-alarms-rejected-and-both-queries-survive|run#16|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: d62632d5afc4df47abfbd2ccd81663059d68714e

# cloudwatch: DeleteAlarms naming two log alarms is refused with an emulator-authored message instead of AWS's "Cannot delete [N] Log Alarms as only one log alarm delete is allowed in single request"

> _Note: this issue was identified against the code base at commit `d62632d5afc4df47abfbd2ccd81663059d68714e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteAlarms

## Description
One net-new root cause in the CloudWatch alarm control plane.

Cause 1 of 1: DeleteAlarms refusing a batch that names MORE THAN ONE log alarm answers the right error code with the emulator's own prose instead of AWS's message for that class.

AWS:      Smithy (cloudwatch 2010-08-01, com.amazonaws.cloudwatch#GraniteServiceVersion20100801): DeleteAlarms.AlarmNames is required, target AlarmNames, @length min 0 max 100; the operation models only ResourceConflict (409) and ResourceNotFound (404), so a batch-composition refusal is the awsQuery common ValidationError with HTTP 400 and code `ValidationError`. Log alarms are the PutLogAlarm/ScheduledQueryConfiguration alarm kind (AlarmTypes=["LogAlarm"]). Recorded behavior for the message: a DeleteAlarms request naming two log alarms is refused whole — nothing is deleted and each alarm's managed Logs scheduled query is left in its existing state — with the message `Cannot delete [N] Log Alarms as only one log alarm delete is allowed in single request`. Its fixed text is `Cannot delete [`, `] Log Alarms as only one log alarm delete is allowed in single request`; the only variable part is N, the number of log alarms named in the request's AlarmNames (2 in the replayed run). Deleting each log alarm on its own succeeds and takes its scheduled query with it (GetScheduledQuery then refuses with ResourceNotFoundException `Scheduled query with identifier <arn> not found`).
Emulator: the call is refused with code `ValidationError`, so the refusal class is recognized, but the message is the emulator's own sentence: `AlarmNames names 2 alarms including a log alarm, and a log alarm cannot be deleted in a batch`. It interpolates the TOTAL AlarmNames count and describes the rule as "a log alarm cannot be deleted in a batch", where AWS's rule (and wording) is that at most one log alarm may be deleted per request and the message counts the LOG alarms, in `[N]` brackets.
Why:      a client, SDK error mapper or CLI user that matches AWS's sentence for this error class never recognizes the refusal, so tooling that branches on the message (retry, surface-to-user, treat-as-fatal) takes the wrong branch; the batch was correctly refused, so the message text is the only thing a caller sees diverge, and it is the only part of the response that carries the rule.
Fix:      DeleteAlarms' batch-composition validation in the CloudWatch crate — specifically the message rendered for the "more than one log alarm in one request" class (count of log alarms, bracketed, and AWS's fixed sentence). Open issue 20261209T104849Z-cloudwatch-5-net-new-causes-deletealarms-log-alarm.md (cause 1) reports the neighbouring but DIFFERENT class — a batch MIXING a log alarm with a metric/composite alarm, whose AWS message is the fixed `Cannot delete log alarms together with metric or composite alarms in the same request` — and its replay keys do not include this check; the all-log-alarm class filed here has its own message with a variable count and is not covered by it.
Traces:   cloudwatch__logs.delete-alarms-naming-two-log-alarms-rejected-and-both-queries-survive (the assertion on the refusal's (code, message) is where the check stops; the downstream assertions — both alarms and both scheduled queries survive the refused batch, and a single-alarm delete removes the alarm and its query — were never reached and are unverified).

## Evidence
Cause 1 — cloudwatch__logs.delete-alarms-naming-two-log-alarms-rejected-and-both-queries-survive [mismatch]

expected (code, message): ('ValidationError', 'Cannot delete [2] Log Alarms as only one log alarm delete is allowed in single request')
actual   (code, message): ('ValidationError', 'AlarmNames names 2 alarms including a log alarm, and a log alarm cannot be deleted in a batch')

From the replay:
  File "check_cloudwatch__logs_delete_alarms_naming_two_log_alarms_rejected_and_both_queries_survive.py", line 152, in run
    assert got == (
  AssertionError: DeleteAlarms naming two log alarms answered ('ValidationError', 'AlarmNames names 2 alarms including a log alarm, and a log alarm cannot be deleted in a batch')

The error code (`ValidationError`) matches; only the message text diverges. Required text for this class: fixed `Cannot delete [` + <number of LOG alarms named in AlarmNames> + `] Log Alarms as only one log alarm delete is allowed in single request`. The `2` in the replayed run is the request-derived count, not part of the template; the emulator additionally counts all AlarmNames entries rather than the log alarms and states a different rule.

## Steps to Reproduce
1. logs.CreateLogGroup with a fresh group name; read its logGroupArn via DescribeLogGroups.
2. iam.CreateRole trusting logs.amazonaws.com and PutRolePolicy allowing logs:StartQuery/StopQuery/GetQueryResults/DescribeLogGroups on that group ARN and <group-arn>:*.
3. cloudwatch.PutLogAlarm twice (two distinct alarm names) with ScheduledQueryConfiguration = {QueryString: 'fields @message | filter @message like /PANIC/', LogGroupIdentifiers: [<group>], ScheduledQueryRoleARN: <role arn>, AggregationExpression: 'count(*)', ScheduleConfiguration: {ScheduleExpression: 'rate(15 minutes)', StartTimeOffset: 900}}, QueryResultsToEvaluate=2, QueryResultsToAlarm=1, Threshold=0.0, ComparisonOperator='GreaterThanThreshold', ActionsEnabled=False.
4. cloudwatch.DescribeAlarms(AlarmNames=[<each>], AlarmTypes=['LogAlarm']) to read each alarm's ScheduledQueryConfiguration.QueryARN, and logs.GetScheduledQuery(identifier=<arn>) to record each query's state.
5. cloudwatch.DeleteAlarms(AlarmNames=[<first log alarm>, <second log alarm>]) and compare the refusal's Error.Code and Error.Message with ('ValidationError', 'Cannot delete [2] Log Alarms as only one log alarm delete is allowed in single request').
6. Then confirm the refused batch changed nothing (both alarms still listed by DescribeAlarms(AlarmTypes=['LogAlarm']), both scheduled queries still in their recorded state), and that DeleteAlarms(AlarmNames=[<one alarm>]) succeeds and makes logs.GetScheduledQuery on its QueryARN answer ResourceNotFoundException 'Scheduled query with identifier <query-arn> not found'.
