Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__logs.cfn-metric-filter-name-string-constraints-rejected cloudformation__logs.deploy-logs-log-group-rename-collision-blocks-replacement-rolls-back
Issue-Key: cloudformation__logs.cfn-metric-filter-name-string-constraints-rejected|run#21|AssertionError|assert _masked(reason) == _PATTERN_REASON, f"pattern violation reason: {reason!r}"
Issue-Key: cloudformation__logs.deploy-logs-log-group-rename-collision-blocks-replacement-rolls-back|run#19|AssertionError|assert _in_order(rows, [
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: cced7b0f9e8dd4fd9c40478efb91229198d767df

# cloudformation__logs: 3 causes — the AWS::Logs::MetricFilter FilterName pattern refusal and the AWS::Logs::LogGroup AlreadyExists refusal are both reworded, and a replacement's UPDATE_IN_PROGRESS/UPDATE_FAILED events carry no PhysicalResourceId

> _Note: this issue was identified against the code base at commit `cced7b0f9e8dd4fd9c40478efb91229198d767df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStackEvents

## Description
Three net-new root causes in CloudFormation's AWS::Logs resource handling, all read back through the stack's resource events. Cause count: 3 — all three must be closed before submitting.

Adjacent open issues named so the fixes stay consistent, none of which covers these checks (the replay report marks both checks neither OWNED nor ALREADY FILED): 20261216T084656Z-cloudformation-logs-cloudformation-3-net-new-causes-on-aws-logs.md (its Cause 3 is the missing ' (SDK Attempt Count: 1)' segment of a handler reason — Cause 1 below additionally loses the whole '(Service: …, Status Code: …, Request ID: …)' wrapper, the 'Invalid request provided: <Type>. ' prefix and names the wrong member), and 20261111T003921Z-cloudformation-logs-a-replaced-aws-logs-loggroup-is.md / 20261111T111216Z-cloudformation-logs-a-replacing-update-of-cloudwatch-logs-resources-is.md (replacement event shapes for AWS::Logs::LogGroup).

Cause 1 of 3: the CREATE_FAILED reason for an AWS::Logs::MetricFilter whose FilterName violates the CloudWatch Logs pattern is reworded.
Failing check: cloudformation__logs.cfn-metric-filter-name-string-constraints-rejected.
AWS: Smithy (services/service-com-amazonaws-cloudwatchlogs-logs-20140328/smithy-model/com-amazonaws-cloudwatchlogs-logs-20140328.json) — PutMetricFilter.filterName is @required, @length 1..512, @pattern ^[^:*]*$, and the operation models InvalidParameterException (httpError 400). The CloudFormation resource schema's own FilterName pattern is unanchored, so a name containing ':' passes template validation and is refused by the Logs handler at create. Recorded behavior for the reason text: ResourceStatusReason is 'Resource handler returned message: "Invalid request provided: AWS::Logs::MetricFilter. 1 validation error detected: Value at ''filterNamePrefix'' failed to satisfy constraint: Member must satisfy regular expression pattern: [^:*]* (Service: CloudWatchLogs, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <id>, HandlerErrorCode: InvalidRequest)'. Message rule: every character above is fixed text except the two opaque per-call ids (Request ID, RequestToken) and the attempt count; note AWS names the member 'filterNamePrefix' and echoes NO value.
Emulator: the reason is 'Resource handler returned message: "1 validation error detected: Value ''<the FilterName from the template>'' at ''filterName'' failed to satisfy constraint: Member must satisfy regular expression pattern: [^:*]*" (RequestToken: <id>, HandlerErrorCode: InvalidRequest)' — it drops the 'Invalid request provided: AWS::Logs::MetricFilter. ' prefix, names member 'filterName' and echoes the offending value, and drops the whole '(Service: CloudWatchLogs, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)' service-exception wrapper. Only the HandlerErrorCode and the final RequestToken segment match.
Why: operators and automation parse this reason to recover the wrapped service, HTTP status and request id of the underlying refusal; a reason without the wrapper and with a different member name cannot be parsed at all, and the echoed FilterName leaks a value AWS deliberately omits, so a diff against a recorded baseline never matches.
Fix: the resource-handler error-to-ResourceStatusReason formatter shared by the CloudFormation crate's handlers, plus the AWS::Logs::MetricFilter create path that produces the validation refusal — wrap the Logs InvalidParameterException in the full 'Invalid request provided: <ResourceType>. <service message> (Service: …, Status Code: …, Request ID: …) (SDK Attempt Count: …)' form and reproduce the member name AWS reports.

Cause 2 of 3: the UPDATE_FAILED reason for an AWS::Logs::LogGroup replacement that collides with an existing log group is reworded.
Failing check: cloudformation__logs.deploy-logs-log-group-rename-collision-blocks-replacement-rolls-back.
AWS: Smithy — CreateLogGroup.logGroupName is @required, @length 1..512, @pattern ^[\.\-_/#A-Za-z0-9]+$ and the operation models ResourceAlreadyExistsException (httpError 400). Recorded behavior for the reason text: renaming the group onto a name that already exists fails the replacement's create step with ResourceStatusReason 'Resource handler returned message: "Resource of type ''AWS::Logs::LogGroup'' with identifier ''{"/properties/LogGroupName":"<name>"}'' already exists." (RequestToken: <token>, HandlerErrorCode: AlreadyExists)' — fixed text throughout, with the LogGroupName from the request inside the identifier JSON and the per-call RequestToken as the only other variable; the stack then settles UPDATE_ROLLBACK_COMPLETE and the original log group survives untouched (the emulator already gets the status and the survival right).
Emulator: the reason is 'Resource handler returned message: "The specified log group already exists" (RequestToken: <token>, HandlerErrorCode: AlreadyExists)' — it relays the bare CloudWatch Logs service sentence instead of the resource handler's typed already-exists message, so the resource type and the conflicting identifier are lost.
Why: the identifier JSON is how a client learns WHICH property collided; tooling that surfaces or matches on the standard 'Resource of type … with identifier … already exists.' text (every CloudFormation resource handler emits it) gets an unrecognised string for Logs resources only.
Fix: the AWS::Logs::LogGroup create/replacement path in the CloudFormation resource handler — raise the handler's AlreadyExists refusal with the resource type and the primary-identifier JSON instead of forwarding the service message.

Cause 3 of 3: the replacement's own resource events carry no PhysicalResourceId.
Failing check: cloudformation__logs.deploy-logs-log-group-rename-collision-blocks-replacement-rolls-back (same check, distinct defect).
AWS: recorded behavior only — for the resource being replaced, the UPDATE_IN_PROGRESS event ('Requested update requires the creation of a new physical resource; hence creating one.'), the following UPDATE_FAILED event and the rollback's UPDATE_COMPLETE event all carry the ORIGINAL PhysicalResourceId (the existing log group's name), and the rollback emits no DELETE_* event for it.
Emulator: the UPDATE_IN_PROGRESS row carries an empty PhysicalResourceId ('') and the UPDATE_FAILED row carries none at all (member absent); only the final UPDATE_COMPLETE row reports the original name.
Why: a client correlating DescribeStackEvents rows to physical resources cannot tell which copy — the surviving original or the attempted replacement — each step refers to, so a failed replacement cannot be attributed to a physical resource at all.
Fix: the stack update/rollback orchestration that records resource events (the event writer in the CloudFormation crate's update path) — stamp the resource's current physical id on the in-progress and failed events of a replacement, not only on the terminal one.

Traces: the two behavioral checks named above (one for Cause 1, the same check for Causes 2 and 3).

## Evidence
Cause 1 — check cloudformation__logs.cfn-metric-filter-name-string-constraints-rejected [mismatch], after a positive control with a legal FilterName deploys and the maxLength/minLength refusals pass:
  File "check_cloudformation__logs_cfn_metric_filter_name_string_constraints_rejected.py", line 181, in run
    assert _masked(reason) == _PATTERN_REASON, f"pattern violation reason: {reason!r}"
  expected: 'Resource handler returned message: "Invalid request provided: AWS::Logs::MetricFilter. 1 validation error detected: Value at ''filterNamePrefix'' failed to satisfy constraint: Member must satisfy regular expression pattern: [^:*]* (Service: CloudWatchLogs, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <id>, HandlerErrorCode: InvalidRequest)'
  actual:   'Resource handler returned message: "1 validation error detected: Value ''sim2real-behav-mf-<suffix>:invalid'' at ''filterName'' failed to satisfy constraint: Member must satisfy regular expression pattern: [^:*]*" (RequestToken: <id>, HandlerErrorCode: InvalidRequest)'
  (the check masks only Request ID / RequestToken / SDK Attempt Count; the filter name shown is a per-run generated value, the template is the requirement.)

Causes 2 and 3 — check cloudformation__logs.deploy-logs-log-group-rename-collision-blocks-replacement-rolls-back [mismatch]. The stack reaches UPDATE_ROLLBACK_COMPLETE and the original log group survives with its original creationTime (both already correct). The (ResourceStatus, ResourceStatusReason, PhysicalResourceId) rows recorded for logical id 'Group' diverge:
  File "check_...deploy_logs_log_group_rename_collision_blocks_replacement_rolls_back.py", line 70, in run
  expected, in order:
    ('UPDATE_IN_PROGRESS', 'Requested update requires the creation of a new physical resource; hence creating one.', <original log group name>)
    ('UPDATE_FAILED', 'Resource handler returned message: "Resource of type ''AWS::Logs::LogGroup'' with identifier ''{"/properties/LogGroupName":"<taken name>"}'' already exists." (RequestToken: <token>, HandlerErrorCode: AlreadyExists)', <original log group name>)
    ('UPDATE_COMPLETE', <no reason>, <original log group name>)
  actual:
    ('UPDATE_IN_PROGRESS', 'Requested update requires the creation of a new physical resource; hence creating one.', '')
    ('UPDATE_FAILED', 'Resource handler returned message: "The specified log group already exists" (RequestToken: <token>, HandlerErrorCode: AlreadyExists)', None)
    ('UPDATE_COMPLETE', '', <original log group name>)
  Log group names, request tokens and ids are per-run generated values filling the templates.

## Steps to Reproduce
Cause 1:
1. CreateLogGroup(logGroupName=<group>).
2. CreateStack with one AWS::Logs::MetricFilter on <group> whose FilterName is legal — expect CREATE_COMPLETE and the filter listed by DescribeMetricFilters (positive control, already passing).
3. CreateStack with the same template but FilterName=<name>:invalid (a colon, which the resource schema's unanchored pattern accepts).
4. Wait for the stack to settle, then read the resource's *_FAILED ResourceStatusReason via DescribeStackEvents.
   Expect the full wrapped reason quoted in the evidence ('Invalid request provided: AWS::Logs::MetricFilter. … (Service: CloudWatchLogs, Status Code: 400, Request ID: …) (SDK Attempt Count: …)' with member 'filterNamePrefix' and no echoed value).
   Observed: the bare validation sentence naming 'filterName' and echoing the value, with no prefix and no service wrapper.

Causes 2 and 3:
1. CreateStack with one AWS::Logs::LogGroup whose LogGroupName is <A>; wait CREATE_COMPLETE.
2. Out of band, CreateLogGroup(logGroupName=<taken>) so the name the replacement will create is occupied.
3. UpdateStack with the same template but LogGroupName=<taken> (a create-only change, so a replacement); wait for UPDATE_ROLLBACK_COMPLETE.
4. DescribeStackEvents and collect (ResourceStatus, ResourceStatusReason, PhysicalResourceId) for the log group's logical id.
   Expect UPDATE_IN_PROGRESS → UPDATE_FAILED (AlreadyExists reason naming the resource type and the '{"/properties/LogGroupName":"<taken>"}' identifier) → UPDATE_COMPLETE, every row carrying <A> as PhysicalResourceId and no DELETE_* row for <A>.
   Observed: the AlreadyExists reason is 'The specified log group already exists', and the first two rows carry '' and no PhysicalResourceId.
5. Positive control (already passing): update the same stack to a free name and expect UPDATE_COMPLETE with the old group removed.

Replay: the two behavioral checks in trace_ids.
