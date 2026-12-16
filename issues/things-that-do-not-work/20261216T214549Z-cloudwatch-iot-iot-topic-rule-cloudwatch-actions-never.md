Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__iot.alarm-rule-action-sets-the-state-and-reason-each-message-carries cloudwatch__iot.disabled-topic-rule-writes-no-datapoint-until-enable-topic-rule-resumes-it cloudwatch__iot.metric-rule-action-records-payload-values-under-the-topic-segment-metric-name cloudwatch__iot.metric-rule-action-with-a-role-iot-cannot-assume-rejected-while-its-trusted-twin-records cloudwatch__iot.topic-match-metric-counts-every-publish-while-the-where-clause-filters-the-action
Issue-Key: cloudwatch__iot.alarm-rule-action-sets-the-state-and-reason-each-message-carries|run#14|AssertionError|assert raised in seen, f"the alarm history never moved to {raised!r}; it holds {seen!r}"
Issue-Key: cloudwatch__iot.disabled-topic-rule-writes-no-datapoint-until-enable-topic-rule-resumes-it|_latency#17|AssertionError|raise AssertionError(f"the enabled rule recorded nothing in {budget_s:.0f}s")
Issue-Key: cloudwatch__iot.metric-rule-action-records-payload-values-under-the-topic-segment-metric-name|run#11|AssertionError|assert got == want, (
Issue-Key: cloudwatch__iot.metric-rule-action-with-a-role-iot-cannot-assume-rejected-while-its-trusted-twin-records|run#27|AssertionError|assert recorded == (11.0, 1.0), (
Issue-Key: cloudwatch__iot.topic-match-metric-counts-every-publish-while-the-where-clause-filters-the-action|run#14|AssertionError|assert action == want_action, (
Issue-Finder-Service: com.amazonaws.iotdataplane#IotMoonrakerService
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.iot#AWSIotService com.amazonaws.iotdataplane#IotMoonrakerService
Issue-Commit: e6c6843d1bd7a2f9f31743f76cc0f7c8df6731e1

# cloudwatch__iot: IoT topic-rule CloudWatch actions never reach CloudWatch — cloudwatchMetric writes no datapoint and cloudwatchAlarm writes no alarm state/history (2 causes, 5 checks)

> _Note: this issue was identified against the code base at commit `e6c6843d1bd7a2f9f31743f76cc0f7c8df6731e1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTopicRule

## Description
Two net-new root causes in the IoT rule engine's CloudWatch action executors. Every failing check under the report heading `### cloudwatch__iot` is grounded here; none is marked ALREADY FILED or OWNED. Other rule-action families in the same suite pass (iot__sns, iot__sqs, iot__s3, iot__kinesis, iot__lambda are all 100%), so this is specific to the two CloudWatch actions, not to rule matching in general.

