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
Issue-Commit: a5dd79b67b6d13872e284333d4b9f35577d63912

# GetAppMonitor's vended CwLogGroup never resolves the corpus vended-log-group binding

> _Note: this issue was identified against the code base at commit `a5dd79b67b6d13872e284333d4b9f35577d63912`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAppMonitor

## Description
ONE cause, in service `rum` (bootstrapped in this checkout as service-com-amazonaws-rum-rum). It is the only wire divergence in the whole corpus that is neither stub-blocked nor already owned by an open issue; the corpus's other mismatched step (rum-page-view-event-is-returned-by-get-app-monitor-data#task#3, GetAppMonitorData) is reported by the replay as owned_by the open issue 20261207T014111Z-rum-rum-event-metadata-reports-a-self-chosen.md and is deliberately NOT part of this issue.

Cause 1 of 1: the vended CloudWatch Logs group name GetAppMonitor advertises as `AppMonitor.DataStorage.CwLog.CwLogGroup` is not a value the corpus's single `cw_log_group` binding for that app monitor resolves to, so every read of a monitor that keeps copies diverges on exactly that one member and on nothing else. Representative fixture rum-app-monitor-full-configuration, step task#2 (GetAppMonitor); the same cluster also fails at rum-basic-app-monitor-lifecycle#task#4.

AWS: Smithy (services/service-com-amazonaws-rum-rum/smithy-model/com-amazonaws-rum-rum.json): GetAppMonitor is `GET /appmonitor/{Name}` -> 200 with `AppMonitor`; `AppMonitor$DataStorage` -> `DataStorage$CwLog` -> `CwLog$CwLogGroup` is a plain `String` with NO @pattern and NO @length, documented only as "The name of the log group where the copies are stored", beside `CwLog$CwLogEnabled` ("Indicated whether the app monitor stores copies of the data that RUM collects in CloudWatch Logs"). Nothing else about the name is modelled, so everything below is RECORDED BEHAVIOR ONLY. What the recording shows: RUM vends exactly one log group per app monitor, under the vended-logs prefix `/aws/vendedlogs/RUMService_` carrying the monitor's own name plus a part the service picks, and the corpus holds that whole name as ONE normalized binding token `{{cw_log_group}}` per monitor — i.e. a single value that the recorded session's responses all carry and that the recorded group actually exists under. The requirements that are pinnable are therefore: (i) the name is a member of AWS's vended-logs family for RUM, recognisable as such by the corpus's normalizer for this member, (ii) one monitor has exactly one such name, reported identically by every response that surfaces it, and (iii) the name is observable wherever the recorded session surfaces it (for GetAppMonitor of a monitor with CwLogEnabled true, the member is present). The recorded run's literal suffix is NOT a requirement and must never be hard-coded.

Emulator: both sides answer 200 and the rest of the `AppMonitor` body matches. The replay reports `$.AppMonitor.DataStorage.CwLog.CwLogGroup: value_mismatch (expected '{{cw_log_group}}', got '/aws/vendedlogs/RUMService_sim2real-probe-rum-rum-fullcfg-d1764408c1c4914e5801')`. Two properties of that line are the finding. First, the EXPECTED side is still the raw, UNRESOLVED binding token: nothing the emulator answered during the replay was accepted as a value of `cw_log_group`, so the comparison never even reached one value against another. Second, the ACTUAL side is a name the emulator mints for itself: `CW_LOG_GROUP_PREFIX` + the monitor's name + twelve lowercase hex characters, concatenated with no separator, minted once per monitor and held on the record — a width the source's own comment calls "this emulator's own" (state.rs CW_LOG_GROUP_PREFIX / CW_LOG_GROUP_SUFFIX_LEN, mint_cw_log_group(), cw_log_group_name(), AppMonitorRecord::vended_log_group, AppMonitorRecord::cw_log_group()). Across replay runs only those twelve hex characters move; the prefix and monitor-name part are stable, and the group is provisioned in CloudWatch Logs under that same stored name.

