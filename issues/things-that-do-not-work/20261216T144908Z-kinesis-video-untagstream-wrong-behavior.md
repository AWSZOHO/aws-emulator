Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.kinesisvideo#KinesisVideo_20170930
Issue-Commit: dfd82880979f1173c0889545cc4435c99a8cfc31

# UntagStream re-mints the stream's Version even when the request removed no tag, invalidating a caller's CurrentVersion after a write that changed nothing

_Filed: 2026-12-16T14:49:08Z_
_Operation: UntagStream | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `dfd82880979f1173c0889545cc4435c99a8cfc31`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UntagStream` removes each requested key from the stored tag map and then re-mints the record's optimistic-concurrency `Version` UNCONDITIONALLY, under a comment that asserts the record changed. For a request whose `TagKeyList` names only keys the stream never carried, nothing is removed — the handler's own comment above the loop says exactly that ("a key it never carried is already in that state and is not an error") — yet the record's `Version` is still replaced. The caller's previously-read `CurrentVersion` is now stale, so every `CurrentVersion`-guarded mutation (`UpdateStream`, `UpdateDataRetention`, `UpdateStreamStorageConfiguration`, `DeleteStream`) is refused `VersionMismatchException` because of a call that wrote nothing.

The same crate implements the opposite rule one file over: `DeleteEdgeConfiguration` tracks whether its call actually wrote (`let started = edge.deletes_at.is_none();`) and re-mints only `if started`, with the comment "A repeated delete wrote nothing, so it leaves the token as it was." The shared helper's own doc also scopes the re-mint to a call that wrote: `remint_stream_version` is documented as being for "after a call WROTE that record".

The same unconditional re-mint sits in the sibling tagging writers of this crate — `untag_resource.rs:188` (removal of absent keys) and `tag_stream.rs:220` / `tag_resource.rs:219` (re-writing a key/value pair the record already carries) — so the no-op re-mint is the whole tagging surface, not one handler; `UntagStream` is named here as the first operation that exhibits it.

## Evidence

Both sides are in this crate.

Side A — the unconditional re-mint, under a comment that asserts a change that did not happen, services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/ops/untag_stream.rs:181-191:
```
// Removal is by key and is idempotent: the request states the tags the stream
// must not carry afterwards, so a key it never carried is already in that
// state and is not an error.
let stream_name = stream.stream_name.clone();
for key in &input.tag_key_list {
    stream.tags.remove(key);
}

// The record changed, so its optimistic-concurrency token is re-minted: a
// `CurrentVersion` read before this write is a stale read from here on.
store.remint_stream_version(&region, &stream_name);
```

Side B — the sibling handler that guards the identical re-mint on an actual write, services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/ops/delete_edge_configuration.rs:209 and :221-226:
```
let started = edge.deletes_at.is_none();
...
// The record changed, so its optimistic-concurrency token is re-minted: a
// `CurrentVersion` read before this write is a stale read from here on. A repeated
// delete wrote nothing, so it leaves the token as it was.
if started {
    store.remint_stream_version(&region, &stream_name);
}
```

Side C — the shared helper's own contract, services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/state.rs:1179-1180:
```
/// Re-mint the `Version` of the stream `stream_name` of `region`, after a call WROTE
/// that record.
```

Test coverage: the existing re-mint table test only covers writes that really changed the map — services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/tests/all/stream_tags.rs:2027-2028 seeds the key before each `Remove` row (`if *write == TagWrite::Remove { write_one_tag(... "owner", "team").await; }`) and tests/all/stream_tags.rs:2044-2045 states "The write reached the stored map, so what follows is about a record that really changed." No test pins the no-op case, so this is not behaviour an existing test fixes.

## Steps to Reproduce

1. CreateStream with StreamName="s1"; poll DescribeStream until Status is ACTIVE.
2. DescribeStream StreamName="s1" and record StreamInfo.Version as V1.
3. UntagStream with StreamName="s1" and TagKeyList=["never-set"] — the stream carries no tags at all, so nothing is removed; the call answers 200.
4. DescribeStream StreamName="s1" again: StreamInfo.Version is a new token V2 != V1, although the stored record is unchanged.
5. UpdateStream with StreamName="s1", CurrentVersion=V1, DeviceName="cam": refused 400 VersionMismatchException, caused solely by the no-op UntagStream.
6. Contrast: call DeleteEdgeConfiguration twice inside the deletion window on a stream that has an edge configuration — the second call writes nothing and deliberately leaves the Version as it was (delete_edge_configuration.rs:224).
