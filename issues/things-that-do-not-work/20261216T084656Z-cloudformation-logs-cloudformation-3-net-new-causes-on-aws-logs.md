Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__logs.cfn-logs-loggroup-class-update-misclassified-in-place-fails-rollback-then-delete cloudformation__logs.deploy-logs-metric-filter-move-to-missing-log-group-rejected-rolls-back cloudformation__logs.unnamed-metric-filter-pattern-update-in-place-then-invalid-rename-rolls-back
Issue-Key: cloudformation__logs.cfn-logs-loggroup-class-update-misclassified-in-place-fails-rollback-then-delete|run#24|AssertionError|assert rows == [
Issue-Key: cloudformation__logs.deploy-logs-metric-filter-move-to-missing-log-group-rejected-rolls-back|run#23|AssertionError|assert _named_filters(logs, home, filter_name) == [], (
Issue-Key: cloudformation__logs.unnamed-metric-filter-pattern-update-in-place-then-invalid-rename-rolls-back|_assert_replacement_failure_reason#34|AssertionError|assert sep == _REASON_MIDDLE, f"failure reason {reason!r} is missing {_REASON_MIDDLE!r}"
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: ab832ac635e0fcd55220343420bef2c2759994be

# cloudformation: 3 net-new causes on AWS::Logs resources — a LogGroupClass update emits one wrong UPDATE_FAILED reason instead of AWS's two, a MetricFilter replacement leaves the old filter on the old log group, and handler failure reasons omit '(SDK Attempt Count: 1)'

> _Note: this issue was identified against the code base at commit `ab832ac635e0fcd55220343420bef2c2759994be`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack / ExecuteChangeSet

## Description
Three net-new root causes in CloudFormation's handling of AWS::Logs resources. Cause count: 3 — all three must be closed.

Cause 1 of 3: a LogGroupClass-only update that CloudFormation itself classified as an in-place change produces a single UPDATE_FAILED event with the wrong reason, where AWS produces two UPDATE_FAILED events with two different reasons.
Failing check: cloudformation__logs.cfn-logs-loggroup-class-update-misclassified-in-place-fails-rollback-then-delete.
AWS: the change set reports Action=Modify, Replacement=False and LogGroupClass RequiresRecreation=Never (the emulator gets all of that right — the check passes those assertions). Executing it nevertheless fails twice and the stack settles UPDATE_ROLLBACK_FAILED (the emulator reaches that status correctly). The two resource events AWS records for the log group, in order, are: (a) ResourceStatus UPDATE_FAILED with ResourceStatusReason "CloudFormation cannot update a stack when a custom-named resource requires replacing. Rename <log-group-name> and update the stack again." — fixed text except <log-group-name>, which is the LogGroupName from the request; then (b) ResourceStatus UPDATE_FAILED with ResourceStatusReason 'Resource handler returned message: "LogGroupClass is a Create-Only Property and cannot be updated" (RequestToken: <token>, HandlerErrorCode: NotUpdatable)' — fixed text except <token>, the per-call request token. recorded behavior only for the pairing; reference https://docs.aws.amazon.com/AWSCloudFormation/latest/UserGuide/aws-resource-logs-loggroup.html documents LogGroupClass as create-only.
Emulator: records exactly one UPDATE_FAILED event, with reason 'Resource handler returned message: "Invalid request provided: AWS::Logs::LogGroup" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)' — the wrong HandlerErrorCode (InvalidRequest instead of NotUpdatable), a generic message that names only the resource type instead of the create-only property, and no forward custom-named-replacement refusal at all.
Why: an operator reading DescribeStackEvents to diagnose a stuck UPDATE_ROLLBACK_FAILED stack is told only "Invalid request provided: AWS::Logs::LogGroup" and cannot tell which property is at fault or that the resource must be renamed; automation that branches on HandlerErrorCode (NotUpdatable -> replace the resource; InvalidRequest -> fix the request) takes the wrong branch, and the missing first event hides that the forward update failed before the rollback did.
Fix: the AWS::Logs::LogGroup resource handler's update path plus the stack update/rollback orchestration that records resource events — detect the create-only LogGroupClass change and emit the custom-named-replacement refusal on the forward update and the NotUpdatable handler message on the rollback.

