Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch.alarm-evaluation-engine-fewer-breaches-than-evaluation-periods-withhold-alarm cloudwatch.alarm-evaluation-engine-greater-than-operators-split-at-equal-threshold cloudwatch.alarm-evaluation-engine-less-than-operators-split-at-equal-threshold cloudwatch.alarm-evaluation-engine-metric-math-alarm-evaluates-the-computed-series cloudwatch.alarm-evaluation-engine-other-dimension-breaches-withheld-from-alarm cloudwatch.alarm-evaluation-engine-state-machine-advances-only-from-published-data cloudwatch.alarm-evaluation-engine-statistic-maximum-alarms-where-average-does-not cloudwatch.alarm-m-of-n-holds-at-m-minus-one-and-fires-at-m cloudwatch.alarm-missing-data-and-m-of-n-non-consecutive-pair-fires-2-of-3-not-3-of-3
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: cloudwatch.alarm-evaluation-engine-fewer-breaches-than-evaluation-periods-withhold-alarm|run#17|AssertionError|assert len(crd["evaluatedDatapoints"]) == 2, f"{crd['evaluatedDatapoints']!r}"
Issue-Key: cloudwatch.alarm-evaluation-engine-greater-than-operators-split-at-equal-threshold|_assert_decision#16|AssertionError|assert len(ev) == evaluated, f"evaluatedDatapoints {ev!r}, expected {evaluated}"
Issue-Key: cloudwatch.alarm-evaluation-engine-less-than-operators-split-at-equal-threshold|_assert_decision#16|AssertionError|assert len(ev) == evaluated, f"evaluatedDatapoints {ev!r}, expected {evaluated}"
Issue-Key: cloudwatch.alarm-evaluation-engine-metric-math-alarm-evaluates-the-computed-series|_words_and_data#12|AssertionError|assert len(ev) == evaluated, f"evaluatedDatapoints {ev!r}, expected {evaluated}"
Issue-Key: cloudwatch.alarm-evaluation-engine-other-dimension-breaches-withheld-from-alarm|_words_and_data#13|AssertionError|assert len(ev) == evaluated, f"evaluatedDatapoints {ev!r}, expected {evaluated}"
Issue-Key: cloudwatch.alarm-evaluation-engine-state-machine-advances-only-from-published-data|run#63|AssertionError|assert dp["value"] == _LOW and _ts(dp["timestamp"]) in resume_buckets, (
Issue-Key: cloudwatch.alarm-evaluation-engine-statistic-maximum-alarms-where-average-does-not|_words_and_data#14|AssertionError|assert len(ev) == evaluated, f"evaluatedDatapoints {ev!r}, expected {evaluated}"
Issue-Key: cloudwatch.alarm-m-of-n-holds-at-m-minus-one-and-fires-at-m|run#33|AssertionError|assert len(evaluated_ok) == _N - _M + 1 and {d["value"] for d in evaluated_ok} == {_CLEAR}, (
Issue-Key: cloudwatch.alarm-missing-data-and-m-of-n-non-consecutive-pair-fires-2-of-3-not-3-of-3|run#13|AssertionError|assert len(counted) == 2 and {d["value"] for d in counted} == {_BREACH}, (
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 2a78a6ee4b3272216e7cacb71e88ada7e802e35e

# cloudwatch: StateReasonData.evaluatedDatapoints is the whole evaluation window instead of only the datapoints that justified the transition

