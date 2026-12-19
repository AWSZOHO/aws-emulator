Issue-Source: trace-sweep-divergence
Issue-Trace: rum-page-view-event-is-returned-by-get-app-monitor-data
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rum-page-view-event-is-returned-by-get-app-monitor-data
Issue-Shape-Id: com.amazonaws.rum#RUM
Issue-Key: rum|GetAppMonitorData|2xx->2xx|$.Events[*]
Issue-Finder-Service: com.amazonaws.rum#RUM
Issue-Trace-Services: com.amazonaws.rum#RUM
Issue-Commit: cdea92216d5926b18e09da166cf40a4877909201

# rum RUM event document reports event_timestamp as the delivery instant instead of the client-supplied RumEvent timestamp

> _Note: this issue was identified against the code base at commit `cdea92216d5926b18e09da166cf40a4877909201`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAppMonitorData

## Description
Cause 1 of 1: the RUM event document that GetAppMonitorData returns carries the wrong instant in its `event_timestamp` field — the instant the batch was ingested by the emulator rather than the instant the delivering client stamped the event with.

AWS: Smithy (services/service-com-amazonaws-rum-rum/smithy-model/com-amazonaws-rum-rum.json) — `RumEvent$timestamp` is `@required`, targets `Timestamp`, and is documented as "The exact time that this event occurred"; `PutRumEvents` accepts that member per event, and `GetAppMonitorData` returns `Events` as `EventDataList` of JSON event documents selected by `TimeRange$After`/`$Before` (`QueryTimestamp`, epoch milliseconds). Recorded behavior pins the document's field shape: the document's `event_timestamp` is the event's OWN instant expressed in epoch MILLISECONDS — i.e. the per-event `RumEvent$timestamp` the client delivered, multiplied onto the millisecond scale the query bounds use — while the instant the SERVICE measured for the delivery is reported separately under `log_stream` as `{seconds, nanos}`. The two are independent: a client that buffers events and flushes them later delivers events whose own instants are earlier than the delivery, and each event is still reported at the instant it occurred.

Emulator: for a batch whose event carried a client instant well before the call, the replayed GetAppMonitorData response returned `$.Events[0]` with `event_timestamp` set to the instant the PutRumEvents call arrived instead of the client's instant. In the replayed step the delivered event's own instant corresponds to `event_timestamp` 1793914958000 (the value recorded for that event) while the emulator reported 1797667329000 — the replay run's own clock at delivery, roughly 43 days later. Both responses were HTTP 200 with the correct document shape and correct `event_id`, `userId`, `sessionId`, `application_id`, `application_name`, `metadata`/`metadata_keys`/`metadata_values` and `event_details`; only the event's instant is displaced onto the service clock. Those concrete epoch values are this run's instances of the rule, not the requirement: the requirement is `event_timestamp == RumEvent$timestamp` of the delivered event, in epoch milliseconds, whatever instant the request carries.

Hypothesis: the handler already intends the client's value — services/service-com-amazonaws-rum-rum/src/ops/put_rum_events.rs builds each stored document through `state::rum_event::event_document`, which inserts `EVENT_TIMESTAMP_FIELD` from `event_timestamp_millis(&event.timestamp)` and reserves `received_now()` for `log_stream` only — so the client's instant is most likely lost before the handler sees it (the `RumEvent$timestamp` member of the PutRumEvents body not being deserialized onto the event and the receipt clock standing in for it), rather than in the document builder.

Why: a client relying on AWS's behavior places events on the timeline they actually happened on. With the delivery instant substituted, every buffered/flushed event is re-dated to ingestion, so a GetAppMonitorData query over the window the event occurred in misses it while a query over the window the batch was uploaded in wrongly returns it; the same document is what CloudWatch Logs copies carry and what custom-metric `EventPattern`/`ValueKey` evaluation reads, so time-based analysis of RUM telemetry is wrong for any client that does not upload each event the instant it occurs.

Fix: PutRumEvents' input deserialization of `RumEvent$timestamp` (the per-event instant must reach the handler as the client sent it), and the event-document construction that fills `event_timestamp` from it — not the delivery's `received_at`, which belongs only to `log_stream`.

Traces: rum-page-view-event-is-returned-by-get-app-monitor-data#task#3 (GetAppMonitorData, expected vs actual `$.Events[0]`).

Not filed with this cause: the same comparison also shows `batch_id` and `log_stream.seconds` differing between the recorded and replayed documents; those are per-run generated/clock values and are not treated as requirements here. The one other open rum issue (20261219T004734Z-rum-getappmonitor-reports-a-datastorage-cwlog-cwloggroup-that.md, GetAppMonitor's DataStorage.CwLog.CwLogGroup) concerns a different field of a different operation and does not cover this.

## Evidence
Replayed step rum-page-view-event-is-returned-by-get-app-monitor-data#task#3, operation GetAppMonitorData, verdict mismatch, expected status 200 / actual status 200.

Diverging key: $.Events[0] (value_mismatch).
  Expected event document field: "event_timestamp": 1793914958000  — the delivered RumEvent's own instant, in epoch milliseconds.
  Actual   event document field: "event_timestamp": 1797667329000  — the instant the PutRumEvents call arrived during the replay (service clock), ~43 days after the event's own instant.
All other asserted members of the document matched (event_id 257addab-...-0dc5e6a1de51, userId/sessionId, application_id, application_version, application_name, event_type com.amazon.rum.page_view_event, metadata and its keys/values projections, event_details, user_details, account_id).

Model basis: RumEvent$timestamp — @required Timestamp, "The exact time that this event occurred"; GetAppMonitorData selects Events with TimeRange{After,Before} (QueryTimestamp, epoch millis), so event and query share one scale.
Code basis: services/service-com-amazonaws-rum-rum/src/ops/put_rum_events.rs (delivery built with received_at = state::rum_event::received_now()); services/service-com-amazonaws-rum-rum/src/state/rum_event.rs lines 340-343 (event_timestamp from event_timestamp_millis(&event.timestamp)) and 354-357 (log_stream from delivery.received_at).

## Steps to Reproduce
1. Create an app monitor (CreateAppMonitor) and note its Id and Name.
2. Call PutRumEvents on that Id with one RumEvent whose `timestamp` is clearly in the past relative to now (e.g. several days earlier), a valid `id`, `type` com.amazon.rum.page_view_event, and `details`/`metadata` documents.
3. Call GetAppMonitorData on the monitor Name with a TimeRange whose After/Before (epoch millis) bracket the event's OWN instant from step 2.
4. Observed: the event is reported with `event_timestamp` equal to the instant the PutRumEvents call was received, not the instant supplied in step 2 (and a query bracketing only the client's instant does not return it, while one bracketing the upload instant does).
5. Expected: `$.Events[0].event_timestamp` equals the delivered RumEvent's `timestamp` in epoch milliseconds, with the service's own receipt instant reported only under `log_stream`.

Or replay fixture rum-page-view-event-is-returned-by-get-app-monitor-data, step task#3.
