// SPDX-License-Identifier: CC0-1.0

//! What an accepted voice message PUBLISHES about itself: the call events a `SendVoiceMessage`
//! reports on the event destinations of the configuration set it named.
//!
//! RULE: a call this service accepts is dialled, rings, is answered and runs to completion, so
//! it reports those four `EventType` values in that order — the last one carrying the `isFinal`
//! marker — and each event is reported by every event destination of the named configuration
//! set that is `Enabled` and whose `MatchingEventTypes` name that event's type, as one JSON
//! record naming the `MessageId` the send was answered with, every number the request carried
//! and the country the destination number belongs to. A destination that is not enabled, or
//! whose types name another event, reports nothing; and whatever a destination does with a
//! record, the send is still answered.
//!
//! The rows span what the rule generalises over: the `MatchingEventTypes` a destination
//! declares (one type, several, every value of the enum, a type the call does not reach, and
//! none at all), whether `Enabled` is true, false or absent, the destination number a send
//! names (several countries, both E.164 forms, a number whose digits name no country), which
//! of the send's three numbers it named (a caller id of its own, one equal to the origination
//! number, one of another country, one in either E.164 form, and none at all), and — for the
//! stream a destination's records are kept apart in — the REGION its configuration set lives
//! in, written as a label, as the service's own default, outside the Region grammar and past
//! its length bound, and the NAME the destination itself was created under, carrying the
//! characters CloudWatch Logs keeps out of a stream name, the character those are written with,
//! and lengths either side of the one a stream name has room for.
//!
//! WHERE a record lands — the Amazon SNS topic, the Amazon Data Firehose delivery stream or
//! the CloudWatch Logs log group a destination names — is a cross-service question and is
//! pinned in `core/router/tests/all/pinpoint_sms_voice_event_destination_delivery.rs`, because
//! only that suite mounts the services that hold those resources over one engine. What this
//! suite pins is this service's own half: which events a call produces, which destinations
//! report each of them, what a record says, and that the send is answered whatever happens to
//! the records.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_pinpointsmsvoice_pinpointsmsvoice::ops::types::EVENT_TYPE_VALUES;
use service_com_amazonaws_pinpointsmsvoice_pinpointsmsvoice::state::{
    voice_events, CloudWatchLogsDest, EventDestinationRecord, KinesisFirehoseDest, SentVoiceMessage,
    SnsDest, VoiceContentRecord, VoiceTextRecord, DEFAULT_REGION,
};
use service_com_amazonaws_pinpointsmsvoice_pinpointsmsvoice::{
    ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState, EmulatedService,
};

/// The region every request of this suite is signed for, which is the region its configuration
/// sets live in.
const REGION: &str = "us-east-1";

/// The instant every constructed send reports, so a record's `eventTimestamp` is a value this
/// suite can state rather than one it reads back from the clock.
const SENT_AT_MILLIS: u64 = 1_764_285_333_456;

/// A send as the handler records one, with `destination` as the number the call went to and
/// `caller_id` as the `CallerId` it named, where it named one.
fn sent(
    message_id: &str,
    destination: &str,
    origination: Option<&str>,
    caller_id: Option<&str>,
) -> SentVoiceMessage {
    SentVoiceMessage {
        message_id: message_id.to_string(),
        region: REGION.to_string(),
        configuration_set_name: Some("voice-events".to_string()),
        caller_id: caller_id.map(ToString::to_string),
        destination_phone_number: Some(destination.to_string()),
        origination_phone_number: origination.map(ToString::to_string),
        content: VoiceContentRecord {
            call_instructions: None,
            plain_text: Some(VoiceTextRecord {
                text: Some("a call".to_string()),
                language_code: Some("en-US".to_string()),
                voice_id: Some("Matthew".to_string()),
            }),
            ssml: None,
        },
        sent_at: SystemTime::UNIX_EPOCH + Duration::from_millis(SENT_AT_MILLIS),
    }
}

/// A stored destination of `matching` types, enabled as `enabled` says, pointed at every kind
/// of target so a reading of WHICH events it reports cannot depend on the kind.
fn destination(
    name: &str,
    enabled: Option<bool>,
    matching: Option<&[&str]>,
) -> EventDestinationRecord {
    EventDestinationRecord {
        name: name.to_string(),
        enabled,
        matching_event_types: matching
            .map(|types| types.iter().map(|value| (*value).to_string()).collect()),
        cloud_watch_logs: Some(CloudWatchLogsDest::default()),
        kinesis_firehose: Some(KinesisFirehoseDest::default()),
        sns: Some(SnsDest::default()),
    }
}

/// The `MatchingEventTypes` a destination declares, as the record holds them.
fn matching(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_string()).collect()
}

