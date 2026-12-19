Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: f48b7e73ca83953660ff517423ed4292503cc093

# ChannelSummary.LastMessageTimestamp is reported without the caller-visibility narrowing the model states, so a TARGETED message's send instant is disclosed to callers that cannot see the message

_Filed: 2026-12-16T20:31:43Z_
_Operation: ListChannels | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f48b7e73ca83953660ff517423ed4292503cc093`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The Smithy model words `ChannelSummary$LastMessageTimestamp` as the time of "the last persistent message **visible to the caller**". The crate projects that member from `ChannelRecord::last_message_millis` through `ChannelRecord::to_summary(&self)`, which takes NO caller at all, and `SendChannelMessage` advances `last_message_millis` for every PERSISTENT message regardless of whether the message carries a `Target`.

So after a member sends a PERSISTENT message with `Target` naming one other member, every OTHER reader of the channel is told, through `ChannelSummary.LastMessageTimestamp`, the instant that targeted message was sent — even though the crate's own message readers withhold the message itself from exactly those callers. `ListChannelMessages` for such a caller reports no message at that instant (it narrows through `ChannelRecord::visible_messages`), and `GetChannelMessage` for that `MessageId` answers the service's one access refusal. The channel summary therefore contradicts, for the very same caller, what every message reader of the same channel says.

The crate already holds the rule and the inputs it needs: `ChannelMessageRecord::visible_to` is documented as "One function, so every operation that reports a channel's messages or acts on one narrows the audience from the same place and withholds the same records", and `ChannelRecord::visible_messages` is documented as "The one view every reporting operation over a channel's messages is built from, so no listing can report a message its single-message reader would withhold." `to_summary()` is the one reporting path over a channel's messages that never consults either. This is not a feature the crate never attempts — `ListChannelMessages` and `GetChannelMessage` already call these helpers — it is a reader that skips a helper the crate already has.

Every operation that projects `ChannelSummary` is affected: `ListChannels`, `SearchChannels`, `ListChannelsModeratedByAppInstanceUser`, `DescribeChannelModeratedByAppInstanceUser`, `ListChannelMembershipsForAppInstanceUser` and `DescribeChannelMembershipForAppInstanceUser` (the last two through `ChannelMembershipRecord::to_app_instance_user_summary`, which calls `channel.to_summary()`).

This is a DIFFERENT cause from the open issue 20261216T052842Z-chime-sdk-messaging-deletechannelmessage-wrong-behavior, which is about `last_message_millis` surviving a message's REMOVAL from the channel. Here the message is still in the channel; it is simply not visible to this caller. Recomputing the field from `channel.messages` (the fix that issue asks for) still gets this case wrong, because that computation has no caller either.

## Evidence

Side 1 — what the model says the member is, `smithy_query(query="shape", shape="ChannelSummary")` → `LastMessageTimestamp`:
```
"LastMessageTimestamp": {"target": "Timestamp", "type": "timestamp", "doc": "<p>The time at which the last persistent message visible to the caller in a channel was sent.</p>"}
```

Side 2 — the projection, with no caller and no narrowing, services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:1617-1627:
```
    /// The modelled `ChannelSummary` this record describes, as `ListChannels` returns it.
    pub fn to_summary(&self) -> ChannelSummary {
        ChannelSummary {
            name: Some(self.name.clone()),
            channel_arn: Some(self.arn.clone()),
            mode: Some(self.mode.clone()),
            privacy: Some(self.privacy.clone()),
            metadata: self.metadata.clone(),
            last_message_timestamp: self.last_message_millis.map(date_time),
        }
    }
```

Side 3 — the only write of the field, taken for every PERSISTENT send whatever `Target` it carries, src/ops/send_channel_message.rs:427-436:
```
        // `Persistence` is what decides whether the message is kept: a PERSISTENT message
        // is stored for the channel's readers and advances the channel's last-message
        // time, a NON_PERSISTENT one is delivered and NOT persisted, so no later
        // `GetChannelMessage` or `ListChannelMessages` can report it.
        if message.persistence == "PERSISTENT" {
            channel.last_message_millis = Some(now);
```
(the record built just above at src/ops/send_channel_message.rs:407-424 stores `target: input.target` and nothing in the branch consults it)

Side 4 — the rule the crate states for every reporting path over a channel's messages, and the two readers that DO apply it:

src/state.rs:1843-1854:
```
    /// The messages of this channel `caller` may SEE, in the order the channel stores them.
    ///
    /// The one view every reporting operation over a channel's messages is built from, so
    /// no listing can report a message its single-message reader would withhold.
    pub fn visible_messages<'a>(
        &'a self,
        caller: &'a str,
    ) -> impl Iterator<Item = &'a ChannelMessageRecord> {
