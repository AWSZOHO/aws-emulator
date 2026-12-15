Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.kinesisvideomedia#AWSAcuityInletService
Issue-Commit: 2e70cf156e901c35cfe49b1597c06addbfcaf10e

# Emit loop recomputes a fragment's epoch stamps instead of calling the crate's own stamp helpers

_Filed: 2026-12-15T21:01:38Z_
_Operation: GetMedia | Class: maintainability_

> _Note: this issue was identified against the code base at commit `2e70cf156e901c35cfe49b1597c06addbfcaf10e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/ops/get_media.rs` states the reading of a fragment's two timestamps once, in two helpers (`server_millis_of`, `producer_millis_of`), and the doc on `server_millis_of` explicitly claims it is the reading the emitted chunk framing uses. The cursor-resolution paths do call them (`newest_stamp(fragments, server_millis_of)`, the PRODUCER_TIMESTAMP/SERVER_TIMESTAMP arm's `stamp` function pointer), but the payload-emitting loop that actually writes `AWS_KINESISVIDEO_SERVER_TIMESTAMP`, `AWS_KINESISVIDEO_PRODUCER_TIMESTAMP` and `AWS_KINESISVIDEO_MILLIS_BEHIND_NOW` bypasses both helpers and calls `crate::state::epoch_millis(...)` on the same two fields inline. So the same computation exists twice in this one file: the helper's claim about where it is used is false, and a change to how either stamp is read (the rounding/resolution question this file already reasons about for the request side in `wire_timestamp_millis`) would silently apply to the cursor the session starts at but not to the tags the session reports, or vice versa. No response byte changes today — both spellings call the same function on the same field — so this is a drift hazard, not a behavioural defect.

## Evidence

The helper and its claim, `src/ops/get_media.rs:536-542`:
```
/// One fragment's SERVER stamp — the instant this service received it — in epoch
/// milliseconds. The stamp every selector that reads receive order resolves its cursor
/// from, and the one every emitted chunk's `AWS_KINESISVIDEO_MILLIS_BEHIND_NOW` is
/// measured in.
fn server_millis_of(fragment: &crate::state::Fragment) -> i64 {
    crate::state::epoch_millis(fragment.server_timestamp)
}
```
and its sibling, `src/ops/get_media.rs:544-548`:
```
/// One fragment's PRODUCER stamp — the instant the producer says it was captured — in
/// epoch milliseconds. The order [`crate::state::MediaStream::fragments`] is held in.
fn producer_millis_of(fragment: &crate::state::Fragment) -> i64 {
    crate::state::epoch_millis(fragment.producer_timestamp)
}
```
The path that calls them, `src/ops/get_media.rs:1293`:
```
            let newest_server_millis = newest_stamp(fragments, server_millis_of);
```
and `src/ops/get_media.rs:1343-1348`:
```
                    let stamp: fn(&crate::state::Fragment) -> i64 =
                        if selector_type == "PRODUCER_TIMESTAMP" {
                            producer_millis_of
                        } else {
                            server_millis_of
                        };
```
The path that needs them and does not call them — the second copy — `src/ops/get_media.rs:1557-1561`:
```
                let server_millis = crate::state::epoch_millis(fragment.server_timestamp);
                let pairs = kvs_tag_pairs(
                    &fragment.fragment_number,
                    server_millis,
                    crate::state::epoch_millis(fragment.producer_timestamp),
```
Test coverage that pins the emitted values and would keep a de-duplication honest: `tests/all/get_media.rs:644-647` asserts `chunk.tag("AWS_KINESISVIDEO_MILLIS_BEHIND_NOW")`; `tests/all/get_media_timestamp_cursor.rs:226-244` reads the same tag against the documented sentence; `tests/all/get_media_now_selector.rs:52,147` parses `MILLIS_BEHIND_NOW_TAG` per chunk; `tests/all/get_media_chunk_tag_placement.rs:50-56` pins the full five-tag set. Fixing this is replacing the two inline calls at 1557/1561 with `server_millis_of(fragment)` / `producer_millis_of(fragment)`; every response and every test above stays byte-for-byte identical.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/src/ops/get_media.rs` and read the doc comment on `server_millis_of` at line 536: it states this helper is "the one every emitted chunk's `AWS_KINESISVIDEO_MILLIS_BEHIND_NOW` is measured in".
2. grep the file for `server_millis_of` and `producer_millis_of`: the only call sites are the cursor-resolution code at lines 1293 and 1343-1348.
3. Read the payload-emitting loop at lines 1548-1569: it computes the same two values inline with `crate::state::epoch_millis(fragment.server_timestamp)` (1557) and `crate::state::epoch_millis(fragment.producer_timestamp)` (1561), so the emitted framing never goes through the helpers that claim to own that reading.
4. Note that a change to either helper (for example applying the same rounding reasoning `wire_timestamp_millis` documents at lines 515-534) would change the cursor a selector resolves but not the stamps the chunk framing reports.
