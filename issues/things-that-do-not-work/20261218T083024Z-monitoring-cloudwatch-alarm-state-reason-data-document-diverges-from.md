Issue-Source: trace-sweep-divergence
Issue-Trace: cloudwatch-alarm-firing-describe-filter-mistakes
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudwatch-alarm-firing-describe-filter-mistakes cloudwatch-albos-alarm-lookup-and-state-mistakes cloudwatch-sftp-traj-add-alarm-actions cloudwatch-sftp-traj-alarm-reference-reads cloudwatch-latency-alarm-history-query-mistakes
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: monitoring|DescribeAlarms|2xx->2xx|$.MetricAlarms[*].StateReasonData
Issue-Key: monitoring|DescribeAlarmHistory|2xx->2xx|$.AlarmHistoryItems[*].HistoryData
Issue-Key: monitoring|DescribeAlarmsForMetric|2xx->2xx|$.MetricAlarms[*].StateReasonData
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 712a3f38ae99d556d40c071c6e89224a5f30d287

# CloudWatch alarm state-reason data document diverges from AWS

> _Note: this issue was identified against the code base at commit `712a3f38ae99d556d40c071c6e89224a5f30d287`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
3 causes, one shared fault: every CloudWatch read path that returns the alarm state-reason DOCUMENT (the JSON carried in StateReasonData, and the copy of it nested inside DescribeAlarmHistory's HistoryData) serves a document whose shape does not match the one AWS serves for the same alarm transition. The three causes are three read paths fed by one builder, so they are one defect observed three times.

Cause 1 of 3: DescribeAlarms on a metric alarm that has transitioned to ALARM. AWS: recorded behavior only — the fixture carries StateReasonData present but its literal value unasserted (volatile dates), and the replay's shape comparison on $.MetricAlarms[0].StateReasonData REJECTS the emulator's document, so the recorded document's shape differs from the emulator's. AWS's StateReasonData is a JSON document whose FIXED parts are the key set (version, queryDate, startDate, the statistic key, period, recentDatapoints, threshold, evaluatedDatapoints) and whose VARIABLE parts are taken from the alarm's configuration (period, threshold, the statistic/extended statistic) and from metric state (the datapoint lists and the dates). Smithy: MetricAlarm.StateReasonData is an explanation of the state in machine-readable JSON (model states no schema for it). Emulator: serves '{"version":"1.0","queryDate":"...","startDate":"...","statistic":"p90","period":60,"recentDatapoints":[],"threshold":15000.0,"evaluatedDatapoints":[{"timestamp":"..."},{"timestamp":"..."},{"timestamp":"..."}]}'. Hypothesis: the alarm under test is configured with ExtendedStatistic 'p90' (Smithy: PutMetricAlarm declares Statistic and ExtendedStatistic as separate members), and the emulator writes that percentile under the 'statistic' key, where AWS reports a percentile alarm's statistic under its extended-statistic key; the per-datapoint entries may likewise be missing the sample/value members AWS emits. Why: StateReasonData exists precisely so that automation can parse WHY an alarm fired — a consumer that reads the statistic, threshold or evaluated datapoints out of the document keys off a key AWS does not use and sees the alarm as having no statistic. Fix: the state-reason-data builder in the CloudWatch alarm evaluation component (the serializer that renders the document from alarm configuration plus evaluated datapoints), not DescribeAlarms' response shaping. Traces: cloudwatch-alarm-firing-describe-filter-mistakes#task#4 (+6 more affected steps, incl. cloudwatch-albos-alarm-lookup-and-state-mistakes#task#4 and cloudwatch-sftp-traj-add-alarm-actions#task#5).

Cause 2 of 3: DescribeAlarmHistory for the same transition. AWS: recorded behavior only — $.AlarmHistoryItems[0].HistoryData is present with its literal value unasserted, and the replay rejects the emulator's document. HistoryData is a JSON document with fixed keys version/oldState/newState, where newState carries stateValue, stateReason and the SAME stateReasonData document as cause 1, all taken from the transition being recorded. Emulator: embeds the cause-1 document verbatim under newState.stateReasonData, so the same shape divergence is served again. Why: history consumers replaying state transitions parse the same keys and mis-read the same field. Fix: same builder — HistoryData must embed whatever the state-reason-data builder produces, so fixing cause 1 must fix this path too. Traces: cloudwatch-alarm-firing-describe-filter-mistakes#task#6 (+3 more, incl. cloudwatch-latency-alarm-history-query-mistakes#task#6).

Cause 3 of 3: DescribeAlarmsForMetric on the same alarm. AWS: recorded behavior only, as in cause 1 — $.MetricAlarms[0].StateReasonData present, value unasserted, shape rejected. Emulator: the same document as cause 1. Why: identical to cause 1, on the metric-scoped lookup. Fix: same builder. Traces: cloudwatch-alarm-firing-describe-filter-mistakes#task#9 (+1 more, cloudwatch-sftp-traj-alarm-reference-reads#task#8).

## Evidence
Replay (simparity-wire-aws-v1), 3 clusters, 13 affected steps, all status 200 -> 200 (bodies diverge, not statuses).
1. DescribeAlarms, cloudwatch-alarm-firing-describe-filter-mistakes#task#4: $.MetricAlarms[0].StateReasonData value_mismatch — expected <shaped-not-asserted>, got '{"version":"1.0","queryDate":"2026-12-18T08:18:50.286+0000","startDate":"2026-12-18T08:15:00.000+0000","statistic":"p90","period":60,"recentDatapoints":[],"threshold":15000.0,"evaluatedDatapoints":[{"timestamp":"2026-12-18T08:15:00.000+0000"},{"timestamp":"2026-12-18T08:16:00.000+0000"},{"timestamp":"2026-12-18T08:17:00.000+0000"}]}'. affected_count 7.
2. DescribeAlarmHistory, cloudwatch-alarm-firing-describe-filter-mistakes#task#6: $.AlarmHistoryItems[0].HistoryData value_mismatch — got '{"version":"1.0","oldState":{"stateValue":"INSUFFICIENT_DATA","stateReason":"Unchecked: Initial alarm creation"},"newState":{"stateValue":"ALARM","stateReason":"Threshold Crossed: no datapoints were received for 3 periods and 3 missing datapoints were treated as [Breaching].","stateReasonData":{ ...the cause-1 document... }}}'. affected_count 4.
3. DescribeAlarmsForMetric, cloudwatch-alarm-firing-describe-filter-mistakes#task#9: $.MetricAlarms[0].StateReasonData value_mismatch, same emulator document. affected_count 2.
The quoted dates, the 15000.0 threshold and the 60-second period are this recording's alarm configuration and clock, not requirements; the key set and which configuration/state value fills each key are.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Create a metric alarm on an extended statistic (ExtendedStatistic p90, Period 60, EvaluationPeriods 3, TreatMissingData breaching) and let it transition to ALARM (fixture cloudwatch-alarm-firing-describe-filter-mistakes).
3. DescribeAlarms (task#4) and DescribeAlarmsForMetric (task#9) and parse $.MetricAlarms[0].StateReasonData as JSON — compare its key set against the recorded document.
4. DescribeAlarmHistory (task#6) and parse $.AlarmHistoryItems[0].HistoryData — observe newState.stateReasonData carries the same divergence.