/// RULE: a call that is answered and completes reports exactly the four `EventType` values of
/// that progress, in the order the call reaches them, and only the last of them is final.
#[test]
fn an_accepted_call_reports_the_events_of_a_call_that_completes() {
    let events = voice_events::call_events(&sent(
        "m-1",
        "+14255550182",
        Some("+12065550100"),
        Some("+12065550111"),
    ));
    let reported: Vec<&str> = events.iter().map(|event| event.event_type).collect();
    assert_eq!(
        reported,
        vec!["INITIATED_CALL", "RINGING", "ANSWERED", "COMPLETED_CALL"],
        "case an accepted call: expected the events of a completed call in order, got \
         {reported:?}"
    );
    let finals: Vec<&str> = events
        .iter()
        .filter(|event| event.is_final)
        .map(|event| event.event_type)
        .collect();
    assert_eq!(
        finals,
        vec!["COMPLETED_CALL"],
        "case an accepted call: only the call's outcome is final, got {finals:?}"
    );
    // Every event of one call reports that one call.
    for event in &events {
        assert_eq!(
            event.message_id, "m-1",
            "case {:?}: every event names the send it reports, got {:?}",
            event.event_type, event.message_id
        );
    }
}

/// One row of the matching table: what a destination declares, and which events of a completed
/// call it therefore reports.
struct MatchingRow {
    case: &'static str,
    enabled: Option<bool>,
    matching: Option<&'static [&'static str]>,
    reported: &'static [&'static str],
}

/// Every way a destination's own definition decides what it takes.
const MATCHING_ROWS: &[MatchingRow] = &[
    MatchingRow {
        case: "one event type of the call",
        enabled: Some(true),
        matching: Some(&["COMPLETED_CALL"]),
        reported: &["COMPLETED_CALL"],
    },
    MatchingRow {
        case: "two event types, declared in neither the call's order nor the enum's",
        enabled: Some(true),
        matching: Some(&["COMPLETED_CALL", "INITIATED_CALL"]),
        reported: &["INITIATED_CALL", "COMPLETED_CALL"],
    },
    MatchingRow {
        case: "an event type the issue did not cite",
        enabled: Some(true),
        matching: Some(&["RINGING"]),
        reported: &["RINGING"],
    },
    MatchingRow {
        case: "every value the EventType enum declares",
        enabled: Some(true),
        matching: Some(EVENT_TYPE_VALUES),
        reported: &["INITIATED_CALL", "RINGING", "ANSWERED", "COMPLETED_CALL"],
    },
    MatchingRow {
        case: "only the outcomes of a call that reached no answer",
        enabled: Some(true),
        matching: Some(&["BUSY", "FAILED", "NO_ANSWER"]),
        reported: &[],
    },
    MatchingRow {
        case: "no event types at all",
        enabled: Some(true),
        matching: Some(&[]),
        reported: &[],
    },
    MatchingRow {
        case: "no MatchingEventTypes member at all",
        enabled: Some(true),
        matching: None,
        reported: &[],
    },
    MatchingRow {
        case: "every event type, but the destination is not enabled",
        enabled: Some(false),
        matching: Some(EVENT_TYPE_VALUES),
        reported: &[],
    },
    MatchingRow {
        case: "every event type, with no Enabled member at all",
        enabled: None,
        matching: Some(EVENT_TYPE_VALUES),
        reported: &[],
    },
];

/// RULE: a destination reports an event exactly when it is enabled and its
/// `MatchingEventTypes` name that event's type.
#[test]
fn a_destination_reports_exactly_the_events_its_definition_names() {
    let events = voice_events::call_events(&sent("m-2", "+14255550182", None, None));
    for row in MATCHING_ROWS {
        let stored = destination("to-somewhere", row.enabled, row.matching);
        let reported: Vec<&str> = events
            .iter()
            .filter(|event| voice_events::reports(&stored, event.event_type))
            .map(|event| event.event_type)
            .collect();
        assert_eq!(
            reported, row.reported,
            "case {:?}: expected the destination to report {:?}, got {reported:?}",
            row.case, row.reported
        );
    }
}

