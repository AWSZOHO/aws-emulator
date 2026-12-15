Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 7928efb4618bdaefcee99384b220746c2c6cb1ef

# An edit escapes the message retention budget twice over: it under-counts the members the message keeps and never evicts, although the crate states no retention path escapes

_Filed: 2026-12-15T10:32:47Z_
_Operation: UpdateChannelMessage | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `7928efb4618bdaefcee99384b220746c2c6cb1ef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdateChannelMessage` is the third path in this crate that GROWS what a channel retains (it replaces `Content`, `Metadata` and `ContentType` with arbitrarily larger values), and it is the only one that does not apply the crate's stated retention rule. Two concrete defects, one root cause:

1. The per-message pre-check calls `crate::state::message_bytes(&input.content, input.metadata, input.content_type, None, None)` — passing `None` for `MessageAttributes` and `None` for `Target`. But an edit does NOT clear those two members: they stay on the stored `ChannelMessageRecord`, and `ChannelMessageRecord::stored_bytes` charges the record for `message_id` + content + metadata + content_type + attributes + target. So the size the handler refuses on is smaller than the size the store accounts for — exactly what `message_bytes`'s own doc says can never happen. The sibling handler with the identical shape (replace some members, keep the rest), `ChannelFlowCallback`, does it correctly: it falls back to `message.message_attributes` and passes `message.target.as_deref()` into the same function.

2. After writing the larger content the handler never calls `ChannelRecord::enforce_message_retention_bounds()`, so neither `MAX_MESSAGES_PER_CHANNEL` nor `MAX_MESSAGE_BYTES_PER_CHANNEL` is re-applied. `ChannelFlowCallback` does call it, for the reason its comment states. A caller can therefore send 1024 one-byte messages (each cheap, none evicted) and then edit each one up to `MAX_MESSAGE_BYTES` (64 KiB) — every edit passes the per-message check — leaving the channel retaining ~64 MiB against a `MAX_MESSAGE_BYTES_PER_CHANNEL` budget of 1 MiB, with nothing ever evicted. The crate's own state doc says the opposite: "there is no retention path a request can take that this budget does not cover".

## Evidence

The rule the crate states, `src/state.rs:319-326`:
```
/// How many caller-supplied bytes one channel's messages keep.
///
/// The oldest messages are dropped until the channel's stored bytes (see
/// [`ChannelMessageRecord::stored_bytes`]) are inside this budget — UNCONDITIONALLY, so
/// there is no retention path a request can take that this budget does not cover.
pub const MAX_MESSAGE_BYTES_PER_CHANNEL: usize = 16 * MAX_MESSAGE_BYTES;
```
and `src/state.rs:1962-1968`:
```
    /// Drop the OLDEST messages until this channel is inside both
    /// [`MAX_MESSAGES_PER_CHANNEL`] and [`MAX_MESSAGE_BYTES_PER_CHANNEL`] ...
    /// One function for the budget, called by every path that GROWS what a channel retains —
    /// the send that appends a message and the channel-flow callback that rewrites one — so
    /// both bounds really do apply unconditionally and no retention path escapes them.
```
and `src/state.rs:364-370` (`message_bytes`):
```
/// The caller-supplied footprint a `SendChannelMessage` request would store, which is
/// what [`MAX_MESSAGE_BYTES`] refuses on and [`MAX_MESSAGE_BYTES_PER_CHANNEL`] budgets.
///
/// One function so the size the handler refuses on and the size the store accounts for
/// can never disagree ...
```
What the store actually charges, `src/state.rs:2076-2085`:
```
    pub fn stored_bytes(&self) -> usize {
        self.message_id.len()
            + message_bytes(
                &self.content,
                self.metadata.as_deref(),
                self.content_type.as_deref(),
                self.message_attributes.as_ref(),
                self.target.as_deref(),
            )
```
The edit breaking both halves, `src/ops/update_channel_message.rs:183-203`:
```
183        // The edited content is stored, so it is held to the same per-message retention
184        // budget as the content a send stores.
185        let request_bytes = crate::state::message_bytes(
186            &input.content,
187            input.metadata.as_deref(),
188            input.content_type.as_deref(),
189            None,
190            None,
191        );
```
and `src/ops/update_channel_message.rs:282-296` — the write, with no call to `enforce_message_retention_bounds`:
```
282        message.content = input.content;
283        message.metadata = input.metadata;
284        message.content_type = input.content_type;
285        message.last_edited_millis = Some(now);
286        message.last_updated_millis = now;
287        let status = message.status_structure();
```
The sibling rewrite path that does both correctly, `src/ops/channel_flow_callback.rs:311-325`:
```
311        let attributes = callback
312            .message_attributes
313            .as_ref()
314            .or(message.message_attributes.as_ref());
...
319            let stored_bytes = crate::state::message_bytes(
320                content,
321                metadata.map(String::as_str),
322                content_type.map(String::as_str),
323                attributes,
324                message.target.as_deref(),
325            );
```
and `src/ops/channel_flow_callback.rs:360-362`:
```
360            // The answer's content is stored, so the channel's retention budget applies to
361            // it the way it applies to the content a send stores.
362            channel.enforce_message_retention_bounds();
```
Test coverage: the rule is asserted only for the SEND path — `tests/all/channel_messaging.rs:1954-1958` states "RULE: a channel keeps at most `MAX_MESSAGE_BYTES_PER_CHANNEL` of caller-supplied message bytes ... so no retention path escapes the budget", and the body (`a_channel_keeps_at_most_the_capped_number_of_message_bytes`, lines 1959-2019) only issues `send_message` calls and asserts `kept_bytes <= MAX_MESSAGE_BYTES_PER_CHANNEL`. No test edits a message and re-checks the budget.

## Steps to Reproduce

1. Create an app instance and an AppInstanceUser alice (Chime SDK Identity), then CreateChannel as alice.
2. Send 1024 PERSISTENT STANDARD messages with one-byte Content and distinct ClientRequestTokens (each is far inside MAX_MESSAGE_BYTES, so nothing is evicted) and record every MessageId.
3. For each MessageId, PUT /channels/{ChannelArn}/messages/{MessageId} as alice with a Content of 4096 bytes (the STANDARD ceiling) — every edit answers 200, because the pre-check at src/ops/update_channel_message.rs:185-191 measures only the new Content/Metadata/ContentType.
4. ListChannelMessages: all 1024 messages are still there, so the channel now retains ~4 MiB of caller-supplied bytes against MAX_MESSAGE_BYTES_PER_CHANNEL = 16 * 64 KiB = 1 MiB, with no eviction — nothing on the edit path calls enforce_message_retention_bounds.
5. Second defect, per message: send one message with Content at the STANDARD ceiling plus a MessageAttributes map near MAX_MESSAGE_ATTRIBUTES / MAX_MESSAGE_ATTRIBUTE_VALUES (accepted, since SendChannelMessage counts all five members), then edit it with Content of 64 KiB — the edit is accepted although ChannelMessageRecord::stored_bytes for the resulting record exceeds MAX_MESSAGE_BYTES, because the attributes it keeps were passed as None.
6. Contrast ChannelFlowCallback on the same message shape (src/ops/channel_flow_callback.rs:319-325): the identical rewrite is measured with the retained attributes and target and is refused.
