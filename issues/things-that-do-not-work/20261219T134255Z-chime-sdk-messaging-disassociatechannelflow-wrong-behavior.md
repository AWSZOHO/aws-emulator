Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 89db20ef951a384cf0ac7d9f65c3c75bb54d3f36

# DisassociateChannelFlow clears the channel's ChannelFlowArn without advancing its LastUpdatedTimestamp

_Filed: 2026-12-19T13:42:55Z_
_Operation: DisassociateChannelFlow | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `89db20ef951a384cf0ac7d9f65c3c75bb54d3f36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`DisassociateChannelFlow` clears `ChannelRecord::channel_flow_arn` — a member of the modelled `Channel` structure that `DescribeChannel` reports — but leaves `channel.last_updated_millis` untouched, so a `DescribeChannel` after a successful disassociation reports the channel with no `ChannelFlowArn` beside a `LastUpdatedTimestamp` that predates the removal.

This is the same defect as on `AssociateChannelFlow`, and it breaks the same convention the rest of the crate follows: the two sibling handlers that write a member of the `Channel` projection — `UpdateChannel` and the other channel sub-resource PUT, `PutChannelExpirationSettings` — both set `channel.last_updated_millis = now` on the accepted write. Nothing in this crate states a reason for the exception.

## Evidence

The model makes `ChannelFlowArn` a member of `Channel` and defines the stamp as the channel's last update:
- `smithy_query(query="shape", shape="Channel")`: `"ChannelFlowArn": {"target": "ChimeArn", ... "doc": "<p>The ARN of the channel flow.</p>"}` and `"LastUpdatedTimestamp": {... "doc": "<p>The time at which a channel was last updated.</p>"}`

Both come off the same record (`src/state.rs:1610-1611`):
```
            last_updated_timestamp: Some(date_time(self.last_updated_millis)),
            channel_flow_arn: self.channel_flow_arn.clone(),
```

This handler writes the one and not the other — `src/ops/disassociate_channel_flow.rs:230-235`:
```
        if channel.channel_flow_arn.as_deref() != Some(input.channel_flow_arn.as_str()) {
            return Err(bad_request(
                crate::state::CHANNEL_FLOW_NOT_ASSOCIATED_MESSAGE,
            ));
        }
        channel.channel_flow_arn = None;
```
(no assignment to `channel.last_updated_millis` anywhere in the file; the handler does not even read `crate::state::now_millis()`)

Sibling writers in the same crate do advance it:
- `src/ops/put_channel_expiration_settings.rs:233-234`:
```
        channel.expiration_settings = input.expiration_settings;
        channel.last_updated_millis = now;
```
- `src/ops/update_channel.rs:216-218`:
```
        // The accepted update is the channel's most recent write, whichever members it
        // carried.
        channel.last_updated_millis = now;
```

Test coverage: `tests/all/channel_flows.rs:1517-1521` pins that `DescribeChannel`'s `ChannelFlowArn` is null after a disassociation, and asserts nothing about `LastUpdatedTimestamp`; no test in `tests/` asserts a channel `LastUpdatedTimestamp` outside `tests/all/channel_updates.rs:449-459` (UpdateChannel).

## Steps to Reproduce

1. Create a channel and a channel flow under the same served app instance, as a bearer that moderates the channel.
2. PUT /channels/{ChannelArn}/channel-flow to associate the flow.
3. GET /channels/{ChannelArn} and record `Channel.LastUpdatedTimestamp`.
4. Wait long enough for the clock to advance, then DELETE /channels/{ChannelArn}/channel-flow?channel-flow-arn=... (DisassociateChannelFlow) — expect 200.
5. GET /channels/{ChannelArn} again: `Channel.ChannelFlowArn` is gone, but `Channel.LastUpdatedTimestamp` is unchanged from step 3.