/// RULE: covering an event is NAMING it — this model's `EventType` enum declares the seven call
/// events and no wildcard, so every value covers itself and nothing else.
#[test]
fn every_event_type_is_covered_by_itself_and_by_no_other_value() {
    for event_type in EVENT_TYPE_VALUES {
        assert!(
            voice_events::covers(&matching(&[event_type]), event_type),
            "case {event_type:?}: a destination naming an event type covers it"
        );
        for other in EVENT_TYPE_VALUES.iter().filter(|value| *value != event_type) {
            assert!(
                !voice_events::covers(&matching(&[other]), event_type),
                "case {event_type:?}: a destination naming only {other:?} must not cover it"
            );
        }
        // No wildcard: the values other services spell for "every event" are not values of
        // this model's enum, so they cover nothing here.
        for wildcard in ["ALL", "VOICE_ALL", "COMPLETED_CALL_ALL"] {
            assert!(
                !voice_events::covers(&matching(&[wildcard]), event_type),
                "case {event_type:?}: {wildcard:?} is no value of this model's EventType enum, \
                 so it covers nothing"
            );
        }
    }
    assert!(
        voice_events::covers(&matching(&["BUSY", "ANSWERED"]), "ANSWERED"),
        "case several values: naming the event among others covers it"
    );
}

/// One row of the record table: the numbers a send carried, and the country its destination
/// number belongs to.
struct RecordRow {
    case: &'static str,
    destination: &'static str,
    origination: Option<&'static str>,
    caller_id: Option<&'static str>,
    iso_country_code: Option<&'static str>,
}

/// The sends whose records are read below; the countries are the published E.164 country-code
/// assignments `service_common::e164_numbering_plan` reads.
const RECORD_ROWS: &[RecordRow] = &[
    RecordRow {
        case: "a United States destination, from a number of the same country",
        destination: "+14255550182",
        origination: Some("+12065550100"),
        caller_id: None,
        iso_country_code: Some("US"),
    },
    RecordRow {
        case: "a United Kingdom destination",
        destination: "+447700900123",
        origination: Some("+12065550100"),
        caller_id: None,
        iso_country_code: Some("GB"),
    },
    RecordRow {
        case: "a Swedish destination, written without its leading +",
        destination: "46790645100",
        origination: Some("+12065550100"),
        caller_id: None,
        iso_country_code: Some("SE"),
    },
    RecordRow {
        case: "a send naming no origination number",
        destination: "+14255550182",
        origination: None,
        caller_id: None,
        iso_country_code: Some("US"),
    },
    RecordRow {
        case: "a destination number whose digits name no country",
        destination: "+99912345678",
        origination: Some("+12065550100"),
        caller_id: None,
        iso_country_code: None,
    },
    RecordRow {
        case: "a send naming a caller id of another number than the one it calls from",
        destination: "+14255550182",
        origination: Some("+12065550100"),
        caller_id: Some("+12065550111"),
        iso_country_code: Some("US"),
    },
    RecordRow {
        case: "a send whose caller id is the number it calls from",
        destination: "+447700900123",
        origination: Some("+12065550100"),
        caller_id: Some("+12065550100"),
        iso_country_code: Some("GB"),
    },
    RecordRow {
        case: "a send naming a caller id of another country than either other number",
        destination: "+14255550182",
        origination: Some("+12065550100"),
        caller_id: Some("+447700900123"),
        iso_country_code: Some("US"),
    },
    RecordRow {
        // `CallerId` targets `String`, which this service refuses no value of, so a caller id
        // written in any form reaches the record exactly as the send named it.
        case: "a send naming a caller id written without its leading +",
        destination: "+14255550182",
        origination: None,
        caller_id: Some("46790645100"),
        iso_country_code: Some("US"),
    },
    RecordRow {
        case: "a send naming a caller id and no origination number",
        destination: "46790645100",
        origination: None,
        caller_id: Some("+12065550111"),
        iso_country_code: Some("SE"),
    },
];

/// RULE: every record is the send's own values — the `MessageId`, EVERY number it named and
/// the country its destination number belongs to — under the event's own envelope, and a
/// member the send has no value for is left out rather than written as null.
#[test]
fn a_record_reports_the_send_it_is_about() {
    for row in RECORD_ROWS {
        let message = sent(
            "0123456789abcdef0123456789abcdef",
            row.destination,
            row.origination,
            row.caller_id,
        );
        for event in voice_events::call_events(&message) {
            let record: Value = serde_json::from_str(&event.record()).unwrap_or_else(|error| {
                panic!("case {:?}: every record is JSON, got {error}", row.case)
            });
            let mut expected = json!({
                "eventType": event.event_type,
                "eventVersion": "1.0",
                "eventTimestamp": SENT_AT_MILLIS,
                "isFinal": event.event_type == "COMPLETED_CALL",
                "messageId": "0123456789abcdef0123456789abcdef",
                "destinationPhoneNumber": row.destination,
                "awsAccountId": engine::emulator_account_id(),
            });
            if let Some(origination) = row.origination {
                expected["originationPhoneNumber"] = json!(origination);
            }
            if let Some(caller_id) = row.caller_id {
                expected["callerId"] = json!(caller_id);
            }
            if let Some(iso_country_code) = row.iso_country_code {
                expected["isoCountryCode"] = json!(iso_country_code);
            }
            assert_eq!(
                record, expected,
                "case {:?} ({}): expected the record {expected}, got {record}",
                row.case, event.event_type
            );
        }
    }
}

