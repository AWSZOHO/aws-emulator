Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.get-log-object-record-pointer-rejected logs.insights-pattern-diff-compares-current-period-with-preceding-one logs.otlp-oversized-body-stored-truncated-with-object-reference logs.otlp-oversized-attribute-truncated-with-pointer-field
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.get-log-object-record-pointer-rejected|_query_pointer#10|AssertionError|assert time.monotonic() < deadline, f"query never finished: {result['status']!r}"
Issue-Key: logs.insights-pattern-diff-compares-current-period-with-preceding-one|_shape#25|AssertionError|assert len(hits) == 1, f"pattern {pattern!r} matches no single planted shape"
Issue-Key: logs.otlp-oversized-body-stored-truncated-with-object-reference|run#24|AssertionError|assert isinstance(reference, str) and reference, (
Issue-Key: logs.otlp-oversized-attribute-truncated-with-pointer-field|run#27|AssertionError|assert big_ptrs == [_PTR_FIELD], f"the truncated record's reference fields were {big_ptrs!r}"
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 6d625dea4bd2ef0b3996fba7472ed3397e804b4e

# logs: 4 net-new causes — a StartQuery on the singular logGroupName never leaves Scheduled, `pattern | diff` rows carry no pattern text, and the OTLP truncation reference field is misnamed `@@ptr.$[...]` (or absent)

> _Note: this issue was identified against the code base at commit `6d625dea4bd2ef0b3996fba7472ed3397e804b4e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQuery

## Description
Four distinct net-new root causes in the CloudWatch Logs surface, each grounded in a failing behavioral check listed under the suite report's `### logs` heading. None of these four checks is marked ALREADY FILED or OWNED in the replay report; every other logs failure in this run is OWNED and was skipped.

----------------------------------------------------------------
Cause 1 of 4: a StartQuery issued with the single-group `logGroupName` parameter is accepted but the query never leaves `Scheduled`, so GetQueryResults never returns rows.
Failing check: logs.get-log-object-record-pointer-rejected

