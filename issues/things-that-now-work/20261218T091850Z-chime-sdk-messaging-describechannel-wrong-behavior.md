Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: e9369f2c49f9d268e208d6a1fac1957ace52a75c

# The channel READ gate never consults the AppInstanceAdmin directory, so an administrator can list, search and destroy a PRIVATE channel but is refused 403 when describing or reading it

_Filed: 2026-12-18T09:18:50Z_
_Operation: DescribeChannel | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `e9369f2c49f9d268e208d6a1fac1957ace52a75c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate has ONE gate for every reporting read of a channel — `ComAmazonawsChimesdkmessagingChimemessagingserviceState::readable_channel`, which delegates to `ChannelRecord::read_refusal`/`readable_by`. That gate weighs exactly three facts: whether the store resolves the ARN, whether the caller is BANNED, and — for a PRIVATE channel — whether the caller is a member or a moderator. It never resolves the family's shared `AppInstanceAdmin` directory, and none of the twelve handlers that call it (`describe_channel.rs`, `describe_channel_ban.rs`, `describe_channel_membership.rs`, `describe_channel_membership_for_app_instance_user.rs`, `describe_channel_moderated_by_app_instance_user.rs`, `describe_channel_moderator.rs`, `get_channel_message.rs`, `get_channel_message_status.rs`, `list_channel_bans.rs`, `list_channel_memberships.rs`, `list_channel_messages.rs`, `list_channel_moderators.rs`) resolves it either — grep for `app_instance_admins` across `src/ops` returns no hit in any of them.

The same crate, on the same channels, does admit the administrator elsewhere:

* `ListChannels` with `privacy=PRIVATE` is reserved to an administrator of the app instance and then serves it EVERY private channel of that app instance, membership or not;
* `SearchChannels` ORs `administrations.administers(&channel.app_instance_arn, bearer)` into its scope filter and serves the administrator the same `ChannelSummary`;
* `DeleteChannel` ORs the administrator into its role gate and lets it destroy the channel and all its messages.

So in this emulator an administrator of an app instance is handed the name, ARN, mode, privacy, metadata and `LastMessageTimestamp` of one of its PRIVATE channels by `ListChannels`/`SearchChannels`, and may then DELETE that channel — but a `DescribeChannel` on the very ARN those listings just returned answers HTTP 403 `ForbiddenException` with the insufficient-access sentence, as do `ListChannelMessages`, `ListChannelMemberships`, `ListChannelBans`, `ListChannelModerators` and the per-sub-resource reads. `delete_channel.rs`'s own comment calls deletion an action "an administrator of the channel's app instance holds every such action over the channels of the instance it administers" — the read is one of those actions and the read gate does not hold it.

The helper (`crate::state::app_instance_admins`) and the exact `administers(&channel.app_instance_arn, &input.chime_bearer)` call shape already exist in eight sibling handlers of this crate, so this is a check a sibling applies and this gate skips — not a feature the crate never attempts.

## Evidence

Side 1 — the read gate, which weighs only membership and moderation and resolves no admin directory:

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:1958-1979
```
    /// Whether `caller` may READ this channel's messages.
    ///
    /// The model states the rule on `CreateChannelMembership`: a PUBLIC channel's messages
    /// can be listed without a membership, a PRIVATE channel's only by its members. A
    /// moderator of the channel reads it the way a member does.
    pub fn readable_by(&self, caller: &str) -> bool {
        self.privacy != "PRIVATE" || self.is_member(caller) || self.is_moderator(caller)
    }

    /// The `Message` a read of this channel by `caller` is refused with, or `None` when
    /// the caller may read it.
    ...
    pub fn read_refusal(&self, caller: &str) -> Option<&'static str> {
        if self.is_banned(caller) {
            return Some(BANNED_MESSAGE);
        }
        (!self.readable_by(caller)).then_some(INSUFFICIENT_ACCESS_MESSAGE)
    }