/// One stream-name case: the Region a send was signed for — which is the Region the
/// configuration set it names belongs to — with the set and the destination that wrote the
/// records.
struct StreamRow {
    case: &'static str,
    /// The credential-scope Region, which this store keeps exactly as signed
    /// (`state::request_region`), so a value outside the Region grammar reaches the stream
    /// name too.
    signed_for: &'static str,
    set: &'static str,
    destination: &'static str,
    /// The Region the stream names: the signed one where it is a Region LABEL — non-empty, at
    /// most `service_common::arn::MAX_REGION_LENGTH` characters, only `[a-z0-9-]` — and this
    /// service's own default Region where it is not, which is the Region the publication is
    /// addressed in for such a value.
    expected_region: &'static str,
}

/// The stream-name rows: the same set and destination names across several Regions, the Region
/// written as a label, as the service's default, in each character class an endpoint grammar
/// excludes, and past the published label length bound.
const STREAM_ROWS: &[StreamRow] = &[
    StreamRow {
        case: "a set of the Region its sends are signed for",
        signed_for: REGION,
        set: "voice-events",
        destination: "to-sns",
        expected_region: REGION,
    },
    StreamRow {
        case: "a set of ANOTHER Region under the same two names",
        signed_for: "eu-west-1",
        set: "voice-events",
        destination: "to-sns",
        expected_region: "eu-west-1",
    },
    StreamRow {
        case: "a third Region holding the same two names",
        signed_for: "ap-southeast-2",
        set: "voice-events",
        destination: "to-sns",
        expected_region: "ap-southeast-2",
    },
    StreamRow {
        case: "names carrying every delimiter either one admits",
        signed_for: "eu-west-1",
        set: "voice.events_2026-config",
        destination: "a destination named with a space",
        expected_region: "eu-west-1",
    },
    StreamRow {
        case: "a signing Region that would truncate an authority",
        signed_for: "a:b",
        set: "voice-events",
        destination: "to-logs",
        expected_region: DEFAULT_REGION,
    },
    StreamRow {
        case: "a signing Region that would re-point a path",
        signed_for: "us-east-1/../sms",
        set: "voice-events",
        destination: "to-logs",
        expected_region: DEFAULT_REGION,
    },
    StreamRow {
        case: "a signing Region in upper case",
        signed_for: "US-EAST-1",
        set: "voice-events",
        destination: "to-logs",
        expected_region: DEFAULT_REGION,
    },
    StreamRow {
        case: "a signing Region past the label length bound",
        signed_for: "aaaaaaaaaaaaaaaaaaaaa",
        set: "voice-events",
        destination: "to-logs",
        expected_region: DEFAULT_REGION,
    },
];

/// RULE: a destination's records are kept apart per DESTINATION, which in this store is the
/// region its configuration set lives in, that set's name and its own name together — a
/// `ConfigurationSetName` is the identity of a set only within one region — so no two
/// destinations pointed at ONE log group run their records together.
#[test]
fn each_destinations_records_name_the_destination_that_wrote_them() {
    let mut streams: Vec<String> = Vec::new();
    for row in STREAM_ROWS {
        let stream = voice_events::log_stream(row.signed_for, row.set, row.destination);
        assert_eq!(
            stream,
            format!("{}/{}/{}", row.expected_region, row.set, row.destination),
            "case {:?}: expected the stream to name the region, the set and the destination, \
             got {stream:?}",
            row.case
        );
        // A stream name travels as a `logStreamName`, which CloudWatch Logs bounds at
        // `^[^:*]*$` — so no region reaches it unread.
        assert!(
            !stream.contains(':') && !stream.contains('*'),
            "case {:?}: a stream name carries neither ':' nor '*', got {stream:?}",
            row.case
        );
        streams.push(stream);
    }

    // The rows that differ ONLY in the region each name a different stream: that is the
    // separation the rule is about, and the one a name of the set and the destination alone
    // could not make.
    for (index, row) in STREAM_ROWS.iter().enumerate() {
        for (other_index, other) in STREAM_ROWS.iter().enumerate() {
            if index == other_index {
                continue;
            }
            let same_destination = row.set == other.set && row.destination == other.destination;
            let same_region = row.expected_region == other.expected_region;
            if same_destination && !same_region {
                assert_ne!(
                    streams[index], streams[other_index],
                    "case {:?} against {:?}: two destinations of one name in different regions \
                     are different destinations, so their records go in different streams",
                    row.case, other.case
                );
            }
        }
    }
}

