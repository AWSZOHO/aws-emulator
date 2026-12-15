Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.kinesisvideo#KinesisVideo_20170930
Issue-Commit: d2307d4834e78e22fa5a429cacadd8ee26ec6093

# The channel→stream media-storage mapping is read twice: media_storage_stream_of hand-rolls SignalingChannel::mapped_stream_arn, which says it is "stated once"

_Filed: 2026-12-15T09:44:38Z_
_Operation: UpdateMediaStorageConfiguration | Class: maintainability_

> _Note: this issue was identified against the code base at commit `d2307d4834e78e22fa5a429cacadd8ee26ec6093`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`SignalingChannel::mapped_stream_arn` is the crate's ONE statement of the channel↔stream media-storage mapping read: "the stream this channel's media is stored in … `Some` only while the configuration is `MEDIA_STORAGE_ENABLED`", and its doc says it is "Stated once here so every reader of the mapping … reads it the one way".

Two readers do ask it: `RegionStore::mapped_resources` (the listing `DescribeMappedResourceConfiguration` and the `DeleteStream` interlock are built from) and `UpdateMediaStorageConfiguration` (`channel.mapped_stream_arn().map(str::to_string)`). A THIRD reader in the same file — `media_storage_stream_of`, the cross-crate READ seam for "which stream is this channel's media recorded into" — does not: it re-implements the identical two steps inline (compare `media_storage_status` against `MEDIA_STORAGE_ENABLED`, then clone `media_storage_stream_arn`).

The two copies compute the same answer today, so no response changes. They are two copies of one rule that can drift: a later change to what "mapped" means (for example a new `MediaStorageConfigurationStatus` value, or a mapping that survives a disable) would be applied to the helper and silently missed by the seam, which is exactly the inconsistency the helper's own doc says it exists to prevent. The fix is to replace the inline body of `media_storage_stream_of` with `channel.mapped_stream_arn().map(str::to_string)`, leaving every response and every existing test unchanged.

Filed against `UpdateMediaStorageConfiguration` because that handler is the writer of `media_storage_status`/`media_storage_stream_arn` and the operation whose handler already calls the helper the duplicate skips.

## Evidence

The ONE statement of the rule, with its own "stated once" claim — services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/state.rs:975-989:
```
    /// The stream this channel's media is stored in, which is the mapping that exists
    /// between the two resources — `Some` only while the configuration is
    /// [`MEDIA_STORAGE_ENABLED`], since "if `StorageStatus` is disabled, no data will be
    /// stored, and the `StreamARN` parameter will not be needed".
    ///
    /// Stated once here so every reader of the mapping — the listing a stream's side is
    /// reported from, and the update that refuses to re-point an already-mapped resource
    /// — reads it the one way.
    pub fn mapped_stream_arn(&self) -> Option<&str> {
        if self.media_storage_status == MEDIA_STORAGE_ENABLED {
            self.media_storage_stream_arn.as_deref()
        } else {
            None
        }
    }
```

The SECOND copy, in the same file — src/state.rs:1499-1514 (`media_storage_stream_of`, documented at src/state.rs:1478-1480 as "the READ seam a plane that RECORDS a channel's media into its stream resolves the mapping through"):
```
pub fn media_storage_stream_of<Eng: Send + Sync + 'static>(
    engine: &Eng,
    channel_arn: &str,
) -> Option<String> {
    let region = arn_region(channel_arn)?;
    let state = service_state(engine)?;
    let store = state.lock();
    let channel = store
        .region(region)
        .resolve_channel(None, Some(channel_arn))
        .ok()?;
    if channel.media_storage_status != MEDIA_STORAGE_ENABLED {
        return None;
    }
    channel.media_storage_stream_arn.clone()
}
```

The readers that DO ask the helper, proving the duplicate is avoidable at that point:
- src/state.rs:1320-1323 (`mapped_resources`): `channel.mapped_stream_arn().is_some_and(|mapped| mapped == stream_arn)`
- src/ops/update_media_storage_configuration.rs:196: `let channel_mapped_stream_arn = channel.mapped_stream_arn().map(str::to_string);`

The tree treats "the mapping is held once" as a rule it pins — tests/all/stream_deletion_state.rs:576-580:
```
/// RULE: the channel↔stream media-storage mapping is held in ONE place — a signaling
/// channel's `ENABLED` configuration naming the stream its media is stored in — and
/// neither side of it is deletable while it is in place, so a delete naming a MAPPED
/// stream is the modeled `ResourceInUseException` (HTTP 400) and leaves the stream, the
/// mapping and both projections of the mapping exactly as they were.
```

Test coverage that must stay green and unchanged after the de-duplication: tests/all/stream_configuration.rs:1113 `a_mapped_resource_is_reported_from_the_mapping_that_created_it`, tests/all/stream_configuration.rs:1294 `re_pointing_an_already_mapped_resource_is_refused_and_keeps_the_mapping`, tests/all/stream_deletion_state.rs:587 `deleting_a_stream_a_channel_stores_its_media_in_is_refused_as_in_use`, tests/all/signaling_channel_lifecycle.rs:2864 `a_webrtc_request_without_media_storage_names_the_configuration_it_requires`, tests/all/signaling_channel_lifecycle.rs:3478 `a_media_storage_update_is_served_only_while_the_channel_is_active`.

## Steps to Reproduce

1. Open services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/state.rs and read `SignalingChannel::mapped_stream_arn` at lines 975-989, including the doc line "Stated once here so every reader of the mapping … reads it the one way".
2. Read `media_storage_stream_of` at lines 1499-1514 in the same file: it compares `channel.media_storage_status != MEDIA_STORAGE_ENABLED` and then clones `channel.media_storage_stream_arn` itself instead of calling `channel.mapped_stream_arn()`.
3. Compare with the two call sites that DO ask the helper — src/state.rs:1320-1323 and src/ops/update_media_storage_configuration.rs:196 — confirming three readers of one rule and only two of them sharing its statement.
4. Confirm no behavioural difference: both bodies answer `Some(stream_arn)` only while the status is ENABLED and `None` otherwise, so replacing the inline copy with `channel.mapped_stream_arn().map(str::to_string)` changes no response and no listed test.
