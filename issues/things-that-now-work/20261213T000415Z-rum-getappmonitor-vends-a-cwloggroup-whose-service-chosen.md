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
Issue-Commit: 9fe54b53852264013763787928fcd53db671d377

# rum GetAppMonitor vends a CwLogGroup whose service-chosen suffix no session-observable value derives

## Resolution (cause 1 implemented: the vended name is now reconstructible from Name + Id)

The report's primary direction was taken: the service-chosen part of an app monitor's vended
log-group name is no longer drawn from a private counter, it is the monitor's OWN identifier.
`CreateAppMonitor` now mints the `AppMonitorId` first and composes the name from the monitor's
`Name` and the final node field of that id (`state.rs` `cw_log_group_name` /
`cw_log_group_suffix`, `CW_LOG_GROUP_SUFFIX_LEN` = the twelve hex characters the modelled
`AppMonitorId` pattern ends in), stores that ONE string on the record
(`AppMonitorRecord::vended_log_group`), provisions the CloudWatch Logs group under exactly it
(`state/cw_log_delivery.rs` `provision_log_group`) and reports it from the single projection
`GetAppMonitor` answers from. The independent id space the suffix used to be drawn from
(`mint_cw_log_group`, `CW_LOG_GROUP_DOMAIN`) is gone, so a session that holds the monitor's
`Name` and the `Id` the create answered reconstructs the advertised name, while the name is
still one value per monitor, stable across reads and delivery toggles, and still the group that
exists. `tests/all/vended_cw_log_group.rs` is re-pointed accordingly: it asserts the advertised
name EQUALS prefix + `Name` + the id's node field over the table of monitor-name shapes and both
calls that turn delivery on, that two runs of the identical request create two monitors and so
vend two different groups, and that nothing the CLIENT supplied (the name it sent, the created
instant) carries the chosen part.

What did not move: the replay of `rum-app-monitor-full-configuration#task#2` and
`rum-basic-app-monitor-lifecycle#task#4` still reports the key as failing, and the harness still
computed NO value for the expected side of `$.AppMonitor.DataStorage.CwLog.CwLogGroup` — the
comparison is against the unresolved binding itself, exactly as it was for the four earlier
behaviours (a 12-hex draw, an epoch-millisecond instant, a 36-character UUID, a name with no
monitor name) and for the behaviour that appended nothing at all. Five distinct advertised
values, one of them now fully reconstructible from what the recorded session observes, produce
the identical unresolved expectation, so the binding is not resolved from anything this API puts
on the wire: `CreateAppMonitor` answers `Id` alone, `UpdateAppMonitor` answers an empty body,
`AppMonitorSummary` carries no `DataStorage`, and a read taken while `CwLogEnabled` is false
reports `CwLog` without `CwLogGroup` (recorded behaviour — surfacing it there makes a third step
of these fixtures diverge). That is recorded here rather than the step being closed unrun.

> _Note: this issue was identified against the code base at commit `9fe54b53852264013763787928fcd53db671d377`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAppMonitor

## Description
ONE cause, in service `rum` (bootstrapped as service-com-amazonaws-rum-rum). It is the only net-new wire divergence in the whole corpus: the replay's other cluster (GetAppMonitorData, $.Events[0]) is already owned by the open issue 20261207T014111Z-rum-rum-event-metadata-reports-a-self-chosen.md and is NOT claimed here.

Cause 1 of 1: the vended CloudWatch Logs group name that GetAppMonitor advertises as AppMonitor.DataStorage.CwLog.CwLogGroup is built from a suffix drawn from this emulator's private id machinery, deliberately unrelated to anything the recorded session can observe, so the corpus's single `{{cw_log_group}}` binding for that app monitor resolves to NO value at all and every read of a monitor whose delivery is on diverges on that one member. Fixture rum-app-monitor-full-configuration, step task#2; same cluster also at rum-basic-app-monitor-lifecycle#task#4.