/// RULE: a region a stream name reports is the one the publication is addressed in, so a
/// signing region the label grammar admits is reported exactly as signed and one it does not is
/// reported as this service's own default region.
#[test]
fn a_streams_region_is_the_one_the_publication_is_addressed_in() {
    for row in STREAM_ROWS {
        let expected = service_common::arn::region_label(row.signed_for).unwrap_or(DEFAULT_REGION);
        assert_eq!(
            row.expected_region, expected,
            "case {:?}: the row states the region the label grammar reads, got {expected:?}",
            row.case
        );
        // The bound itself, as `service_common::arn` publishes it: a label of exactly the
        // longest admitted length is a region, one character more is not.
        let longest = "a".repeat(service_common::arn::MAX_REGION_LENGTH);
        let past = format!("{longest}a");
        let stream = voice_events::log_stream(&longest, row.set, row.destination);
        assert!(
            stream.starts_with(&format!("{longest}/")),
            "case {:?}: a region of the longest admitted length names the stream, got {stream:?}",
            row.case
        );
        let stream = voice_events::log_stream(&past, row.set, row.destination);
        assert!(
            stream.starts_with(&format!("{DEFAULT_REGION}/")),
            "case {:?}: a region past the length bound names no region, so the stream names the \
             default one, got {stream:?}",
            row.case
        );
    }
}

/// The set every destination-name row below belongs to, so a row differs from the others in the
/// DESTINATION name alone.
const NAMED_DESTINATIONS_SET: &str = "voice-events";

/// One destination-name case: the `EventDestinationName` a create stored — any `NonEmptyString`,
/// kept exactly as sent — and the last part of the stream name its records are written into.
struct DestinationNameRow {
    case: &'static str,
    destination: &'static str,
    /// What the destination's name is written as inside a `LogStreamName`: the two characters
    /// CloudWatch Logs excludes (`^[^:*]*$`), the character they are written with and a byte
    /// outside ASCII, each as `%` and the hexadecimal digits of that byte; everything else
    /// exactly as the name has it.
    expected_part: &'static str,
}

/// The destination-name rows: names spanning the character classes a `NonEmptyString` admits —
/// none of the excluded characters, each of them, both together, several times, at either end,
/// the escape character itself, and characters the shape admits that a stream name keeps as they
/// are.
const DESTINATION_NAME_ROWS: &[DestinationNameRow] = &[
    DestinationNameRow {
        case: "a name of word characters with delimiters",
        destination: "to-logs",
        expected_part: "to-logs",
    },
    DestinationNameRow {
        case: "a name carrying the colon CloudWatch Logs addresses with",
        destination: "voice:events",
        expected_part: "voice%3Aevents",
    },
    DestinationNameRow {
        case: "a name carrying the wildcard CloudWatch Logs matches with",
        destination: "to-*",
        expected_part: "to-%2A",
    },
    DestinationNameRow {
        case: "a name carrying both, at either end and inside",
        destination: "*:voice:*",
        expected_part: "%2A%3Avoice%3A%2A",
    },
    DestinationNameRow {
        case: "a name that is one excluded character alone",
        destination: ":",
        expected_part: "%3A",
    },
    DestinationNameRow {
        case: "a name carrying the escape character itself",
        destination: "to%3Aevents",
        expected_part: "to%253Aevents",
    },
    DestinationNameRow {
        case: "a name of characters the stream name keeps as they are",
        destination: "a destination named with a space/a.dot_2026",
        expected_part: "a destination named with a space/a.dot_2026",
    },
    DestinationNameRow {
        case: "a name outside ASCII",
        destination: "vöice-events",
        expected_part: "v%C3%B6ice-events",
    },
];

/// RULE: the stream a destination's records are written into is named with values CloudWatch
/// Logs can hold a stream under — a `LogStreamName` is `^[^:*]*$` and at most
/// `service_common::cloudwatch_logs::MAX_LOG_GROUP_NAME_CHARS` characters — for EVERY name the
/// create admits, and two destinations of different names still name two streams.
#[test]
fn a_destinations_stream_is_named_with_a_value_cloudwatch_logs_can_hold() {
    let mut streams: Vec<String> = Vec::new();
    for row in DESTINATION_NAME_ROWS {
        let stream = voice_events::log_stream(REGION, NAMED_DESTINATIONS_SET, row.destination);
        assert_eq!(
            stream,
            format!("{REGION}/{NAMED_DESTINATIONS_SET}/{}", row.expected_part),
            "case {:?}: expected the stream to name the region, the set and the destination \
             written as a stream name admits it, got {stream:?}",
            row.case
        );
        assert_stream_name_admitted(row.case, &stream);
        streams.push(stream);
    }

    // Different destinations keep their records apart, which a name a destination's own cannot
    // be read into would not.
    for (index, row) in DESTINATION_NAME_ROWS.iter().enumerate() {
        for (other_index, other) in DESTINATION_NAME_ROWS.iter().enumerate() {
            if index == other_index {
                continue;
            }
            assert_ne!(
                streams[index], streams[other_index],
                "case {:?} against {:?}: two destinations of different names are different \
                 destinations, so their records go in different streams",
                row.case, other.case
            );
        }
    }
}

