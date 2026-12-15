Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecr__ecs__logs.logs-subscription-filter-without-permission-does-not-deliver
Issue-Key: cloudwatch__ecr__ecs__logs.logs-subscription-filter-without-permission-does-not-deliver|run#17|AssertionError|assert bad_msg.startswith(prefix) and bad_msg.endswith(suffix), (
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: b006873fce845f6fbc5b88a639e851f365f8a4f5

# cloudwatch__ecr__ecs__logs: PutSubscriptionFilter's test-delivery refusal for a role without kinesis:PutRecord carries the stream-state message instead of AWS's IAM authorization message (1 cause)

> _Note: this issue was identified against the code base at commit `b006873fce845f6fbc5b88a639e851f365f8a4f5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutSubscriptionFilter

## Description
ONE root cause, grounded in 1 failing check. No open issue carries this replay key and the suite marks the check neither OWNED nor ALREADY FILED; the service's other filed issues (all status fixed, e.g. 20261111T030649Z-cloudwatch-ecr-ecs-logs-an-ecs-task-whose.md) concern ECS task/awslogs behaviour, not this refusal text.

Cause 1 of 1: PutSubscriptionFilter correctly refuses a Kinesis destination whose roleArn is not permitted to write to the stream, but the refusal message is the generic "stream is not ACTIVE" fallback instead of the IAM authorization denial AWS reports, so the refusal names no principal, action or resource. Failing check for this cause: cloudwatch__ecr__ecs__logs.logs-subscription-filter-without-permission-does-not-deliver.

AWS: Smithy (logs-20140328, PutSubscriptionFilter) input logGroupName/filterName/filterPattern/destinationArn required, roleArn optional; modelled errors InvalidOperationException, InvalidParameterException, LimitExceededException, OperationAbortedException, ResourceNotFoundException (all client, httpError 400) and ServiceUnavailableException (500). The model does not state the message text, so the text below is recorded behavior only. CloudWatch Logs validates the destination synchronously at PutSubscriptionFilter time: it assumes the given role and puts a test record on the stream. When the role's identity-based policy does not allow kinesis:PutRecord on that stream, the call is refused HTTP 400 with Error.Code InvalidParameterException and the message

  "Could not deliver test message to specified Kinesis stream. User: arn:aws:sts::<account-id>:assumed-role/<role-name>/<session-name> is not authorized to perform: kinesis:PutRecord on resource: <stream-arn> because no identity-based policy allows the kinesis:PutRecord action"

Fixed text of that message: "Could not deliver test message to specified Kinesis stream. User: ", then " is not authorized to perform: kinesis:PutRecord on resource: ", then " because no identity-based policy allows the kinesis:PutRecord action". Variable parts taken from the request and from state: <account-id> (the caller's account), <role-name> (the last path element of the request's roleArn), <session-name> (the per-call assumed-role session CloudWatch Logs opens — a per-run value, not part of the requirement) and <stream-arn> (the request's destinationArn). The stream-state wording ("Check if the given Kinesis stream is in ACTIVE state.") belongs to a different failure class: a destination stream that is not ACTIVE.

Emulator: the status and error code are right (400 / InvalidParameterException) but the message is "Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state." for a stream that is ACTIVE and a role that simply has no kinesis:PutRecord grant. The authorization clause is absent entirely — no assumed-role principal, no action, no resource ARN, no "because no identity-based policy allows ..." tail. The check's positive control (an identical filter whose role IS granted kinesis:PutRecord on the stream) is accepted and delivers, so the emulator does evaluate the grant well enough to refuse; only the composed message diverges.

Why: the refusal is the only signal a client gets, and it points at the wrong cause. An operator or IaC tool wiring a subscription filter is told to check the stream's state — which is ACTIVE — and is never told that the delivery role is missing kinesis:PutRecord on that specific stream ARN, so the real fix (attaching the policy) is never found. Automation and runbooks that key off the "is not authorized to perform: kinesis:PutRecord" clause to repair the role's policy never fire, and log-streaming pipelines stay silently unwired.

Fix: the logs PutSubscriptionFilter handler's destination validation — the test-delivery path that evaluates the roleArn's identity-based policy against kinesis:PutRecord on the destinationArn must compose the authorization-denial message (fixed text above, with account id, role name, assumed-role session and stream ARN filled in) and must only emit the ACTIVE-state sentence when the destination stream is genuinely not ACTIVE.

Traces: cloudwatch__ecr__ecs__logs.logs-subscription-filter-without-permission-does-not-deliver.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against the booted emulator: 1297/1457 passed (89.0%), 126 mismatched, 34 errored, bootstrap_signal false. Service heading cloudwatch__ecr__ecs__logs: 11/13 (85%), 1 failed.

  #### [mismatch] cloudwatch__ecr__ecs__logs.logs-subscription-filter-without-permission-does-not-deliver
  AssertionError: PutSubscriptionFilter must say 'Could not deliver test message to specified Kinesis stream. User: arn:aws:sts::<account>:assumed-role/<role-name>/'<session>' is not authorized to perform: kinesis:PutRecord on resource: <stream-arn> because no identity-based policy allows the kinesis:PutRecord action', got 'Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state.'

Expected (AWS): HTTP 400, Error.Code InvalidParameterException, message "Could not deliver test message to specified Kinesis stream. User: arn:aws:sts::<account-id>:assumed-role/<role-name>/<session-name> is not authorized to perform: kinesis:PutRecord on resource: <stream-arn> because no identity-based policy allows the kinesis:PutRecord action".
Actual (emulator): HTTP 400, Error.Code InvalidParameterException, message "Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state."
The account id, generated role name, generated stream name/ARN and the assumed-role session name are per-run values filling the template; the defect is the missing IAM authorization clause, not any of those values.
Smithy consulted: logs-20140328 PutSubscriptionFilter input members and its modelled error set (InvalidParameterException, client, httpError 400); the model carries no message text, so the sentence is recorded behavior only.

## Steps to Reproduce
1. kinesis CreateStream (1 shard) and wait until ACTIVE; note its StreamARN.
2. iam CreateRole trusting logs.amazonaws.com (sts:AssumeRole) and attach NO inline policy — the role has no kinesis:PutRecord grant.
3. logs CreateLogGroup (default STANDARD class).
4. logs PutSubscriptionFilter(logGroupName=<group>, filterName=<name>, filterPattern="", destinationArn=<streamArn>, roleArn=<unpermitted role arn>).
5. Observe the refusal: expected HTTP 400 InvalidParameterException whose message starts "Could not deliver test message to specified Kinesis stream. User: arn:aws:sts::<account>:assumed-role/<role-name>/" and ends " is not authorized to perform: kinesis:PutRecord on resource: <streamArn> because no identity-based policy allows the kinesis:PutRecord action". Observed: the message is "... Check if the given Kinesis stream is in ACTIVE state." although the stream is ACTIVE.
6. Positive control (should keep passing): repeat with a second stream and a role granted kinesis:PutRecord on it — PutSubscriptionFilter is accepted and a PutLogEvents event arrives on that stream.
7. Re-replay the id in trace_ids to confirm the fix.
