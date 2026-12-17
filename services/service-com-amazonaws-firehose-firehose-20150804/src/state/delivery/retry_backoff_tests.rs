// SPDX-License-Identifier: CC0-1.0

//! WHEN a buffer a destination did not take is attempted again: the back-off
//! ([`super::delivery_retry_span`]) and the hold-off the re-owe path
//! ([`super::restore`]) writes with it. WHEN a buffer first comes due is the sibling
//! modules [`super::window_tests`] and [`super::tests`].

use std::time::{Duration, SystemTime};

use super::{
    delivery_retry_span, restore, PendingDelivery, INITIAL_DELIVERY_RETRY_SPAN,
    MAX_DELIVERY_RETRY_SPAN,
};
use crate::state::{
    ComAmazonawsFirehoseFirehose20150804State, DeliveryStream, StoredRecord, StreamStatus,
};

/// The stream every row re-owes a buffer for.
const STREAM: &str = "backed-off";

/// A stream holding `records`, with nothing else of its configuration in play: what a
/// re-owed delivery is put back into.
fn stream_holding(records: Vec<StoredRecord>) -> DeliveryStream {
    let created = SystemTime::UNIX_EPOCH;
    DeliveryStream {
        name: STREAM.to_string(),
        arn: format!("arn:aws:firehose:us-east-1:000000000000:deliverystream/{STREAM}"),
        status: StreamStatus::Active,
        pending: None,
        stream_type: "DirectPut".to_string(),
        version_id: 1,
        create_timestamp: created,
        last_update_timestamp: created,
        source: None,
        destinations: Vec::new(),
        encryption: None,
        pending_encryption: None,
        encryption_calls: Vec::new(),
        tags: ::std::collections::BTreeMap::new(),
        buffered_bytes: records.iter().map(|record| record.data.len()).sum(),
        records,
        next_destination_id: 1,
        delivery_retry_at: None,
        source_positions: ::std::collections::BTreeMap::new(),
        source_read_decision: None,
    }
}

/// One record that `attempts` delivery attempts have already failed for.
fn record(ordinal: usize, attempts: u32, received_at: SystemTime) -> StoredRecord {
    StoredRecord {
        record_id: format!("record-{ordinal}"),
        data: format!("payload-{ordinal}").into_bytes(),
        received_at,
        delivery_attempts: attempts,
    }
}

/// The buffer `records` make up, taken out of the store and refused by its destination.
fn refused_delivery(records: Vec<StoredRecord>) -> PendingDelivery {
    PendingDelivery {
        stream: STREAM.to_string(),
        source_arn: format!("arn:aws:firehose:us-east-1:000000000000:deliverystream/{STREAM}"),
        kinesis_source_arn: None,
        version_id: 1,
        records,
        targets: Vec::new(),
        endpoints: Vec::new(),
        searches: Vec::new(),
        splunks: Vec::new(),
        icebergs: Vec::new(),
    }
}

/// RULE: the reattempts of one buffer a destination did not take are BACKED OFF — the first
/// one a second after the attempt that failed, each further one twice the last up to the
/// ceiling the growth stops at — so two consecutive attempts of the same buffer are never
/// closer together than a second, whatever the destination's own retry window allows.
#[test]
fn a_refused_buffer_is_held_off_by_a_backoff_that_grows_with_its_failed_attempts() {
    // (case, how many attempts have already failed for the buffer, the span the rule holds
    // it off for). The rows span what the rule generalises over: the first failure, each
    // doubling, the attempt the ceiling first answers for, and counts far past it including
    // the largest a record's counter can hold.
    let rows: Vec<(&str, u32, Duration)> = vec![
        ("no attempt has failed yet, so none is held off", 0, Duration::ZERO),
        ("the first failed attempt", 1, INITIAL_DELIVERY_RETRY_SPAN),
        ("the second", 2, Duration::from_secs(2)),
        ("the third", 3, Duration::from_secs(4)),
        ("the fourth, which is the ceiling", 4, MAX_DELIVERY_RETRY_SPAN),
        ("the fifth, held at the ceiling", 5, MAX_DELIVERY_RETRY_SPAN),
        ("a buffer that has failed a dozen attempts", 12, MAX_DELIVERY_RETRY_SPAN),
        ("the most attempts a record can carry", u32::MAX, MAX_DELIVERY_RETRY_SPAN),
    ];
    for (case, failed_attempts, expected) in rows {
        let span = delivery_retry_span(failed_attempts);
        assert_eq!(
            span, expected,
            "case {case:?}: expected a hold-off of {expected:?} after {failed_attempts} failed \
             attempts, got {span:?}"
        );
        assert!(
            failed_attempts == 0 || span >= Duration::from_secs(1),
            "case {case:?}: two consecutive attempts of one buffer are a second or more apart, \
             got {span:?}"
        );
        assert!(
            span <= MAX_DELIVERY_RETRY_SPAN,
            "case {case:?}: the growth stops at {MAX_DELIVERY_RETRY_SPAN:?}, got {span:?}"
        );
    }
}

