Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 2a3905b5b8c2c77052845a40bd4284e909a3ab15

# A send to an ELASTIC channel stores the message on the channel itself and advances its LastMessageTimestamp, contradicting the crate's own elastic-channel rule

_Filed: 2026-12-16T15:51:44Z_
_Operation: SendChannelMessage | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `2a3905b5b8c2c77052845a40bd4284e909a3ab15`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states, as the ground for a refusal it implements and tests, that an elastic channel's messages belong to its SUB-CHANNELS and that such a channel therefore has no last-message instant at all. `SendChannelMessage` breaks that rule: `sub_channel_admission(None)` returns `Ok` for every channel, elastic or not, so a send that carries no `SubChannelId` is admitted on an elastic channel and the handler then appends the message to `channel.messages` and sets `channel.last_message_millis = Some(now)` — the very instant the crate says an elastic channel does not have.

The result is a store that disagrees with itself: `DescribeChannel` / `ListChannels` report a `LastMessageTimestamp` for an elastic channel whose `PutChannelExpirationSettings` is simultaneously refused `LAST_MESSAGE_TIMESTAMP` on the grounds that no such instant exists; and `ListChannelMessages` on that elastic channel pages channel-level messages that, by the crate's own account, should be sub-channel messages. Every other request addressed to an elastic channel's sub-channels is honestly answered 501 (`crate::state::sub_channels_unserved`), so this path is the one that silently invents channel-level message state instead.

The check the path skips already exists in the crate: `ChannelRecord::is_elastic()` (state.rs:1642), used by `PutChannelExpirationSettings`, `ListSubChannels`, `GetChannelMembershipPreferences` and `PutChannelMembershipPreferences`.

## Evidence

The crate's own rule — services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:2459-2462:
```
/// An elastic channel's messages belong to its sub-channels rather than to the channel
/// itself, so there is no last-message instant such a channel could be expired on: of the
/// two values the modelled `ExpirationCriterion` carries, only `CREATED_TIMESTAMP` is
/// served for an elastic channel
```
and restated as the RULE of the test that pins it — tests/all/channel_resource_refusals.rs:2237-2239:
```
/// RULE: a channel created with an `ElasticChannelConfiguration` keeps its messages in its
/// sub-channels, so it has no last-message instant to expire on: expiration settings whose
/// `ExpirationCriterion` is `LAST_MESSAGE_TIMESTAMP` are refused for such a channel
```
(enforced at src/state.rs:2481-2491, `expiration_settings_refusal`).

The code that breaks it — src/ops/send_channel_message.rs:361-363, which admits the send on an elastic channel because no `SubChannelId` was supplied:
```
        if let Err(refusal) = channel.sub_channel_admission(input.sub_channel_id.as_deref()) {
            return Err(sub_channel_refused(refusal, Self::NAME));
        }
```
with src/state.rs:1661-1666:
```
        match (sub_channel_id, self.is_elastic()) {
            // The request addresses the channel itself, which every channel is.
            (None, _) => Ok(()),
            (Some(_), false) => Err(SubChannelRefusal::NonElasticChannel),
            (Some(_), true) => Err(SubChannelRefusal::SubChannelsUnserved),
        }
```
and then src/ops/send_channel_message.rs:431-436, which writes the instant the crate says does not exist:
```
        if message.persistence == "PERSISTENT" {
            channel.last_message_millis = Some(now);
            // `append_message` is what keeps the channel's messages and its per-channel
            // idempotency records inside their caps, evicting oldest-first.
            channel.append_message(message, input.client_request_token, request);
        }
```
`last_message_millis` is what `DescribeChannel` and `ListChannels` report (src/state.rs:1607 `last_message_timestamp: self.last_message_millis.map(date_time)`, and 1623 in `to_summary`).

Test coverage: no test sends a message to an elastic channel — the elastic suites (tests/all/sub_channels.rs, tests/all/sub_channel_refusals.rs, tests/all/elastic_membership_preferences.rs, tests/all/channel_resource_refusals.rs:2250 `last_message_expiration_is_refused_for_an_elastic_channel`) exercise memberships, sub-channel listings, preferences and expiry only, so nothing pins the behaviour described here.

## Steps to Reproduce

1. CreateChannel with an ElasticChannelConfiguration (e.g. MaximumSubChannels 2, TargetMembershipsPerSubChannel 2, MinimumMembershipPercentage 40).
2. PutChannelExpirationSettings on that channel with ExpirationCriterion LAST_MESSAGE_TIMESTAMP — observe HTTP 400 BadRequestException "Elastic channels do not support expiration settings based on LastMessageTimestamp." (the service asserting the channel has no last-message instant).
3. SendChannelMessage to the SAME channel with Content "x", Type STANDARD, Persistence PERSISTENT and NO SubChannelId.
4. Observed: HTTP 201 and the message is stored on the channel record.
5. DescribeChannel: the response now carries Channel.LastMessageTimestamp for the elastic channel whose last-message instant step 2 refused as non-existent.
6. ListChannelMessages on the elastic channel with no SubChannelId: the channel-level message is paged back, although the crate states an elastic channel's messages belong to its sub-channels and refuses every sub-channel-addressed request with 501.
