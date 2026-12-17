Issue-Source: trace-sweep-divergence
Issue-Trace: cloudcontrol-create-desired-state-over-modelled-length-accepted
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudcontrol-create-desired-state-over-modelled-length-accepted update-resource-patch-ops-on-absent-paths
Issue-Shape-Id: com.amazonaws.cloudcontrol#CloudApiService
Issue-Key: logs|DescribeLogGroups|2xx->2xx|$.logGroups[*]
Issue-Key: logs|DescribeLogGroups|2xx->2xx|$.logGroups[*].retentionInDays
Issue-Finder-Service: com.amazonaws.cloudcontrol#CloudApiService
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService
Issue-Commit: d58ebddc301eb56615a7263737d074c9314eb30a

# logs: DescribeLogGroups omits log groups and retention provisioned through Cloud Control

> _Note: this issue was identified against the code base at commit `d58ebddc301eb56615a7263737d074c9314eb30a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeLogGroups

## Description
TWO net-new root causes in the CloudWatch Logs (logs) service: a log group provisioned through the Cloud Control API is not visible to the logs API, and a retention setting applied through Cloud Control is not reflected on the native log group. Both are observed on the native read path (DescribeLogGroups answers HTTP 200 but with the wrong body), so they are logs-side state/read-through defects even though the write came in through cloudcontrolapi. A fixer must close both.

Cause 1 of 2: a log group created through Cloud Control does not appear in DescribeLogGroups.
AWS: logs and Cloud Control share one resource store — AWS::Logs::LogGroup created via cloudcontrol CreateResource is the same log group the logs API serves. DescribeLogGroups (optionally filtered by logGroupNamePrefix) therefore returns an entry for it with the members the service materialises: logGroupName, arn in the "arn:aws:logs:<region>:<account>:log-group:<name>:*" form, logGroupArn in the same form without the trailing ":*", logGroupClass ("STANDARD" by default), metricFilterCount 0, storedBytes 0, deletionProtectionEnabled false, bearerTokenAuthenticationEnabled false, and a generated creationTime. Recorded behavior: the replayed step expects exactly that entry at $.logGroups[0].
Emulator: HTTP 200 with $.logGroups[0] absent — the listing is empty.
Why: a caller that provisions through Cloud Control and then operates through the native API (put a retention policy, create a stream, tag, or simply confirm the group exists) finds nothing, so the two control surfaces disagree about what exists and any cross-surface workflow breaks.
Fix: the log-group state the cloudcontrolapi AWS::Logs::LogGroup handler writes must be the same state DescribeLogGroups reads (one store, not two), so a Cloud Control create is listed by the native read path.
Traces: cloudcontrol-create-desired-state-over-modelled-length-accepted#task#4. Note the create in that fixture is itself refused by the emulator (filed separately for cloudcontrolapi), so this cause must be re-verified once the create is accepted; it is a distinct replay cluster on the logs read path.

Cause 2 of 2: a retention period set through Cloud Control is absent from the native log group.
AWS: AWS::Logs::LogGroup's RetentionInDays property is the same setting PutRetentionPolicy writes, so after a Cloud Control update that sets RetentionInDays=<n>, DescribeLogGroups reports retentionInDays=<n> on that group. A group with no retention configured omits the member entirely — so the member's presence and value are the signal.
Emulator: HTTP 200 with the group present but $.logGroups[0].retentionInDays absent (expected the value set by the patch).
Why: the caller is told the group has unlimited retention after explicitly configuring a retention period, so log-expiry behavior and any compliance check reading retention through the native API are wrong, while the Cloud Control view claims the setting was applied.
Fix: the AWS::Logs::LogGroup update handler must write RetentionInDays into the native log-group record that DescribeLogGroups projects as retentionInDays.
Traces: update-resource-patch-ops-on-absent-paths#task#7.

Related open issue that does NOT cover these causes: 20261209T122229Z-cloudcontrolapi-the-resource-model-is-rendered-incompletely-updateresource concerns Cloud Control's own ResourceModel/Properties rendering, not what the native logs API reports.

## Evidence
Replayed against the emulator (trace set simparity-wire-aws-v1); both clusters are verdict=mismatch with expected_status 200 and actual_status 200 — only the body diverges. Names, ARNs and creation times below are per-run fill-ins of the shapes described.

Cause 1 — DescribeLogGroups, cloudcontrol-create-desired-state-over-modelled-length-accepted#task#4:
  $.logGroups[0]: missing — expected {'arn': 'arn:aws:logs:us-west-2:000000000000:log-group:sim2real-probe-ccds-be3b0b4c:*', 'bearerTokenAuthenticationEnabled': False, 'creationTime': <generated>, 'deletionProtectionEnabled': False, 'logGroupArn': 'arn:aws:logs:us-west-2:000000000000:log-group:sim2real-probe-ccds-be3b0b4c', 'logGroupClass': 'STANDARD', 'logGroupName': 'sim2real-probe-ccds-be3b0b4c', 'metricFilterCount': 0, 'storedBytes': 0}, got None.

Cause 2 — DescribeLogGroups, update-resource-patch-ops-on-absent-paths#task#7:
  $.logGroups[0].retentionInDays: missing — expected 14 (the value the preceding Cloud Control patch set), got None.

## Steps to Reproduce
Boot the emulator; cc = boto3.client("cloudcontrol", endpoint_url=<emulator>), logs = boto3.client("logs", endpoint_url=<emulator>).

Cause 1: cc.create_resource(TypeName="AWS::Logs::LogGroup", DesiredState='{"LogGroupName":"<name>"}') and poll to SUCCESS, then logs.describe_log_groups(logGroupNamePrefix="<name>") → logGroups must contain that group with logGroupName/arn/logGroupArn/logGroupClass/metricFilterCount/storedBytes populated; observed an empty logGroups list.
Cause 2: with that group present, cc.update_resource(TypeName="AWS::Logs::LogGroup", Identifier="<name>", PatchDocument='[{"op":"add","path":"/RetentionInDays","value":14}]') and poll to SUCCESS, then logs.describe_log_groups(logGroupNamePrefix="<name>") → logGroups[0].retentionInDays must be 14; observed the member absent.
