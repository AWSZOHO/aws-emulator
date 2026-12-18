Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch.alarm-unit-and-percentile-traps-low-sample-percentile-floor-is-ten-over-one-minus-p cloudwatch.p90-alarm-withholds-on-one-outlier-where-a-maximum-alarm-fires cloudwatch.p90-latency-alarm-fires-on-degraded-dependency-and-recovers-on-healthy cloudwatch.cw-get-metric-data-math-expression-is-computed-server-side cloudwatch.metric-math-multi-metric-fill-rate-query cloudwatch.alarm-actions-disabled-suppresses-state-triggered-action cloudwatch.delete-alarms-batch-with-log-alarm-rejected cloudwatch.tag-resource-malformed-arn-rejected
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: cloudwatch.alarm-unit-and-percentile-traps-low-sample-percentile-floor-is-ten-over-one-minus-p|run#15|AssertionError|assert srd.get("statistic") == specs[key][1], (
Issue-Key: cloudwatch.p90-alarm-withholds-on-one-outlier-where-a-maximum-alarm-fires|run#19|KeyError|assert rd["statistic"] == "p90" and rd["evaluatedDatapoints"], f"p90 alarm reason data {rd!r}"
Issue-Key: cloudwatch.p90-latency-alarm-fires-on-degraded-dependency-and-recovers-on-healthy|run#13|KeyError|assert (rd["statistic"], rd["period"], rd["threshold"]) == ("p90", _PERIOD, _THRESHOLD), (
Issue-Key: cloudwatch.cw-get-metric-data-math-expression-is-computed-server-side|run#20|AssertionError|assert by_id["e5"]["Values"] == [0.0], (
Issue-Key: cloudwatch.metric-math-multi-metric-fill-rate-query|run#24|AssertionError|assert e_mul["Values"] == [10.0, 0.0, 120.0], (
Issue-Key: cloudwatch.alarm-actions-disabled-suppresses-state-triggered-action|_receive#27|Timeout|resp = sqs.receive_message(QueueUrl=queue_url, MaxNumberOfMessages=10, WaitTimeSeconds=2)
Issue-Key: cloudwatch.delete-alarms-batch-with-log-alarm-rejected|run#26|AssertionError|assert pair == (
Issue-Key: cloudwatch.tag-resource-malformed-arn-rejected|run#6|AssertionError|assert message == expected_message, f"expected message {expected_message!r}, got {message!r}"
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: c20302eac7d409c6401e3a552ae751c8cf9082b7

# cloudwatch: 5 net-new causes — percentile alarms' StateReasonData omits "statistic", metric math drops a bucket where a multiplied operand is absent, SetAlarmState delivers no AlarmActions notification, and two refusal messages are emulator-authored

