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
Issue-Commit: 2eb4382510d43ca3b315ab9e1bcd624eda921cf7

# Metric alarm state-reason JSON documents are built from a generic template

> _Note: this issue was identified against the code base at commit `2eb4382510d43ca3b315ab9e1bcd624eda921cf7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
Every CloudWatch read that surfaces a metric alarm's state explanation serves a JSON document whose key set does not match the document the service serves for that alarm: the emulator emits one fixed template regardless of how the alarm is actually configured. All three steps matched on status (200 -> 200) and still returned the wrong body, so this is a serialization/state defect, not an error-path one. 3 causes are bundled here; all 3 must be closed.

Cause 1 of 3 - DescribeAlarms serves a MetricAlarms[].StateReasonData document with the wrong key set for an alarm defined with an extended statistic.
AWS: Smithy: MetricAlarm.StateReasonData (@length 0..4000) is documented as 'An explanation for the alarm state, in JSON format'; MetricAlarm carries Statistic (enum Statistic: SampleCount|Average|Sum|Minimum|Maximum) and ExtendedStatistic (@pattern p(\d{1,2}(\.\d{0,2})?|100)) as two DISTINCT members, so a percentile such as p90 is an ExtendedStatistic and is never a value of Statistic. The recording's StateReasonData is a JSON object describing the evaluation that drove the state change (its document version, the query and evaluation window, the statistic the alarm is defined on, the period, the recent and evaluated datapoints and the threshold); the replay asserts its shape, and the emulator's document is rejected against it. Hypothesis: the diverging key is the statistic key - AWS keys an extended statistic as "extendedStatistic":"p90" where the emulator emits "statistic":"p90", i.e. it writes whichever percentile string it holds into the Statistic slot of a fixed template instead of keying it from the member the alarm was actually created with.
Emulator: a constant-shaped document '{"version":"1.0","queryDate":...,"startDate":...,"statistic":"p90","period":...,"recentDatapoints":[],"threshold":...,"evaluatedDatapoints":[{"timestamp":...},...]}' - the literal dates, period and threshold are per-run/per-request values and are NOT the requirement; the key set is.
Why: StateReasonData is parsed, not displayed: clients read the statistic key to know which statistic drove the breach and to re-run the same query. A document that reports a percentile under 'statistic' is a value the Statistic enum cannot hold, so a strict deserializer fails and a lenient one mis-attributes the breach to a basic statistic the alarm does not use.
Fix: the metric-alarm state-reason builder in alarm state (the component that composes StateReasonData when an alarm transitions), not the DescribeAlarms serializer alone - see cause 3, which proves the same document is wrong on a second read path.
Traces: cloudwatch-alarm-firing-describe-filter-mistakes#task#4 (cluster also covers cloudwatch-alarm-firing-describe-filter-mistakes#task#5, cloudwatch-albos-alarm-lookup-and-state-mistakes#task#4, cloudwatch-albos-alarm-lookup-and-state-mistakes#task#6, cloudwatch-sftp-traj-add-alarm-actions#task#7, cloudwatch-sftp-traj-alarm-reference-reads#task#2)

Cause 2 of 3 - DescribeAlarmHistory serves an AlarmHistoryItems[].HistoryData document carrying the same wrong state-reason object nested inside it.
AWS: Smithy: AlarmHistoryItem.HistoryData (@length 1..4095) is 'Data about the alarm, in JSON format'. For a state-update item the recorded document carries the version, an oldState and a newState, each with its state value and state reason, and the newState additionally carries the same stateReasonData object as cause 1. The replay's shape assertion rejects the emulator's version of that nested object.
Emulator: '{"version":"1.0","oldState":{...},"newState":{...,"stateReasonData":{..."statistic":"p90"...}}}' - the nested stateReasonData is the same template as cause 1, so the history record repeats the defect.
Why: alarm history is how a caller reconstructs why an alarm fired after the fact; the nested document is parsed by the same client code as StateReasonData, so it fails or mis-attributes in exactly the same way.
Fix: the same state-reason builder, consumed by the alarm-history writer - fixing only the DescribeAlarms projection leaves the history items already written through this path wrong.
Traces: cloudwatch-alarm-firing-describe-filter-mistakes#task#6 (cluster also covers cloudwatch-albos-alarm-lookup-and-state-mistakes#task#8, cloudwatch-latency-alarm-history-query-mistakes#task#6, cloudwatch-sftp-traj-alarm-reference-reads#task#5)

Cause 3 of 3 - DescribeAlarmsForMetric serves the same wrong MetricAlarms[].StateReasonData document.
AWS: Smithy: DescribeAlarmsForMetricOutput.MetricAlarms targets the same MetricAlarm structure, so StateReasonData must be the identical document DescribeAlarms serves for that alarm.
Emulator: the same constant template as cause 1.
Why: the divergence is reachable from a second read operation, so a client that looks an alarm up by metric rather than by name sees it too; it also confirms the fault is in how the document is composed, not in one operation's projection.
Fix: as cause 1; verify through the DescribeAlarmsForMetric projection.
Traces: cloudwatch-alarm-firing-describe-filter-mistakes#task#9 (cluster also covers cloudwatch-sftp-traj-alarm-reference-reads#task#8)

Related but NOT covering this: open issue 20261209T154025Z-monitoring-alarm-metric-and-dashboard-read-responses-omit-modeled.md files the COMPOSITE alarm's StateReason/StateReasonData (where the recording shows AWS serving exactly {"triggeringAlarms":[]}, with no version key). That issue's keys are scoped to $.CompositeAlarms[*], and the replay reports these three clusters as unowned; the metric-alarm document and the history document are a separate code path and are filed here.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (score 93.0%, 1208 steps, 83 mismatched). All three clusters are 200 -> 200 with a body-level shape assertion failure.

Cause 1 - cloudwatch-alarm-firing-describe-filter-mistakes#task#4, DescribeAlarms, expected 200 got 200. $.MetricAlarms[0].StateReasonData: value_mismatch (expected the recorded shape, got '{"version":"1.0","queryDate":"2026-12-13T20:15:48.740+0000","startDate":"2026-12-13T20:12:00.000+0000","statistic":"p90","period":60,"recentDatapoints":[],"threshold":15000.0,"evaluatedDatapoints":[{"timestamp":"2026-12-13T20:14:00.000+0000"},{"timestamp":"2026-12-13T20:13:00.000+0000"},{"timestamp":"2026-12-13T20:12:00.000+0000"}]}'). 6 steps affected across 4 fixtures.
Cause 2 - cloudwatch-alarm-firing-describe-filter-mistakes#task#6, DescribeAlarmHistory, expected 200 got 200. $.AlarmHistoryItems[0].HistoryData: value_mismatch, got '{"version":"1.0","oldState":{"stateValue":"INSUFFICIENT_DATA","stateReason":"Unchecked: Initial alarm creation"},"newState":{"stateValue":"ALARM","stateReason":"Threshold Crossed: no datapoints were received for 3 periods and 3 missing datapoints were treated as [Breaching].","stateReasonData":{"version":"1.0",...,"statistic":"p90",...}}}'. 4 steps affected.
Cause 3 - cloudwatch-alarm-firing-describe-filter-mistakes#task#9, DescribeAlarmsForMetric, expected 200 got 200. $.MetricAlarms[0].StateReasonData: value_mismatch, same document as cause 1. 2 steps affected.

Divergence keys: monitoring|DescribeAlarms|status=200->200|keys=$.MetricAlarms[0].StateReasonData ; monitoring|DescribeAlarmHistory|status=200->200|keys=$.AlarmHistoryItems[0].HistoryData ; monitoring|DescribeAlarmsForMetric|status=200->200|keys=$.MetricAlarms[0].StateReasonData.

Model citations: smithy_query operation=DescribeAlarms/DescribeAlarmHistory/DescribeAlarmsForMetric and shape=MetricAlarm/AlarmHistoryItem, doc shape=MetricAlarm member=StateReasonData ('An explanation for the alarm state, in JSON format') on services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/smithy-model/com-amazonaws-cloudwatch-graniteserviceversion20100801.json. The model does not specify the JSON document's internal keys - their requirement is grounded in the recording; the Statistic vs ExtendedStatistic split IS modeled.

## Steps to Reproduce
1. Clone this checkout and boot the emulator from it.
2. Replay the simparity-wire-aws-v1 corpus; the three clusters below reproduce deterministically.
3. PutMetricAlarm for an alarm defined with ExtendedStatistic 'p90' (not Statistic), a 60s period, 3 evaluation periods and TreatMissingData=breaching; let it transition to ALARM with no datapoints.
4. DescribeAlarms for that alarm -> parse MetricAlarms[0].StateReasonData: the percentile must appear under the extended-statistic key the service uses for an ExtendedStatistic alarm, not under 'statistic' (cause 1). Fixture cloudwatch-alarm-firing-describe-filter-mistakes#task#4.
5. DescribeAlarmHistory with HistoryItemType=StateUpdate for the same alarm -> AlarmHistoryItems[0].HistoryData's newState.stateReasonData must carry the corrected document (cause 2). Fixture cloudwatch-alarm-firing-describe-filter-mistakes#task#6.
6. DescribeAlarmsForMetric with the alarm's namespace/metric name -> MetricAlarms[0].StateReasonData must match the DescribeAlarms document (cause 3). Fixture cloudwatch-alarm-firing-describe-filter-mistakes#task#9.
7. Ignore the per-run queryDate/startDate/evaluatedDatapoints timestamps and the request's own threshold and period - only the document's key set and the statistic keying are at issue.
