Issue-Severity: MEDIUM
Issue-Gap-Class: event-propagation
Issue-Finder-Service: com.amazonaws.pinpointsmsvoice#PinpointSMSVoice
Issue-Commit: c8a9e8f5a6221f4897b953592f85b96acd380fda

# Voice-event log stream omits the region, so two same-named sets' destinations pointed at one log group run their records together

_Filed: 2026-12-12T22:57:30Z_
_Operation: SendVoiceMessage | Class: event-propagation_

> _Note: this issue was identified against the code base at commit `c8a9e8f5a6221f4897b953592f85b96acd380fda`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`voice_events::log_stream` composes the CloudWatch Logs stream a destination's voice-event records go into from the configuration-set name and the event-destination name only. Its own doc argues this keeps records apart because a `ConfigurationSetName` cannot carry the `/` it joins with — but a configuration-set name is NOT unique in this crate's own store: `state.rs` partitions sets per region and states explicitly that a name is the identity of a set only together with a region. Two DIFFERENT event destinations — one in region A's set `cs` named `d`, one in region B's set `cs` named `d` — that carry the same log-group ARN therefore write into the SAME stream `cs/d`.

The published record document carries no field naming the configuration set or the region (`eventType`, `eventVersion`, `eventTimestamp`, `isFinal`, `messageId`, `destinationPhoneNumber`, `originationPhoneNumber`, `isoCountryCode`, `awsAccountId` — `VoiceEvent::record`, voice_events.rs:130-155), so once interleaved the records of the two distinct destinations cannot be told apart by any consumer. That is exactly the outcome the `log_stream` doc claims cannot happen, and it contradicts the region-identity rule the state module states for every other region-scoped record (the send log carries `SentVoiceMessage::region` for precisely this reason).

## Evidence

Both sides are in this crate.

The claim and the code, services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/state/voice_events.rs:244-253:
```
/// The log stream one destination's records go in: the destination that wrote them, within the
/// configuration set that holds it.
///
/// A `ConfigurationSetName` is word characters with delimiters
/// (`ops::types::member_form::is_word_characters_with_delimiters`), so it cannot carry the `/`
/// this joins with and two destinations pointed at ONE log group keep their records apart.
#[must_use]
pub fn log_stream(configuration_set_name: &str, event_destination_name: &str) -> String {
    format!("{configuration_set_name}/{event_destination_name}")
}
```

The rule it breaks, services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/state.rs:21-24:
```
//! A record of something a request DID therefore has to say which region it did it in: a
//! `ConfigurationSetName` is the identity of a set only together with a region, so the send
//! log's records each carry the region their request was signed for
//! ([`SentVoiceMessage::region`]) ...
```
and state.rs:198-201: "This region's configuration sets, keyed by `ConfigurationSetName` — the name is unique within an account and region, so the region partition plus this key is the identity of a set."

The call site that passes no region, src/state/voice_events.rs:510-519 (`published_to_log_group`):
```
let log_region = endpoint_region(log_group_arn, LOGS_VENDOR, region);
let stream = log_stream(configuration_set_name, &destination.name);
let written = ::service_common::cloudwatch_logs::delivered_into_held_group(
    ctx, log_region, log_group, &stream, records,
)
```
`region` is in scope here (it is the signed region used for the endpoint fallback) yet reaches the stream name nowhere.

Cross-region uniqueness IS enforced on the sets themselves, src/ops/create_configuration_set.rs:210-220: "A configuration set name is unique within an account and region, so a second create of the same name IN THAT REGION is a conflict ... while the same name in another region names another set and is created there."

Test coverage: the only test of this helper is scoped to one set and never crosses regions — tests/all/voice_event_publication.rs:325-339, "RULE: a destination's records are kept apart per destination **within its configuration set**, so two destinations of one set pointed at ONE log group do not run their records together", asserting `log_stream(set, destination_name) == format!("{set}/{destination_name}")`. The region-crossing case the region-scope suite exercises for every other path (tests/all/configuration_set_region_scope.rs:326 "RULE: a configuration set name is unique within an account AND REGION, so the same name ...", :537 "RULE: an event destination belongs to the set that owns it, which belongs to one region") is not exercised against the stream name at all.

## Steps to Reproduce

1. Grant the legacy-surface entitlement on the store (as every behavioural suite does: `engine.state::<ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState>().lock().legacy_surface_entitled = true`).
2. Signed for us-east-1: POST /v1/sms-voice/configuration-sets with {"ConfigurationSetName":"cs"}.
3. Signed for us-east-1: POST /v1/sms-voice/configuration-sets/cs/event-destinations with EventDestinationName "d", Enabled true, MatchingEventTypes ["INITIATED_CALL","RINGING","ANSWERED","COMPLETED_CALL"] and CloudWatchLogsDestination.LogGroupArn = arn:aws:logs:us-east-1:<emulator-account>:log-group:/voice.
4. Signed for eu-west-1: POST /v1/sms-voice/configuration-sets with {"ConfigurationSetName":"cs"} — a DIFFERENT set, per the region-partition rule.
5. Signed for eu-west-1: create event destination "d" on that set with the SAME LogGroupArn.
6. Signed for us-east-1: POST /v1/sms-voice/voice/message naming ConfigurationSetName "cs" with a PlainTextMessage body and a DestinationPhoneNumber.
7. Signed for eu-west-1: POST /v1/sms-voice/voice/message naming ConfigurationSetName "cs" the same way.
8. Read the log group /voice in us-east-1 (both publications resolve the endpoint region from the ARN, so both land there): both sends' records sit in the single stream "cs/d", and no field of either record names the configuration set or the region that produced it — the two distinct destinations' records are not kept apart.
