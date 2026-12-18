Issue-Source: trace-sweep-divergence
Issue-Trace: cwp-describe-alarms-prefix-pagination
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cwp-describe-alarms-prefix-pagination cwp-list-alarm-mute-rules-pagination
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: monitoring|DescribeAlarms|2xx->2xx|$.MetricAlarms[*]
Issue-Key: monitoring|ListAlarmMuteRules|2xx->2xx|$.AlarmMuteRuleSummaries[*]
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 712a3f38ae99d556d40c071c6e89224a5f30d287

# CloudWatch pagination replays the first page instead of ending the walk

> _Note: this issue was identified against the code base at commit `712a3f38ae99d556d40c071c6e89224a5f30d287`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
2 causes, one shared fault: when a CloudWatch list operation is continued with the NextToken the emulator itself issued, the emulator ignores the token's position and serves the FIRST page's items again instead of the remaining (empty) page, so a paginated walk never terminates and returns duplicates.

Cause 1 of 2: DescribeAlarms continued with its own NextToken after a prefix+MaxRecords walk is exhausted. AWS: 200 with the remaining page — the item lists are present and EMPTY once the listing is exhausted, and the alarms already handed out on earlier pages are NOT repeated. Smithy: DescribeAlarms is @paginated(inputToken NextToken, outputToken NextToken, pageSize MaxRecords) with output members CompositeAlarms/MetricAlarms/LogAlarms and error InvalidNextToken. Emulator: 200 whose $.MetricAlarms carries two alarms the walk had already returned (the AlarmNamePrefix-matching alarms '...-a' and '...-b'), where the recording has no MetricAlarms entries at all. Why: a client that loops 'while NextToken' either loops forever or accumulates each alarm once per page, so any enumeration of more than one page of alarms is wrong. Fix: DescribeAlarms' pagination component — the continuation token must carry (and the handler must apply) the position in the filtered result set, not be accepted and discarded. Note: open issue 20261029T203422Z-monitoring-cloudwatch-alarm-writes-and-pagination-skip-validation-or.md names this same fixture step for an EARLIER symptom (the token being refused with 400); the token is now accepted but not honoured, which that issue's replay key no longer covers. Traces: cwp-describe-alarms-prefix-pagination#task#7.

Cause 2 of 2: ListAlarmMuteRules continued with its own NextToken after the mute-rule walk is exhausted. AWS: 200 with an empty AlarmMuteRuleSummaries list on the terminal page and no repetition of rules already returned. Smithy: ListAlarmMuteRules is @paginated(inputToken NextToken, outputToken NextToken, items AlarmMuteRuleSummaries, pageSize MaxRecords) with error InvalidNextToken. Emulator: 200 repeating the two mute-rule summaries ('...-mr-a' and '...-mr-b') the earlier page already returned, where the recording expects none. Why: identical — mute-rule enumeration never terminates and double-counts rules. Fix: the same shared pagination/continuation-token component as applied to ListAlarmMuteRules. Traces: cwp-list-alarm-mute-rules-pagination#task#9.

## Evidence
Replay (simparity-wire-aws-v1), 2 clusters, both status 200 -> 200 with extra items where the recording has none.
1. DescribeAlarms, cwp-describe-alarms-prefix-pagination#task#7: $.MetricAlarms[0] extra (expected None, got AlarmName 'sim2real-probe-cwp-alpg-002b89fc-a', StateValue INSUFFICIENT_DATA, MetricName 'cwp-alpg', Namespace 'Sim2Real/Probe'); $.MetricAlarms[1] extra (expected None, got AlarmName 'sim2real-probe-cwp-alpg-002b89fc-b'). Both are the alarms the preceding page already served.
2. ListAlarmMuteRules, cwp-list-alarm-mute-rules-pagination#task#9: $.AlarmMuteRuleSummaries[0] extra (expected None, got AlarmMuteRuleArn 'arn:aws:cloudwatch:us-west-2:000000000000:alarm-mute-rule:sim2real-probe-cwp-mrpg-62429154-mr-a', Status SCHEDULED, MuteType 'recurring'); $.AlarmMuteRuleSummaries[1] extra (expected None, got '...-mr-b').
The generated alarm/mute-rule names, ARNs and timestamps above are this run's; the requirement is that the continuation page contain the items AFTER the token's position (here: none), not the first page's items again.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Create two alarms sharing a name prefix, then DescribeAlarms with that AlarmNamePrefix and MaxRecords small enough to page; take the returned NextToken and call DescribeAlarms again with it (cwp-describe-alarms-prefix-pagination#task#7) — observe the same alarms returned a second time instead of empty MetricAlarms.
3. Create two alarm mute rules, page ListAlarmMuteRules with MaxRecords, then re-submit the returned NextToken (cwp-list-alarm-mute-rules-pagination#task#9) — observe the same summaries returned again.
