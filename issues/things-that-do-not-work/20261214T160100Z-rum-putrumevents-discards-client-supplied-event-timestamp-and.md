Issue-Source: trace-sweep-divergence
Issue-Trace: rum-page-view-event-is-returned-by-get-app-monitor-data
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rum-page-view-event-is-returned-by-get-app-monitor-data
Issue-Shape-Id: com.amazonaws.rum#RUM
Issue-Key: rum|GetAppMonitorData|2xx->2xx|$.Events[*]
Issue-Finder-Service: com.amazonaws.rum#RUM
Issue-Trace-Services: com.amazonaws.rum#RUM
Issue-Commit: 3138e2aa81d26b57327165a55dcaf70a52fedb6a

# rum PutRumEvents discards client-supplied event timestamp and BatchId in stored app monitor data

> _Note: this issue was identified against the code base at commit `3138e2aa81d26b57327165a55dcaf70a52fedb6a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAppMonitorData

## Description
GetAppMonitorData returns 200 with one event, but the event document the emulator stores for a PutRumEvents batch replaces two request-supplied values with server-generated ones. Two causes, both in the PutRumEvents ingest path, both observed on the same event document ($.Events[0]) of the same step.

Cause 1 of 2: event_timestamp is the ingest clock, not the event's own timestamp.
AWS: Smithy: PutRumEvents.RumEvents -> RumEventList -> RumEvent; RumEvent.timestamp is @required, target Timestamp, documented "The exact time that this event occurred." GetAppMonitorData returns EventData strings (Events: EventDataList of EventData, a string carrying the JSON event document) and is @paginated/@readonly with a @required TimeRange input, so the stored event_timestamp is the value the service both echoes and filters on. AWS carries the caller's RumEvent.timestamp through to the event document's event_timestamp field (epoch milliseconds); the service's own receive time appears separately as log_stream.{seconds,nanos}. The model does not name the event-document field itself, so the field naming is recorded behavior only; the requirement that it is the caller's timestamp is the model's (@required RumEvent.timestamp, "the exact time that this event occurred").
Emulator: event_timestamp is set to the ingest time instead. In the replayed step the recorded event document has event_timestamp equal to the timestamp sent in the PutRumEvents request, while the emulator returned event_timestamp equal to log_stream.seconds * 1000 — i.e. its own receive instant, the same value it had just stamped into log_stream. The two fields are always equal in the emulator's output and the caller's value is nowhere in the document.
Why: a client that batches events and uploads them later (the normal RUM web-client behaviour: buffer, then flush) sees every event dated at upload time. Session timelines collapse, page-load/interaction ordering is lost, and because GetAppMonitorData selects on TimeRange, a query over the window in which the events actually happened returns nothing while a query over the upload instant returns everything. Any downstream correlation against CloudWatch Logs or application logs is off by the buffering delay.
Fix: the PutRumEvents handler/state write for RUM events — the code that materialises the stored event document from the request's RumEvent list must copy RumEvent.timestamp into event_timestamp and use "now" only for log_stream.

Cause 2 of 2: batch_id is regenerated instead of echoing the request's BatchId.
AWS: Smithy: PutRumEvents.BatchId is @required, target String, @length min 36 max 36, @pattern ^[a-fA-F0-9]{8}-[a-fA-F0-9]{4}-[a-fA-F0-9]{4}-[a-fA-F0-9]{4}-[a-fA-F0-9]{12}$ — the batch identifier is chosen by the caller, not the service. The event document's batch_id carries that caller value through to GetAppMonitorData (field naming: recorded behavior only).
Emulator: it mints a fresh UUID for batch_id. Replaying the recorded PutRumEvents request unchanged, the returned event document's batch_id is a newly generated UUID bearing no relation to the BatchId in the request body, which is why the recorded and actual values are two unrelated UUIDs rather than the same one.
Why: BatchId exists so a client can deduplicate and acknowledge an upload batch — a client correlating its own batch id against the events read back finds no match, and retry/dedup logic that keys on batch_id treats every re-read as a new batch.
Fix: same PutRumEvents handler/state write — propagate the request's BatchId into each stored event's batch_id rather than generating one.

Both causes are value fidelity only: status is 200 as expected and the surrounding members (userId, sessionId, application_id, application_version, application_name, event_id, event_type, event_version, metadata, metadata_keys, metadata_values, event_details, user_details, account_id) match. The already-open issue 20261213T000415Z-rum-getappmonitor-vends-a-cwloggroup-whose-service-chosen.md covers a different operation (GetAppMonitor's CwLogGroup naming) and does not cover this.

Traces: rum-page-view-event-is-returned-by-get-app-monitor-data#task#3.

## Evidence
Fixture rum-page-view-event-is-returned-by-get-app-monitor-data, step task#3, operation GetAppMonitorData, verdict mismatch, expected status 200 / actual status 200, diverging key $.Events[0] (value_mismatch).

Cause 1 — event_timestamp:
  expected (recorded AWS): "event_timestamp": 1793914958000, with "log_stream": {"seconds": 1797263967, "nanos": 0}
  actual   (emulator):     "event_timestamp": 1797263967000, with "log_stream": {"seconds": 1797263967, "nanos": 0}
The emulator's event_timestamp is exactly log_stream.seconds * 1000, i.e. its own ingest instant; the recorded value is the timestamp carried on the RumEvent in the PutRumEvents request and is unrelated to log_stream. The literal epoch values above are this run's clock and are NOT the requirement — the requirement is event_timestamp == the request's RumEvent.timestamp in epoch milliseconds, and log_stream == the ingest instant.

Cause 2 — batch_id:
  expected (recorded AWS): "batch_id": "2a526089-0dda-4c57-a64c-441ba0255536"
  actual   (emulator):     "batch_id": "d3b5cf63-1cf1-496e-a759-32c78bc21296"
The replayed PutRumEvents request body is the recorded one, so an echoed BatchId would have compared equal; the emulator returned an unrelated UUID instead. The literal UUIDs above are per-run values and are NOT the requirement — the requirement is batch_id == the BatchId member of the PutRumEvents request that carried the event.

Unaffected in the same document (so the defect is scoped to these two fields): userId, sessionId, application_id, application_version, application_name, event_id, event_type, event_version, metadata and its metadata_keys/metadata_values projections, event_details, user_details, account_id.

## Steps to Reproduce
1. CreateAppMonitor for an app monitor with event storage enabled, then read back its Id (as fixture rum-page-view-event-is-returned-by-get-app-monitor-data does).
2. Call PutRumEvents on POST /appmonitors/{Id}/ (dataplane host prefix) with a caller-chosen BatchId (36-char UUID) and one RumEvent whose type is com.amazon.rum.page_view_event and whose timestamp is some instant clearly in the past relative to the call (e.g. an hour earlier), carrying details/metadata for a page view.
3. Call GetAppMonitorData on POST /appmonitor/{Name}/data with a TimeRange that spans the RumEvent's own timestamp.
4. Parse Events[0] as JSON and compare: event_timestamp is the ingest instant (equal to log_stream.seconds * 1000) rather than the RumEvent.timestamp sent in step 2, and batch_id is a freshly generated UUID rather than the BatchId sent in step 2.
5. Equivalently, replay fixture rum-page-view-event-is-returned-by-get-app-monitor-data step task#3 against the emulator and observe the $.Events[0] value_mismatch.