/// RULE: the same bound holds however LONG the names are — neither name shape carries a
/// `@length` — so a composed name past the stream-name bound is still a name CloudWatch Logs
/// holds a stream under, and two such destinations still name two streams.
#[test]
fn a_stream_name_is_held_to_the_length_cloudwatch_logs_has_room_for() {
    let case = "names past the stream-name length bound";
    let bound = service_common::cloudwatch_logs::MAX_LOG_GROUP_NAME_CHARS;
    // What the region and the set already spend of the bound, read off the composition itself.
    let joined = voice_events::log_stream(REGION, NAMED_DESTINATIONS_SET, "")
        .chars()
        .count();

    // The bound itself: a name composing exactly the longest admitted stream name is kept whole,
    // one character more is shortened to the bound.
    let longest = "d".repeat(bound - joined);
    let stream = voice_events::log_stream(REGION, NAMED_DESTINATIONS_SET, &longest);
    assert_eq!(
        stream,
        format!("{REGION}/{NAMED_DESTINATIONS_SET}/{longest}"),
        "case {case:?}: a name composing exactly the longest admitted stream name is the stream \
         name, got {} characters",
        stream.chars().count()
    );
    assert_stream_name_admitted(case, &stream);

    for past in [1_usize, 2, 64, 4_096] {
        let name = "d".repeat(bound - joined + past);
        let stream = voice_events::log_stream(REGION, NAMED_DESTINATIONS_SET, &name);
        assert_eq!(
            stream.chars().count(),
            bound,
            "case {case:?} ({past} past the bound): a stream name is held to the bound, got \
             {stream:?}"
        );
        assert_stream_name_admitted(case, &stream);
    }

    // Two long names that agree up to the cut are still two destinations: the shortened name
    // identifies the whole name it was composed from.
    let head = "d".repeat(bound);
    let first = voice_events::log_stream(REGION, NAMED_DESTINATIONS_SET, &format!("{head}-first"));
    let second = voice_events::log_stream(REGION, NAMED_DESTINATIONS_SET, &format!("{head}-second"));
    assert_ne!(
        first, second,
        "case {case:?}: two destinations whose long names agree up to the cut still name two \
         streams"
    );
    // An excluded character past the cut is still no part of the name CloudWatch Logs is asked
    // for.
    let excluded =
        voice_events::log_stream(REGION, NAMED_DESTINATIONS_SET, &format!("{head}:voice*"));
    assert_stream_name_admitted(case, &excluded);
}

/// Assert `stream` is a value CloudWatch Logs holds a stream under: `LogStreamName` is
/// `@length` 1..512 and `@pattern ^[^:*]*$`
/// (`smithy_query(query="shape",shape="LogStreamName",model_path="services/service-com-amazonaws-cloudwatchlogs-logs-20140328/smithy-model/com-amazonaws-cloudwatchlogs-logs-20140328.json")`),
/// which this service's own CloudWatch Logs applies to the stream a publication creates — so a
/// composed name outside it loses every record of that destination.
fn assert_stream_name_admitted(case: &str, stream: &str) {
    let characters = stream.chars().count();
    assert!(
        (service_common::cloudwatch_logs::MIN_LOG_GROUP_NAME_CHARS
            ..=service_common::cloudwatch_logs::MAX_LOG_GROUP_NAME_CHARS)
            .contains(&characters),
        "case {case:?}: a stream name is 1..=512 characters, got {characters} in {stream:?}"
    );
    assert!(
        !stream.contains(':') && !stream.contains('*'),
        "case {case:?}: a stream name carries neither ':' nor '*', got {stream:?}"
    );
}

