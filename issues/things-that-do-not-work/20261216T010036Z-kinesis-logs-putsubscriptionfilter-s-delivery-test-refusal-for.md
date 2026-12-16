Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis__logs.kinesis-subscription-filter-rejected-until-role-may-put-records
Issue-Key: kinesis__logs.kinesis-subscription-filter-rejected-until-role-may-put-records|run#22|AssertionError|assert got == expected, f"a filter whose role may not put records answered {got!r}, expected {expected!r}"
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: e73b465feab967013af5b77506cedb3822d73865

# kinesis__logs: PutSubscriptionFilter's delivery-test refusal for a role without kinesis:PutRecord carries an IAM authorization sentence instead of AWS's fixed test-message text

> _Note: this issue was identified against the code base at commit `e73b465feab967013af5b77506cedb3822d73865`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutSubscriptionFilter

## Description
One net-new root cause, grounded in the single failing check listed under the `kinesis__logs` heading. Open issue 20261215T203040Z-kinesis-lambda-logs-putsubscriptionfilter-s-delivery-test-refusal.md describes the same behaviour but carries only the `kinesis__lambda__logs` check's replay key, and this check is not marked owned by it or by any other open issue, so it is filed here. This surface has also been filed and closed repeatedly in BOTH directions (fixed: 20261208T071245Z-kinesis-logs-logs-putsubscriptionfilter-delivery-test-refusal-for-a-role.md and 20261208T053524Z-kinesis-lambda-logs-logs-putsubscriptionfilter-a-delivery-role-without-kinesis-putrecord.md asked for AWS's fixed sentence; 20261204T222527Z-kinesis-logs-logs-putsubscriptionfilter-answers-the-kinesis-putrecord-authorization-sentence.md and 20261207T184846Z / 20261212T120140Z asked for the authorization sentence). The emulator currently emits the authorization sentence and this check records the fixed sentence, so the earlier fix did not hold.

Cause 1 of 1: the refusal message is emulator-authored IAM prose instead of AWS's fixed delivery-test sentence.
  AWS: Smithy (com.amazonaws.cloudwatchlogs#Logs_20140328): PutSubscriptionFilter takes logGroupName, filterName, filterPattern, destinationArn (required) and roleArn, and models InvalidParameterException (client error, HTTP 400) among its errors. The model does not state message text, so for the text this is recorded behavior only: when the given roleArn cannot deliver to the named Kinesis stream, CloudWatch Logs refuses with HTTP 400 InvalidParameterException and the message `Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state.` The whole message is FIXED text with NO variable parts — AWS deliberately names neither the role, nor the stream, nor the action, nor the real reason the test delivery failed. The refused filter must also not be attached to the log group.
  Emulator: status 400 and error code InvalidParameterException are right, but the message is `Could not deliver test message to specified Kinesis stream. User: arn:aws:sts::<account>:assumed-role/<role-name>/CloudWatchLogsSubscriptionDelivery is not authorized to perform: kinesis:PutRecord on resource: arn:aws:kinesis:<region>:<account>:stream/<stream-name> because no identity-based policy allows the kinesis:PutRecord action`. Only the first sentence is AWS's; the rest is an IAM authorization sentence AWS never emits for this refusal. (Fixed text the emulator adds: `User: `, ` is not authorized to perform: `, ` on resource: `, ` because no identity-based policy allows the `, ` action`; the values interpolated into it come from the request and emulator state — the assumed-role ARN derived from the request's roleArn, the stream ARN from the request's destinationArn, and the action name. None of it belongs in the response.)
  Why: a client that matches the refusal message — the only way to tell a destination-delivery refusal from PutSubscriptionFilter's other InvalidParameterException causes, since the code is shared — does not recognise the refusal, and anything that logs or surfaces the message leaks a role ARN, a stream ARN and authorization detail that real CloudWatch Logs withholds. The divergence is in the fixed text, not a per-run value.
  Fix: the PutSubscriptionFilter handler's destination delivery-test step — the branch that formats the InvalidParameterException after the test delivery to the Kinesis destination fails must emit AWS's fixed sentence instead of propagating the underlying IAM authorization message.
  Traces: kinesis__logs.kinesis-subscription-filter-rejected-until-role-may-put-records.

## Evidence
Check kinesis__logs.kinesis-subscription-filter-rejected-until-role-may-put-records, verdict mismatch.
Assertion: `assert got == expected, f"a filter whose role may not put records answered {got!r}, expected {expected!r}"`.
AssertionError: a filter whose role may not put records answered ('InvalidParameterException', 'Could not deliver test message to specified Kinesis stream. User: arn:aws:sts::<account>:assumed-role/<role>/CloudWatchLogsSubscriptionDelivery is not authorized to perform: kinesis:PutRecord on resource: arn:aws:kinesis:<region>:<account>:stream/<stream> because no identity-based policy allows the kinesis:PutRecord action'), expected ('InvalidParameterException', 'Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state.').
Expected (HTTP 400): code InvalidParameterException, message exactly `Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state.` — entirely fixed text.
Actual (HTTP 400): code InvalidParameterException (correct), message as above with the kinesis:PutRecord authorization sentence appended. The role, stream and account values shown are per-run; the divergence is the appended fixed text itself.

## Steps to Reproduce
1. Create a Kinesis stream with ShardCount=1 (PROVISIONED) and wait for it to be ACTIVE.
2. Create a CloudWatch Logs log group.
3. Create an IAM role trusted by logs.amazonaws.com with NO identity-based policy granting kinesis:PutRecord.
4. Call logs PutSubscriptionFilter(logGroupName=<group>, filterName=<name>, filterPattern='', destinationArn=<stream ARN>, roleArn=<the un-permissioned role>).
5. Observe HTTP 400 InvalidParameterException whose message appends the kinesis:PutRecord IAM authorization sentence instead of AWS's fixed `... Check if the given Kinesis stream is in ACTIVE state.`; DescribeSubscriptionFilters must still show no filter on the group.
6. Replay: kinesis__logs.kinesis-subscription-filter-rejected-until-role-may-put-records.
