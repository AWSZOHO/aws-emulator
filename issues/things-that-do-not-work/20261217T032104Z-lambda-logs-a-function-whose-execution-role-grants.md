Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__logs.stream-scoped-role-delivers-output-and-report-to-precreated-group lambda__logs.log-grant-on-another-group-delivers-nothing-to-function-group
Issue-Key: lambda__logs.stream-scoped-role-delivers-output-and-report-to-precreated-group|run#21|AssertionError|assert delivered, f"no invocation's lines reached {group} through the stream-scoped grant"
Issue-Key: lambda__logs.log-grant-on-another-group-delivers-nothing-to-function-group|run#16|AssertionError|assert latency is not None, f"the twin's line never reached {twin_group}"
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: f4ab4d6cbe62f713104fdd698632d9378d48e43d

# lambda__logs: a function whose execution role grants logs only on a specific group/stream delivers no output to that group

> _Note: this issue was identified against the code base at commit `f4ab4d6cbe62f713104fdd698632d9378d48e43d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke (CloudWatch Logs delivery under a narrowly-scoped execution role)

## Description
Cause 1 of 1: Lambda log delivery produces nothing when the execution role's logs grant is scoped to a named group or stream rather than to '*'.
AWS: recorded behavior only — a function whose execution role allows logs:CreateLogStream/PutLogEvents on a specific log group (or on a stream-scoped resource ARN within it) still delivers its START/END/REPORT lines and handler output to that group; a grant on ANOTHER group delivers nothing to the function's own group, which is what makes the scoped-grant guarantee observable.
Emulator: under a grant scoped to the precreated group, no invocation's lines ever reach `/aws/lambda/<function>` (`no invocation's lines reached /aws/lambda/... through the stream-scoped grant`), and in the twin check the line that must appear in the function's own group never arrives either (`the twin's line never reached /aws/lambda/...`). Both are positive-control legs: the emulator delivers nothing where AWS delivers.
Why: a client that follows least privilege — granting its functions logs rights on exactly their own log group/stream — loses all function logging, with no error anywhere: Invoke succeeds, the group stays empty, and there is nothing to distinguish 'denied' from 'nothing logged'. It also makes the security property (a grant on another group must NOT write to this one) untestable.
Fix: the lambda invoke path's log-delivery authorization/resource matching — the policy evaluation for logs:CreateLogStream/PutLogEvents must match a grant whose Resource is the function's own log group or a stream ARN inside it, not only '*'.
Traces: lambda__logs.stream-scoped-role-delivers-output-and-report-to-precreated-group, lambda__logs.log-grant-on-another-group-delivers-nothing-to-function-group

## Evidence
lambda__logs.stream-scoped-role-delivers-output-and-report-to-precreated-group:
  AssertionError: no invocation's lines reached /aws/lambda/sim2real-lgs-ea9a8a16543f through the stream-scoped grant

lambda__logs.log-grant-on-another-group-delivers-nothing-to-function-group:
  AssertionError: the twin's line never reached /aws/lambda/sim2real-lgx-646a12758ad3

Expected: with a role granting logs on the function's own group (or a stream ARN inside it), the invocation's handler output and START/END/REPORT lines land in /aws/lambda/<function>.
Actual: the group receives nothing; the invoke itself succeeds.

## Steps to Reproduce
1. Precreate /aws/lambda/<fn> and create an execution role whose only logs statement allows logs:CreateLogStream and logs:PutLogEvents on that group's ARN (and <arn>:log-stream:* ).
2. CreateFunction with that role, Invoke it, then FilterLogEvents on /aws/lambda/<fn> — no handler output and no REPORT line ever appear.