/// The emulator for the wire half of this suite: only this service, over the one shared engine
/// the suite also grants the entitlement on.
struct Harness {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The emulator verifies signatures itself; a service never checks them.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        engine
            .state::<ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState>()
            .lock()
            .legacy_surface_entitled = true;
        Self { router, engine }
    }

    /// One request of this API, as `(status, parsed body)`.
    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let payload = body.map_or_else(bytes::Bytes::new, |value| {
            bytes::Bytes::from(value.to_string())
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://sms-voice.{REGION}.amazonaws.com{path}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/sms-voice/aws4_request, \
                     SignedHeaders=host, Signature=00"
                ),
            )
            .header("content-type", "application/json")
            .body(payload)
            .expect("the test request must build");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let raw = response.into_body();
        let parsed = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One request that must be served.
    async fn ok(&self, case: &str, method: &str, path: &str, body: Option<Value>) -> Value {
        let (status, parsed) = self.call(method, path, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from {method} {path}, got {status} with {parsed}"
        );
        parsed
    }

    /// The `MessageId` values this store recorded, oldest first.
    fn recorded_message_ids(&self) -> Vec<String> {
        self.recorded_sends()
            .iter()
            .map(|message| message.message_id.clone())
            .collect()
    }

    /// The sends this store recorded, oldest first.
    fn recorded_sends(&self) -> Vec<SentVoiceMessage> {
        self.engine
            .state::<ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState>()
            .lock()
            .sent_messages
            .clone()
    }
}

/// RULE: the publication is best effort — a destination pointed at a topic, a delivery stream
/// or a log group nothing in this emulator holds takes nothing, and the send is answered with
/// its own `MessageId` and recorded all the same.
#[tokio::test]
async fn a_send_is_answered_whatever_its_event_destinations_do_with_the_events() {
    let harness = Harness::new();
    let case = "a set whose destinations name resources nothing holds";
    let account = engine::emulator_account_id();
    harness
        .ok(
            case,
            "POST",
            "/v1/sms-voice/configuration-sets",
            Some(json!({ "ConfigurationSetName": "voice-events" })),
        )
        .await;
    for (name, definition) in [
        (
            "to-sns",
            json!({
                "Enabled": true,
                "MatchingEventTypes": ["INITIATED_CALL", "COMPLETED_CALL"],
                "SnsDestination": {
                    "TopicArn": format!("arn:aws:sns:{REGION}:{account}:voice-events"),
                },
            }),
        ),
        (
            "to-firehose",
            json!({
                "Enabled": true,
                "MatchingEventTypes": ["ANSWERED"],
                "KinesisFirehoseDestination": {
                    "DeliveryStreamArn": format!(
                        "arn:aws:firehose:{REGION}:{account}:deliverystream/voice-events"
                    ),
                    "IamRoleArn": format!("arn:aws:iam::{account}:role/voice-events"),
                },
            }),
        ),
        (
            "to-logs",
            json!({
                "Enabled": true,
                "MatchingEventTypes": ["RINGING"],
                "CloudWatchLogsDestination": {
                    "IamRoleArn": format!("arn:aws:iam::{account}:role/voice-events"),
                    "LogGroupArn": format!(
                        "arn:aws:logs:{REGION}:{account}:log-group:/aws/voice-events"
                    ),
                },
            }),
        ),
        (
            "named-nothing",
            json!({
                "Enabled": true,
                "MatchingEventTypes": ["COMPLETED_CALL"],
                "SnsDestination": {},
                "KinesisFirehoseDestination": {},
                "CloudWatchLogsDestination": {},
            }),
        ),
    ] {
        harness
            .ok(
                case,
                "POST",
                "/v1/sms-voice/configuration-sets/voice-events/event-destinations",
                Some(json!({ "EventDestinationName": name, "EventDestination": definition })),
            )
            .await;
    }

    let mut minted: Vec<String> = Vec::new();
    for destination_phone_number in ["+14255550182", "+447700900123", "46790645100"] {
        let answered = harness
            .ok(
                case,
                "POST",
                "/v1/sms-voice/voice/message",
                Some(json!({
                    "ConfigurationSetName": "voice-events",
                    "DestinationPhoneNumber": destination_phone_number,
                    "OriginationPhoneNumber": "+12065550100",
                    "Content": { "PlainTextMessage": { "Text": "a call" } },
                })),
            )
            .await;
        let message_id = answered["MessageId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: the send answers a MessageId, got {answered}")
            })
            .to_string();
        assert!(
            !minted.contains(&message_id),
            "case {case:?}: every send mints its own MessageId, got {message_id:?} twice in \
             {minted:?}"
        );
        minted.push(message_id);
    }

    assert_eq!(
        harness.recorded_message_ids(),
        minted,
        "case {case:?}: every accepted send is recorded, in order"
    );
}