This cluster has been filed and closed four times without the step moving: 20261030T003813Z-rum-getappmonitor-advertises-a-vended-cwloggroup-derived-only-from.md, 20261031T105414Z-rum-reads-report-emulator-minted-values-instead-of.md (Cause 1), 20261119T125459Z-rum-service-derived-response-fields-diverge-from-aws.md (Cause 1) and 20261130T121642Z-rum-getappmonitor-s-vended-cwloggroup-still-fails-the-corpus.md. All are RESOLVED, so none covers this failure; the last of them DECLINED the cause on the reading that the expectation is one recorded run's generated literal, and added tests (tests/all/vended_cw_log_group.rs) that pin the current behaviour — including an assertion that the service-chosen part is NOT derivable from the monitor's name, its `Id` or its `Created` instant. Read that resolution before touching anything, and note what it does NOT explain: if the expected side were a recorded literal, the replay would report that literal; it reports the UNRESOLVED token `{{cw_log_group}}`, and the full-configuration fixture creates the monitor with CwLogEnabled true and then reads it, so the first and only observation of the name in that fixture is the diverging step itself. A capture-based binding would have bound on that very response and compared equal to it; a binding that stays raw instead points at the name's FORM not being accepted as a vended RUM log-group name at all.

Hypothesis (stated by neither the model nor the recording, and the one thing left to test): the corpus resolves this member by RECOGNISING AWS's vended-name family, so a name outside it binds nothing. The previous round reports having tried four shapes of the service-chosen part — a 12-hex run, the creation instant in epoch milliseconds, a 36-character dashed UUID, and a name carrying no monitor name — all still failing. Shapes NOT yet tried, and cheap to try, are a 32-hex (undashed UUID) part and a part derived from the monitor's own `AppMonitorId` (whose dashless hex AWS could plausibly reuse, since it is per-monitor and service-chosen while still being one stable value for that monitor); the declined round's test that forbids deriving the part from the `Id` is itself an assumption and would have to be revisited if that is what AWS does. Also still open from that round: `AppMonitorRecord::cw_log_group()` returns `None` whenever `cw_log_enabled` is false, so the name the record already holds is invisible until delivery is on — which is the shape rum-basic-app-monitor-lifecycle exercises (create with delivery off, UpdateAppMonitor to turn it on, then read at task#4).

Why: `CwLogGroup` is the only handle a client has on where its RUM telemetry copies land — it is what a client tails (logs:DescribeLogStreams / GetLogEvents / FilterLogEvents), sets retention on, or attaches a resource policy to. A client that reads the name from GetAppMonitor and uses it against CloudWatch Logs must get the one group RUM vended for that monitor; a name of a different family makes the app monitor's log destination uncorrelatable with what a recorded client saw, and makes every "the advertised group is the group that exists" assertion built on recorded data fail.

Fix: the app monitor's vended-log-group state and the single projection that puts it on the wire — the vended-name constants and minting in the rum crate's state module (CW_LOG_GROUP_PREFIX / CW_LOG_GROUP_SUFFIX_LEN, mint_cw_log_group(), cw_log_group_name()), the stored AppMonitorRecord::vended_log_group and its AppMonitorRecord::cw_log_group() reader, the DataStorage/CwLog arm of AppMonitorRecord::to_app_monitor() that GetAppMonitor answers from, and the CloudWatch Logs provisioning that must create the group under whatever name is settled on. Whatever name is chosen must stay ONE stored value per monitor, advertised and provisioned identically, and must be surfaced wherever the recorded session surfaces it. Do not hard-code any recorded literal, and re-replay BOTH steps under Traces before submitting — the cluster closes only when the expected side of that key resolves to a value and equals what the emulator answers in both fixtures. If the cause is declined a second time, say in the resolution which of the untried forms above was tested and what the replay then reported, so the next pass is not sent round the same loop.

Traces: rum-app-monitor-full-configuration#task#2 (representative) and rum-basic-app-monitor-lifecycle#task#4, both GetAppMonitor, expected 200 / actual 200, diverging key $.AppMonitor.DataStorage.CwLog.CwLogGroup.

Not claimed here: the per-run deltas of rum-page-view-event-is-returned-by-get-app-monitor-data#task#3 (`event_timestamp` and `batch_id`, both echoed verbatim from the replayed PutRumEvents request) are not emulator behaviour, and that step's geolocation members are owned by the open issue named at the top of this description.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true ("/__admin/health answered 200 and the :38473 data listener accepts"), bootstrap_signal false, 47 fixtures replayed, 283 steps total, 280 passed, 3 mismatched, 0 errored, 0 blocked, score_pct 98.9, 2 divergence clusters.

This cause — cluster divergence_key `service=rum|GetAppMonitor|status=200->200|keys=$.AppMonitor.DataStorage.CwLog.CwLogGroup`, verdict mismatch, expected_status 200, actual_status 200, stub_path empty, owned_by empty, affected_count 2:
  rum-app-monitor-full-configuration#task#2 (representative)
  rum-basic-app-monitor-lifecycle#task#4
  detail: $.AppMonitor.DataStorage.CwLog.CwLogGroup: value_mismatch (expected '{{cw_log_group}}', got '/aws/vendedlogs/RUMService_sim2real-probe-rum-rum-fullcfg-d1764408c1c4914e5801')