```

and the handler that reaches it first:

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/describe_channel.rs:181-193
```
        let store = state.lock();
        // One gate: a channel ARN this service cannot resolve, a PRIVATE channel the
        // caller is not in and a caller BANNED from it are all the modelled
        // `ForbiddenException` — the only terminal client error this operation declares
        // for a channel it will not report.
        let channel = store
            .readable_channel(&input.channel_arn, &input.chime_bearer)
            .map_err(forbidden)?;
```

Side 2 — the same crate serving the administrator the same PRIVATE channels:

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/list_channels.rs:216-242, 261-267
```
            // Listing the private channels of an app instance is an ADMINISTRATOR's
            // action: the caller has to be one of the identities the Chime SDK Identity
            // service promoted over this app instance.
            if privacy == "PRIVATE" {
                ...
                let administers = directory
                    .lock()
                    .administers(&input.app_instance_arn, &input.chime_bearer);
                if !administers {
                    return Err(ListChannelsErrorModeled::ForbiddenException(...));
                }
            }
```
```
        let wanted_privacy = input.privacy.as_deref().unwrap_or("PUBLIC");
        let mut view: Vec<&crate::state::ChannelRecord> = store
            .channels
            .values()
            .filter(|c| c.app_instance_arn == input.app_instance_arn)
            .filter(|c| c.privacy == wanted_privacy)
            .collect();
```
(no membership filter: the administrator is served every PRIVATE channel of the app instance)

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/search_channels.rs:248-254
```
        let mut view: Vec<&crate::state::ChannelRecord> = store
            .channels
            .values()
            .filter(|channel| {
                channel.is_member(bearer)
                    || administrations.administers(&channel.app_instance_arn, bearer)
            })
```

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/delete_channel.rs:230-242
```
        // Deleting the channel is the channel's own configuration taken to its end, so it
        // is a moderator's action exactly as renaming it (`UpdateChannel`), setting its
        // expiry or lifting one of its bans is — and an administrator of the channel's app
        // instance holds every such action over the channels of the instance it
        // administers. ...
        let administers = admin_directory
            .lock()
            .administers(&channel.app_instance_arn, &input.chime_bearer);
        if !administers && !channel.moderates(&input.chime_bearer) {
            return Err(forbidden(crate::state::INSUFFICIENT_ACCESS_MESSAGE));
        }
```

Test coverage: no test pins the current 403 for an ADMINISTRATOR on a read. The case that exists uses a plain outsider —
services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/tests/all/channel_resource_refusals.rs:474-484
```
        Case {
            label: "DescribeChannel, PRIVATE channel the caller is not in",
            bearer: OUTSIDER,
            ...
            status: 403,
```
and grep for `administer`/`AppInstanceAdmin`/`app_instance_admin` in `tests/all/channel_resource_refusals.rs`, `tests/all/absent_channel_sub_resource.rs` and `tests/all/absent_channel_message.rs` returns no match, so OR-ing the administrator into the read gate leaves every existing assertion unchanged (OUTSIDER administers nothing).

## Steps to Reproduce

1. Record an identity ADMIN as an `AppInstanceAdmin` of app instance `ai1` in the family's shared `AppInstanceAdminDirectory` (as tests/all/membership_add_roles.rs:116-128 does).
2. As CREATOR (an identity of `ai1`), call `CreateChannel` with `"Privacy": "PRIVATE"` under `ai1`. ADMIN holds no membership and no moderator record on the resulting channel.
3. As ADMIN, call `ListChannels?app-instance-arn=ai1&privacy=PRIVATE` — HTTP 200, and the private channel's `ChannelSummary` (name, ARN, mode, privacy, metadata, LastMessageTimestamp) is returned.
4. As ADMIN, call `DescribeChannel` on the ARN that listing just returned — HTTP 403 `ForbiddenException`, `Code` `Forbidden`, "You do not have sufficient access to perform this action."
5. As the same ADMIN, call `ListChannelMessages`, `ListChannelMemberships`, `ListChannelBans` and `ListChannelModerators` on that ARN — all answer the same 403.
6. As the same ADMIN, call `DeleteChannel` on that ARN — 204, the channel and all its messages are destroyed, which delete_channel.rs:230-236 calls an action an administrator "holds every such action" over.