> _Note: this issue was identified against the code base at commit `2a78a6ee4b3272216e7cacb71e88ada7e802e35e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
Cause 1 of 1: the CloudWatch alarm evaluator serialises `evaluatedDatapoints` inside StateReasonData as a copy of the full evaluation window (the same set it reports as `recentDatapoints`), rather than as the subset of datapoints that actually satisfied the predicate for the transition it is recording. Every one of the nine failing checks below stops on this one member; none of them is marked ALREADY FILED or OWNED in the suite report.

Failing check ids for this cause: cloudwatch.alarm-evaluation-engine-fewer-breaches-than-evaluation-periods-withhold-alarm, cloudwatch.alarm-evaluation-engine-greater-than-operators-split-at-equal-threshold, cloudwatch.alarm-evaluation-engine-less-than-operators-split-at-equal-threshold, cloudwatch.alarm-evaluation-engine-metric-math-alarm-evaluates-the-computed-series, cloudwatch.alarm-evaluation-engine-other-dimension-breaches-withheld-from-alarm, cloudwatch.alarm-evaluation-engine-state-machine-advances-only-from-published-data, cloudwatch.alarm-evaluation-engine-statistic-maximum-alarms-where-average-does-not, cloudwatch.alarm-m-of-n-holds-at-m-minus-one-and-fires-at-m, cloudwatch.alarm-missing-data-and-m-of-n-non-consecutive-pair-fires-2-of-3-not-3-of-3.

AWS:      Smithy (cloudwatch 2010-08-01, com.amazonaws.cloudwatch#GraniteServiceVersion20100801) documents MetricAlarm.StateReasonData only as "An explanation for the alarm state, in JSON format.", and the same document is embedded in each DescribeAlarmHistory HistoryItemType=StateUpdate record under newState.stateReasonData. The model does not spell the JSON out, so for this member it is recorded behavior only: the stateReasonData object carries BOTH `recentDatapoints` — the evaluation window, i.e. the last EvaluationPeriods aggregated periods the evaluator looked at — and `evaluatedDatapoints`, which is the JUSTIFICATION: exactly the datapoints whose comparison against the threshold produced the verdict, and nothing else. Consequently, for a transition into ALARM it holds exactly DatapointsToAlarm (M) datapoints, every one of them on the breaching side of the comparison; for a transition into OK it holds exactly EvaluationPeriods - DatapointsToAlarm + 1 (N - M + 1) datapoints, every one of them on the non-breaching side — the minimum set that makes M breaches in the window impossible. The entries also agree with the sentence in StateReason, which cites that same set ("Threshold Crossed: k out of the last n datapoints [<value> (<timestamp>), ...] was/were <relation> the threshold (<threshold>) (minimum <m> datapoints for <from> -> <to> transition)."). This holds identically for alarms on a plain metric, on a dimensioned metric, on a non-default Statistic (Maximum vs Average), and on a metric-math expression, and for both the strict and the or-equal-to comparison operators.

Emulator: `evaluatedDatapoints` is filled with every datapoint in the window, regardless of which side of the threshold each one sits on and regardless of the verdict being recorded. Observed across the nine checks:
  - 2-of-3 ALARM (Statistic=Maximum, Period=10, N=3, M=2, Threshold=50, GreaterThanThreshold) over a window holding two breaches and one in-range value: 3 entries `[{value: 90.0}, {value: 10.0}, {value: 90.0}]`, including the non-breaching 10.0, where AWS lists exactly the two 90.0 datapoints.
  - 3-of-3 OK on the same data: the OK record cites breaching values instead of the in-range one.
  - N=2, M=2 OK ("not greater than" / "not less than" at a value exactly equal to the threshold, and the metric-math, other-dimension and Statistic=Maximum-vs-Average variants): 2 entries where AWS lists 1 (N - M + 1).
  - 5-period, 3-of-5 OK verdict: 5 entries `[1.0, 1.0, 1.0, 99.0, 99.0]` — the whole window including the two breaching 99.0s — where AWS lists exactly the 3 non-breaching 1.0s.
  - 2-of-3 ALARM over an alternating breach/clear minute pattern: 3 entries `[99.0, 1.0, 99.0]` where AWS lists exactly the two 99.0s.
  - ALARM -> OK on a resumed in-range series: the OK record cites a datapoint whose value is the breaching 87.0 at a bucket from BEFORE the resume, instead of one of the in-range buckets that produced the OK.
The surrounding evaluation is otherwise right — the alarms do reach the correct StateValue over the published data (the 2-of-3 control alarms, the 3-of-3 subject stays OK, the or-equal-to operator splits correctly at the threshold) — only this one array in the document is wrong. Because the checks stop on it, the assertions that follow (the timestamp consecutiveness of a 3-of-3 ALARM's cited periods, the observation windows proving no forbidden ALARM, and the StateReason/evaluatedDatapoints cross-check) were never reached and remain unverified.

Why:      stateReasonData is the machine-readable half of an alarm transition and `evaluatedDatapoints` is the part that names WHY. Runbooks, Application Auto Scaling/EC2 policies, incident tooling and dashboards read it to show which periods breached and to attribute a transition to specific buckets; a client that reads it from this emulator is told that in-range datapoints breached (on an ALARM record) or that breaching datapoints cleared the alarm (on an OK record), and any client that derives the effective M (or checks that the cited periods are consecutive) from its length gets EvaluationPeriods every time, so an m-of-n alarm is indistinguishable from an n-of-n one. It also contradicts the alarm's own StateReason sentence, which cites the correct, smaller set, so the two halves of the same record disagree.

Fix:      the StateReasonData serializer in the CloudWatch alarm evaluator (the component that builds the document served by DescribeAlarms' MetricAlarm.StateReasonData and embedded in DescribeAlarmHistory's StateUpdate newState.stateReasonData). It must emit `evaluatedDatapoints` from the datapoints that satisfied the transition predicate — the M breaching datapoints for a transition into ALARM, the N - M + 1 non-breaching datapoints for a transition into OK — keeping `recentDatapoints` as the full window, and must apply the same selection for dimensioned metrics, non-default statistics and metric-math alarms.

Traces:   the nine failing checks listed above; see Evidence for the exact assertion and array from each.

## Evidence
Cause 1 — evaluatedDatapoints is the window, not the justification

  cloudwatch.alarm-evaluation-engine-fewer-breaches-than-evaluation-periods-withhold-alarm [mismatch]
    Period=10, Statistic=Maximum, Threshold=50, GreaterThanThreshold, TreatMissingData=missing;
    control alarm N=3 M=2, subject alarm N=3 M=3; data breaches twice in every three periods.
    assert len(crd["evaluatedDatapoints"]) == 2
    AssertionError: [{'timestamp': '...T03:59:50.000+0000', 'sampleCount': 1.0, 'value': 90.0},
                     {'timestamp': '...T04:00:00.000+0000', 'sampleCount': 1.0, 'value': 10.0},
                     {'timestamp': '...T04:00:10.000+0000', 'sampleCount': 1.0, 'value': 90.0}]
    expected: exactly the two breaching 90.0 datapoints (M=2) for the 2-of-3 ALARM record
    actual:   all three window datapoints, including the in-range 10.0

  cloudwatch.alarm-evaluation-engine-greater-than-operators-split-at-equal-threshold [mismatch]
    N=2, M=2, Threshold=50, value published exactly 50.0; GreaterThanThreshold reaches OK.
    _assert_decision(miss, "not greater than", 50.0, ..., evaluated=1) -> assert len(ev) == evaluated
    AssertionError: evaluatedDatapoints [{value: 50.0}, {value: 50.0}], expected 1

  cloudwatch.alarm-evaluation-engine-less-than-operators-split-at-equal-threshold [mismatch]
    Same shape with LessThan*; the "not less than" OK record:
    AssertionError: evaluatedDatapoints [{value: 50.0}, {value: 50.0}], expected 1

  cloudwatch.alarm-evaluation-engine-metric-math-alarm-evaluates-the-computed-series [mismatch]
    Alarm on expression a+b (20+20=40, below Threshold 50), N=2 M=2, OK record:
    AssertionError: evaluatedDatapoints [{value: 40.0}, {value: 40.0}], expected 1
    (the computed series is evaluated correctly; only the cited set is wrong)

  cloudwatch.alarm-evaluation-engine-other-dimension-breaches-withheld-from-alarm [mismatch]
    N=2 M=2, the alarm's own dimension stays quiet at 5.0, OK record:
    AssertionError: evaluatedDatapoints [{value: 5.0}, {value: 5.0}], expected 1

  cloudwatch.alarm-evaluation-engine-statistic-maximum-alarms-where-average-does-not [mismatch]
    Per period 10,10,10,100 -> Maximum 100.0 (ALARM), Average 32.5 (OK); N=2 M=2, the Average alarm's OK record:
    AssertionError: evaluatedDatapoints [{sampleCount: 4.0, value: 32.5}, {sampleCount: 4.0, value: 32.5}], expected 1

  cloudwatch.alarm-m-of-n-holds-at-m-minus-one-and-fires-at-m [mismatch]
    N=5, M=3, Threshold=10, breach=99.0, clear=1.0; the OK verdict's record:
    assert len(evaluated_ok) == _N - _M + 1 and {d["value"] for d in evaluated_ok} == {1.0}
    AssertionError: the engine's evaluatedDatapoints for the OK verdict are
      [{value: 1.0}, {value: 1.0}, {value: 1.0}, {value: 99.0}, {value: 99.0}];
      real CloudWatch lists exactly the 3 datapoints that satisfied the predicate, all of them the
      non-breaching 1.0 -- it is the justification, not the window

  cloudwatch.alarm-missing-data-and-m-of-n-non-consecutive-pair-fires-2-of-3-not-3-of-3 [mismatch]
    Alternating breach/clear minutes, 2-of-3 alarm, ALARM record:
    assert len(counted) == 2 and {d["value"] for d in counted} == {99.0}
    AssertionError: the ALARM verdict counted [{value: 99.0}, {value: 1.0}, {value: 99.0}];
      expected exactly the two 99.0 datapoints

  cloudwatch.alarm-evaluation-engine-state-machine-advances-only-from-published-data [mismatch]
    High-resolution alarm (Period=10, N=3, Threshold=50, breach 87.0, clear 12.0); after the series
    resumes with in-range values the alarm transitions ALARM -> OK:
    assert dp["value"] == 12.0 and _ts(dp["timestamp"]) in resume_buckets
    AssertionError: ALARM -> OK cites {'timestamp': '...T04:03:40.000+0000', 'sampleCount': 5.0,
      'value': 87.0}, not a resumed in-range bucket ['...T04:04:00+00:00', '...T04:04:10+00:00']
    expected: the OK record cites only in-range datapoints from the resumed buckets
    actual:   it cites a breaching 87.0 datapoint from the pre-resume window

  In every case recentDatapoints (the window) is correct; evaluatedDatapoints duplicates it.

## Steps to Reproduce
ALARM record (justification = the M breaching datapoints):
1. cloudwatch.PutMetricAlarm(AlarmName=<fresh>, Namespace=<fresh ns>, MetricName='Pattern', Statistic='Maximum', Period=10, EvaluationPeriods=3, DatapointsToAlarm=2, Threshold=50.0, ComparisonOperator='GreaterThanThreshold', TreatMissingData='missing', ActionsEnabled=False).
2. PutMetricData (StorageResolution=1) so that the last three 10 s periods hold Maximum 90.0, 10.0, 90.0 — two breaches and one in-range value — keep publishing the pattern until DescribeAlarms reports StateValue='ALARM'.
3. DescribeAlarmHistory(AlarmName=<name>, HistoryItemType='StateUpdate', ScanBy='TimestampAscending'); take the item whose newState.stateValue=='ALARM' and json-parse newState.stateReasonData.
4. Expect recentDatapoints == the three window values and evaluatedDatapoints == exactly the two 90.0 datapoints (len 2), each also named in newState.stateReason's bracketed citation list. The emulator returns all three, including the in-range 10.0.

OK record (justification = N - M + 1 non-breaching datapoints):
5. PutMetricAlarm(AlarmName=<fresh>, Namespace=<fresh ns>, MetricName='Edge', Statistic='Maximum', Period=10, EvaluationPeriods=2, DatapointsToAlarm=2, Threshold=50.0, ComparisonOperator='GreaterThanThreshold', TreatMissingData='missing', ActionsEnabled=False).
6. PutMetricData 50.0 (exactly the threshold) into the last three 10 s buckets and poll DescribeAlarms until the alarm leaves INSUFFICIENT_DATA — it must read 'OK' ("not greater than").
7. Read the StateUpdate into OK as in step 3 and expect len(evaluatedDatapoints) == EvaluationPeriods - DatapointsToAlarm + 1 == 1. The emulator returns 2.
8. Wider m-of-n variant: EvaluationPeriods=5, DatapointsToAlarm=3, Threshold=10.0, publish 1.0,1.0,1.0,99.0,99.0 across five 60 s buckets so the alarm holds OK — expect exactly 3 evaluatedDatapoints, all 1.0; the emulator returns all 5 including both 99.0s.
9. ALARM -> OK variant: drive the alarm into ALARM with breaching values (87.0, Threshold 50.0, Period=10, EvaluationPeriods=3), then resume publishing in-range values (12.0) until it returns to OK — expect the OK record's evaluatedDatapoints to cite only the resumed in-range buckets; the emulator cites a pre-resume breaching 87.0.
10. Repeat steps 5-7 with (a) LessThanThreshold at a value equal to the threshold, (b) an alarm on a metric-math expression a+b whose computed value is below the threshold, (c) a dimensioned metric whose own dimension stays quiet while another dimension breaches, and (d) Statistic='Average' over per-period samples 10,10,10,100 — all four must report 1 evaluated datapoint and all four report 2.
