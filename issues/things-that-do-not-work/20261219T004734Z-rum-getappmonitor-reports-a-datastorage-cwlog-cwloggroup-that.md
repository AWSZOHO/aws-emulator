Issue-Source: trace-sweep-divergence
Issue-Trace: rum-app-monitor-full-configuration
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rum-app-monitor-full-configuration rum-basic-app-monitor-lifecycle
Issue-Shape-Id: com.amazonaws.rum#RUM
Issue-Key: rum|GetAppMonitor|2xx->2xx|$.AppMonitor.DataStorage.CwLog.CwLogGroup
Issue-Finder-Service: com.amazonaws.rum#RUM
Issue-Trace-Services: com.amazonaws.rum#RUM
Issue-Commit: cc5d4f46ba22439b606391c5bfd2d0ab79c55121

# rum GetAppMonitor reports a DataStorage.CwLog.CwLogGroup that is not the app monitor's vended log group

> _Note: this issue was identified against the code base at commit `cc5d4f46ba22439b606391c5bfd2d0ab79c55121`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAppMonitor

## Description
Cause 1 of 1: GetAppMonitor answers 200 with an AppMonitor whose DataStorage.CwLog.CwLogGroup is a name the emulator composes for itself, not the vended CloudWatch Logs group name the scenario resolves for that monitor. Fixture rum-app-monitor-full-configuration step task#2 (and the same check in rum-basic-app-monitor-lifecycle step task#4).

AWS: the Smithy model constrains the field only loosely — CwLog$CwLogGroup is a plain String documented as "The name of the log group where the copies are stored", and CwLog$CwLogEnabled is "Indicated whether the app monitor stores copies of the data that RUM collects in CloudWatch Logs" (com.amazonaws.rum#CwLog, reported inside com.amazonaws.rum#DataStorage on GetAppMonitor's AppMonitor output). The NAME itself is therefore recorded behavior only: for an app monitor with CloudWatch Logs delivery on, the recording's GetAppMonitor returns HTTP 200 whose DataStorage.CwLog.CwLogGroup is the one vended-logs group RUM provisioned for that monitor — the value the fixture carries as its cw_log_group binding and the value a later CloudWatch Logs read of that group resolves against. The status on both sides is 200; only the group name diverges.

Emulator: GetAppMonitor projects the stored record through AppMonitorRecord::to_app_monitor, which fills CwLogGroup from AppMonitorRecord::cw_log_group() — the string composed once at create time by state::cw_log_group_name as the vended-logs prefix "/aws/vendedlogs/RUMService_" + the app monitor's own Name + state::cw_log_group_suffix(Id), i.e. the last CW_LOG_GROUP_SUFFIX_LEN (12) hex characters of the monitor's Id with the UUID hyphens stripped. The replayed read returned '/aws/vendedlogs/RUMService_sim2real-probe-rum-rum-fullcfg-d1764408461573a23758' where the fixture expected its cw_log_group binding, so the name the emulator advertises is not the group name the recorded scenario resolves for the same monitor. (The emulator is internally consistent — the same string is what cw_log_delivery::provision_log_group creates and cw_log_delivery::deliver_events writes copies to — so the whole derivation moves together and the advertised name is wrong wherever that derivation is wrong.) Nothing here is a per-run id in an error message: the name is a pure function of the monitor's Name and Id, both of which the client holds, so its FORM is the requirement, not the particular monitor name and id in this recording.

Why: a client that enables CwLogEnabled and then reads DataStorage.CwLog.CwLogGroup uses that name to address the log group — tailing it (logs:DescribeLogStreams / GetLogEvents / FilterLogEvents), setting retention on it, attaching a policy, or asserting on it in infrastructure tests. Against the emulator that name disagrees with the group the recorded service vends, so code and assertions written against real RUM resolve a different group name here and every such read misses, even though the call returned 200.

Fix: the vended log-group name composition in the service state — state::cw_log_group_name / state::cw_log_group_suffix (and the CW_LOG_GROUP_PREFIX / CW_LOG_GROUP_SUFFIX_LEN constants beside them) — whose single stored result CreateAppMonitor writes onto AppMonitorRecord::vended_log_group and GetAppMonitor's projection reports. Change the composition there, not at the read: the provisioning path in state::cw_log_delivery must keep creating the group under the very name the read advertises.

Traces: rum-app-monitor-full-configuration#task#2 (GetAppMonitor after a create carrying the full configuration with CloudWatch Logs delivery on); rum-basic-app-monitor-lifecycle#task#4 (the same field on the lifecycle fixture's read).

## Evidence
Replay verdict: mismatch, expected_status 200, actual_status 200, operation GetAppMonitor, service rum.
Detail: $.AppMonitor.DataStorage.CwLog.CwLogGroup: value_mismatch (expected '{{cw_log_group}}' — the fixture's binding for the monitor's vended CloudWatch Logs group — got '/aws/vendedlogs/RUMService_sim2real-probe-rum-rum-fullcfg-d1764408461573a23758').
In that actual value only the fixed vended-logs prefix '/aws/vendedlogs/RUMService_' is template text; everything after it is derived by the emulator from the request's app monitor Name plus the last 12 hex characters of the Id CreateAppMonitor minted, so the specific 'sim2real-probe-rum-...' name and 'a23758'-style tail are this run's values, not the requirement.
Cluster members (3 mismatched steps overall in the corpus, 2 in this cluster): rum-app-monitor-full-configuration#task#2, rum-basic-app-monitor-lifecycle#task#4.
Emulator source backing the actual value: services/service-com-amazonaws-rum-rum/src/state.rs — CW_LOG_GROUP_PREFIX (line 154), CW_LOG_GROUP_SUFFIX_LEN = 12 (line 166), AppMonitorRecord::cw_log_group (lines 1000-1003), to_app_monitor's DataStorage/CwLog projection (lines 1058-1063), cw_log_group_name (lines 2826-2831) and cw_log_group_suffix (lines 2842-2851); the name is composed and stored by services/service-com-amazonaws-rum-rum/src/ops/create_app_monitor.rs (lines 339-344, 462).
Note: the sibling open issue 20261215T194154Z-rum-getappmonitordata-returns-server-generated-ingest-values-instead.md covers GetAppMonitorData's ingest values and does NOT cover this field.

## Steps to Reproduce
1. Call CreateAppMonitor with a Name, a Domain and CwLogEnabled=true (the full-configuration fixture's shape); alternatively create with CwLogEnabled unset and then UpdateAppMonitor with CwLogEnabled=true, as the lifecycle fixture does.
2. Call GetAppMonitor with that Name.
3. Read $.AppMonitor.DataStorage.CwLog.CwLogGroup from the 200 response. The emulator returns '/aws/vendedlogs/RUMService_' + <Name> + <last 12 hex characters of the monitor's Id>, which is not the vended group name the recorded scenario binds as cw_log_group for the same monitor.
4. Replay rum-app-monitor-full-configuration step task#2 and rum-basic-app-monitor-lifecycle step task#4 to see the mismatch on that JSON path with both sides at HTTP 200.