AWS: Smithy (logs) models StartQuery with three mutually-alternative group selectors — `logGroupName` (LogGroupName, @length 1-512, @pattern ^[\.\-_/#A-Za-z0-9]+$), `logGroupNames` (list) and `logGroupIdentifiers` (list) — plus required `startTime`, `endTime`, `queryString`; it returns `queryId`. GetQueryResults returns `status` from the QueryStatus enum (Scheduled | Running | Complete | Failed | Cancelled | Timeout | Unknown). A query AWS accepts advances out of the non-terminal statuses (Scheduled -> Running -> Complete) and, for `fields @ptr, @message | limit 5` over a group that has one ingested event, completes with one row carrying a non-empty `@ptr`. The single-group `logGroupName` form selects exactly the same group as the one-element `logGroupNames` form; AWS runs both.
Emulator: StartQuery returns a queryId, and GetQueryResults then reports `status` = 'Scheduled' on every poll until the check's own ~240 s budget expires — the query is registered and never executed. Hypothesis: only the list selectors are wired, because the sibling checks in Causes 2-4 call StartQuery with `logGroupNames=[group]` and their queries do reach `Complete` on this same emulator; the one check that passes `logGroupName=<group>` is the one that hangs.
Why: a client that uses the single-group form of StartQuery (the form the SDK has carried since 2018 and that most examples use) can never read a result at all: the call succeeds, so there is no error to branch on, and the consumer polls a non-terminal status forever. Every downstream behaviour that needs a query row is unreachable from that form — here the `@ptr` the check needs before it can exercise GetLogRecord and the GetLogObject refusal, so that refusal (AWS: 400 InvalidParameterException, message `Invalid log object pointer format.` — fixed text, no variable parts) is left unverified behind the hang.
Fix: the StartQuery handler's group-selection (it must resolve `logGroupName` to the same group set as a one-element `logGroupNames`) and the Insights query driver/state that advances a scheduled query to Running/Complete.
Traces: logs.get-log-object-record-pointer-rejected.

----------------------------------------------------------------
Cause 2 of 4: `pattern @message | diff` completes but its rows carry no pattern text — `@timelinePattern`/`@baselinePattern` are absent or hold no `pattern` member.
Failing check: logs.insights-pattern-diff-compares-current-period-with-preceding-one

AWS: documented in the CloudWatch Logs Insights `diff` query-syntax reference (CWL_QuerySyntax-Diff). `pattern @message | diff` compares the queried period with the equal-length period immediately before it and returns, per pattern, `@timelinePattern` and `@baselinePattern` as JSON objects carrying that pattern's abstracted `pattern` text and its `sampleCount`, together with `@findingType` (NEW for a pattern seen only in the current period, MISSING for one seen only before, CHANGE_IN_COUNT otherwise) and `@diffCount`. The `pattern` text is the shape with the per-event varying token abstracted away — for events `cache warmed for shard 0..4` it keeps the constant leading words and does not keep any one event's value verbatim.
Emulator: the diff query reaches `Complete`, but the row's pattern text resolves to the empty string: neither `@timelinePattern` nor `@baselinePattern` yields a `pattern` member, so no row can be attributed to any planted message shape. The plain `pattern @message` leg (and the `@findingType`/`@diffCount`/`sampleCount` values) therefore cannot be compared either.
Why: a client using `diff` to find new/vanished log shapes gets rows it cannot interpret — no pattern text means no way to tell which shape appeared or disappeared — while the Complete status says the answer is authoritative.
Fix: the Insights query engine's `pattern`/`diff` commands — the pattern-abstraction step and the serialisation of the `@timelinePattern`/`@baselinePattern`/`@findingType`/`@diffCount` result fields.
Traces: logs.insights-pattern-diff-compares-current-period-with-preceding-one.

----------------------------------------------------------------
Cause 3 of 4: the OTLP oversized-body truncation reference field is named with a doubled sigil, `@@ptr.$['body']`, instead of AWS's `@ptr.$['body']`.
Failing check: logs.otlp-oversized-body-stored-truncated-with-object-reference

AWS: documented for the CloudWatch OTLP log endpoint (CloudWatch-OTLPEndpoint). A record whose body pushes the event past 1 MiB is accepted whole (HTTP 200, empty JSON body), stored under 1 MiB with the body cut to a leading prefix ending in the marker `...[TRUNCATED]`, and the stored record gains a reference field for the truncated path. That field's key is `@ptr.` followed by the JSONPath of the truncated member — fixed text `@ptr.` plus a value derived from the record, here `$['body']` — and its value is a base64 object reference distinct from the record's own `@ptr`. GetLogRecord returns these as members of the LogRecord map (Smithy: GetLogRecord -> LogRecord, a map of Field to Value).
Emulator: the truncation itself now works (status 200, body cut with the marker, prefix a genuine prefix of the sent body, attributes kept), but GetLogRecord returns the reference under the key `@@ptr.$['body']` — the sigil is emitted twice. Record fields observed: ["@@ptr.$['body']", '@ingestionTime', '@log', '@logStream', '@message', '@ptr', '@timestamp', 'attributes.probe', 'body', 'severityText', 'timeUnixNano'], so the modelled key `@ptr.$['body']` is missing.
Why: the field name is the contract. A client reading the truncated object follows `@ptr.$['<path>']`; under a doubled sigil it finds nothing and concludes the body was not truncated, while a generic `startswith('@ptr.')` scan also misses it. The full body is then silently unreachable.
Fix: the OTLP ingestion path's truncation-reference field naming (the code that composes the reference key for a truncated JSON path) and the GetLogRecord serialisation of those keys. Note: the previously FIXED issue 20261127T155721Z-logs-9-net-new-causes-putlogevents-entity-validation.md (its Cause 3) lifted the blanket HTTP 403 on this endpoint, which is why these two checks now reach the truncation assertions; this naming defect is what they fail on now, and it is not a refusal.
Traces: logs.otlp-oversized-body-stored-truncated-with-object-reference.

----------------------------------------------------------------
Cause 4 of 4: an OTLP record truncated at an ATTRIBUTE path gets no truncation reference field at all.
Failing check: logs.otlp-oversized-attribute-truncated-with-pointer-field

AWS: same OTLP endpoint reference. When the oversized part of the record is an attribute rather than the body, the same rule applies per truncated path: the record keeps the attribute cut to a prefix ending in `...[TRUNCATED]` and gains exactly one reference field keyed `@ptr.` + that attribute's JSONPath — for attribute `payload`, `@ptr.$['attributes']['payload']` (fixed text `@ptr.`, variable JSONPath from the record) — holding an object reference distinct from any record `@ptr`. A record that stays under 1 MiB gains no reference field at all.
Emulator: the attribute is truncated correctly (prefix ends in the marker, is a genuine prefix, is cut to just under 1 048 576 chars, and the smaller `note` attribute is kept whole), the under-1-MiB control record correctly carries no reference field, but the truncated record's set of `@ptr.`-prefixed fields is EMPTY — no reference field is produced for the truncated attribute path. (Given Cause 3, the same doubled-sigil naming may be the whole explanation here; it is listed separately because the evidence shows no reference field under the modelled key, and a caller that only fixes the key spelling must still confirm one is emitted for an attribute path.)
Why: as in Cause 3 — the client has no way to retrieve the dropped attribute value, and cannot even tell which path was truncated.
Fix: the OTLP ingestion path's per-path truncation handling — it must emit one reference field per truncated path, attributes included, under the `@ptr.$[...]` key, and none for a record that fits.
Traces: logs.otlp-oversized-attribute-truncated-with-pointer-field.

## Evidence
Suite: simparity-behavioral-aws-v1, 1306/1457 passed; service heading `### logs` 668/706 (38 failed), of which these 4 are the only ones not OWNED by an open issue.

Cause 1 — [mismatch] logs.get-log-object-record-pointer-rejected
  check_logs_get_log_object_record_pointer_rejected.py line 85 -> _query_pointer line 53:
    assert time.monotonic() < deadline, f"query never finished: {result['status']!r}"
    AssertionError: query never finished: 'Scheduled'
  Call under test: logs.start_query(logGroupName=<group>, startTime=t-300, endTime=t+300, queryString="fields @ptr, @message | limit 5") -> queryId, then logs.get_query_results(queryId=...) polled every 1 s.
  Expected: status leaves Scheduled/Running and reaches 'Complete' with one row carrying a non-empty @ptr.
  Actual:   status stays 'Scheduled' until the ~240 s budget expires.
  Left unverified behind the hang: GetLogObject(logObjectPointer=<a log RECORD pointer>) must be refused 400 InvalidParameterException with the fixed message "Invalid log object pointer format.", and GetLogRecord must still resolve that pointer afterwards.
  Contrast (same emulator, same run): the StartQuery calls in the three checks below all pass logGroupNames=[group] and do reach 'Complete'.

Cause 2 — [mismatch] logs.insights-pattern-diff-compares-current-period-with-preceding-one
  check_...py line 121 -> _shape line 54:
    assert len(hits) == 1, f"pattern {pattern!r} matches no single planted shape"
    AssertionError: pattern '' matches no single planted shape
  Query: logs.start_query(logGroupNames=[group], startTime=cur_start, endTime=cur_end, queryString="pattern @message | diff"); status Complete.
  Expected per row: @timelinePattern/@baselinePattern JSON carrying `pattern` (the abstracted shape, e.g. leading "cache warmed for shard " with the varying token abstracted, never a planted message verbatim) and `sampleCount`, plus @findingType/@diffCount — for the planted data: disk -> (NEW, +4, 4, None), warm -> (CHANGE_IN_COUNT, +2, 5, 3), lag -> (MISSING, -2, None, 2).
  Actual:   row['@timelinePattern'] and row['@baselinePattern'] yield no `pattern`, so the text resolves to ''.

Cause 3 — [mismatch] logs.otlp-oversized-body-stored-truncated-with-object-reference
  check_...py line 67:
    assert isinstance(reference, str) and reference, f"expected a non-empty {_REFERENCE_FIELD} field, record fields are {sorted(record)!r}"
    AssertionError: expected a non-empty @ptr.$['body'] field, record fields are ["@@ptr.$['body']", '@ingestionTime', '@log', '@logStream', '@message', '@ptr', '@timestamp', 'attributes.probe', 'body', 'severityText', 'timeUnixNano']
  Everything before it passed: POST /v1/logs (SigV4-signed, x-aws-log-group/x-aws-log-stream headers) answered 200 with body {}; the stored event is <= 1 MiB; the stored body ends in "...[TRUNCATED]"; the kept prefix is >= 256 KiB and a genuine prefix of the 1.4 MB body; attributes == {"probe": "kept-small"}.
  Expected: a record field keyed exactly `@ptr.$['body']` whose value is base64 decoding to printable ASCII and differing from the record's own @ptr.
  Actual:   the key is `@@ptr.$['body']` — the `@` sigil doubled — and `@ptr.$['body']` is absent.

Cause 4 — [mismatch] logs.otlp-oversized-attribute-truncated-with-pointer-field
  check_...py line 129:
    assert big_ptrs == [_PTR_FIELD], f"the truncated record's reference fields were {big_ptrs!r}"
    AssertionError: the truncated record's reference fields were []
  Everything before it passed: both OTLP posts answered 200; both records queryable; the under-1-MiB record kept `attributes.payload`/`attributes.note` whole and carries NO `@ptr.`-prefixed field; the oversized record's `attributes.payload` ends in "...[TRUNCATED]", its kept prefix is a genuine prefix sized between 0.9 and 1.0 x 1 048 576, and its smaller `attributes.note` is kept whole.
  Expected: exactly one `@ptr.`-prefixed field, `@ptr.$['attributes']['payload']`, holding an object reference (len > 16) that is neither record's @ptr.
  Actual:   no field whose key starts with `@ptr.` at all.

## Steps to Reproduce
Boot the emulator from this checkout and replay the four `logs` checks named in trace_ids.

Cause 1 (StartQuery on the singular logGroupName never runs):
  1. logs.CreateLogGroup(<g>); logs.CreateLogStream(<g>, 'pointer-source').
  2. logs.PutLogEvents(<g>, 'pointer-source', one JSON event at now).
  3. logs.StartQuery(logGroupName=<g>, startTime=now-300, endTime=now+300, queryString="fields @ptr, @message | limit 5") -> queryId.
  4. Poll logs.GetQueryResults(queryId) -> expect the status to leave Scheduled/Running and reach Complete with one row holding a non-empty @ptr; observe 'Scheduled' indefinitely.
  5. Re-issue step 3 with logGroupNames=[<g>] instead -> the query completes, isolating the selector.
  6. With the @ptr from step 5: logs.GetLogObject(logObjectPointer=<that @ptr>) -> expect 400 InvalidParameterException, message exactly "Invalid log object pointer format."; then logs.GetLogRecord(logRecordPointer=<same>) must still resolve the event.

Cause 2 (pattern | diff carries no pattern text):
  1. logs.CreateLogGroup(<g>) + CreateLogStream(<g>, 'periods').
  2. PutLogEvents into two adjacent 120 s windows after the group's creationTime: 3x "cache warmed for shard <i>" and 2x "replica lagging by <n> seconds" in the earlier window; 5x "cache warmed for shard <i>" and 4x "disk quota breached on volume <i>" in the later one.
  3. StartQuery(logGroupNames=[<g>], startTime=<later window start>, endTime=<later window end>, queryString="pattern @message | diff") and poll to Complete.
  4. Inspect the rows -> expect @timelinePattern/@baselinePattern JSON with an abstracted `pattern` and `sampleCount`, plus @findingType NEW/CHANGE_IN_COUNT/MISSING and @diffCount +4/+2/-2; observe no `pattern` text.
  5. Run "pattern @message" over the same window -> expect the same two current-period pattern texts with sampleCounts 4 and 5.

Causes 3 and 4 (OTLP truncation reference field):
  1. logs.CreateLogGroup(<g>) + CreateLogStream(<g>, <s>).
  2. POST a SigV4-signed (service 'logs') OTLP/JSON document to <logs-endpoint>/v1/logs with headers Content-Type: application/json, x-aws-log-group: <g>, x-aws-log-stream: <s>, carrying one logRecord whose stringValue body is ~1.4 MB (Cause 3) -> expect 200 with body {}.
  3. GetLogEvents(<g>, <s>) -> the stored message is <= 1 MiB and its `body` ends in "...[TRUNCATED]".
  4. StartQuery(logGroupNames=[<g>], queryString="fields @ptr | limit 1") -> GetLogRecord(logRecordPointer=<@ptr>) -> expect a field keyed `@ptr.$['body']` holding a base64 object reference != the record's @ptr; observe the key `@@ptr.$['body']` instead.
  5. Repeat step 2 with a record under 1 MiB and a second record whose `payload` ATTRIBUTE is ~1.25 M chars plus a small `note` attribute (Cause 4) -> expect the small record to carry no `@ptr.`-prefixed field and the oversized one to carry exactly `@ptr.$['attributes']['payload']`; observe no `@ptr.`-prefixed field on the oversized record.
