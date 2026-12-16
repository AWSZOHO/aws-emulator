Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: a7c027b099843adbff3873b1cd1968f9323e9a13

# Targeted messages are listed and read by every channel reader, not only the target and the sender

_Filed: 2026-12-14T05:20:37Z_
_Operation: ListChannelMessages | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `a7c027b099843adbff3873b1cd1968f9323e9a13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`SendChannelMessage` stores the request's `Target` list on the message record, but no read path narrows a targeted message's audience: `ListChannelMessages` builds its view from `channel.messages` filtered only by the `not-before`/`not-after` timestamps, and `GetChannelMessage` serves any message the channel holds to any caller that may read the channel (for a PUBLIC channel, that is every identity of the app instance — no membership needed). The model states the opposite rule twice, on the member the handler stores. A message addressed at one member is therefore readable, and reported with its `Target`, by unrelated members and outsiders.

## Evidence

Model, `smithy_query(query="doc", shape="SendChannelMessageRequest", member="Target")`: "The target of a message. Must be a member of the channel, such as another user, a bot, or the sender. Only the target and the sender can view targeted messages. Only users who can see targeted messages can take actions on them." The same sentence on the output shape, `smithy_query(query="doc", shape="ChannelMessage", member="Target")`: "Only the target and the sender can view targeted messages." The crate carries that sentence in its own handler header, `src/ops/send_channel_message.rs:104-107`: "//! * `Target` (TargetList, len 1..1) — The target of a message. Must be a member of the\n//!   channel, such as another user, a bot, or the sender. Only the target and the sender can\n//!   view targeted messages."

The message is stored with its target — `src/ops/send_channel_message.rs:418`: `target: input.target,` — and projected back unconditionally, `src/state.rs:1973`: `target: self.target.clone(),`.

The read paths apply no such filter. `src/ops/list_channel_messages.rs:248-256`: `let mut view: Vec<&crate::state::ChannelMessageRecord> = channel\n    .messages\n    .iter()\n    .filter(|m| not_before.is_none_or(|bound| m.created_millis >= bound))\n    .filter(|m| not_after.is_none_or(|bound| m.created_millis <= bound))\n    .collect();` — the caller (`input.chime_bearer`) is used only for the channel-level gate at line 235-237. `src/ops/get_channel_message.rs:201-216`: `let message = channel.message(&input.message_id).ok_or_else(...)?; ... channel_message: Some(message.to_channel_message(&channel.arn, &names))` — no comparison of the bearer with `message.target` or `message.sender_arn`. A grep for "targeted" across `src/` matches only the doc lines above: no helper, and nothing in the crate narrows the audience.

## Steps to Reproduce

1. Create a PUBLIC UNRESTRICTED channel as CREATOR and add two members, alice and bob.
2. As CREATOR, POST /channels/{ChannelArn}/messages with Content="for alice only", Type=STANDARD, Persistence=PERSISTENT, ClientRequestToken="t1", Target=[{"MemberArn": <alice>}].
3. GET /channels/{ChannelArn}/messages with x-amz-chime-bearer=<bob>.
4. Observe the targeted message in ChannelMessages (expected: bob is neither the target nor the sender, so the message is not his to view).
5. GET /channels/{ChannelArn}/messages/{MessageId} as bob: 200 with the full ChannelMessage including its Target.
