Issue-Severity: MEDIUM
Issue-Gap-Class: event-propagation
Issue-Finder-Service: com.amazonaws.pinpointsmsvoice#PinpointSMSVoice
Issue-Commit: 43c32ac38ea1c0ffd39e2c4c65cd556907c216e2

# CloudWatch Logs publication silently delivers nothing for an event destination whose name carries ':' or '*', which the create handler admits

_Filed: 2026-12-17T08:25:00Z_
_Operation: SendVoiceMessage | Class: event-propagation_

> _Note: this issue was identified against the code base at commit `43c32ac38ea1c0ffd39e2c4c65cd556907c216e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The log stream a voice event's CloudWatch Logs hand-over writes into is assembled from three parts — the signing region, the configuration-set name and the EVENT DESTINATION NAME. The crate states (and asserts) the rule that such a stream name must satisfy CloudWatch Logs' `LogStreamName` bound `^[^:*]*$`, and it holds the REGION part to that bound by reading it as a `[a-z0-9-]` label first (`stream_region`). The destination-name part is NOT held to anything of the kind: `CreateConfigurationSetEventDestination` admits any value its shape (`NonEmptyString`) accepts — `member_form::is_non_empty_string` only requires non-whitespace content — and stores it verbatim as the record key and `EventDestinationRecord::name`.

So a destination created as e.g. `voice:events` (or `all*events`) is accepted and stored, and every subsequent accepted `SendVoiceMessage` on its configuration set builds the stream name `us-east-1/voice-events/voice:events`. CloudWatch Logs' own `logStreamName` is `@pattern ^[^:*]*$` on `CreateLogStream`/`PutLogEvents`, so the delivery is refused at the boundary, `delivered_into_held_group` answers `false`, and the handler only emits a `tracing::warn!`. The result is that, for such a destination, the CloudWatch Logs half of the publication delivers NOTHING for every call event while the SNS and Firehose halves of the SAME stored destination deliver normally — a silent, permanent loss of the records the destination exists to receive, with the send still answered 200.

The same construction also puts no bound on the length of the assembled name while `LogStreamName` is bounded, so a long set/destination name pair loses its records the same way.

## Evidence

The crate states the bound it only partly enforces:

- services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/state/voice_events.rs:306-307 — "The value needs reading at all because this service's store keeps the signing Region exactly as signed (`crate::state::request_region`), while a stream name is a `LogStreamName`, which CloudWatch Logs bounds at `^[^:*]*$`."
- services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/tests/all/voice_event_publication.rs:488-494 — "// A stream name travels as a `logStreamName`, which CloudWatch Logs bounds at `^[^:*]*$` — so no region reaches it unread." followed by `assert!(!stream.contains(':') && !stream.contains('*'), "case {:?}: a stream name carries neither ':' nor '*', got {stream:?}", row.case);` — the assertion is over the WHOLE stream name, but every `STREAM_ROWS` entry varies only the region (voice_event_publication.rs:413-470, destinations are `to-sns`, `to-logs`, "a destination named with a space"), so no row exercises a destination name carrying `:` or `*`.

The code only guards one of the three parts:

- voice_events.rs:292-295 — `format!("{}/{configuration_set_name}/{event_destination_name}", stream_region(region))`
- voice_events.rs:310-312 — `fn stream_region(signed_for: &str) -> &str { ::service_common::arn::region_label(signed_for).unwrap_or(super::DEFAULT_REGION) }`
- voice_events.rs:574 — `let stream = log_stream(region, configuration_set_name, &destination.name);` (the value passed is the stored `EventDestinationRecord::name`)

The name reaching it is caller-chosen and unchecked against that bound:

- src/ops/create_configuration_set_event_destination.rs:175-177 — `let named_destination = input.event_destination_name.filter(|name| super::types::member_form::is_non_empty_string(name));`
- src/ops/create_configuration_set_event_destination.rs:172-174 (comment) — "The name is stored EXACTLY as sent — trimming is only how blankness is detected"
- src/ops/types/member_form.rs:55-57 — `pub fn is_non_empty_string(value: &str) -> bool { !value.trim().is_empty() }` (the shape "admits a value whose content is surrounded by whitespace"; no character class at all)
- Smithy: `CreateConfigurationSetEventDestinationRequest$EventDestinationName` targets `NonEmptyString`, "type": "string" with no `@pattern` and no `@length` (smithy_query closure for CreateConfigurationSetEventDestination).

The downstream refusal is this repo's own CloudWatch Logs emulator: services/service-com-amazonaws-cloudwatchlogs-logs-20140328/src/ops/create_log_stream.rs:64 — "* `logStreamName` (LogStreamName, len 1..512, pattern ^[^:*]*$) **required**" and .../src/ops/put_log_events.rs:131 — same bound; services/common/src/cloudwatch_logs.rs:350-370 passes `log_stream` straight through and returns `false` on failure, which voice_events.rs:583-589 answers with a `tracing::warn!` only.

Test coverage: voice_event_publication.rs `each_destinations_records_name_the_destination_that_wrote_them` (line 477) covers the region component only; no suite creates a destination whose name carries `:` or `*`.

## Steps to Reproduce

1. Stand up the emulator with this service and CloudWatch Logs mounted on one engine, with the account's legacy-surface entitlement granted (as the cross-service delivery suite does).
2. POST /v1/sms-voice/configuration-sets with {"ConfigurationSetName":"voice-events"}.
3. POST /v1/sms-voice/configuration-sets/voice-events/event-destinations with {"EventDestinationName":"voice:events", "EventDestination":{"Enabled":true, "MatchingEventTypes":["INITIATED_CALL","RINGING","ANSWERED","COMPLETED_CALL"], "CloudWatchLogsDestination":{"LogGroupArn":"arn:aws:logs:us-east-1:<account>:log-group:/voice:*"}, "SnsDestination":{"TopicArn":"arn:aws:sns:us-east-1:<account>:voice"}}} — observe HTTP 200 (the name is admitted and stored).
4. POST /v1/sms-voice/voice/message naming that configuration set with a usable DestinationPhoneNumber and one message body — observe HTTP 200 with a MessageId.
5. Read the SNS topic: the four call-event records arrived. Read the CloudWatch Logs group with FilterLogEvents: NO stream and NO records exist, because the stream name `us-east-1/voice-events/voice:events` carries ':' and is outside `LogStreamName`'s `^[^:*]*$`; the only trace is the `tracing::warn!` at voice_events.rs:584.
6. Repeat with EventDestinationName `to-logs`: the same group now receives the records, showing the loss is caused by the assembled stream name alone.
