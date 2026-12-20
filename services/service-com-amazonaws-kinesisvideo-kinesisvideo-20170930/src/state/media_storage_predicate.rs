// SPDX-License-Identifier: CC0-1.0

//! Coverage for the ONE statement of "this channel's media storage is ENABLED" this store
//! owns: [`super::SignalingChannel::stores_media`], asked of
//! [`super::SignalingChannel::mapped_stream_arn`].
//!
//! RULE: a signaling channel stores its media in a stream exactly while its media-storage
//! configuration is `ENABLED` and names that stream, so the channel's own side of the
//! mapping and the stream's ([`super::RegionStore::is_mapped_stream`]) answer the same for
//! every stored record — including one whose status field says `ENABLED` while no stream
//! is named, which no served request can write and which the two sides would disagree
//! about if either read the status field on its own.
//!
//! It lives beside the predicate rather than in the crate's integration target because
//! those records are built directly: the rows are the whole cross product of the record's
//! two media-storage fields, which a client cannot drive the store into.

use super::{
    RegionStore, SignalingChannel, MEDIA_STORAGE_DISABLED, MEDIA_STORAGE_ENABLED, STATUS_ACTIVE,
};
use std::collections::BTreeMap;

/// The region every record below is built in.
const REGION: &str = "us-east-1";

/// The creation instant every record below carries, as Unix epoch milliseconds.
const CREATED_MILLIS: i64 = 1_700_000_000_000;

/// One stored channel record with the media-storage fields a row names.
fn channel(name: &str, status: &str, stream_arn: Option<&str>) -> SignalingChannel {
    SignalingChannel {
        channel_name: name.to_string(),
        channel_arn: super::channel_arn(REGION, name, CREATED_MILLIS),
        channel_type: super::CHANNEL_TYPE_SINGLE_MASTER.to_string(),
        status: STATUS_ACTIVE.to_string(),
        creation_time_millis: CREATED_MILLIS,
        message_ttl_seconds: super::DEFAULT_MESSAGE_TTL_SECONDS,
        version: "v1".to_string(),
        tags: BTreeMap::new(),
        media_storage_status: status.to_string(),
        media_storage_stream_arn: stream_arn.map(str::to_string),
        activates_at: None,
        deletes_at: None,
    }
}

/// RULE: whether a channel stores its media is read off the record as the mapping — an
/// `ENABLED` configuration that NAMES a stream — so the channel's side and the stream's
/// side of that one mapping agree about every stored record.
///
/// The rows are the cross product of the record's two media-storage fields: each status
/// value this service serves, with and without a stream named.
#[test]
fn the_channel_and_the_stream_side_of_the_mapping_agree_about_every_record() {
    // The stream a row's record may name.
    let mapped_stream = super::stream_arn(REGION, "predicate-stream", CREATED_MILLIS);

    // (case, the stored `Status`, whether the record names a stream, whether it stores
    // its media)
    let rows = [
        (
            "ENABLED and naming the stream",
            MEDIA_STORAGE_ENABLED,
            true,
            true,
        ),
        (
            "ENABLED while naming no stream",
            MEDIA_STORAGE_ENABLED,
            false,
            false,
        ),
        (
            "DISABLED while a stream is still named",
            MEDIA_STORAGE_DISABLED,
            true,
            false,
        ),
        (
            "DISABLED and naming no stream",
            MEDIA_STORAGE_DISABLED,
            false,
            false,
        ),
    ];

    for (index, (case, status, names_stream, stores_media)) in rows.into_iter().enumerate() {
        let named = names_stream.then_some(mapped_stream.as_str());
        let record = channel(&format!("predicate-channel-{index}"), status, named);

        assert_eq!(
            record.stores_media(),
            stores_media,
            "case {case:?}: expected stores_media() == {stores_media}, got {} for {record:?}",
            record.stores_media()
        );
        assert_eq!(
            record.stores_media(),
            record.mapped_stream_arn().is_some(),
            "case {case:?}: the predicate must be the mapping, got {} against {:?}",
            record.stores_media(),
            record.mapped_stream_arn()
        );

        // The stream's side of the same mapping, read the way `DeleteStream` reads it.
        let mut store = RegionStore::default();
        store.insert_channel(record);
        assert_eq!(
            store.is_mapped_stream(&mapped_stream),
            stores_media,
            "case {case:?}: the stream side expected {stores_media}, got {} for {:?}",
            store.is_mapped_stream(&mapped_stream),
            store.mapped_resources(&mapped_stream)
        );
    }
}
