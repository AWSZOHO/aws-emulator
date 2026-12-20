Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.kinesisvideo#KinesisVideo_20170930
Issue-Commit: 39c6c33ab6f1a7c36812924e2efa6f0ce75350c8

# "This channel's media storage is ENABLED" is hand-rolled in two handlers instead of read off the record, which the state module says states it once

_Filed: 2026-12-19T07:51:51Z_
_Operation: DeleteSignalingChannel | Class: maintainability_

> _Note: this issue was identified against the code base at commit `39c6c33ab6f1a7c36812924e2efa6f0ce75350c8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`SignalingChannel` centralises every predicate the handlers ask of a stored channel record — `is_active()`, and `mapped_stream_arn()` for the channel\u2194stream media-storage mapping — and each one's doc says it exists so that the readers of that record state the rule once. `mapped_stream_arn()` is the crate's single statement of what "this channel's media storage is ENABLED (and therefore mapped)" means: `if self.media_storage_status == MEDIA_STORAGE_ENABLED { self.media_storage_stream_arn.as_deref() }`.

Two handlers of this crate ask that same question by comparing the raw `media_storage_status` field against `crate::state::MEDIA_STORAGE_ENABLED` themselves instead of asking the record:

* `delete_signaling_channel.rs:194-195` computes `media_storage_enabled` by hand and uses it as the channel half of the media-storage delete interlock;
* `get_signaling_channel_endpoint.rs:219` computes `ingestion_enabled` by hand, in the SAME tuple expression whose next line calls the centralised `channel.is_active()` (`get_signaling_channel_endpoint.rs:221`).

The sharpest consequence is that the two halves of ONE interlock read the one mapping two different ways. The crate itself calls them one interlock: `delete_stream.rs:235-236` says "The mapping gate, the stream's side of the interlock `DeleteSignalingChannel` applies to a channel", and the stream side reads it through the centralised path (`is_mapped_stream` \u2192 `mapped_resources` \u2192 `mapped_stream_arn`) while the channel side reads the raw status field. `mapped_stream_arn()` additionally requires `media_storage_stream_arn` to be `Some`; the hand-rolled copies do not, so a record whose status is `ENABLED` with no stream ARN would make the stream side say "not mapped" and the channel side say "mapped" \u2014 the drift the "stated once" doc exists to prevent.

The fix is to ask the record (add the predicate beside `is_active()`/`mapped_stream_arn()` on `SignalingChannel`, or read `mapped_stream_arn().is_some()`), leaving every response and every existing test unchanged. This is the same class of defect as the already-FIXED `UpdateMediaStorageConfiguration` maintainability issue (`20261215T094438Z-kinesis-video-updatemediastorageconfiguration-maintainability.md`, "media_storage_stream_of hand-rolls SignalingChannel::mapped_stream_arn, which says it is 'stated once'"), on the two readers that fix did not reach.

## Evidence

Side A \u2014 the crate's single statement of the rule, with the doc that says it is stated once, services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/state.rs:975-990:
```
    /// The stream this channel's media is stored in, which is the mapping that exists
    /// between the two resources — `Some` only while the configuration is
    /// [`MEDIA_STORAGE_ENABLED`], since "if `StorageStatus` is disabled, no data will be
    /// stored, and the `StreamARN` parameter will not be needed".
    ///
    /// Stated once here so every reader of the mapping — the listing a stream's side is
    /// reported from, the update that refuses to re-point an already-mapped resource, and
    /// the read seam a plane that records a channel's media resolves it through
    /// ([`media_storage_stream_of`]) — reads it the one way.
    pub fn mapped_stream_arn(&self) -> Option<&str> {
        if self.media_storage_status == MEDIA_STORAGE_ENABLED {
            self.media_storage_stream_arn.as_deref()
        } else {
            None
        }
    }
```
and the sibling predicate on the same record that carries the identical "stated once" instruction, src/state.rs:952-956:
```
    /// [`CHANNEL_NOT_ACTIVE_MESSAGE`]. The companion of [`Stream::is_active`], stated once
    /// here so every operation that acts on a channel reads the status one way.
    pub fn is_active(&self) -> bool {
        self.status == STATUS_ACTIVE
    }
```

Side B \u2014 copy 1, src/ops/delete_signaling_channel.rs:194-195 (used as the channel half of the interlock at :223):
```
        let media_storage_enabled =
            channel.media_storage_status == crate::state::MEDIA_STORAGE_ENABLED;
```

Side B \u2014 copy 2, src/ops/get_signaling_channel_endpoint.rs:218-222, hand-rolling the predicate on the line above a call to the centralised one:
```
            (
                channel.media_storage_status == crate::state::MEDIA_STORAGE_ENABLED,
                channel.channel_type.clone(),
                channel.is_active(),
            )
```

Side C \u2014 the other half of the SAME interlock, reading the mapping through the centralised path, src/ops/delete_stream.rs:235-236 and :246:
```
        // The mapping gate, the stream's side of the interlock `DeleteSignalingChannel`
        // applies to a channel: a stream a channel's ENABLED media-storage configuration
...
        if store.region(&region).is_mapped_stream(&stream_arn) {
```
with `is_mapped_stream` itself documented as reading it the one way, src/state.rs:1335-1342:
```
    /// Whether the channel↔stream mapping holds the stream `stream_arn`, i.e. whether any
    /// signaling channel's ENABLED media-storage configuration points at it.
    ///
    /// Read through [`Self::mapped_resources`], so the delete that is interlocked on the
    /// mapping and the listing that reports it read the one record the one way.
    pub fn is_mapped_stream(&self, stream_arn: &str) -> bool {
        !self.mapped_resources(stream_arn).is_empty()
    }
```

Test coverage that pins the behaviour the fix must not change:
* tests/all/signaling_channel_lifecycle.rs:2859-2864 `a_webrtc_request_without_media_storage_names_the_configuration_it_requires` \u2014 the `GetSignalingChannelEndpoint` reader (copy 2).
* tests/all/stream_deletion_state.rs:576-587 `deleting_a_stream_a_channel_stores_its_media_in_is_refused_as_in_use` and :822-833 \u2014 both sides of the interlock, including "the channel must delete once it maps nothing" (copy 1 and Side C).
* tests/all/signaling_channel_lifecycle.rs:3463-3478 `a_media_storage_update_is_served_only_while_the_channel_is_active` and tests/all/media_storage_mapping_seam.rs:176 \u2014 the centralised reader.

## Steps to Reproduce

1. Open services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/state.rs:975-990 and read `SignalingChannel::mapped_stream_arn`, whose doc states it is "Stated once here so every reader of the mapping … reads it the one way".
2. Open src/ops/delete_signaling_channel.rs:194-195: the channel half of the media-storage delete interlock compares `channel.media_storage_status` against `crate::state::MEDIA_STORAGE_ENABLED` itself rather than asking the record.
3. Open src/ops/get_signaling_channel_endpoint.rs:218-222: the same comparison is written a second time, on the line immediately above a call to the centralised `channel.is_active()`.
4. Open src/ops/delete_stream.rs:235-246: the stream half of that same interlock reads the mapping through `is_mapped_stream` → `mapped_resources` → `mapped_stream_arn`, so one interlock is implemented two ways and the copies can drift (the centralised reading also requires `media_storage_stream_arn` to be `Some`; the two hand-rolled copies do not).
