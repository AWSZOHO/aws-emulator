Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 39abbcd1be6cd93157b8bb0e4b4a85f765819659

# A channel keeps reporting the LastMessageTimestamp of a message that has left the channel, although the model words it as the last message "visible to the caller"

_Filed: 2026-12-16T05:28:42Z_
_Operation: DeleteChannelMessage | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `39abbcd1be6cd93157b8bb0e4b4a85f765819659`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ChannelRecord::last_message_millis` is written in exactly one place — the PERSISTENT branch of `SendChannelMessage` — and is never recomputed or cleared when that message LEAVES the channel. `ChannelRecord::remove_message`, the crate's single statement of "every way a message leaves a channel", takes the record and its idempotency entry out and leaves `last_message_millis` pointing at the message it just removed.

So after `DeleteChannelMessage` removes the newest (or only) persistent message of a channel — or after a channel flow DENIES it via `ChannelFlowCallback` with `DeleteResource` true, which reaches the same helper — `DescribeChannel`, `ListChannels`, `SearchChannels`, `ListChannelsModeratedByAppInstanceUser` and `DescribeChannelModeratedByAppInstanceUser` all keep reporting a `LastMessageTimestamp` for a message no caller can read any more, instead of the instant of the newest message the channel still holds (or no member at all, as a channel that never had one reports).

The model words the `ChannelSummary` member as the time of "the last persistent message visible to the caller" — a message `DeleteChannelMessage` has made "inaccessible immediately" is visible to no caller at all, and a message the processor denied was never delivered to one. The crate already has every input it needs to compute this correctly: `ChannelRecord::messages` holds the surviving persistent messages, and `remove_message` is the one place every removal passes through.

## Evidence

The modelled meaning of the member, `smithy_query(query="shape", shape="ChannelSummary")` → `LastMessageTimestamp`:
```
"doc": "<p>The time at which the last persistent message visible to the caller in a channel was sent.</p>"
```

The only write of the field — `src/ops/send_channel_message.rs:419-428`:
```
        // `Persistence` is what decides whether the message is kept: a PERSISTENT message
        // is stored for the channel's readers and advances the channel's last-message
        // time, a NON_PERSISTENT one is delivered and NOT persisted, so no later
        // `GetChannelMessage` or `ListChannelMessages` can report it.
        if message.persistence == "PERSISTENT" {
            channel.last_message_millis = Some(now);
```

The crate's ONE removal path, which does not touch it — `src/state.rs:1785-1803`:
```
    /// Take the message `message_id` names out of this channel, answering whether the
    /// channel held one.
    ///
    /// The record and the `SendChannelMessage` idempotency entry that named it both go, for
    /// the reason an eviction takes both ([`Self::append_message`]) ... One function, so every way a message leaves a channel — an administrator's
    /// delete, a channel flow's denial — leaves the channel in the same state.
    pub fn remove_message(&mut self, message_id: &str) -> bool {
        let before = self.messages.len();
        self.messages
            .retain(|message| message.message_id != message_id);
        if self.messages.len() == before {
            return false;
        }
        self.message_idempotency
            .retain(|_, remembered| remembered.result != message_id);
        true
    }
```

The callers of that helper — `src/ops/delete_channel_message.rs:236-244`:
```
        // Deletion makes the message inaccessible immediately, so the record and the
        // idempotency entry that named it both go — the one rule for taking a message out
        // of a channel ([`crate::state::ChannelRecord::remove_message`]).
        if !channel.remove_message(&input.message_id) {
```
and `src/ops/channel_flow_callback.rs:340-343`:
```
        if input.delete_resource {
            // The processor DENIED the message, and the service stores a denied message no
            // longer, so the record and the idempotency entry that named it both go.
            channel.remove_message(&callback.message_id);
```

What every reader then projects, with no caller and no recomputation — `src/state.rs:1569-1578`:
```
    pub fn to_summary(&self) -> ChannelSummary {
        ChannelSummary {
            ...
            last_message_timestamp: self.last_message_millis.map(date_time),
        }
    }
```
and the field's own declaration — `src/state.rs:1417-1418`:
```
    /// Set by the last PERSISTENT message sent to the channel; `None` until then.
    pub last_message_millis: Option<i64>,
```

Test coverage: `tests/all/channel_messaging.rs:541-544` pins "a channel with no message must carry no LastMessageTimestamp", `:753-756` pins that a NON_PERSISTENT send does not advance it and `:862-865` that a PERSISTENT send does. No test in the crate reads `LastMessageTimestamp` after a message has been deleted or denied (`grep -rn LastMessageTimestamp tests/` returns only those rows, `tests/all/describe_moderated_channel_for_app_instance_user.rs:175-179` for a channel that never had a message, and the unrelated elastic-expiration sentence), so nothing pins the current value.

## Steps to Reproduce

1. chime-sdk-identity: CreateAppInstance, CreateAppInstanceUser for alice, and promote alice with CreateAppInstanceAdmin.
2. chime-sdk-messaging: POST /channels as alice to create channel C.
3. POST /channels/{C}/messages as alice with {"Content":"hello","Type":"STANDARD","Persistence":"PERSISTENT","ClientRequestToken":"t1"} — note the MessageId.
4. GET /channels?app-instance-arn=... as alice — C's ChannelSummary carries LastMessageTimestamp = the send instant.
5. DELETE /channels/{C}/messages/{MessageId} as alice (the admin) — 204, and GET /channels/{C}/messages now reports an empty ChannelMessages list.
6. GET /channels?app-instance-arn=... again, and GET /channels/{C}: both still report the same LastMessageTimestamp, for a message the channel no longer holds and no caller can read.
7. Same result through the flow-denial path: associate a channel flow, send a message, then POST /channels/{C}?operation=channel-flow-callback with DeleteResource=true — the message is gone but LastMessageTimestamp stays.
8. Regression check: tests/all/channel_messaging.rs:541-544, :753-756 and :862-865 must keep passing (never-sent, NON_PERSISTENT and PERSISTENT sends are unchanged).
