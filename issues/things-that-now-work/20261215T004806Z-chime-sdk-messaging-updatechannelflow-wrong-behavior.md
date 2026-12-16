Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 950f0384c63ed882f855d48287c6633e0dc7d8a4

# An UpdateChannelFlow never changes how the messages the flow is already processing settle, although the crate states it does

_Filed: 2026-12-15T00:48:06Z_
_Operation: UpdateChannelFlow | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `950f0384c63ed882f855d48287c6633e0dc7d8a4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`FlowProcessing` snapshots the flow's fallback verdict ONCE, at the instant `SendChannelMessage` accepts the message, into the `unanswered_status: &'static str` field of the record held on the message. `ChannelMessageRecord::status_at` then reads that stored snapshot forever. So an `UpdateChannelFlow` that replaces the flow's `Processors` while one of its channel's messages is still `PENDING` has no effect on how that message settles: a flow updated from `CONTINUE` to `ABORT` still settles its in-flight message `SENT`, and one updated from `ABORT` to `CONTINUE` still settles it `FAILED`.

That is the exact opposite of what the crate states two lines above the snapshot: the doc on `FlowProcessing::unanswered_status` says the declaration is read off the processors the flow holds NOW, so "a flow the caller UPDATED settles the messages it is processing by what it declares now". Nothing re-reads the flow after the send — `UpdateChannelFlow`'s handler replaces `channel_flow.processors` and recomputes nothing, and no other path touches a stored `FlowProcessing`.

The crate is careful to DERIVE the settling transition from the clock rather than write it (`status_at`, "a transition the clock owes, so it is derived here instead of being written by a reader"), precisely so a reader cannot pin a stale verdict — but the verdict itself is pinned at send time, which defeats that design for the one input that is documented to change it.

## Evidence

The claim — `src/state/channel_flow_processing.rs:92-93` (doc of `unanswered_status`):
```
    /// The declaration is read off the processors the channel flow holds, so a flow the
    /// caller UPDATED settles the messages it is processing by what it declares now.
```

The snapshot that breaks it — `src/state/channel_flow_processing.rs:70-72` and `79-84`:
```
    /// The `ChannelMessageStatus` it carries from that instant: what the flow's own
    /// `FallbackAction`s declare for a processor that did not answer.
    pub unanswered_status: &'static str,
...
    pub fn starting_at(now: i64, processors: &[Processor]) -> Self {
        Self {
            settles_millis: now.saturating_add(CHANNEL_FLOW_PROCESSING_MILLIS),
            unanswered_status: Self::unanswered_status(processors),
        }
    }
```
and the reader that returns the snapshot rather than re-reading the flow — `src/state/channel_flow_processing.rs:115-121`:
```
    pub fn status_at(&self, now: i64) -> &str {
        match &self.flow_processing {
            Some(processing) if now < processing.settles_millis => PENDING_MESSAGE_STATUS,
            Some(processing) => processing.unanswered_status,
            None => self.status.as_str(),
        }
    }
```

The one place a `FlowProcessing` is built, at SEND time — `src/state.rs:846-854`:
```
    pub fn flow_processing_for_channel(
        &self,
        channel_arn: &str,
        now: i64,
    ) -> Option<FlowProcessing> {
        let channel_flow_arn = self.channels.get(channel_arn)?.channel_flow_arn.as_deref()?;
        let flow = self.channel_flows.get(channel_flow_arn)?;
        Some(FlowProcessing::starting_at(now, &flow.processors))
    }
```
(whose own doc, `src/state.rs:843-845`, correctly scopes itself to "the NEXT message it accepts": "a channel whose flow was replaced, or whose flow's processors were updated, processes the next message it accepts by what the store holds now" — the two docs disagree about the messages already in flight).

The update that recomputes nothing — `src/ops/update_channel_flow.rs:216-222`:
```
        // Both attributes are `@required`, so an accepted update states the flow's name
        // and its WHOLE processor list: each replaces what the flow held, in the order the
        // request declared them. ...
        channel_flow.name = input.name;
        channel_flow.processors = input.processors;
        channel_flow.last_updated_millis = now;
```

Test coverage: nothing pins the current behaviour. `tests/all/channel_flow_processing.rs` exercises the fallback rule only on flows that are never updated — `an_unanswered_message_settles_the_way_its_flow_declares` (line 683) builds each flow with fixed `fallback_actions` (lines 687-690) and `grep -n 'UpdateChannelFlow' tests/all/channel_flow_processing.rs` matches nothing, so no case sends a message and then updates the flow inside the `CHANNEL_FLOW_PROCESSING_MILLIS` window.

## Steps to Reproduce

1. chime-sdk-identity: CreateAppInstance and CreateAppInstanceUser for alice.
2. chime-sdk-messaging: CreateChannelFlow with a single processor whose FallbackAction is CONTINUE; CreateChannel as alice; AssociateChannelFlow.
3. POST /channels/{ChannelArn}/messages as alice (Persistence=PERSISTENT) — the message is accepted PENDING (flow_processing.unanswered_status is frozen to SENT here).
4. Immediately (inside the 3 s CHANNEL_FLOW_PROCESSING_MILLIS window) PUT /channel-flows/{ChannelFlowArn} with the same processor but FallbackAction=ABORT.
5. Wait past the window and GET /channels/{ChannelArn}/messages/{MessageId}/status as alice: Status.Value is SENT.
6. Expected per src/state/channel_flow_processing.rs:92-93 ("a flow the caller UPDATED settles the messages it is processing by what it declares now"): FAILED, the status ABORT declares — the action the same doc quotes as one that "does not send the message to any recipients".
7. Regression check: the no-update cases in tests/all/channel_flow_processing.rs:683-700 must keep answering exactly as they do.