AWS: Smithy (services/service-com-amazonaws-rum-rum/smithy-model/com-amazonaws-rum-rum.json, read with smithy_query(query="shape", shape="CwLog,DataStorage,AppMonitor")): CwLog$CwLogGroup is a plain `String` with NO @pattern and NO @length, documented only "The name of the log group where the copies are stored"; CwLog$CwLogEnabled is "Indicated whether the app monitor stores copies of the data that RUM collects in CloudWatch Logs"; AppMonitor$Id is a 36-character v4-shaped UUID (@length 36..36, @pattern ^[a-fA-F0-9]{8}-[a-fA-F0-9]{4}-[a-fA-F0-9]{4}-[a-fA-F0-9]{4}-[a-fA-F0-9]{12}$) and AppMonitor$Name carries @length 1..255 / @pattern ^(?!\.)[\.\-_#A-Za-z0-9]+$. Everything past that is recorded behavior only: RUM vends exactly ONE log group per app monitor under the vended-logs prefix `/aws/vendedlogs/RUMService_` followed by the monitor's own name and a service-chosen part, and the corpus keeps that whole name as ONE normalized binding `{{cw_log_group}}` per monitor — so every recorded response that surfaces the group for that monitor carries the same string, and that string names the group CloudWatch Logs actually holds. The recorded literal is NOT the requirement. The requirements are: (i) the name belongs to that vended-logs family, (ii) one monitor has exactly one such name, reported identically by every response that surfaces it and naming the group that exists, and (iii) the name is RESOLVABLE within the session the corpus records — i.e. once the session knows the monitor's Name and the Id that CreateAppMonitor answered, the advertised name is reconstructible, which is the property that lets a normalized binding be bound and then compared against every later read.

Emulator: status is 200 on both sides and the rest of the AppMonitor body matches. The replay reports `$.AppMonitor.DataStorage.CwLog.CwLogGroup: value_mismatch (expected '{{cw_log_group}}', got '/aws/vendedlogs/RUMService_sim2real-probe-rum-rum-fullcfg-d176440821f2cfc240d4')`. Two facts about that line: the expected side is the RAW, UNRESOLVED binding, so nothing the emulator answered during the replay ever bound `cw_log_group` — the corpus never obtained a value to compare, as opposed to obtaining one that differed; and the actual side is CW_LOG_GROUP_PREFIX + the monitor's name + twelve lowercase hex characters with no separator, where those twelve characters come from `mint_id(CW_LOG_GROUP_DOMAIN)`, a token the state's own doc comment describes as "a value only the service knows and no caller can derive from the request" and whose WIDTH the code calls "this emulator's own". Across replay runs only those twelve characters change (this run `21f2cfc240d4`, earlier runs `6a3d3dbe6c09` / `975138b88884`); the prefix and monitor-name part are stable.

Hypothesis (stated by neither the model nor the recording, and the one direction the four closed rounds have not tried): the service-chosen part of AWS's name is not an opaque draw but is derived from the app monitor's own Id — the modelled UUID's final node field is exactly twelve hex characters, the same width this emulator draws randomly — so a recorded session that has the Name from its request and the Id from CreateAppMonitor can reconstruct the whole group name, which is precisely what makes `{{cw_log_group}}` a bindable normalization. This emulator draws the suffix from a counter/seed digest that is independent of the Id by construction, and the resolution of 20261130T121642Z added tests (tests/all/vended_cw_log_group.rs) that actively PIN that independence — asserting the chosen part "cannot be read out of the monitor's name, its `Id` (with or without its hyphens) or its `Created` instant" and that two services driven through byte-identical calls vend different names. If the hypothesis holds, those tests pin the defect rather than the rule, and must be re-pointed at "derived from the monitor's Name and its Id" (still per-monitor unique, still stable across reads, still the provisioned group) rather than at "not derivable from anything observable".

This cluster has now been filed and closed FOUR times without the step moving: 20261030T003813Z-rum-getappmonitor-advertises-a-vended-cwloggroup-derived-only-from.md, 20261031T105414Z-rum-reads-report-emulator-minted-values-instead-of.md (Cause 1), 20261119T125459Z-rum-service-derived-response-fields-diverge-from-aws.md (Cause 1) and 20261130T121642Z-rum-getappmonitor-s-vended-cwloggroup-still-fails-the-corpus.md, whose resolution DECLINED the cause as a per-run value and changed no behavior. A resolved issue does not cover a live failure, and the step still fails, so it is filed again — but do not simply re-shape the suffix a fifth time: the earlier rounds already tried a 12-hex run, an epoch-millisecond instant, a 36-character UUID and a name with no monitor name at all, and all four kept the binding unresolved. Either make the advertised name reconstructible from what the session observes (Name + Id), or, if replay still cannot bind it, record that the corpus expectation itself is unsatisfiable with the exact bound value the harness computed, instead of closing the step unrun.

Why: CwLogGroup is the only handle a client has on where its RUM telemetry copies land — it is what a client tails (logs:GetLogEvents / FilterLogEvents / DescribeLogStreams), sets retention on, or attaches a resource policy to, and what infrastructure-as-code records as the monitor's log destination. A client that reads it from a RUM response and then uses it against CloudWatch Logs must get the one group RUM vended for that monitor; a name whose service-chosen part belongs to a different family than AWS's leaves the app monitor's log destination uncorrelatable, and makes every automated check of "the advertised group is the group AWS vended" fail even though the emulator's own group exists.

Fix: the app monitor's vended-log-group state and the single projection that puts it on the wire — services/service-com-amazonaws-rum-rum/src/state.rs (CW_LOG_GROUP_PREFIX, CW_LOG_GROUP_SUFFIX_LEN, ComAmazonawsRumRumState::mint_cw_log_group(), cw_log_group_name(), AppMonitorRecord::vended_log_group / AppMonitorRecord::cw_log_group(), the DataStorage/CwLog arm of AppMonitorRecord::to_app_monitor()), the group provisioning in services/service-com-amazonaws-rum-rum/src/state/cw_log_delivery.rs that must keep creating the group under exactly the advertised name, and the tests in tests/all/vended_cw_log_group.rs that currently pin the suffix as non-derivable. Whatever name is settled on must stay the ONE stored value that is both advertised and provisioned, identical on every read of that monitor. Do not hard-code any recorded literal. Re-replay BOTH steps named under Traces before submitting: the step closes only when the expected side of that key resolves to a value and equals what the emulator answers in both fixtures.

Traces: rum-app-monitor-full-configuration#task#2 (representative) and rum-basic-app-monitor-lifecycle#task#4 — one cluster, GetAppMonitor, 200 vs 200, diverging key $.AppMonitor.DataStorage.CwLog.CwLogGroup.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (branch issues/finder-wi-7e4bd30cde124664ab9c69074ef49c2e-1797118985678): 47 fixtures replayed, 283 steps, 280 passed, 3 mismatched, 0 errored, 0 blocked, score_pct 98.9, bootstrap_signal false, emulator_up true (/__admin/health answered 200 and the :42861 data listener accepts). 2 divergence clusters.

This cause — cluster divergence_key `service=rum|GetAppMonitor|status=200->200|keys=$.AppMonitor.DataStorage.CwLog.CwLogGroup`, verdict mismatch, expected_status 200, actual_status 200, stub_path empty, owned_by empty, affected_count 2:
  rum-app-monitor-full-configuration#task#2 (representative)
  rum-basic-app-monitor-lifecycle#task#4
  detail: $.AppMonitor.DataStorage.CwLog.CwLogGroup: value_mismatch (expected '{{cw_log_group}}', got '/aws/vendedlogs/RUMService_sim2real-probe-rum-rum-fullcfg-d176440821f2cfc240d4')

Expected side = the corpus's normalized vended-log-group binding, still RAW: it resolved to no value during this replay. Actual side = the locally minted name. Fixed text vs values: `/aws/vendedlogs/RUMService_` is fixed; the monitor-name part is the Name from the request (here `sim2real-probe-rum-rum-fullcfg-d1764408`, itself a probe-generated per-run name and not a requirement); the trailing part is the service-chosen one (here twelve lowercase hex characters, `21f2cfc240d4`, which differs on every replay run — earlier runs showed `6a3d3dbe6c09` and `975138b88884`). No recorded literal of that part is being asserted; what is asserted is that the name AWS advertises is one per monitor and reconstructible within the recorded session.

Code read in this checkout, for orientation (file:line, no patch implied):
  services/service-com-amazonaws-rum-rum/src/state.rs:142-162 — CW_LOG_GROUP_PREFIX = "/aws/vendedlogs/RUMService_"; CW_LOG_GROUP_SUFFIX_LEN = 12, commented "the WIDTH is this emulator's own".
  services/service-com-amazonaws-rum-rum/src/state.rs:1453-1469 — mint_cw_log_group(): prefix + monitor name + the hex of `mint_id(CW_LOG_GROUP_DOMAIN)`, documented as "a value only the service knows and no caller can derive from the request".
  services/service-com-amazonaws-rum-rum/src/state.rs:1431-1451 — mint_app_monitor_id(), the sibling draw that produces the observable AppMonitor$Id the hypothesis would derive the suffix from.
  services/service-com-amazonaws-rum-rum/src/state/cw_log_delivery.rs — provision_log_group(), which creates the group under the same stored name (must stay in step with whatever name is advertised).

Model facts cited: smithy_query(query="shape", shape="CwLog,DataStorage,AppMonitor") on services/service-com-amazonaws-rum-rum/smithy-model/com-amazonaws-rum-rum.json — CwLog$CwLogGroup: String, no pattern, no length, doc "The name of the log group where the copies are stored"; AppMonitor$Id: @length 36..36, UUID @pattern (final node field = 12 hex).

Prior closed issues over this same cluster, none of which moved the step: 20261030T003813Z, 20261031T105414Z, 20261119T125459Z, 20261130T121642Z (the last one's resolution declined the cause). The one other open RUM issue, 20261207T014111Z-rum-rum-event-metadata-reports-a-self-chosen.md, is about GetAppMonitorData event metadata and does not cover DataStorage.CwLog.CwLogGroup.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1). Steps rum-app-monitor-full-configuration#task#2 and rum-basic-app-monitor-lifecycle#task#4 mismatch on $.AppMonitor.DataStorage.CwLog.CwLogGroup.

Manual, full-configuration shape:
1. CreateAppMonitor(Name=<m>, Domain="example.com", CwLogEnabled=true, AppMonitorConfiguration={...}); keep the Id it answers.
2. GetAppMonitor(Name=<m>) and read AppMonitor.DataStorage.CwLog.CwLogGroup.
   Observed: `/aws/vendedlogs/RUMService_<m><12 lowercase hex drawn from the emulator's id machinery>` — a value unrelated to <m>'s Id or Created instant, so nothing the session observed predicts it and the corpus's `cw_log_group` binding stays the literal '{{cw_log_group}}'.
   Expected: the vended log-group name RUM advertises for <m> — one value per monitor, of AWS's vended-logs family, identical in every response that surfaces it, naming a group logs:DescribeLogGroups finds, and reconstructible from what the session already holds for <m> (its Name and the Id CreateAppMonitor answered).
3. logs:DescribeLogGroups(logGroupNamePrefix=<the advertised name>) must find exactly that group, whatever name is settled on.

Manual, lifecycle shape (the cluster's second step):
1. CreateAppMonitor(Name=<m>, Domain="example.com", CwLogEnabled=false).
2. GetAppMonitor(Name=<m>): DataStorage.CwLog = {CwLogEnabled:false} with no CwLogGroup (recorded behavior; keep it).
3. UpdateAppMonitor(Name=<m>, CwLogEnabled=true), then GetAppMonitor(Name=<m>) again: the name must appear, be stable across further reads and toggles, and be the one group that exists.

Do not assert any recorded literal of the service-chosen part. The acceptance test is the replay: the step closes only when the expected side of $.AppMonitor.DataStorage.CwLog.CwLogGroup resolves to a value and that value equals what the emulator answers in BOTH fixtures.