```

src/state.rs:2190-2202:
```
    /// Whether `caller` may SEE this message at all.
    ///
    /// The model states the rule twice on `Target` ... "Only the target and the sender
    /// can view targeted messages. ..."
    ///
    /// One function, so every operation that reports a channel's messages or acts on one
    /// narrows the audience from the same place and withholds the same records.
    pub fn visible_to(&self, caller: &str) -> bool {
```

src/ops/list_channel_messages.rs:251-255 (the sibling that narrows):
```
        let mut view: Vec<&crate::state::ChannelMessageRecord> = channel
            .visible_messages(&input.chime_bearer)
```
src/ops/get_channel_message.rs:201-202:
```
        let message = channel
            .visible_message(&input.message_id, &input.chime_bearer)
```

Side 5 — the callers of the un-narrowed projection: src/ops/list_channels.rs:284 (`page.items.iter().map(|c| c.to_summary())`), src/ops/search_channels.rs:278, src/ops/list_channels_moderated_by_app_instance_user.rs:263, src/ops/describe_channel_moderated_by_app_instance_user.rs:206, and src/state.rs:2314 inside `to_app_instance_user_summary` (`channel_summary: Some(channel.to_summary())`), reached by `ListChannelMembershipsForAppInstanceUser` (src/ops/list_channel_memberships_for_app_instance_user.rs:266) and `DescribeChannelMembershipForAppInstanceUser` (src/ops/describe_channel_membership_for_app_instance_user.rs:207).

Test coverage: `grep -rn LastMessageTimestamp tests/` returns only tests/all/channel_messaging.rs:541-544 (a channel with no message carries none), :755-758 (a NON_PERSISTENT send does not advance it), :864-867 (a PERSISTENT send does advance it — all three read `Channel`, not `ChannelSummary`), tests/all/describe_moderated_channel_for_app_instance_user.rs:177-179 (a channel that never had a message) and the unrelated elastic-expiration sentence in tests/all/channel_resource_refusals.rs:2137. tests/all/targeted_channel_messages.rs asserts nothing about `LastMessageTimestamp`, so nothing in the crate pins the current value for a targeted message, and all five existing assertions keep passing under a caller-aware projection (none of them involves a `Target`).

## Steps to Reproduce

1. chime-sdk-identity: CreateAppInstance, then CreateAppInstanceUser for alice, bob and carol.
2. chime-sdk-messaging: as alice, POST /channels to create a PUBLIC channel C; add bob and carol with CreateChannelMembership so all three are members.
3. As alice, POST /channels/{C}/messages with {"Content":"for carol only","Type":"STANDARD","Persistence":"PERSISTENT","ClientRequestToken":"t1","Target":[{"MemberArn":"<carol>"}]}.
4. As bob, GET /channels/{C}/messages — ChannelMessages is EMPTY: the crate correctly withholds the targeted message from bob (src/ops/list_channel_messages.rs:251-255).
5. As bob, GET /channels?app-instance-arn=... — C's ChannelSummary carries LastMessageTimestamp = the instant of step 3, a message bob may not see. Expected, per the quoted member doc, the instant of the last persistent message VISIBLE TO BOB — i.e. no member at all in this scenario.
6. Same divergence through SearchChannels, ListChannelsModeratedByAppInstanceUser, DescribeChannelModeratedByAppInstanceUser and ListChannelMembershipsForAppInstanceUser as bob, all of which project the same ChannelSummary via ChannelRecord::to_summary().
7. Regression check: tests/all/channel_messaging.rs:541-544, :755-758, :864-867 and tests/all/describe_moderated_channel_for_app_instance_user.rs:177-179 must keep passing — none of them sends a targeted message.
