Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.pinpointsmsvoice#PinpointSMSVoice
Issue-Commit: b953ce5252a0f6da7b65e6d03b5f385a072c5ed1

# A voice event's CloudWatch Logs stream name interpolates an EventDestinationName the crate admits ':' and '*' in, so every record of such a destination is dropped

_Filed: 2026-12-19T22:54:04Z_
_Operation: SendVoiceMessage | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `b953ce5252a0f6da7b65e6d03b5f385a072c5ed1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::voice_events::log_stream` composes the CloudWatch Logs stream name a publication writes into by interpolating the raw `EventDestinationName`. The crate states — in its own doc and asserts in its own test — that such a name is a `LogStreamName`, which CloudWatch Logs bounds at `^[^:*]*$`, and it holds the REGION part of that name to a `[a-z0-9-]` label for exactly that reason. The DESTINATION part is not held to anything: `CreateConfigurationSetEventDestination` admits any value its shape's form (`NonEmptyString` = `!value.trim().is_empty()`) accepts and stores it "EXACTLY as sent", so a destination legitimately named `voice:events` or `to-*` composes a stream name carrying `:` or `*`.

The consequence is a silent loss: `service_common::cloudwatch_logs::write_events` calls `create_log_stream` with that name, the refusal is caught, `false` is returned, and every CloudWatch Logs record of that destination is dropped with nothing but a `tracing::warn!`. The send has already answered 200, and `GetConfigurationSetEventDestinations` still reports the destination as enabled and matching, so nothing a caller can observe says its events went nowhere. A destination of the same name pointed at SNS or Firehose is unaffected, which is what makes this a defect of the stream-name composition rather than of the destination.

## Evidence

The composition, with no bound on the interpolated destination name — `services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/state/voice_events.rs:287-296`:
```
pub fn log_stream(
    region: &str,
    configuration_set_name: &str,
    event_destination_name: &str,
) -> String {
    format!(
        "{}/{configuration_set_name}/{event_destination_name}",
        stream_region(region)
    )
}
```
The bound the crate itself states, and why the REGION part is read first — `src/state/voice_events.rs:305-307`:
```
/// value needs reading at all because this service's store keeps the signing Region exactly as
/// signed ([`crate::state::request_region`]), while a stream name is a `LogStreamName`, which
/// CloudWatch Logs bounds at `^[^:*]*$`.
```
The crate's own test asserts that invariant over the composed name, but only for rows whose destination names happen to carry neither character — `tests/all/voice_event_publication.rs:488-494`:
```
        // A stream name travels as a `logStreamName`, which CloudWatch Logs bounds at
        // `^[^:*]*$` — so no region reaches it unread.
        assert!(
            !stream.contains(':') && !stream.contains('*'),
            "case {:?}: a stream name carries neither ':' nor '*', got {stream:?}",
            row.case
        );
```
(the rows do reach for exotic destination names — `tests/all/voice_event_publication.rs:439`: `destination: "a destination named with a space"` — but never one carrying `:` or `*`.)

The other side: the destination name the create handler admits and stores verbatim — `src/ops/create_configuration_set_event_destination.rs:172-177`:
```
        // values the member's shape admits is `types::member_form`'s to state
        // (`NonEmptyString`, for every member targeting it). The name is stored EXACTLY as
        // sent — trimming is only how blankness is detected, because `Update`/`Delete`
        // resolve the destination by the raw `{EventDestinationName}` path label.
        let named_destination = input
            .event_destination_name
            .filter(|name| super::types::member_form::is_non_empty_string(name));
```
and the form that admits `:`/`*` — `src/ops/types/member_form.rs:55-57`:
```
pub fn is_non_empty_string(value: &str) -> bool {
    !value.trim().is_empty()
}
```
Where the records are lost — `services/common/src/cloudwatch_logs.rs:826-835`: the `create_log_stream` error arm warns "the vended-logs stream could not be created, so these records are not delivered" and `return false`, which `published_to_log_group` only traces (`src/state/voice_events.rs:583-589`).

## Steps to Reproduce

1. Entitle the account (`ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState::legacy_surface_entitled = true`) and `POST /v1/sms-voice/configuration-sets` with `ConfigurationSetName=voice-events`.
2. Create a log group in the emulator's CloudWatch Logs, then `POST /v1/sms-voice/configuration-sets/voice-events/event-destinations` with `EventDestinationName="voice:events"` (admitted: it is a non-blank `NonEmptyString`) and `EventDestination={"Enabled":true,"MatchingEventTypes":["INITIATED_CALL","RINGING","ANSWERED","COMPLETED_CALL"],"CloudWatchLogsDestination":{"LogGroupArn":"<that group's ARN>"}}`.
3. `POST /v1/sms-voice/voice/message` with `ConfigurationSetName=voice-events`, a `DestinationPhoneNumber` and a `Content.PlainTextMessage` — it answers 200 with a `MessageId`.
4. Read the group back with `FilterLogEvents`: no records. `log_stream` produced `us-east-1/voice-events/voice:events`, which CloudWatch Logs refuses for the `^[^:*]*$` bound the crate quotes, so `delivered_into_held_group` answered `false` and the four call events were dropped.
5. Repeat with `EventDestinationName="voice-events"`: the same four records arrive, showing the destination name alone decides whether the publication survives.
