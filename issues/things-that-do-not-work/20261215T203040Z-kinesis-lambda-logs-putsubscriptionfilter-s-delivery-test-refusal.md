Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis__lambda__logs.function-group-subscription-rejected-while-feed-role-lacks-put-record
Issue-Key: kinesis__lambda__logs.function-group-subscription-rejected-while-feed-role-lacks-put-record|run#21|AssertionError|assert (code, message) == ("InvalidParameterException", expected), (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.kinesis#Kinesis_20131202 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: cbc07e05d72ff6acd76ee32847f259ce393ba69e

# kinesis__lambda__logs: PutSubscriptionFilter's delivery-test refusal for a role without kinesis:PutRecord carries an IAM authorization sentence instead of AWS's fixed test-message text

> _Note: this issue was identified against the code base at commit `cbc07e05d72ff6acd76ee32847f259ce393ba69e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutSubscriptionFilter

## Description
One net-new root cause, grounded in the single failing check listed under the `kinesis__lambda__logs` heading. This surface has been filed and closed repeatedly in both directions (fixed: 20261208T053524Z-kinesis-lambda-logs-logs-putsubscriptionfilter-a-delivery-role-without-kinesis-putrecord.md, 20261208T071245Z-kinesis-logs-logs-putsubscriptionfilter-delivery-test-refusal-for-a-role.md, 20261204T222527Z-kinesis-lambda-logs-logs-putsubscriptionfilter-on-a-function-log-group-answers.md; open: 20261127T155721Z-iam-kinesis-lambda-logs-logs-putsubscriptionfilter-does-not-probe-the-destination-with.md). None of them covers this failure now: the call IS refused with the right code, only the message text diverges, and the check is not marked owned by any open issue.

Cause 1 of 1: the refusal message is emulator-authored IAM prose instead of AWS's fixed delivery-test sentence.
  AWS: Smithy — logs PutSubscriptionFilter takes `logGroupName`, `filterName`, `filterPattern`, `destinationArn` (all required) and `roleArn`, and models `InvalidParameterException` (client, HTTP 400) among its errors. Recorded behavior: when the given `roleArn` cannot deliver to the named Kinesis stream, CloudWatch Logs refuses the call with HTTP 400 `InvalidParameterException` and the fixed message `Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state.` The whole message is fixed text — it has NO variable parts: AWS does not name the role, the stream, the action or the reason, whatever the actual delivery-test failure was. The refused filter must also not be attached to the log group.
  Emulator: the status and the error code are right (`InvalidParameterException`), but the message is `Could not deliver test message to specified Kinesis stream. User: arn:aws:sts::<account>:assumed-role/<delivery-role-name>/CloudWatchLogsSubscriptionDelivery is not authorized to perform: kinesis:PutRecord on resource: arn:aws:kinesis:<region>:<account>:stream/<stream-name> because no identity-based policy allows the kinesis:PutRecord action` — the first sentence is AWS's, the remainder is an IAM authorization sentence AWS never emits here. (Fixed text in that remainder: `User: `, ` is not authorized to perform: `, ` on resource: `, ` because no identity-based policy allows the `, ` action`; the values interpolated into it come from the request and emulator state: the assumed-role ARN built from the request's `roleArn`, the stream ARN from the request's `destinationArn`, and the action name. None of it belongs in the response.)
  Why: a client that matches on the refusal message — the documented way to tell a destination-delivery refusal from the other InvalidParameterException causes PutSubscriptionFilter can raise — does not recognise the refusal, and anything that logs or surfaces the message leaks a role ARN, stream ARN and authorization detail that real CloudWatch Logs deliberately withholds. The divergence is in the fixed text of the message, not in a per-run value.
  Fix: the PutSubscriptionFilter handler's destination delivery-test step — the branch that formats the InvalidParameterException message after the test delivery to the Kinesis destination fails must emit AWS's fixed sentence rather than propagating the underlying IAM authorization message.
  Traces: kinesis__lambda__logs.function-group-subscription-rejected-while-feed-role-lacks-put-record.

## Evidence
Expected (HTTP 400): error code `InvalidParameterException`, message exactly `Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state.`
Actual (HTTP 400): error code `InvalidParameterException` (correct), message `Could not deliver test message to specified Kinesis stream. User: arn:aws:sts::<account>:assumed-role/<delivery-role>/CloudWatchLogsSubscriptionDelivery is not authorized to perform: kinesis:PutRecord on resource: arn:aws:kinesis:<region>:<account>:stream/<stream> because no identity-based policy allows the kinesis:PutRecord action`.
Check assertion: `assert (code, message) == ("InvalidParameterException", expected)` fails with `AssertionError: the filter was refused with ('InvalidParameterException', 'Could not deliver test message to specified Kinesis stream. User: ... because no identity-based policy allows the kinesis:PutRecord action')`.

## Steps to Reproduce
1. Create an IAM role trusted by logs.amazonaws.com with NO identity-based policy (in particular no kinesis:PutRecord).
2. Create a Kinesis stream with one shard and wait for it to be ACTIVE.
3. Create a log group, e.g. /aws/lambda/<function>.
4. Call logs PutSubscriptionFilter with that log group, an empty filterPattern, destinationArn = the stream ARN and roleArn = the un-permissioned role.
5. Observe HTTP 400 InvalidParameterException whose message appends the kinesis:PutRecord IAM authorization sentence instead of AWS's fixed `... Check if the given Kinesis stream is in ACTIVE state.`
6. Replay: kinesis__lambda__logs.function-group-subscription-rejected-while-feed-role-lacks-put-record.