Cause 1 of 2: a topic rule whose action is `cloudwatchMetric` matches and the message is accepted, but no datapoint ever appears in CloudWatch for the configured namespace/metric name, so every CloudWatch read of that metric returns empty statistics.
AWS: Smithy com.amazonaws.iot#CloudwatchMetricAction — required members roleArn, metricNamespace, metricName, metricValue, metricUnit, and optional metricTimestamp ("An optional Unix timestamp"); doc "Describes an action that captures a CloudWatch metric." For every message a matching, enabled rule accepts, IoT assumes roleArn and puts one CloudWatch datapoint with the evaluated metricValue under metricNamespace/metricName (equivalent to cloudwatch PutMetricData), so a following GetMetricStatistics/GetMetricData over a window covering the publish returns Sum = the sum of the published values and SampleCount = the number of accepted messages. A rule whose `ruleDisabled` is true accepts nothing and writes no datapoint; EnableTopicRule resumes writing. A WHERE clause that filters a message suppresses that message's datapoint only.
Emulator: the rules are created and the publishes are accepted, but the metric reads all come back at zero/empty. Observed, verbatim: "metric 'alpha' holds (Sum, SampleCount) (0, 0); the readings published on its topic give (10.0, 2.0)"; "the action recorded (Sum, SampleCount) (0, 0); the readings above 10 give (50.0, 2.0)"; "the trusted rule recorded (Sum, SampleCount) (0, 0) for one message of reading 11"; "the enabled rule recorded nothing in 30s" (after EnableTopicRule). The metric names, namespaces and numeric readings in those diagnostics are per-run request values; the requirement is that a matching message produce exactly one datapoint carrying the evaluated metricValue.
Why: a client that wires device telemetry to CloudWatch through a rule sees permanently empty metrics — alarms built on them never evaluate, dashboards stay blank, and the WHERE-clause/rule-state semantics (a disabled rule writes nothing, an enabled one resumes, a filtered message is dropped while the topic-match count still advances) are unobservable because every reading is zero whether the rule fired or not.
Fix: the iot service's topic-rule action dispatch — the cloudwatchMetric action executor must, on each accepted message, evaluate metricValue/metricTimestamp from the payload and write the datapoint into the cloudwatch service's metric state (the same state GetMetricStatistics/GetMetricData read), honouring the rule's enabled/disabled state and its WHERE clause.
Traces: cloudwatch__iot.metric-rule-action-records-payload-values-under-the-topic-segment-metric-name, cloudwatch__iot.topic-match-metric-counts-every-publish-while-the-where-clause-filters-the-action, cloudwatch__iot.metric-rule-action-with-a-role-iot-cannot-assume-rejected-while-its-trusted-twin-records, cloudwatch__iot.disabled-topic-rule-writes-no-datapoint-until-enable-topic-rule-resumes-it.

Cause 2 of 2: a topic rule whose action is `cloudwatchAlarm` never changes the named alarm's state, and the alarm's history stays empty, so DescribeAlarmHistory/DescribeAlarms show no transition for any message the rule accepted.
AWS: Smithy com.amazonaws.iot#CloudwatchAlarmAction — required members roleArn, alarmName, stateReason and stateValue, whose documentation states "The value of the alarm state. Acceptable values are: OK, ALARM, INSUFFICIENT_DATA"; doc "Describes an action that updates a CloudWatch alarm." For each accepted message IoT assumes roleArn and sets that alarm's state to the evaluated stateValue with the evaluated stateReason (equivalent to cloudwatch SetAlarmState), so the alarm's current state becomes that value and a StateUpdate entry naming that state and reason appears in DescribeAlarmHistory.
Emulator: the alarm history never gains any entry at all. Observed, verbatim: "the alarm history never moved to ('ALARM', 'reading over limit 5b28c5'); it holds []". The state reason string in that diagnostic is a per-run value built from the request; the requirement is that the state value and the reason carried by the accepted message become the alarm's state and the history entry's reason.
Why: a client using an IoT rule to drive an alarm (the documented pattern for turning a device reading into an operational alert) sees an alarm that never leaves its initial state and a history that records nothing, so no downstream alarm action ever fires and the rule's effect is silently lost.
Fix: the iot service's topic-rule action dispatch — the cloudwatchAlarm action executor must apply the evaluated stateValue/stateReason to the named alarm in the cloudwatch service's alarm state and append the corresponding StateUpdate history item.
Traces: cloudwatch__iot.alarm-rule-action-sets-the-state-and-reason-each-message-carries.

## Evidence
Suite: 105/125 passed. Per-service: cloudwatch__iot 0/5 (0%), 5 failed. Error details, verbatim from the failing list:

Cause 1:
[mismatch] cloudwatch__iot.metric-rule-action-records-payload-values-under-the-topic-segment-metric-name
  AssertionError: metric 'alpha' holds (Sum, SampleCount) (0, 0); the readings published on its topic give (10.0, 2.0)
  Expected: after two accepted publishes on the rule's topic carrying readings summing to 10, the metric named by the topic segment holds Sum 10.0 / SampleCount 2.0.
  Actual: Sum 0, SampleCount 0 — no datapoint at all.