Cause 2 of 3: replacing an AWS::Logs::MetricFilter by changing its LogGroupName creates the filter on the new log group but never deletes it from the old one.
Failing check: cloudformation__logs.deploy-logs-metric-filter-move-to-missing-log-group-rejected-rolls-back.
AWS: AWS::Logs::MetricFilter has no update path for LogGroupName/FilterName, so a change to either requires replacement, and CloudFormation completes the replacement by deleting the old physical resource (DeleteMetricFilter on the OLD log group) once the new one is created. After UPDATE_COMPLETE, DescribeMetricFilters(logGroupName=<old group>, filterNamePrefix=<name>) returns no filters and only the new group carries it. recorded behavior only.
Emulator: after the successful move the filter is present on BOTH log groups — DescribeMetricFilters on the original group still lists the filter with its pattern '"checkout failed"'.
Why: the orphaned filter keeps publishing the same metric from the old log group, so the metric double-counts and the stack's resource inventory no longer matches reality; a later deploy that re-creates a filter of that name on the old group hits a conflict the template cannot explain, and DeleteStack leaves the stray filter behind.
Fix: the replacement/cleanup path for AWS::Logs::MetricFilter in the CloudFormation resource handler — issue the delete of the old physical resource (log-group + filter-name pair) when the replacement succeeds.

Cause 3 of 3: resource-handler failure reasons omit the ' (SDK Attempt Count: 1)' segment AWS always appends inside the quoted handler message.
Failing check: cloudformation__logs.unnamed-metric-filter-pattern-update-in-place-then-invalid-rename-rolls-back.
AWS: when a resource handler surfaces a service refusal, the ResourceStatusReason is 'Resource handler returned message: "<service message> (Service: <Svc>, Status Code: <code>, Request ID: <id>) (SDK Attempt Count: 1)" (RequestToken: <token>, HandlerErrorCode: <code>)'. For an invalid metric filter pattern the full reason is 'Resource handler returned message: "Invalid request provided: AWS::Logs::MetricFilter. Invalid metric filter pattern (Service: CloudWatchLogs, Status Code: 400, Request ID: <request-id>) (SDK Attempt Count: 1)" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)'. Fixed text: everything except <request-id> and <token>, the two opaque per-call ids the check explicitly tolerates. recorded behavior only.
Emulator: emits the same reason with the ' (SDK Attempt Count: 1)' segment missing — '... Request ID: cd372f5a-...)" (RequestToken: ..., HandlerErrorCode: InvalidRequest)'.
Why: operators and tooling parse this reason to recover the underlying service, status code and attempt count; a reason missing the attempt-count segment does not match the documented/recorded format, so parsers keyed on it fail to extract the wrapped service error and report the whole string as unstructured text.
Fix: the resource-handler error-to-ResourceStatusReason formatter in the CloudFormation crate (shared by every handler, so the fix is not MetricFilter-specific).

Traces: the three behavioral checks named above, one per cause.

## Evidence
Cause 1 — cloudformation__logs.cfn-logs-loggroup-class-update-misclassified-in-place-fails-rollback-then-delete (mismatch):
  File "check_cloudformation__logs_cfn_logs_loggroup_class_update_misclassified_in_place_fails_rollback_then_delete.py", line 89, in run
    assert rows == [...]
  AssertionError: the forward update and the rollback must fail with these two reasons, in order: [('UPDATE_FAILED', 'Resource handler returned message: "Invalid request provided: AWS::Logs::LogGroup" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)')]
Expected (AWS), in order:
  ('UPDATE_FAILED', 'CloudFormation cannot update a stack when a custom-named resource requires replacing. Rename <log-group-name> and update the stack again.')
  ('UPDATE_FAILED', 'Resource handler returned message: "LogGroupClass is a Create-Only Property and cannot be updated" (RequestToken: <token>, HandlerErrorCode: NotUpdatable)')
