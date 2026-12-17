Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis__logs.subscription-naming-a-destination-arn-before-it-exists-rejected-until-it-is-created kinesis__logs.subscription-filter-to-deleted-destination-arn-rejected-until-recreated
Issue-Key: kinesis__logs.subscription-naming-a-destination-arn-before-it-exists-rejected-until-it-is-created|_refusal#25|AssertionError|raise AssertionError(f"expected a refusal, but the call was accepted: {result!r}")
Issue-Key: kinesis__logs.subscription-filter-to-deleted-destination-arn-rejected-until-recreated|_refused#31|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {got!r}")
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e

# kinesis__logs: PutSubscriptionFilter accepts a destinationArn naming a cross-account destination that does not exist (never created, or deleted) instead of refusing it with ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutSubscriptionFilter

## Description
Cause 1 of 1: a CloudWatch Logs subscription filter whose destinationArn names a logs *destination* that does not exist is created instead of refused.
AWS: PutSubscriptionFilter resolves destinationArn before it stores the filter. When the ARN is of the destination form (arn:<partition>:logs:<region>:<account>:destination:<name>) and no such destination exists — because it was never created, or because DeleteDestination removed it — the call is refused with ResourceNotFoundException and the fixed message "The specified destination does not exist." (no variable part), and DescribeSubscriptionFilters on the log group still reports no filters. Only once the destination exists AND its access policy allows logs:PutSubscriptionFilter for the caller does the identical call succeed; without a destination policy the same call is refused AccessDeniedException with "User with accountId: <account-id> is not authorized to perform: logs:PutSubscriptionFilter on resource: <destination ARN>".
Emulator: the call returns HTTP 200 with an empty body in BOTH situations — for an ARN naming a destination the account has never created, and for the ARN of a destination that was just deleted (DescribeDestinations already reports it gone). The filter is created against a destination that does not exist.
Why: a caller gets a subscription that can never deliver and no error saying why; the ordering guarantee AWS gives (destination first, then policy, then filter) is unobservable, and a mistyped or stale destination ARN is silently accepted. It also means the downstream AccessDeniedException beat — the refusal for a destination that exists but carries no access policy — is never reached, so the whole destination authorization path is untested against the emulator.
Fix: destination resolution in the PutSubscriptionFilter handler — a destination-form destinationArn must be looked up (and its access policy evaluated) before the filter is stored.
Traces: kinesis__logs.subscription-naming-a-destination-arn-before-it-exists-rejected-until-it-is-created, kinesis__logs.subscription-filter-to-deleted-destination-arn-rejected-until-recreated.

## Evidence
Both checks: "expected a refusal, but the call was accepted: {'ResponseMetadata': {'RequestId': '8bbdee8a-2c9c-48d3-ba0c-7e2f1da2a26b', 'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.1', 'content-length': '2', …}, 'RetryAttempts': 0}}" / "the call was expected to be refused but returned {'ResponseMetadata': {'HTTPStatusCode': 200, …, 'content-length': '2', …}}". Expected ('ResourceNotFoundException', 'The specified destination does not exist.') with DescribeSubscriptionFilters(logGroupName) still returning [].
The deleted-destination variant first confirms the destination is gone (DeleteDestination then DescribeDestinations lists nothing under that name) and only then sends the filter, so the ARN is unambiguously unresolvable at the time of the call.

## Steps to Reproduce
1. Create a Kinesis stream and an IAM role that may kinesis:PutRecord on it; create a log group and a log stream.
2. Never-created case: compose dest_arn = arn:aws:logs:<region>:<account>:destination:<a name no PutDestination has used> and call logs.PutSubscriptionFilter(logGroupName=<group>, filterName='to-destination', filterPattern='', destinationArn=dest_arn). Expect ResourceNotFoundException 'The specified destination does not exist.'; observed HTTP 200. Then DescribeSubscriptionFilters(logGroupName=<group>) — expect [].
3. Deleted case: PutDestination(destinationName=<name>, targetArn=<stream ARN>, roleArn=<role ARN>), confirm DescribeDestinations lists it, then DeleteDestination(destinationName=<name>) and confirm DescribeDestinations no longer lists it; re-send the same PutSubscriptionFilter with that destination ARN. Expect the same refusal; observed HTTP 200.
4. Re-create the destination with no access policy and re-send: expect AccessDeniedException 'User with accountId: <account-id> is not authorized to perform: logs:PutSubscriptionFilter on resource: <destination ARN>'; then PutDestinationPolicy allowing the account and re-send to see it succeed.
