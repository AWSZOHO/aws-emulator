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
Issue-Commit: fe3ca2ed358b7bdc6e36f0fb716a3f64a08782a1

# rum GetAppMonitorData returns server-generated ingest values instead of the PutRumEvents request's event timestamp and batch id

> _Note: this issue was identified against the code base at commit `fe3ca2ed358b7bdc6e36f0fb716a3f64a08782a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAppMonitorData

## Description
Cause 1 of 1: the event documents GetAppMonitorData serves back do not preserve the request-supplied fields of the PutRumEvents call that created them. Fixture rum-page-view-event-is-returned-by-get-app-monitor-data, step task#3.

AWS: PutRumEvents (POST /appmonitors/{Id}/, dataplane. host prefix) accepts RumEvents: RumEventList, and each com.amazonaws.rum#RumEvent carries required members `id` (36-char UUID), `timestamp` (Timestamp, documented as "The exact time that this event occurred"), `type` and `details`, plus a required top-level `BatchId` (String, @length 36/36, UUID pattern). GetAppMonitorData (POST /appmonitor/{Name}/data, 200) returns Events: EventDataList, whose members are EventData strings - each a JSON serialization of one stored RUM event. AWS persists the event as the client reported it: the serialized document's `event_timestamp` is the client's RumEvent.timestamp expressed in epoch milliseconds, and `batch_id` is the BatchId the ingesting PutRumEvents request supplied. The only fields RUM stamps itself are ingest-side fields such as `log_stream`. This is what the recording shows as well: the replayed PutRumEvents body is echoed field-for-field for `userId`, `sessionId`, `application_id`, `application_version`, `application_name`, `event_id`, `event_type`, `event_version`, `metadata`, `event_details` and `user_details`, which all match, so the request reaching the emulator on replay is byte-identical to the recorded one.

Emulator: for the same replayed PutRumEvents request, the event document GetAppMonitorData returns at $.Events[0] replaces two request-supplied values with values minted at ingest time. `event_timestamp` is set to the emulator's own receive clock rather than the RumEvent.timestamp from the request (recorded 1793914958000, served 1797363619000 - i.e. the wall clock of the replay, the same instant the recorded run put in `log_stream.seconds`), and `batch_id` is a freshly generated UUID rather than the request's BatchId (recorded 2a526089-0dda-4c57-a64c-441ba0255536, served 6e9bfb09-3584-4d96-a288-67f04a11ab2d). Both values are generically wrong, not just numerically different: `event_timestamp` tracks the server clock in every run, and `batch_id` is unrelated to anything the caller sent. HTTP status is 200 as expected and no error code is involved; the divergence is purely in the returned event body. The per-run drift in `log_stream.seconds` (recorded 1797363619 vs served 1797363624) is an ingest clock value and is NOT part of this report.

Why: RUM clients and dashboards use `event_timestamp` as the event's occurrence time, which is why the browser web client buffers events and reports the time each one happened rather than the time the batch was flushed. An emulator that overwrites it with ingest time collapses every event in a batch onto the upload instant, so time-range queries (GetAppMonitorData's required TimeRange) select the wrong events, late- or offline-flushed batches are mis-sequenced, and any latency or ordering computed from the event stream is wrong. Losing the request's `batch_id` breaks the correlation a caller uses to tie the events it reads back to the PutRumEvents call it made, so de-duplication and delivery verification against a known batch id never match.

Fix: the PutRumEvents handler's ingest path for this service - where the request's RumEvent entries are converted into the stored event document that GetAppMonitorData later serializes. The stored document must take `event_timestamp` from RumEvent.timestamp (epoch milliseconds) and `batch_id` from the request's BatchId, leaving only the ingest-stamped fields (`log_stream`) to be generated; it must not substitute the receive clock or a new UUID for either.

Traces: rum-page-view-event-is-returned-by-get-app-monitor-data#task#3 (GetAppMonitorData, expected 200 / actual 200, $.Events[0] value_mismatch).

Related but not the same defect: open issue 20261215T075236Z-rum-getappmonitor-advertises-a-vended-cwloggroup-name-that.md covers GetAppMonitor's vended CwLogGroup name and owns the other rum divergence in this corpus; it does not cover event-document fidelity on the data path.

## Evidence
Replay of fixture rum-page-view-event-is-returned-by-get-app-monitor-data, step task#3, operation GetAppMonitorData, verdict mismatch, expected_status 200 / actual_status 200.

Diverging path: $.Events[0] (value_mismatch).

Expected (recorded AWS) event document, abridged to the diverging members:
  "event_id": "821d8974-05cf-0c8a-4a3c-1606d8680962"   (matches)
  "event_timestamp": 1793914958000                      <- client RumEvent.timestamp
  "batch_id": "2a526089-0dda-4c57-a64c-441ba0255536"     <- request BatchId
  "log_stream": {"seconds": 1797363619, "nanos": 0}      (ingest clock, per-run)

Actual (emulator) event document, same members:
  "event_id": "821d8974-05cf-0c8a-4a3c-1606d8680962"   (matches)
  "event_timestamp": 1797363619000                      <- emulator receive clock
  "batch_id": "6e9bfb09-3584-4d96-a288-67f04a11ab2d"     <- freshly minted UUID
  "log_stream": {"seconds": 1797363624, "nanos": 0}      (ingest clock, per-run - excluded)

All other members of the document are identical, including userId, sessionId, application_id, application_version, application_name, event_type, event_version, metadata, metadata_keys, metadata_values, event_details and user_details - confirming the replayed PutRumEvents body matched the recording and that only the two ingest-substituted values diverge.

Model citations: Smithy com.amazonaws.rum#RumEvent.timestamp (target Timestamp, @required, "The exact time that this event occurred"); PutRumEvents.BatchId (String, @required, @length min 36 max 36, UUID pattern); GetAppMonitorData output Events: EventDataList of EventData (string), http POST /appmonitor/{Name}/data code 200.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from it.
2. Replay wire fixture rum-page-view-event-is-returned-by-get-app-monitor-data. Its earlier steps create an app monitor and call PutRumEvents on POST /appmonitors/{Id}/ with BatchId 2a526089-0dda-4c57-a64c-441ba0255536 and a single RumEvent of type com.amazon.rum.page_view_event whose id is 821d8974-05cf-0c8a-4a3c-1606d8680962 and whose timestamp is the recorded occurrence time (epoch millis 1793914958000).
3. At step task#3 call GetAppMonitorData (POST /appmonitor/{Name}/data) with a TimeRange covering the event and read $.Events[0], parsing the returned EventData string as JSON.
4. Observe that `event_timestamp` equals the emulator's receive time for the PutRumEvents call rather than the RumEvent.timestamp that was sent, and that `batch_id` is a UUID the emulator generated rather than the BatchId the request carried, while every other member of the document round-trips correctly.
5. Expected: event_timestamp == the submitted RumEvent.timestamp in epoch milliseconds, and batch_id == the submitted PutRumEvents BatchId.
