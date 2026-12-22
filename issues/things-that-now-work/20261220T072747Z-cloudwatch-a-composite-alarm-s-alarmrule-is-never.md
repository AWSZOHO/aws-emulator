Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch.composite-alarm-and-rule-requires-all-children cloudwatch.composite-alarm-boolean-and-logic
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: cloudwatch.composite-alarm-and-rule-requires-all-children|_poll_until#16|Timeout|time.sleep(interval_s)
Issue-Key: cloudwatch.composite-alarm-boolean-and-logic|_poll_composite_state#17|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: d9dee896732ce6e51826920db3436456fc778f6a

# cloudwatch: a composite alarm's AlarmRule is never evaluated against its child alarms — the composite never transitions when the children change state (1 cause)

> _Note: this issue was identified against the code base at commit `d9dee896732ce6e51826920db3436456fc778f6a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutCompositeAlarm

## Description
Cause 1 of 1: a composite alarm created with PutCompositeAlarm does not evaluate its AlarmRule against the live states of the child alarms it names, so DescribeAlarms(AlarmTypes=['CompositeAlarm']) never reports the StateValue the rule implies. Failing checks: cloudwatch.composite-alarm-and-rule-requires-all-children, cloudwatch.composite-alarm-boolean-and-logic.

AWS:      Smithy (com.amazonaws.cloudwatch): PutCompositeAlarmInput$AlarmRule (required, @length 1..10240) is documented as "An expression that specifies which other alarms are to be evaluated to determine this composite alarm's state. For each alarm that you reference, you designate a function that specifies whether that alarm needs to be in ALARM state, OK state, or INSUFFICIENT_DATA state. You can use operators (AND, OR and NOT) to combine multiple functions" — with ALARM("<alarm-name or ARN>") TRUE if the named alarm is in ALARM state, and the documented example 'ALARM(CPUUtilizationTooHigh) AND ALARM(DiskReadOpsTooHigh)' specifying "that the composite alarm goes into ALARM state only if both ... alarms are in ALARM state". CompositeAlarm$StateValue -> StateValue enum [OK, ALARM, INSUFFICIENT_DATA], "The state value for the alarm", with CompositeAlarm$StateTransitionedTimestamp "the timestamp of the last change to the alarm's StateValue". SetAlarmState (AlarmName, StateValue, StateReason all required) drives a child alarm's state temporarily, and CloudWatch re-evaluates every composite alarm whose rule references that child. So for a rule 'ALARM("A") AND ALARM("B")': while both children are OK the composite is OK; with only A in ALARM the composite must stay out of ALARM; once B is also in ALARM the composite must transition to ALARM (and back when a child recovers). The evaluation is a service-side one — a client only writes the children's states and reads the composite's.

Emulator: the composite is created and is visible to DescribeAlarms, but its StateValue does not follow its rule. Both checks drive the two children with SetAlarmState and poll DescribeAlarms(AlarmNames=[composite], AlarmTypes=['CompositeAlarm'])['CompositeAlarms'][0]['StateValue']; both are killed at the suite's 60.0 s ceiling ("Error: Check timed out after 60.0s"). The budget arithmetic places the stall on the final transition, not on the harness: cloudwatch.composite-alarm-boolean-and-logic spends a fixed 20 s window confirming the composite does NOT trip on one child and then polls up to 90 s for ALARM once BOTH children are in ALARM — a composite that evaluates its rule returns from that last poll within one 3 s interval (~23 s total, well inside 60 s), and only a composite that never reaches ALARM can burn the remaining budget. cloudwatch.composite-alarm-and-rule-requires-all-children is the same shape with a 45 s non-transition window plus a 90 s poll for ALARM (~48 s total when the rule is honoured) and is likewise cut at 60 s. Neither check reached an assertion, so no wrong StateValue string was captured; what is observable is that the state the rule requires is never served inside a window many times the one AWS needs.

Why:      composite alarms exist to aggregate child alarms, and every client of one reads the aggregate rather than the children — dashboards, PagerDuty/SNS escalation wired to a composite's AlarmActions, CodeDeploy/AppConfig/Auto Scaling gates that watch a composite, and any 'poll until the composite is ALARM' loop. Against this emulator the aggregate never moves: an AND rule never fires when all of its children fire, so no composite-driven action or gate can ever be exercised, and a client's wait for the composite's state hangs instead of converging. It also silently inverts negative testing — a composite that can never reach ALARM trivially 'passes' a check that it must not fire early.

Fix:      the composite-alarm evaluation component of the cloudwatch service's alarm state: a composite alarm's stored AlarmRule must be parsed and evaluated over the current states of the alarms it references (ALARM/OK/INSUFFICIENT_DATA functions combined with AND/OR/NOT and parentheses, child alarms addressable by name or ARN), and the composite's StateValue (plus StateUpdatedTimestamp/StateTransitionedTimestamp, StateReason) must be recomputed whenever a referenced child's state changes — including changes made through SetAlarmState, not only through metric evaluation — so DescribeAlarms serves the rule's verdict. No open issue covers this: 20261217T070027Z-cloudwatch-7-net-new-causes-in-getmetricdata-expressions.md concerns composite-alarm NOTIFICATION payloads and tag propagation, 20261217T070027Z-cloudwatch-alarm-and-metric-publish-input-validation-is.md concerns PutCompositeAlarm INPUT validation (rule grammar refusals), 20261218T042222Z-cloudwatch-statereasondata-evaluateddatapoints-is-the-whole-evaluation-window.md concerns metric-alarm StateReasonData, and 20261114T080626Z-cloudformation-cloudwatch-2-net-new-causes-a-cfn.md concerns a CFN-deployed composite alarm being invisible to DescribeAlarms (here the composite IS visible). The suite marked neither check ALREADY FILED nor OWNED.

Traces:   cloudwatch.composite-alarm-and-rule-requires-all-children, cloudwatch.composite-alarm-boolean-and-logic.

## Evidence
Failing checks, with the suite's reported detail:

1) cloudwatch.composite-alarm-boolean-and-logic [mismatch]
   Error: Check timed out after 60.0s
   Sequence: PutMetricAlarm x2 (children a, b; Namespace unique, MetricName 'InvocationCount', Statistic Average, Period 60, EvaluationPeriods 1, Threshold 1.0, GreaterThanThreshold) -> PutCompositeAlarm(AlarmRule='ALARM("<a>") AND ALARM("<b>")') -> DescribeAlarms(AlarmNames=[composite], AlarmTypes=['CompositeAlarm']) until visible (<=30 s) -> SetAlarmState(a, ALARM) -> poll 20 s asserting the composite is NOT ALARM -> SetAlarmState(b, ALARM) -> poll up to 90 s for StateValue=='ALARM'.
   Expected (AWS): the last poll observes CompositeAlarms[0].StateValue == 'ALARM' once both AND-ed children are in ALARM; total runtime ~23 s.
   Actual (emulator): the run is killed at the 60 s ceiling, which is only reachable if the final 90 s poll never observes 'ALARM' — the composite does not follow its AND rule when every child it names is in ALARM.

2) cloudwatch.composite-alarm-and-rule-requires-all-children [mismatch]
   Error: Check timed out after 60.0s
   Sequence: PutMetricAlarm x2 + SetAlarmState(child, OK) -> PutCompositeAlarm(AlarmRule='ALARM("<a>") AND ALARM("<b>")') -> poll <=90 s for composite StateValue=='OK' -> SetAlarmState(a, ALARM) -> poll 45 s asserting the composite never becomes ALARM -> SetAlarmState(b, ALARM) -> poll <=90 s for 'ALARM'.
   Expected (AWS): initial OK, no transition on one child, then ALARM once the second child trips; total runtime ~48 s.
   Actual (emulator): killed at the 60 s ceiling — the composite never settles into the state its rule requires (initially OK, and/or ALARM once both children are in ALARM).

Both children are driven only by SetAlarmState, so no metric data or evaluation period is involved: the only thing between the children's states and the composite's StateValue is the AlarmRule evaluation.

## Steps to Reproduce
1. cloudwatch:PutMetricAlarm twice to create two child alarms A and B (any namespace/metric; Period=60, EvaluationPeriods=1, Threshold=1.0, ComparisonOperator=GreaterThanThreshold).
2. cloudwatch:SetAlarmState(AlarmName=A, StateValue='OK', StateReason='init') and the same for B.
3. cloudwatch:PutCompositeAlarm(AlarmName=C, AlarmRule='ALARM("A") AND ALARM("B")').
4. cloudwatch:DescribeAlarms(AlarmNames=[C], AlarmTypes=['CompositeAlarm']) -> expect CompositeAlarms[0].StateValue == 'OK'.
5. cloudwatch:SetAlarmState(AlarmName=A, StateValue='ALARM', StateReason='trip-a-only'); poll step 4 for ~45 s -> expect StateValue stays out of 'ALARM' (one of two AND-ed children).
6. cloudwatch:SetAlarmState(AlarmName=B, StateValue='ALARM', StateReason='trip-b-too'); poll step 4.
   Expected: StateValue becomes 'ALARM' (with StateTransitionedTimestamp advanced) within seconds, as the rule names only these two children and both are in ALARM.
   Observed: the composite never reports 'ALARM'; a poll written against AWS does not terminate and the check is cut at its budget.
7. Repeat with 'ALARM("A") OR ALARM("B")' and with one child in ALARM: the composite must read 'ALARM'; with 'ALARM("A") AND ALARM("B")' and one child OK it must read 'OK'.
