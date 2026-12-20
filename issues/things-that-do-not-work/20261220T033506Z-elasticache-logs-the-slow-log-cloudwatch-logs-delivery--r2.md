Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticache__logs.slow-log-delivery-lands-the-engine-command-in-cloudwatch-logs
Issue-Key: elasticache__logs.slow-log-delivery-lands-the-engine-command-in-cloudwatch-logs|_body#1|Timeout|time.sleep(_POLL_S)
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: 4036a26d491e2ac10a0297d75c9263f5517fa365

# elasticache__logs: the slow-log → CloudWatch Logs delivery scenario reaches no verdict — the check is cut at the 60 s ceiling with nothing graded

> _Note: this issue was identified against the code base at commit `4036a26d491e2ac10a0297d75c9263f5517fa365`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyCacheCluster

## Description
THIS BUNDLE CARRIES 1 CAUSE (Cause 1 of 1); it must be closed before submitting.

Cause 1 of 1 — the slow-log vended-log-delivery scenario never reaches an assertion: the emulator's staging (bring up the in-VPC executor, create the log group, create a cache cluster with a parameter group that records every command, wait for it to become available, run a RESP command, then poll CloudWatch Logs) consumes the whole per-check ceiling, so the check is cut with no verdict. Failing check: elasticache__logs.slow-log-delivery-lands-the-engine-command-in-cloudwatch-logs.
  AWS: Smithy (services/service-com-amazonaws-elasticache-amazonelasticachev9/smithy-model/com-amazonaws-elasticache-amazonelasticachev9.json) — CreateCacheCluster/ModifyCacheCluster accept LogDeliveryConfigurationRequest{LogType, DestinationType, DestinationDetails{CloudWatchLogsDetails{LogGroup}}, LogFormat, Enabled} and report the resulting LogDeliveryConfigurations on CacheCluster; a disable must name only the log type (ModifyCacheCluster refuses a disable that also carries the destination with 'Failed to disable the log delivery. Specify only the log type.'). Recorded behavior for the delivery itself: with slow-log delivery enabled to a CloudWatch Logs group in 'json' format, a RESP command run against the cache is delivered into that log group as a JSON slow-log record; while delivery is disabled nothing new arrives for 3x the measured delivery latency; re-enabling it delivers a later command again.
  Emulator: the check ends 'Error: Check timed out after 60.0s' with not one of those assertions graded — the control-plane staging alone exhausts the ceiling, so the emulator never has to produce a delivered record at all.
  Why: a client cannot tell whether vended slow-log delivery works at all. Nothing pins that enabling the configuration produces records, that disabling it stops them, or that re-enabling resumes them; an application wiring ElastiCache slow logs into CloudWatch Logs gets no signal locally and finds out only against AWS. It also masks whatever the delivered record would have looked like, so the record-content defect already filed cannot even be re-confirmed from this check.
  Fix: the ElastiCache cache-cluster status state machine (create→available must advance on elapsed time rather than costing a client one poll interval per sequential wait) and the slow-log delivery path that must then emit records into the configured CloudWatch Logs group promptly enough for a client to observe them.
  Related but NOT covering: open issue 20261119T003525Z-elasticache-logs-delivered-slow-log-records-are-synthesised.md concerns the CONTENT of a delivered record (ClientAddress '?:0', empty ClientName); this failure is that no record is reached at all, and the report binds this check id to no open issue. Open issue 20261212T191622Z-elasticache-two-lifecycle-flows-reach-no-verdict-inside-the-per-check-ceiling.md names the same slow-staging mechanism but carries only its own two elasticache check ids.
  Traces: elasticache__logs.slow-log-delivery-lands-the-engine-command-in-cloudwatch-logs.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against this checkout: 201/232 passed (86.6%); 24 mismatched, 7 errored, 0 skipped, 0 unloadable. Service elasticache__logs: 1/2 (50%), 1 failed.

Under the report heading `### elasticache__logs`:
  [mismatch] elasticache__logs.slow-log-delivery-lands-the-engine-command-in-cloudwatch-logs
    Error: Check timed out after 60.0s

The check body (`_body`) stages, in order: an in-VPC RESP executor on the redis port; a CloudWatch Logs group '/aws/elasticache/sim2real-behav-slowlog-<unique>'; a cache parameter group with slowlog-log-slower-than lowered and slowlog-max-len raised so the engine records everything; a cache cluster with LogDeliveryConfigurations [{LogType: 'slow-log', DestinationType: 'cloudwatch-logs', DestinationDetails: {CloudWatchLogsDetails: {LogGroup: <group>}}, LogFormat: 'json', Enabled: true}]; then it runs a RESP command and reads the log group.

Expected (AWS): the RESP command appears in the configured log group as a JSON slow-log record; after ModifyCacheCluster with {LogType: 'slow-log', Enabled: false} no new record arrives for 3x the measured delivery latency; after re-enabling, a later command is delivered again.
Observed: the check is cut at the 60 s ceiling before any of that is evaluated — no delivered record, no disable window and no re-enable leg is graded. The generated log-group suffix and the measured latency are per-run values and are not requirements.

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay suite simparity-behavioral-aws-v1 (run_behavioral_suite).
1. Create a VPC with private subnets and a cache subnet group, a security group admitting the redis port from an in-VPC client, and a CloudWatch Logs log group '/aws/elasticache/<name>'.
2. CreateCacheParameterGroup for the engine family and ModifyCacheParameterGroup so the engine records every command (slowlog-log-slower-than low, slowlog-max-len raised).
3. CreateCacheCluster (redis/valkey, cache.t3.micro, that parameter group and subnet group) with LogDeliveryConfigurations [{LogType: 'slow-log', DestinationType: 'cloudwatch-logs', DestinationDetails: {CloudWatchLogsDetails: {LogGroup: <group>}}, LogFormat: 'json', Enabled: true}] and poll DescribeCacheClusters until Status='available'.
4. OBSERVE: the staging above consumes the whole per-check ceiling and the check is cut ('Check timed out after 60.0s') before any assertion runs. EXPECT create→available to advance on elapsed time instead of costing a poll interval per sequential wait, so the graded legs are reached.
5. EXPECT then: run a RESP command against the cache endpoint from inside the VPC and find it in the log group as a JSON slow-log record; ModifyCacheCluster with LogDeliveryConfigurations [{LogType: 'slow-log', Enabled: false}] (log type only) and see no new record for 3x the measured delivery latency; re-enable with the full request and see a later command delivered again.
6. Re-replay elasticache__logs.slow-log-delivery-lands-the-engine-command-in-cloudwatch-logs to confirm it reaches a verdict.