> _Note: this issue was identified against the code base at commit `c20302eac7d409c6401e3a552ae751c8cf9082b7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
Five net-new root causes in the CloudWatch data plane and alarm control plane, all in the cloudwatch service. Every cause below is grounded in a failing behavioral check of this sweep; none is marked ALREADY FILED or OWNED.

Cause 1 of 5: an alarm defined with ExtendedStatistic (a percentile) publishes StateReasonData JSON with no `statistic` member, on both the DescribeAlarms read and the DescribeAlarmHistory state-update record.
AWS:      Smithy (cloudwatch 2010-08-01, com.amazonaws.cloudwatch#GraniteServiceVersion20100801): MetricAlarm.StateReasonData is documented as "An explanation for the alarm state, in JSON format."; PutMetricAlarm.ExtendedStatistic carries the percentile (p90, p99) in place of Statistic. The model does not spell the JSON out, so for the document's shape this is recorded behavior only: a metric alarm's stateReasonData object carries `statistic` naming the statistic the evaluation used, alongside `period`, `threshold` and the evaluated/recent datapoints, and for an ExtendedStatistic alarm that member is the percentile string itself ("p90", "p99") — not absent, and not moved to another key. The same object is embedded in each DescribeAlarmHistory HistoryItemType=StateUpdate record under newState.stateReasonData.
Emulator: the key is simply missing. Reading DescribeAlarms StateReasonData of a fired p90 alarm and parsing it gives statistic=None; reading the history record's newState.stateReasonData and indexing ["statistic"] raises KeyError. The surrounding evaluation is right — the p90 and p99 alarms do reach ALARM over the published samples and the record exists — only the document is incomplete.
Why:      stateReasonData is the machine-readable half of an alarm transition. EC2/Application Auto Scaling policies, runbooks and diagnosis tooling read `statistic` (with period and threshold) out of it to decide which series and aggregation caused the breach; with the member absent they see a transition they cannot attribute, and a client that indexes it crashes instead of branching.
Fix:      the CloudWatch alarm evaluator's StateReasonData serializer — the percentile/ExtendedStatistic path must emit `statistic` with the percentile string, in the document served by DescribeAlarms and in the copy embedded in DescribeAlarmHistory's newState.
Traces:   cloudwatch.alarm-unit-and-percentile-traps-low-sample-percentile-floor-is-ten-over-one-minus-p ('p90-100-ignore' StateReasonData statistic=None, expected 'p90'), cloudwatch.p90-alarm-withholds-on-one-outlier-where-a-maximum-alarm-fires (KeyError: 'statistic'), cloudwatch.p90-latency-alarm-fires-on-degraded-dependency-and-recovers-on-healthy (KeyError: 'statistic'). The last two stop on this key, so their downstream assertions (evaluatedDatapoints/recentDatapoints contents, the OK recovery, the withheld-transition evidence) were never reached and are unverified.

Cause 2 of 5: GetMetricData metric math emits NO datapoint at a timestamp where one operand of a MULTIPLICATION is absent, instead of coercing the absent operand to 0 and keeping the bucket.
AWS:      Smithy: GetMetricData.MetricDataQueries[].Expression is free-form metric math and the model states no evaluation rule, so this is recorded behavior only (AWS metric-math documentation states it as well): in a binary arithmetic expression, at a timestamp where at least one operand HAS a datapoint, an absent operand is counted as 0 and the bucket is still emitted; only a timestamp at which EVERY operand is absent emits no datapoint, and the result is still StatusCode Complete. So `m1 * mghost` over a present 4.0 and a never-written series yields 0.0 at that timestamp, and `m1 * m2` over a series with a hole yields 0.0 in the hole's bucket, keeping the bucket count.
Emulator: addition follows the rule (`m1 + mghost` returns [4.0] and `mghost + mghost` returns []), but multiplication drops the bucket: `m1 * mghost` returns [] where AWS returns [0.0], and `m1*m2` over three buckets with SeriesB missing at t1 returns [10.0, 120.0] (two values) where AWS returns [10.0, 0.0, 120.0]. The timestamp disappears from the result rather than being valued 0.
Why:      the values and the bucket COUNT of a math result are what dashboards and math alarms evaluate. A dropped bucket silently shortens the series, so an N-of-M math alarm evaluates a window it never actually filled (and with TreatMissingData it may read the hole as missing rather than as the 0 AWS reports), and a ratio/product panel shows a gap where AWS shows zero.
Fix:      GetMetricData's metric-math expression evaluator in the CloudWatch crate — the absent-operand rule must be applied per TIMESTAMP and uniformly across binary operators (emit 0 for the absent side when any operand has a datapoint; emit nothing only when all are absent), not per operator.
Traces:   cloudwatch.cw-get-metric-data-math-expression-is-computed-server-side (`m1 * mghost` returned [], expected [0.0]), cloudwatch.metric-math-multi-metric-fill-rate-query (`m1*m2` returned [10.0, 120.0], expected [10.0, 0.0, 120.0]). The second check stops here, so its FILL() and RATE() legs are unverified.

Cause 3 of 5: SetAlarmState driving a plain metric alarm into ALARM delivers no AlarmActions notification to its SNS topic, so the actions-enabled/-disabled differential never reaches a verdict.
AWS:      Smithy: SetAlarmState is documented as "Temporarily sets the state of an alarm for testing purposes. When the updated state differs from the previous value, the action configured for the appropriate state is invoked. For example, if your alarm is configured to send an Amazon SNS message when an alarm is triggered, temporarily changing the alarm state to ALARM sends an SNS message." So an alarm created with AlarmActions=[<topic arn>] and ActionsEnabled true (the default) must publish an alarm notification to that topic on a SetAlarmState('ALARM') transition, and the SQS subscriber of that topic receives a message whose Message body names AlarmName and NewStateValue=ALARM.
Emulator: nothing is delivered. The check's POSITIVE CONTROL — actions still enabled, one SetAlarmState('ALARM') on a freshly created alarm whose AlarmActions is a subscribed SNS topic — never sees a message and the check is killed at its 60 s budget before DisableAlarmActions is ever exercised. DescribeAlarms/Disable/EnableAlarmActions themselves were not reached.
Why:      the alarm action is the whole point of an alarm. A client testing its notification wiring with SetAlarmState (the documented way to do it) sees silence, and any negative-delivery assertion about DisableAlarmActions is vacuous because delivery never happens either way.
Fix:      the alarm-action dispatch path shared by SetAlarmState and the evaluator in the CloudWatch crate — a state transition must publish the configured AlarmActions (SNS publish) and record the Action history item, gated on ActionsEnabled. Open issues 20261210T141905Z-cloudwatch-sns-a-cfn-deployed-alarm-driven-to.md and 20261126T150900Z-cloudwatch-sns-the-cfn-deployed-alarm-sns-sqs.md report the same silence for a CFN-DEPLOYED alarm under the cloudwatch__sns heading; neither carries this check's replay key, and this one shows the same failure for an alarm created directly by PutMetricAlarm, with no CloudFormation involved.
Traces:   cloudwatch.alarm-actions-disabled-suppresses-state-triggered-action (Check timed out after 60.0s, waiting on the baseline delivery).

Cause 4 of 5: DeleteAlarms refusing a batch that names MORE THAN ONE log alarm answers the right code and status with an emulator-authored message.
AWS:      Smithy: DeleteAlarms.AlarmNames is required, @length min 0 max 100; the operation models only ResourceConflict (409) and ResourceNotFound (404), so a batch-composition refusal is the awsQuery common ValidationError at HTTP 400. Recorded behavior for the message: the request is refused whole with code `ValidationError`, HTTP 400 and message `Cannot delete [N] Log Alarms as only one log alarm delete is allowed in single request` — fixed text `Cannot delete [` ... `] Log Alarms as only one log alarm delete is allowed in single request`, with the single variable part N = the number of LOG alarms named in the request's AlarmNames (2 in the replayed run, which is a request-derived value and not part of the template).
Emulator: code `ValidationError` and HTTP 400 are right; the message is `Log alarms cannot be batch deleted.` — a different sentence that carries neither the bracketed count nor AWS's statement of the rule (at most one log alarm per request). The neighbouring class, a log alarm MIXED with a metric alarm, is already correct in this emulator (`Cannot delete log alarms together with metric or composite alarms in the same request` matched).
Why:      the batch was correctly refused, so the message is the only part of the response that carries the rule; a client, SDK error mapper or CLI user matching AWS's sentence for this class does not recognize the refusal and cannot read how many log alarms offended.
Fix:      DeleteAlarms' batch-composition validation in the CloudWatch crate — the message for the "more than one log alarm in one request" class. Open issue 20261213T045217Z-cloudwatch-logs-cloudwatch-deletealarms-naming-two-log-alarms-is-refused.md reports this class from a cloudwatch__logs check and its replay key does not include this check; the emulator's current wording has also changed from the one that issue quotes, so this check's key must be re-replayed in its own right.
Traces:   cloudwatch.delete-alarms-batch-with-log-alarm-rejected (two log alarms in one DeleteAlarms gave ('ValidationError', 'Log alarms cannot be batch deleted.', 400)).

Cause 5 of 5: TagResource refusing a ResourceARN that is not ARN-shaped answers the right code with an emulator-authored message that drops the offending value.
AWS:      Smithy: TagResource.ResourceARN is required, @length min 1 max 1024; the operation models InvalidParameterValueException with awsQueryError code `InvalidParameterValue` at HTTP 400. Recorded behavior for the message: a non-ARN ResourceARN is refused with code `InvalidParameterValue` and message `ResourceARN must be valid and belong to a CloudWatch resource: <value>` — fixed text `ResourceARN must be valid and belong to a CloudWatch resource: ` followed by the rejected ResourceARN exactly as the request sent it. ListTagsForResource refuses the same value with the same code and message.
Emulator: the code `InvalidParameterValue` is right, but the message is `ARN is invalid.` — a different sentence that also omits the offending value, so the caller cannot tell which ResourceARN was rejected. (The check stops on TagResource, so the ListTagsForResource message and the positive control on a real alarm ARN are unverified; the same validator serves both.)
Why:      a client that surfaces or matches AWS's message for this class gets neither the rule ("must be valid and belong to a CloudWatch resource") nor the value it sent, which is the only way to identify the bad entry when tagging is driven from a list of ARNs.
Fix:      ResourceARN validation shared by TagResource/ListTagsForResource/UntagResource in the CloudWatch crate — render AWS's sentence and interpolate the request's ResourceARN.
Traces:   cloudwatch.tag-resource-malformed-arn-rejected (expected message 'ResourceARN must be valid and belong to a CloudWatch resource: <value>', got 'ARN is invalid.').

## Evidence
Cause 1 — percentile alarm StateReasonData omits `statistic`
  cloudwatch.alarm-unit-and-percentile-traps-low-sample-percentile-floor-is-ten-over-one-minus-p [mismatch]
    File "check_cloudwatch_alarm_unit_and_percentile_traps_low_sample_percentile_floor_is_ten_over_one_minus_p.py", line 108, in run
      assert srd.get("statistic") == specs[key][1]
    AssertionError: 'p90-100-ignore' StateReasonData statistic=None, expected 'p90'
  cloudwatch.p90-alarm-withholds-on-one-outlier-where-a-maximum-alarm-fires [error]
    line 74: assert rd["statistic"] == "p90" and rd["evaluatedDatapoints"]  -> KeyError: 'statistic'
  cloudwatch.p90-latency-alarm-fires-on-degraded-dependency-and-recovers-on-healthy [error]
    line 59: assert (rd["statistic"], rd["period"], rd["threshold"]) == ("p90", 10, 15000.0)  -> KeyError: 'statistic'
    (rd is DescribeAlarmHistory item newState.stateReasonData of the ALARM transition)
  expected: stateReasonData JSON contains statistic=<the alarm's ExtendedStatistic percentile>, e.g. "p90"
  actual:   the key is absent from the document entirely

Cause 2 — metric math drops the bucket for an absent MULTIPLIED operand
  cloudwatch.cw-get-metric-data-math-expression-is-computed-server-side [mismatch]
    one GetMetricData over Numerator=4.0, Denominator=1.0 and a never-written NeverWritten (mghost):
      e1 'm1 + m2'        -> [5.0]   (expected [5.0])   PASS
      e2 'm1 / m2 * 100'  -> [400.0] (expected [400.0]) PASS
      e3 'SUM([m1,m2])'   -> [5.0]   (expected [5.0])   PASS
      e4 'm1 + mghost'    -> [4.0]   (expected [4.0])   PASS
      e5 'm1 * mghost'    -> []      (expected [0.0])   FAIL
    AssertionError: m1 * mghost returned [], expected [0.0]. ... if the absent operand were IGNORED rather than coerced to 0 the product would be 4.0, and if the expression were dropped it would be []
  cloudwatch.metric-math-multi-metric-fill-rate-query [mismatch]
    SeriesA = 10/20/40 at t0/t1/t2, SeriesB = 1 at t0 and 3 at t2 (no datapoint at t1):
    expected e_mul 'm1*m2' Values [10.0, 0.0, 120.0]; got [10.0, 120.0] — the t1 bucket is missing, not 0

Cause 3 — SetAlarmState delivers no AlarmActions notification
  cloudwatch.alarm-actions-disabled-suppresses-state-triggered-action [mismatch]
    Error: Check timed out after 60.0s
    The check creates an SQS queue with an sns.amazonaws.com SendMessage policy, subscribes it to a
    fresh SNS topic, PutMetricAlarm(..., AlarmActions=[topic], ActionsEnabled default true), then
    SetAlarmState(StateValue='ALARM'). The positive control waits for exactly one notification
    (expecting Message.AlarmName == the alarm and NewStateValue == 'ALARM'); none arrives and the
    run is killed at its budget before DisableAlarmActions is reached.
    expected: one SNS->SQS message per state transition while ActionsEnabled is true
    actual:   no message at all

Cause 4 — DeleteAlarms two-log-alarm refusal message
  cloudwatch.delete-alarms-batch-with-log-alarm-rejected [mismatch]
    DeleteAlarms(AlarmNames=[<metric alarm>, <log alarm>]) -> ('ValidationError', 'Cannot delete log alarms together with metric or composite alarms in the same request', 400)  PASS
    DeleteAlarms(AlarmNames=[<log alarm A>, <log alarm B>]):
      expected ('ValidationError', 'Cannot delete [2] Log Alarms as only one log alarm delete is allowed in single request', 400)
      actual   ('ValidationError', 'Log alarms cannot be batch deleted.', 400)
    Only the message diverges; the `2` is the count of LOG alarms named in the request, the rest is fixed text.

Cause 5 — TagResource malformed-ARN refusal message
  cloudwatch.tag-resource-malformed-arn-rejected [mismatch]
    TagResource(ResourceARN='<a bare name, not an ARN>', Tags=[{team: sim2real}]):
      Error.Code: InvalidParameterValue (matches AWS)
      expected Error.Message: 'ResourceARN must be valid and belong to a CloudWatch resource: <the rejected value>'
      actual   Error.Message: 'ARN is invalid.'
    Fixed text is 'ResourceARN must be valid and belong to a CloudWatch resource: '; the trailing value is the request's ResourceARN.

## Steps to Reproduce
Cause 1 (percentile stateReasonData):
1. PutMetricAlarm with ExtendedStatistic='p90', Namespace/MetricName of a fresh series, Period=10, EvaluationPeriods=1, Threshold=15000.0, ComparisonOperator='GreaterThanThreshold', TreatMissingData='notBreaching', ActionsEnabled=false.
2. PutMetricData one datum per period above the threshold until DescribeAlarms reports StateValue='ALARM'.
3. json.loads(DescribeAlarms(AlarmNames=[name]).MetricAlarms[0].StateReasonData) and read 'statistic' — expect the percentile string 'p90'.
4. DescribeAlarmHistory(AlarmName=name, HistoryItemType='StateUpdate'), take the item whose newState.stateValue=='ALARM', json-parse newState.stateReasonData and read 'statistic', 'period', 'threshold' — expect ('p90', <Period>, <Threshold>).

Cause 2 (metric math absent operand under '*'):
1. PutMetricData Namespace=<fresh ns>: Numerator=4.0 and Denominator=1.0 at the same minute T (Unit=Count); write NOTHING for a third metric name 'NeverWritten'.
2. GetMetricData(StartTime=T-2m, EndTime=T+2m) with MetricStat queries m1=Numerator, m2=Denominator, mghost=NeverWritten (all ReturnData=false, Period=60, Stat='Maximum') and expressions e4='m1 + mghost', e5='m1 * mghost', e6='mghost + mghost' (ReturnData=true).
3. Compare: e4.Values == [4.0], e5.Values == [0.0], e6.Values == [] with StatusCode 'Complete'. The emulator returns [] for e5.
4. Variant with a hole inside a series: write SeriesA at t0/t1/t2 = 10/20/40 and SeriesB at t0/t2 = 1/3 only, then GetMetricData with expression 'm1*m2' over those three 60 s buckets — expect [10.0, 0.0, 120.0] (three values).

Cause 3 (SetAlarmState action delivery):
1. CreateQueue; SetQueueAttributes with a Policy allowing sns.amazonaws.com sqs:SendMessage on the queue ARN for the topic ARN; CreateTopic; Subscribe(Protocol='sqs', Endpoint=<queue arn>).
2. PutMetricAlarm(AlarmName=<fresh>, Namespace=<fresh>, MetricName='Errors', Statistic='Average', Period=60, EvaluationPeriods=1, Threshold=1.0, ComparisonOperator='GreaterThanThreshold', AlarmActions=[<topic arn>], TreatMissingData='missing').
3. SetAlarmState(AlarmName=<alarm>, StateValue='ALARM', StateReason='baseline') and ReceiveMessage on the queue — expect one message whose Message body has AlarmName=<alarm> and NewStateValue='ALARM'.
4. Then DisableAlarmActions / SetAlarmState('OK') -> SetAlarmState('ALARM') (expect no delivery) and EnableAlarmActions / fresh transition (expect exactly one).

Cause 4 (DeleteAlarms batch):
1. CreateLogGroup; create an IAM role trusting logs.amazonaws.com; PutLogAlarm twice against that group (ScheduledQueryConfiguration with QueryString/LogGroupIdentifiers/ScheduledQueryRoleARN/AggregationExpression 'count(*)'/rate(15 minutes)), plus one ordinary PutMetricAlarm.
2. DeleteAlarms(AlarmNames=[<metric alarm>, <log alarm A>]) — refusal must be ('ValidationError', 'Cannot delete log alarms together with metric or composite alarms in the same request', 400).
3. DeleteAlarms(AlarmNames=[<log alarm A>, <log alarm B>]) — refusal must be ('ValidationError', 'Cannot delete [2] Log Alarms as only one log alarm delete is allowed in single request', 400); the emulator answers 'Log alarms cannot be batch deleted.'.
4. Confirm nothing was deleted, then delete each alarm one by one (each succeeds).

Cause 5 (TagResource ResourceARN validation):
1. cloudwatch.TagResource(ResourceARN='<a fresh bare name, not an ARN>', Tags=[{'Key':'team','Value':'sim2real'}]) and read Error.Code/Error.Message — expect InvalidParameterValue / 'ResourceARN must be valid and belong to a CloudWatch resource: <that value>'.
2. cloudwatch.ListTagsForResource(ResourceARN=<same value>) — expect the same code and message.
3. Positive control: PutMetricAlarm, then TagResource/ListTagsForResource on 'arn:aws:cloudwatch:<region>:<account>:alarm:<name>' succeed and round-trip the tag.

## Resolution

* Cause 2 — "metric math drops the bucket for an absent MULTIPLIED operand" — is FIXED. The reading
  of an absent operand was a property of the OPERATOR
  (`src/state/metric_math.rs`, `Operator::reads_an_absent_operand_as_zero`, false for `*`, `/`, `%`
  and `^`), so `Evaluation::zip_indexed` skipped the whole bucket for those operators and a
  product's time stamps were the INTERSECTION of its operands'. The reading is now per TIME STAMP
  and the same for every binary operator: a bucket at least one operand reports is answered, with
  the absent side read as 0; a bucket no operand reports is in neither series and is answered by
  neither; a bucket whose two values leave the operator no finite number (a quotient or a remainder
  by a zero, published or filled) is still counted among the result's dropped points. The suites
  that had pinned the operator-keyed rule now pin this one
  (`tests/all/metric_math_operand_alignment.rs`, `tests/all/metric_data_plane_identity.rs`),
  with rows for the recorded shapes: a hole BETWEEN two reported periods, which keeps the bucket
  count, and a never-written operand.
* Causes 1, 4 and 5 — the percentile `stateReasonData` `statistic` member, the "more than one log
  alarm" refusal message and the non-ARN `ResourceARN` refusal message — are FIXED in the tree this
  fix was made on: the evaluator's serializer emits the statistic the fold used whichever member
  configured it (`src/state/alarm_evaluation.rs`, `state_reason_data`), `DeleteAlarms` words the
  count-bearing refusal (`src/ops/delete_alarms.rs`, `multiple_log_alarms_refusal`) and the ARN
  validator interpolates the rejected value (`src/state.rs`). All three replay clean.
* Cause 3 — "SetAlarmState delivers no AlarmActions notification" — is NOT A DEFECT: the leg is
  served, and what consumes the check's budget is the check's own wall clock. The publish is made
  INSIDE the forcing call (`src/ops/set_alarm_state.rs` settles the alarms it moved before it
  answers), so the notification is on the subscribed queue by the time `SetAlarmState` replies. The
  new suite `tests/all/zz_probe_query_wire_delivery.rs` drives the whole round — the alarm written
  with `AlarmActions.member.1` on the `awsQuery` FORM wire a query-protocol client sends, the
  baseline force, `DisableAlarmActions` with the suppressed transition still moving the state and
  delivering nothing, and `EnableAlarmActions` restoring delivery — in 0.2 s, and
  `core/router/tests/all/cloudwatch_client_forced_alarm_action_on_a_started_emulator.rs` already
  drives the same sequence against the BUILT BINARY with request authentication on. The check's own
  mandatory waits (a baseline poll of up to 90 s and an absence window held for at least
  max(60 s, 3x the measured latency)) are at or past its 60 s per-check cap whatever the emulator
  answers, which is why the cut lands in `_receive`, the helper every one of its polls goes through.
  The same reason is recorded for this trace id in
  `issues/things-that-now-work/20261125T151059Z-cloudwatch-the-disablealarmactions-suppression-scenario-reaches-no-verdict.md`
  and `issues/things-that-now-work/20261130T212151Z-cloudwatch-setalarmstate-delivers-no-alarmactions-notification-so-the.md`.
