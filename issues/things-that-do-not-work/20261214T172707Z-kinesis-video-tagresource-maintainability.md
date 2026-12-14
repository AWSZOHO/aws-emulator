Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.kinesisvideo#KinesisVideo_20170930
Issue-Commit: 337884aeb250ab16dcb3830ac5339b1e6570a594

# The per-resource tag ceiling is computed twice, in TagResource and TagStream, so the two copies can drift

_Filed: 2026-12-14T17:27:07Z_
_Operation: TagResource | Class: maintainability_

> _Note: this issue was identified against the code base at commit `337884aeb250ab16dcb3830ac5339b1e6570a594`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

One rule — "the union of the tags a resource already carries and the tags this request adds may not exceed `MAX_TAGS_PER_RESOURCE`, and a request that would exceed it writes nothing and is refused `TagsPerResourceExceededLimitException`" — is implemented twice in this crate, with two different computations of the same union: `TagResource` clones the stored map, inserts the request's pairs and measures the result, while `TagStream` builds a `BTreeSet` of the two key sets and measures that. The two already differ in form, which is exactly how one can gain a condition the other does not; the comparison, the error variant and the decision to write nothing on refusal are restated in both places.

A single helper beside `MAX_TAGS_PER_RESOURCE` in `crate::state` (answering the merged COUNT when it crosses the ceiling, `None` otherwise) lets both callers keep their own refusal sentences, so every response and both existing tests stay byte-for-byte unchanged.

## Evidence

Copy 1 — services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/ops/tag_resource.rs:187-209:
```rust
        // A tag under a key the resource already carries REPLACES that key's value, so
        // only the keys that are new count towards the ceiling. …
        let mut merged = stored.clone();
        for tag in input.tags {
            merged.insert(tag.key, tag.value);
        }
        if merged.len() > crate::state::MAX_TAGS_PER_RESOURCE {
            return Err(
                TagResourceErrorModeled::TagsPerResourceExceededLimitException(
                    TagsPerResourceExceededLimitException { … }
```

Copy 2 — services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/ops/tag_stream.rs:188-214:
```rust
        // Tagging is a MERGE: a key the stream already carries takes the new value,
        // a key it does not is added. The per-resource ceiling is therefore checked
        // against the UNION, not against the request alone …
        let merged = stream
            .tags
            .keys()
            .map(String::as_str)
            .chain(input.tags.keys().map(String::as_str))
            .collect::<::std::collections::BTreeSet<_>>()
            .len();
        if merged > crate::state::MAX_TAGS_PER_RESOURCE {
            return Err(
                TagStreamErrorModeled::TagsPerResourceExceededLimitException(
                    TagsPerResourceExceededLimitException { … }
```

The one rule both restate — src/state.rs:700-709:
```rust
/// The most tags one stream carries at once.
/// …One request cannot carry more
/// than this (the boundary validator refuses it), so the ceiling bites when a
/// request's tags are MERGED into the ones a stream already holds.
pub const MAX_TAGS_PER_RESOURCE: usize = 50;
```

Existing tests that pin both copies, and that must keep passing unchanged:
- tests/all/stream_tags.rs:443 `a_stream_holds_the_modeled_maximum_tags_and_refuses_one_more` (TagStream: 50 tags accepted, one more refused 400 `TagsPerResourceExceededLimitException`, tag map unchanged — lines 496-521)
- tests/all/signaling_channel_lifecycle.rs:1616 `the_tagging_operations_address_whichever_resource_the_arn_names` (TagResource past the ceiling refused 400 `TagsPerResourceExceededLimitException`, map unchanged — lines 1776-1805)

## Steps to Reproduce

1. Read src/ops/tag_resource.rs:187-209 — the merged-union ceiling rule, computed by cloning the stored map
2. Read src/ops/tag_stream.rs:188-214 — the same rule, computed as a key-set union
3. Note both compare against `crate::state::MAX_TAGS_PER_RESOURCE` and both raise `TagsPerResourceExceededLimitException` with nothing written, so a change to the rule has to be made in two places
4. Confirm the behaviour is covered by tests/all/stream_tags.rs:443 and tests/all/signaling_channel_lifecycle.rs:1776-1805, so a single shared helper can be introduced with no response or test changing
