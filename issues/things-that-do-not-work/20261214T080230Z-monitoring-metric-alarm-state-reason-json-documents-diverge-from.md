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
Issue-Commit: ad786fa5d2b6be84c4b6ca4ecdce2d9143aa7a90

# Metric alarm state-reason JSON documents diverge from AWS

> _Note: this issue was identified against the code base at commit `ad786fa5d2b6be84c4b6ca4ecdce2d9143aa7a90`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
Every CloudWatch read that surfaces a METRIC alarm's machine-readable state explanation serves a JSON document that does not conform to the document AWS serves for the same evaluation. All three steps matched on status (200 -> 200) and on the human-readable StateReason text, and still returned the wrong embedded document, so this is a body-fidelity defect in the builder that composes that document, not an error-path divergence. The replay redacts the document's per-run values and asserts its SHAPE; the assertion fails on all three surfaces. 3 causes are bundled here; all 3 must be closed.

Cause 1 of 3 - DescribeAlarms serves a MetricAlarms[].StateReasonData document whose shape does not match AWS's.
AWS: Smithy: MetricAlarm.StateReasonData targets StateReasonData (@length 0..4000), documented as 'An explanation for the alarm state, in JSON format'; the model does not fix the document's keys, so the document itself is recorded behavior only. The recording shows AWS serving, for a percentile (ExtendedStatistic) alarm that transitioned to ALARM because no datapoints arrived and missing datapoints are treated as breaching, a fixed-key evaluation document whose variable parts are the evaluation's own values (the query and window timestamps, the alarm's statistic/extended statistic, its period and threshold, and one entry per evaluated period); the replay asserts that shape and rejects the emulator's.
Emulator: serves {"version":"1.0","queryDate":<ts>,"startDate":<ts>,"extendedStatistic":<stat>,"period":<n>,"recentDatapoints":[],"threshold":<n>,"evaluatedDatapoints":[{"timestamp":<ts>},...]} - the shape assertion fails on it. Hypothesis: the mismatch is in how the per-period entries and the surrounding keys are composed (the emulator's evaluatedDatapoints entries carry only a 'timestamp' member and are emitted newest-period-first), not in the per-run timestamp or threshold values, which are redacted before comparison.
Why: StateReasonData is the machine-readable half of the alarm explanation; clients parse it with strict, fixed-key deserializers to find out which periods were evaluated and why the alarm fired. A document with a different key composition than the service's either fails to deserialize or yields a null where the caller looks for the evaluated periods, so automation that reacts to an alarm transition sees no evidence for it.
Fix: the metric-alarm state-reason-data builder in alarm state (the component that composes the evaluation document when an alarm's state is recomputed), surfaced through the DescribeAlarms serializer. The same document is re-used by causes 2 and 3, so it must be fixed once in the builder and not patched per serializer.
Traces: cloudwatch-alarm-firing-describe-filter-mistakes#task#4 (cluster also covers cloudwatch-alarm-firing-describe-filter-mistakes#task#5, cloudwatch-albos-alarm-lookup-and-state-mistakes#task#4, cloudwatch-albos-alarm-lookup-and-state-mistakes#task#6, cloudwatch-sftp-traj-add-alarm-actions#task#5, cloudwatch-sftp-traj-add-alarm-actions#task#7, cloudwatch-sftp-traj-alarm-reference-reads#task#2)

Cause 2 of 3 - DescribeAlarmHistory serves an AlarmHistoryItems[].HistoryData document that embeds the same defective evaluation document.
AWS: Smithy: AlarmHistoryItem.HistoryData targets HistoryData (@length 1..4095), documented as 'Data about the alarm, in JSON format'; the document's keys are recorded behavior only. The recording shows a state-update history item as a document carrying the transition's old and new state - each with its state value and its text explanation, and the new state additionally with the machine-readable evaluation document of cause 1. The replay asserts that shape and rejects the emulator's.
Emulator: serves {"version":"1.0","oldState":{"stateValue":...,"stateReason":...},"newState":{"stateValue":...,"stateReason":...,"stateReasonData":{<the cause-1 document>}}} and fails the shape assertion.
Why: HistoryData is how a caller audits an alarm transition after the fact - a post-incident review reads the old and new state and the evaluated periods out of it. Because the history document nests the cause-1 evaluation document verbatim, the defect is republished on the history surface: a client that parses either one gets the same wrong keys, and fixing only the DescribeAlarms projection would leave the history read wrong.
Fix: as cause 1 - the shared state-reason-data builder; verify through the DescribeAlarmHistory projection, which must embed the corrected document rather than re-derive it.
Traces: cloudwatch-alarm-firing-describe-filter-mistakes#task#6 (cluster also covers cloudwatch-albos-alarm-lookup-and-state-mistakes#task#8, cloudwatch-latency-alarm-history-query-mistakes#task#6, cloudwatch-sftp-traj-alarm-reference-reads#task#5)

Cause 3 of 3 - DescribeAlarmsForMetric serves the same wrong MetricAlarms[].StateReasonData document.
AWS: Smithy: DescribeAlarmsForMetric returns MetricAlarms (list of MetricAlarm), so StateReasonData is the same modeled member and carries the same document as in cause 1; recorded behavior only for the document's keys.
Emulator: echoes the cause-1 document and fails the shape assertion on it.
Why: this is the third read surface for the same field, reached by metric lookup rather than by alarm name. It confirms the defect is in how the document is built and stored, not in one serializer, so a caller cannot avoid it by changing which read it uses.
Fix: as cause 1; verify through the DescribeAlarmsForMetric projection.
Traces: cloudwatch-alarm-firing-describe-filter-mistakes#task#9 (cluster also covers cloudwatch-sftp-traj-alarm-reference-reads#task#8)

Related open issue, which does NOT own these clusters: 20261209T154025Z-monitoring-alarm-metric-and-dashboard-read-responses-omit-modeled.md covers the COMPOSITE alarm's StateReason/StateReasonData (its cause 3, where the emulator adds an extra 'version' key to {"triggeringAlarms":[]}). The three causes here are the METRIC alarm evaluation document and the alarm history document, which that issue does not cover.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout (emulator_up=true, score 93.0%, 1208 steps, 84 mismatched). All three clusters are 200 -> 200 with the status and every other member matching; only the embedded JSON document diverges.

Cause 1 - cloudwatch-alarm-firing-describe-filter-mistakes#task#4, DescribeAlarms, expected status 200, actual 200. Reported divergence: "$.MetricAlarms[0].StateReasonData: value_mismatch (expected '<shaped-not-asserted>', got '{\"version\":\"1.0\",\"queryDate\":\"2026-12-14T07:57:33.427+0000\",\"startDate\":\"2026-12-14T07:54:00.000+0000\",\"extendedStatistic\":\"p90\",\"period\":60,\"recentDatapoints\":[],\"threshold\":15000.0,\"evaluatedDatapoints\":[{\"timestamp\":\"2026-12-14T07:56:00.000+0000\"},{\"timestamp\":\"2026-12-14T07:55:00.000+0000\"},{\"timestamp\":\"2026-12-14T07:54:00.000+0000\"}]}')". 'expected <shaped-not-asserted>' means the recorded value's per-run contents were redacted and only its shape is asserted; the assertion failed. divergence_key: service=monitoring|DescribeAlarms|status=200->200|keys=$.MetricAlarms[0].StateReasonData. Cluster size 7.
The timestamps, the 15000.0 threshold and the p90 statistic above are this run's values filling the document, not requirements; the requirement is the document's key composition.

Cause 2 - cloudwatch-alarm-firing-describe-filter-mistakes#task#6, DescribeAlarmHistory, expected 200, actual 200. "$.AlarmHistoryItems[0].HistoryData: value_mismatch (expected '<shaped-not-asserted>', got '{\"version\":\"1.0\",\"oldState\":{\"stateValue\":\"INSUFFICIENT_DATA\",\"stateReason\":\"Unchecked: Initial alarm creation\"},\"newState\":{\"stateValue\":\"ALARM\",\"stateReason\":\"Threshold Crossed: no datapoints were received for 3 periods and 3 missing datapoints were treated as [Breaching].\",\"stateReasonData\":{ ... same document as cause 1 ... }}}')". divergence_key: service=monitoring|DescribeAlarmHistory|status=200->200|keys=$.AlarmHistoryItems[0].HistoryData. Cluster size 4.

Cause 3 - cloudwatch-alarm-firing-describe-filter-mistakes#task#9, DescribeAlarmsForMetric, expected 200, actual 200. "$.MetricAlarms[0].StateReasonData: value_mismatch (expected '<shaped-not-asserted>', got '{\"version\":\"1.0\",...,\"evaluatedDatapoints\":[{\"timestamp\":...},...]}')" - byte-identical to cause 1's actual document. divergence_key: service=monitoring|DescribeAlarmsForMetric|status=200->200|keys=$.MetricAlarms[0].StateReasonData. Cluster size 2.

Model citations: smithy_query shape=MetricAlarm,AlarmHistoryItem and doc shape=MetricAlarm member=StateReasonData on services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/smithy-model/com-amazonaws-cloudwatch-graniteserviceversion20100801.json - StateReasonData (@length 0..4000) 'An explanation for the alarm state, in JSON format'; HistoryData (@length 1..4095) 'Data about the alarm, in JSON format'. Neither member constrains the document's keys, so the document's composition is grounded in the recording.

## Steps to Reproduce
1. Clone this checkout and boot the emulator from it.
2. Replay the simparity-wire-aws-v1 corpus (replay_wire_corpus).
3. Cause 1: replay cloudwatch-alarm-firing-describe-filter-mistakes and stop at task#4 - PutMetricAlarm for a percentile alarm with TreatMissingData=breaching, let it transition to ALARM with no datapoints, then DescribeAlarms. MetricAlarms[0].StateReasonData must be the evaluation document AWS serves for that transition (same keys, same per-period entry composition and ordering), not the emulator's current composition.
4. Cause 2: same fixture, task#6 - DescribeAlarmHistory for that alarm. AlarmHistoryItems[0].HistoryData must be AWS's state-update document, with the corrected evaluation document nested under the new state.
5. Cause 3: same fixture, task#9 - DescribeAlarmsForMetric for the alarm's namespace/metric/dimensions. MetricAlarms[0].StateReasonData must match the corrected document from step 3.
6. Re-replay cloudwatch-albos-alarm-lookup-and-state-mistakes, cloudwatch-sftp-traj-add-alarm-actions, cloudwatch-sftp-traj-alarm-reference-reads and cloudwatch-latency-alarm-history-query-mistakes to confirm the other cluster members clear too.