[mismatch] cloudwatch__iot.topic-match-metric-counts-every-publish-while-the-where-clause-filters-the-action
  AssertionError: the action recorded (Sum, SampleCount) (0, 0); the readings above 10 give (50.0, 2.0)

[mismatch] cloudwatch__iot.metric-rule-action-with-a-role-iot-cannot-assume-rejected-while-its-trusted-twin-records
  AssertionError: the trusted rule recorded (Sum, SampleCount) (0, 0) for one message of reading 11
  Expected: the rule whose role iot.amazonaws.com can assume records (11.0, 1.0); the twin with an unassumable role records nothing.
  Actual: both record (0, 0) — the allow half is indistinguishable from the deny half.

[mismatch] cloudwatch__iot.disabled-topic-rule-writes-no-datapoint-until-enable-topic-rule-resumes-it
  AssertionError: the enabled rule recorded nothing in 30s
  Expected: while ruleDisabled=true no datapoint appears; after EnableTopicRule a publish produces one within the measured latency.
  Actual: nothing is recorded in either state.

Cause 2:
[mismatch] cloudwatch__iot.alarm-rule-action-sets-the-state-and-reason-each-message-carries
  AssertionError: the alarm history never moved to ('ALARM', 'reading over limit 5b28c5'); it holds []
  Expected: each accepted message sets the alarm to the stateValue it carries with the stateReason it carries, and DescribeAlarmHistory shows that transition.
  Actual: the history list is empty.

Requirements vs per-run values: the datapoint existence, its value (the evaluated metricValue) and unit, the SampleCount equal to the number of accepted messages, the alarm's resulting state value and the history entry carrying the request's stateReason are requirements. The generated namespace/metric/alarm/rule/topic names, the particular readings and the reason suffix are per-run values.

## Steps to Reproduce
Cause 1:
1. Boot the emulator. Create an IAM role iot.amazonaws.com can assume granting cloudwatch:PutMetricData.
2. iot CreateTopicRule with sql "SELECT * FROM '<topic>'", awsIotSqlVersion 2016-03-23, ruleDisabled false, and one action {"cloudwatchMetric": {"roleArn": <role>, "metricNamespace": <ns>, "metricName": "alpha", "metricValue": "${reading}", "metricUnit": "Count"}}.
3. iot-data Publish two messages to <topic> with readings 4 and 6.
4. cloudwatch GetMetricStatistics over a window covering the publishes for <ns>/alpha with Sum and SampleCount. Observe Sum 0 / SampleCount 0 (no datapoint) instead of Sum 10 / SampleCount 2.
5. Repeat with ruleDisabled true, then EnableTopicRule and publish again: no datapoint appears in either state.
6. Re-replay cloudwatch__iot.metric-rule-action-records-payload-values-under-the-topic-segment-metric-name, cloudwatch__iot.topic-match-metric-counts-every-publish-while-the-where-clause-filters-the-action, cloudwatch__iot.metric-rule-action-with-a-role-iot-cannot-assume-rejected-while-its-trusted-twin-records, cloudwatch__iot.disabled-topic-rule-writes-no-datapoint-until-enable-topic-rule-resumes-it.

Cause 2:
1. cloudwatch PutMetricAlarm to create an alarm <alarm>.
2. iot CreateTopicRule with one action {"cloudwatchAlarm": {"roleArn": <role>, "alarmName": "<alarm>", "stateValue": "${state}", "stateReason": "${reason}"}}.
3. iot-data Publish {"state":"ALARM","reason":"reading over limit"} to the rule's topic.
4. cloudwatch DescribeAlarmHistory(AlarmName=<alarm>) and DescribeAlarms. Observe an empty history and an unchanged alarm state instead of a StateUpdate to ALARM with that reason.
5. Re-replay cloudwatch__iot.alarm-rule-action-sets-the-state-and-reason-each-message-carries.
