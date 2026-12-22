Issue-Severity: MEDIUM
Issue-Gap-Class: event-propagation
Issue-Finder-Service: com.amazonaws.pinpointsmsvoice#PinpointSMSVoice
Issue-Commit: a049adc128659dd8c9cd86eaca34f7ab30e802a3

# Voice-event log stream reduces the signing region to a label, so destinations of several store partitions share one stream

_Filed: 2026-12-22T17:33:11Z_
_Operation: SendVoiceMessage | Class: event-propagation_

> _Note: this issue was identified against the code base at commit `a049adc128659dd8c9cd86eaca34f7ab30e802a3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The store partitions configuration sets by the signing region EXACTLY AS SIGNED (`state::request_region` does no normalisation at all), so "US-EAST-1", "a:b", "us-east-1/../sms" and a 21-character region are four DIFFERENT partitions, each able to hold a configuration set of the same name holding an event destination of the same name.

The CloudWatch Logs stream a destination's records are written into is composed by `voice_events::log_stream`, whose first part is `stream_region(region)` — and `stream_region` is `region_label(signed_for).unwrap_or(DEFAULT_REGION)`, a MANY-TO-ONE reduction: every signing region the `[a-z0-9-]` label grammar does not admit collapses to the single value `us-east-1`.

So two (or more) genuinely different destinations — one per partition, same set name, same destination name, pointed at the same log group — are written into ONE log stream and their records run together. That is exactly the failure `log_stream`'s own doc says the region part exists to prevent, and the published record names neither its set nor its region, so no consumer can tell the two destinations' records apart again. This is NOT the earlier "the stream omits the region" gap (the region IS in the name now): the residual defect is that the region is folded through a many-to-one reading while the partition key is the raw value.

The crate solves the same "keep two regions' things apart" problem correctly elsewhere: `list_configuration_sets::cursor_scope` digests the region EXACTLY AS SIGNED, precisely so that one region's cursor can never name a position in another region's listing.

## Evidence

Both repo sides:

1. The invariant the stream name is supposed to hold — services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/state/voice_events.rs:272-279:
   "All THREE name the destination, because that is what identifies one here: this store partitions configuration sets per region and a `ConfigurationSetName` is the identity of a set only together with a region ([`crate::state`]), so two regions can each hold a set of one name, each holding an event destination of one name, and those are two DIFFERENT destinations. A stream named for the set and the destination alone would be the same stream for both of them, so two such destinations pointed at ONE log group would run their records together — and a record names neither its set nor its region, so no consumer could tell them apart again."

2. The code that breaks it — voice_events.rs:305-310 and voice_events.rs:378-380:
   `held_to_stream_name_length(format!("{}/{}/{}", stream_region(region), stream_name_text(configuration_set_name), stream_name_text(event_destination_name)))`
   `fn stream_region(signed_for: &str) -> &str { ::service_common::arn::region_label(signed_for).unwrap_or(super::DEFAULT_REGION) }`
   with services/common/src/arn.rs:338-345: `region_label` answers `None` for any value that is empty, longer than `MAX_REGION_LENGTH`, or carries a byte outside `[a-z0-9-]` — so ALL of those signing regions become the one value `DEFAULT_REGION`.

3. The partition key is the raw value — src/state.rs:366-369:
   `pub fn request_region(parts: &::http::request::Parts) -> String { ::emulator_server::sigv4_credential_scope(&parts.headers).map_or_else(|| DEFAULT_REGION.to_string(), |scope| scope.region) }`
   with src/state.rs:356-359: "its parser ... answers `None` for a header it cannot parse rather than failing" and src/state.rs:370-371: "One partition of configuration sets per region something is stored in".

4. The crate's own correct treatment of the same question — src/ops/list_configuration_sets.rs:399-404 (`cursor_scope`), documented at :385-398: "The region travels DIGESTED ... and not verbatim, because the region is REQUEST TEXT: it is read out of the SigV4 credential scope and used exactly as signed ... a cursor minted for one region would then name a position in ANOTHER region's listing, which is the one thing a scoped cursor must never do."

Test coverage: tests/all/voice_event_publication.rs:444-472 holds FOUR rows whose `signed_for` differ ("a:b", "us-east-1/../sms", "US-EAST-1", "aaaaaaaaaaaaaaaaaaaaa") but which all carry set "voice-events" and destination "to-logs" and all state `expected_region: DEFAULT_REGION` — i.e. the suite's own data shows four partitions composing the one stream name "us-east-1/voice-events/to-logs". The separation assertion at tests/all/voice_event_publication.rs:503-519 cannot catch it, because it compares `row.expected_region == other.expected_region` and skips every pair whose EXPECTED region is equal (`if same_destination && !same_region`), so the collision is exempted rather than pinned.

## Steps to Reproduce

1. Set `legacy_surface_entitled = true` on the store (as every suite does).
2. Signing with credential scope region `US-EAST-1`, call CreateConfigurationSet{ConfigurationSetName:"voice-events"}, then CreateConfigurationSetEventDestination on that set with EventDestinationName "to-logs", EventDestination{Enabled:true, MatchingEventTypes:["COMPLETED_CALL"], CloudWatchLogsDestination:{LogGroupArn:"arn:aws:logs:us-east-1:<emulator-account>:log-group:/aws/voice"}}.
3. Signing with credential scope region `a:b`, repeat both calls with the SAME set name, destination name and log group ARN (a different store partition, a different destination).
4. Call SendVoiceMessage{ConfigurationSetName:"voice-events", DestinationPhoneNumber:"+12065550100", Content:{PlainTextMessage:{Text:"x"}}} once under each credential scope.
5. Read the log group back (FilterLogEvents): both partitions' destinations wrote into the single stream `us-east-1/voice-events/to-logs`, so the two different destinations' records are interleaved in one stream and no record names its set or its region — the outcome voice_events.rs:276-279 states must never happen.
6. Equivalently, in-process: `voice_events::log_stream("US-EAST-1", "voice-events", "to-logs") == voice_events::log_stream("a:b", "voice-events", "to-logs")`.
