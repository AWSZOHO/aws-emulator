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
Issue-Commit: 465d4e6746c301d65a54f8d33f49597e806ee8ef

# rum GetAppMonitor advertises a vended CwLogGroup name that diverges from the recorded group name

> _Note: this issue was identified against the code base at commit `465d4e6746c301d65a54f8d33f49597e806ee8ef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAppMonitor

## Description
Cause 1 of 1: GetAppMonitor reports a DataStorage.CwLog.CwLogGroup whose name the emulator composes from its own rule, and that name is not the vended log-group name the recorded GetAppMonitor response for a CwLogEnabled app monitor carries. Both diverging steps are a GetAppMonitor read of a monitor created with CloudWatch Logs delivery on (fixture rum-app-monitor-full-configuration step task#2 and fixture rum-basic-app-monitor-lifecycle step task#4), and in both the ONLY member of the AppMonitor document that diverges is $.AppMonitor.DataStorage.CwLog.CwLogGroup; every other member of the projection matches.

AWS: recorded behavior only — the model constrains this value in no way. Smithy: GetAppMonitor (GET /appmonitor/{Name}, 200, output AppMonitor) -> AppMonitor$DataStorage -> DataStorage$CwLog -> CwLog$CwLogGroup (target String, documented "The name of the log group where the copies are stored"), beside CwLog$CwLogEnabled ("Indicated whether the app monitor stores copies of the data that RUM collects in CloudWatch Logs"). The recorded response pins ONE specific vended log-group name for the monitor the fixture created; the corpus carries that pinned value at this JSON path as the fixture's cw_log_group binding, so the name AWS vends for a monitor is a value the recording fixes and not a free choice of the implementation. The recording states no status or error divergence here: both sides answer HTTP 200, so the whole divergence is the value of this one member.

Emulator: it never reports a vended name it obtained from the CloudWatch Logs side of the delivery; it MINTS one at create time from a rule of its own and stores it on the record, and GetAppMonitor projects that stored value. The rule is the prefix "/aws/vendedlogs/RUMService_", then the app monitor's own Name verbatim, then the last twelve hex characters of the minted AppMonitorId with the UUID hyphens stripped and lower-cased. The replayed step therefore answered 200 with $.AppMonitor.DataStorage.CwLog.CwLogGroup = "/aws/vendedlogs/RUMService_<AppMonitorName><12 lower-case hex characters taken from the tail of the monitor's Id>" (in this run: '/aws/vendedlogs/RUMService_sim2real-probe-rum-rum-fullcfg-d1764408ad2dc6024c10'), where the recorded step expects the group name the recording pinned for that monitor. The run-specific name and id in that example fill the template; they are not the requirement — the composition RULE is what diverges.

Why: CwLogGroup is the handle a client uses to reach the copies of its telemetry. A client that reads it and then tails or queries that group (logs:DescribeLogStreams, logs:GetLogEvents, logs:FilterLogEvents), sets retention on it, attaches a subscription filter or writes an IAM policy whose Resource is that group's ARN addresses a group spelled by the emulator's own convention rather than the one AWS vends. Infrastructure that derives the group name from the app monitor (or that asserts the name RUM published for it, as this fixture does) therefore agrees with the emulator and disagrees with AWS, and any consumer pinned to AWS's vended spelling reads an empty/absent log group.

Fix: the vended-name composition the create path chooses and the GetAppMonitor projection that reports it — the name must be the one RUM actually vends for the monitor (the same value the group is provisioned in CloudWatch Logs under), not a locally invented suffix rule, so the advertised name, the provisioned group and the recorded name are one. The composition helper and the record field it is stored on are in this service's state module; the reader is GetAppMonitor's AppMonitor projection. No open issue covers this: a listing of open issues for "rum" returns none, and the replay reported neither a stub_path nor an owned_by for this cluster.

Traces: rum-app-monitor-full-configuration#task#2 (representative) and rum-basic-app-monitor-lifecycle#task#4 — the same cause in two fixtures (affected_count 2, divergence_key service=rum|GetAppMonitor|status=200->200|keys=$.AppMonitor.DataStorage.CwLog.CwLogGroup).

## Evidence
Replay verdict: mismatch. Expected status 200, actual status 200.
Detail (fixture rum-app-monitor-full-configuration, step task#2): $.AppMonitor.DataStorage.CwLog.CwLogGroup: value_mismatch (expected '{{cw_log_group}}' — the fixture's binding for the vended log-group name the recording pinned —, got '/aws/vendedlogs/RUMService_sim2real-probe-rum-rum-fullcfg-d1764408ad2dc6024c10').
Same divergence_key, same JSON path, in fixture rum-basic-app-monitor-lifecycle step task#4 (affected_count 2).
Every other member of the returned AppMonitor document matched, so the status, the error channel and the shape of the response are not in question — only the value of CwLog.CwLogGroup.
Emulator-side origin of the actual value: the create path composes '<prefix><Name><suffix>' once and stores it on the app-monitor record, and the read reports the stored value; the prefix is '/aws/vendedlogs/RUMService_' and the suffix is the last 12 hex characters of the minted AppMonitorId (services/service-com-amazonaws-rum-rum/src/state.rs, cw_log_group_name / cw_log_group_suffix / CW_LOG_GROUP_PREFIX / CW_LOG_GROUP_SUFFIX_LEN; chosen at services/service-com-amazonaws-rum-rum/src/ops/create_app_monitor.rs around the mint-and-compose block).

## Steps to Reproduce
1. Replay fixture rum-app-monitor-full-configuration against the emulator and stop at step task#2 (GET /appmonitor/{Name}, GetAppMonitor) for the app monitor step task#1 created with CwLogEnabled=true.
2. Read $.AppMonitor.DataStorage.CwLog.CwLogGroup from the 200 response: it is '/aws/vendedlogs/RUMService_' + the monitor's Name + the last twelve hex characters of the Id CreateAppMonitor minted, instead of the vended group name the recorded response pins for that monitor.
3. The same read in fixture rum-basic-app-monitor-lifecycle at step task#4 diverges identically.
4. Equivalently, by hand: CreateAppMonitor(Name=<name>, Domain=<domain>, CwLogEnabled=true), then GetAppMonitor(Name=<name>), and compare DataStorage.CwLog.CwLogGroup with the name AWS vends for that monitor.