/// RULE: a send that names no configuration set, or one this region holds no set under, has no
/// subscription to report on — it is served, and answers its own `MessageId`.
#[tokio::test]
async fn a_send_naming_no_event_destinations_is_served() {
    let harness = Harness::new();
    for (case, request) in [
        (
            "a send naming no configuration set",
            json!({
                "DestinationPhoneNumber": "+14255550182",
                "Content": { "PlainTextMessage": { "Text": "a call" } },
            }),
        ),
        (
            "a send naming a configuration set this region holds none under",
            json!({
                "ConfigurationSetName": "no-such-set",
                "DestinationPhoneNumber": "+14255550182",
                "Content": { "SSMLMessage": { "Text": "<speak>a call</speak>" } },
            }),
        ),
    ] {
        let answered = harness
            .ok(case, "POST", "/v1/sms-voice/voice/message", Some(request))
            .await;
        assert!(
            answered["MessageId"]
                .as_str()
                .is_some_and(|id| !id.is_empty()),
            "case {case:?}: the send answers a MessageId, got {answered}"
        );
    }
}

/// What one wire send names of its three numbers, and what its records therefore report.
struct WireNumbersRow {
    case: &'static str,
    caller_id: Option<&'static str>,
    origination: Option<&'static str>,
    destination: &'static str,
}

/// The sends driven over the wire below: every combination of the two optional numbers a send
/// may name, the caller id both equal to and different from the origination number.
const WIRE_NUMBERS_ROWS: &[WireNumbersRow] = &[
    WireNumbersRow {
        case: "a send naming all three numbers, the caller id its own",
        caller_id: Some("+12065550111"),
        origination: Some("+12065550199"),
        destination: "+12065550100",
    },
    WireNumbersRow {
        case: "a send whose caller id is the number it calls from",
        caller_id: Some("+12065550199"),
        origination: Some("+12065550199"),
        destination: "+447700900123",
    },
    WireNumbersRow {
        case: "a send naming a caller id and no origination number",
        caller_id: Some("46790645100"),
        origination: None,
        destination: "+12065550100",
    },
    WireNumbersRow {
        case: "a send naming no caller id",
        caller_id: None,
        origination: Some("+12065550199"),
        destination: "+12065550100",
    },
    WireNumbersRow {
        case: "a send naming neither optional number",
        caller_id: None,
        origination: None,
        destination: "+12065550100",
    },
];

/// RULE over the wire: every number a request to this API names reaches the records the
/// accepted send publishes, each under its own member, and a number the request did not name
/// is a member the record leaves out.
#[tokio::test]
async fn every_number_an_accepted_send_names_reaches_its_records() {
    let harness = Harness::new();
    harness
        .ok(
            "the set the sends below name",
            "POST",
            "/v1/sms-voice/configuration-sets",
            Some(json!({ "ConfigurationSetName": "voice-events" })),
        )
        .await;

    for (position, row) in WIRE_NUMBERS_ROWS.iter().enumerate() {
        let mut request = json!({
            "ConfigurationSetName": "voice-events",
            "DestinationPhoneNumber": row.destination,
            "Content": { "PlainTextMessage": { "Text": "a call" } },
        });
        if let Some(caller_id) = row.caller_id {
            request["CallerId"] = json!(caller_id);
        }
        if let Some(origination) = row.origination {
            request["OriginationPhoneNumber"] = json!(origination);
        }
        let answered = harness
            .ok(
                row.case,
                "POST",
                "/v1/sms-voice/voice/message",
                Some(request),
            )
            .await;
        let message_id = answered["MessageId"].as_str().unwrap_or_else(|| {
            panic!("case {:?}: the send answers a MessageId, got {answered}", row.case)
        });

        let recorded = harness.recorded_sends();
        let message = recorded.get(position).unwrap_or_else(|| {
            panic!(
                "case {:?}: the accepted send is recorded, got {} records",
                row.case,
                recorded.len()
            )
        });
        assert_eq!(
            message.message_id, message_id,
            "case {:?}: the record is the send just answered, got {:?}",
            row.case, message.message_id
        );

        let events = voice_events::call_events(message);
        assert!(
            !events.is_empty(),
            "case {:?}: an accepted call produces events, got none",
            row.case
        );
        for event in events {
            let record: Value = serde_json::from_str(&event.record()).unwrap_or_else(|error| {
                panic!("case {:?}: every record is JSON, got {error}", row.case)
            });
            for (member, named) in [
                ("callerId", row.caller_id),
                ("originationPhoneNumber", row.origination),
                ("destinationPhoneNumber", Some(row.destination)),
            ] {
                let reported = record.get(member);
                match named {
                    Some(number) => assert_eq!(
                        reported,
                        Some(&json!(number)),
                        "case {:?} ({}): expected {member} {number:?}, got {record}",
                        row.case,
                        event.event_type
                    ),
                    None => assert_eq!(
                        reported, None,
                        "case {:?} ({}): the request named no {member}, so the record claims \
                         none, got {record}",
                        row.case, event.event_type
                    ),
                }
            }
        }
    }
}