Actual (emulator): the single event quoted above. The change-set classification (Modify / Replacement=False / RequiresRecreation=Never) and the final UPDATE_ROLLBACK_FAILED status both already match.

Cause 2 — cloudformation__logs.deploy-logs-metric-filter-move-to-missing-log-group-rejected-rolls-back (mismatch):
  File "check_cloudformation__logs_deploy_logs_metric_filter_move_to_missing_log_group_rejected_rolls_back.py", line 142, in run
    assert _named_filters(logs, home, filter_name) == [], ...
  AssertionError: the filter must have left 'sim2real-xsvc-mfmiss-47dc96441b53-home': ['"checkout failed"']
Expected (AWS): after the UPDATE_COMPLETE that moves the named filter onto the newly created log group, DescribeMetricFilters on the ORIGINAL log group lists no filter of that name.
Actual (emulator): the original group still lists the filter (pattern '"checkout failed"'), i.e. the filter now exists on both groups. The generated stack/group/filter names are per-run values.

Cause 3 — cloudformation__logs.unnamed-metric-filter-pattern-update-in-place-then-invalid-rename-rolls-back (mismatch):
  File "check_cloudformation__logs_unnamed_metric_filter_pattern_update_in_place_then_invalid_rename_rolls_back.py", line 146, in _assert_replacement_failure_reason
    assert sep == _REASON_MIDDLE, ...
  AssertionError: failure reason 'Resource handler returned message: "Invalid request provided: AWS::Logs::MetricFilter. Invalid metric filter pattern (Service: CloudWatchLogs, Status Code: 400, Request ID: cd372f5a-b992-57af-ea13-2da584831abd)" (RequestToken: ccab541e-3a6c-392d-8757-8d9811db31ed, HandlerErrorCode: InvalidRequest)' is missing ') (SDK Attempt Count: 1)" (RequestToken: '
Expected (AWS): the quoted handler message closes with ') (SDK Attempt Count: 1)"' before ' (RequestToken: '.
Actual (emulator): the attempt-count segment is absent. The Request ID and RequestToken shown are per-call values the check masks and does not require.

## Steps to Reproduce
Cause 1:
1. CreateStack with an AWS::Logs::LogGroup whose LogGroupName is explicit and LogGroupClass is STANDARD; wait CREATE_COMPLETE.
2. CreateChangeSet with the same template but LogGroupClass INFREQUENT_ACCESS; confirm Action=Modify, Replacement=False, LogGroupClass RequiresRecreation=Never.
3. ExecuteChangeSet; wait for the stack to settle (UPDATE_ROLLBACK_FAILED).
4. DescribeStackEvents and collect the log group's UPDATE_FAILED events in order.
   Expect two: the custom-named-replacement refusal naming the log group, then the 'LogGroupClass is a Create-Only Property and cannot be updated' handler message with HandlerErrorCode: NotUpdatable.
   Observed: one event, 'Invalid request provided: AWS::Logs::LogGroup' with HandlerErrorCode: InvalidRequest.

Cause 2:
1. CreateStack with an AWS::Logs::LogGroup 'home' and an AWS::Logs::MetricFilter with an explicit FilterName on it; wait CREATE_COMPLETE.
2. UpdateStack with a template that also declares a second log group and points the same named filter's LogGroupName at it; wait UPDATE_COMPLETE.
3. DescribeMetricFilters(logGroupName='home', filterNamePrefix=<FilterName>).
   Expect: no filters.
   Observed: the filter is still listed on 'home' as well as on the new group.

Cause 3:
1. Deploy a stack with an AWS::Logs::MetricFilter (no FilterName), then UpdateStack giving it a FilterName together with an invalid FilterPattern such as '{ $.duration = }' so the replacement's create fails.
2. DescribeStackEvents and read the filter's *_FAILED ResourceStatusReason.
   Expect: '... Request ID: <id>) (SDK Attempt Count: 1)" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)'.
   Observed: the ' (SDK Attempt Count: 1)' segment is missing.

Replay: the three behavioral checks named in trace_ids.