/// RULE: a delivery that could not be made goes back into its stream's buffer and the stream
/// is held off until the buffer's own back-off has passed, measured from the attempt that
/// failed — so the hold-off grows with what THIS buffer has already cost and is never the
/// one sub-second span every re-owed delivery of every stream shares.
#[test]
fn the_re_owe_path_holds_the_next_attempt_off_by_the_buffers_own_backoff() {
    // (case, the attempts that had already failed for each record of the refused buffer,
    // the span the stream is then held off for). The rows span what the rule generalises
    // over: one record and several, a buffer on its first failure and on later ones, a
    // buffer whose records carry DIFFERENT counts because some arrived later than others,
    // and a buffer far past the ceiling.
    let rows: Vec<(&str, Vec<u32>, Duration)> = vec![
        (
            "one record, first failure",
            vec![0],
            INITIAL_DELIVERY_RETRY_SPAN,
        ),
        (
            "several records, first failure",
            vec![0, 0, 0],
            INITIAL_DELIVERY_RETRY_SPAN,
        ),
        ("one record, second failure", vec![1], Duration::from_secs(2)),
        (
            "several records, third failure",
            vec![2, 2],
            Duration::from_secs(4),
        ),
        (
            "a record that arrived since rides the attempt the oldest records are held for",
            vec![2, 0],
            Duration::from_secs(4),
        ),
        (
            "a buffer whose growth has reached the ceiling",
            vec![9, 9],
            MAX_DELIVERY_RETRY_SPAN,
        ),
    ];
    for (case, attempts, expected) in rows {
        // The hold-off runs from the instant the attempt FAILED, so a `now` the real clock
        // has not reached yet is the anchor of this delivery and the arithmetic is exact.
        let now = SystemTime::now() + Duration::from_secs(3_600);
        let arrived = now - Duration::from_secs(30);
        let refused: Vec<StoredRecord> = attempts
            .iter()
            .enumerate()
            .map(|(ordinal, failed)| record(ordinal, *failed, arrived))
            .collect();
        // One record that arrived while the delivery was in flight, so the re-owed buffer is
        // put back AHEAD of it rather than after it.
        let since = record(attempts.len(), 0, now);
        let mut store = ComAmazonawsFirehoseFirehose20150804State::default();
        store
            .streams
            .insert(STREAM.to_string(), stream_holding(vec![since.clone()]));

        restore(&mut store, refused_delivery(refused.clone()), now);

        let stream = store
            .streams
            .get(STREAM)
            .unwrap_or_else(|| panic!("case {case:?}: the stream is still registered"));
        let retry_at = stream
            .delivery_retry_at
            .unwrap_or_else(|| panic!("case {case:?}: the re-owed buffer is held off"));
        assert_eq!(
            retry_at,
            now + expected,
            "case {case:?}: expected the next attempt {expected:?} after the failure, got {:?} \
             away",
            retry_at.duration_since(now)
        );
        assert!(
            retry_at >= now + Duration::from_secs(1),
            "case {case:?}: the next attempt of a refused buffer is a second or more away, got \
             {:?}",
            retry_at.duration_since(now)
        );
        // The records are back where they came from, ahead of what arrived since, each
        // carrying the attempt that just failed.
        let buffered: Vec<&str> = stream
            .records
            .iter()
            .map(|record| record.record_id.as_str())
            .collect();
        let mut expected_ids: Vec<&str> = refused
            .iter()
            .map(|record| record.record_id.as_str())
            .collect();
        expected_ids.push(since.record_id.as_str());
        assert_eq!(
            buffered, expected_ids,
            "case {case:?}: the refused records go back ahead of what arrived since, got \
             {buffered:?}"
        );
        let counted: Vec<u32> = stream
            .records
            .iter()
            .map(|record| record.delivery_attempts)
            .collect();
        let mut expected_counts: Vec<u32> =
            attempts.iter().map(|failed| failed.saturating_add(1)).collect();
        expected_counts.push(0);
        assert_eq!(
            counted, expected_counts,
            "case {case:?}: every refused record counts the attempt that just failed, got \
             {counted:?}"
        );
    }
}