Reading of the two sides:
  Expected = the corpus's vended-log-group binding, STILL UNRESOLVED (`{{cw_log_group}}` verbatim), i.e. nothing the emulator answered was taken as a value for it.
  Actual = the locally minted name. Against the same cluster's detail recorded in earlier runs of this corpus ('...-d17644086a3d3dbe6c09', '...-d176440894ef43fb48', '...-d1764408975138b88884'), the stable part is `/aws/vendedlogs/RUMService_` + the app monitor name `sim2real-probe-rum-rum-fullcfg-d1764408` and the varying part is exactly 12 lowercase hex characters.

Fixed text vs values: the FIXED part of the requirement is the vended-logs prefix `/aws/vendedlogs/RUMService_` and the presence of the monitor's own name; the service-chosen tail is a generated value and no recorded literal of it is a requirement. The requirement being broken is that the name must be a member of the family the corpus recognises for this member, one value per monitor, present on every response that surfaces it.

Code read in this checkout for orientation (file:line, no patch implied):
  services/service-com-amazonaws-rum-rum/src/state.rs:142-162 — CW_LOG_GROUP_PREFIX = "/aws/vendedlogs/RUMService_" and CW_LOG_GROUP_SUFFIX_LEN = 12 ("the WIDTH is this emulator's own").
  services/service-com-amazonaws-rum-rum/src/state.rs:930 — AppMonitorRecord::vended_log_group, held for every monitor.
  services/service-com-amazonaws-rum-rum/src/state.rs:993-1000 — AppMonitorRecord::cw_log_group(): `self.cw_log_enabled.then(|| self.vended_log_group.clone())`, i.e. None while delivery is off.
  services/service-com-amazonaws-rum-rum/src/state.rs:1041-1049+ — AppMonitorRecord::to_app_monitor(), the one projection GetAppMonitor answers from.
  mint_cw_log_group() / cw_log_group_name() in the same module, and the log-group provisioning in services/service-com-amazonaws-rum-rum/src/state/cw_log_delivery.rs.

Model evidence: smithy_query(query="operation", operation="GetAppMonitor,CreateAppMonitor,UpdateAppMonitor") on services/service-com-amazonaws-rum-rum/smithy-model/com-amazonaws-rum-rum.json — CreateAppMonitor answers `Id` only, UpdateAppMonitor answers an empty body, so GetAppMonitor is the only place in this API where the vended group name is observable.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1). Steps rum-app-monitor-full-configuration#task#2 and rum-basic-app-monitor-lifecycle#task#4 mismatch on $.AppMonitor.DataStorage.CwLog.CwLogGroup; all 280 other steps pass.

Manual, full-configuration shape (the representative):
1. CreateAppMonitor(Name=<m>, Domain="example.com", CwLogEnabled=true, AppMonitorConfiguration={...}).
2. GetAppMonitor(Name=<m>) and read AppMonitor.DataStorage.CwLog.CwLogGroup.
   Observed: `/aws/vendedlogs/RUMService_<m><12 lowercase hex>`, a name the corpus's `cw_log_group` binding for <m> does not resolve to (the expected side of the comparison stays the literal `{{cw_log_group}}`).
   Expected: the vended log-group name RUM advertises for <m> — one value per monitor, of AWS's vended-logs family as the corpus recognises it, identical in every response that surfaces it, and naming a group logs:DescribeLogGroups finds.

Manual, lifecycle shape (the second member of the cluster):
1. CreateAppMonitor(Name=<m>, Domain="example.com", CwLogEnabled=false).
2. GetAppMonitor(Name=<m>): DataStorage.CwLog = {CwLogEnabled:false} with no CwLogGroup, although the record already holds a vended name for <m>.
3. UpdateAppMonitor(Name=<m>, CwLogEnabled=true), then GetAppMonitor(Name=<m>) again: the name must be learnable once and seen again unchanged.
4. logs:DescribeLogGroups(logGroupNamePrefix=<the advertised name>) must find exactly that group.

Acceptance is the replay, not a literal: assert no recorded suffix. The cluster closes only when the expected side of $.AppMonitor.DataStorage.CwLog.CwLogGroup resolves to a value and that value equals what the emulator answers in BOTH fixtures.
