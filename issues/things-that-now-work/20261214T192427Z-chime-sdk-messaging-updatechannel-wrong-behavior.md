Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: c92eda03bfe07be14acfba5f973b5ed09dab6e27

# An app-instance administrator may delete a channel but is refused 403 when renaming it, setting its expiry, or lifting a ban — contradicting DeleteChannel's own statement of the rule

_Filed: 2026-12-14T19:24:27Z_
_Operation: UpdateChannel | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `c92eda03bfe07be14acfba5f973b5ed09dab6e27`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`DeleteChannel` consults the family's shared `AppInstanceAdmin` directory and admits an administrator of the channel's app instance alongside the channel's moderators. The comment that justifies that check states the rule much more broadly: it names renaming the channel (`UpdateChannel`), setting its expiry and lifting one of its bans as the SAME kind of action, and says an administrator "holds every such action over the channels of the instance it administers".

The three handlers it names do not implement that. `UpdateChannel`, `PutChannelExpirationSettings` and `DeleteChannelBan` each gate on `channel.is_moderator(...)` alone and never resolve the admin directory, so an identity recorded as an administrator of the channel's app instance — one the emulator already lets destroy the channel and all its messages — is refused HTTP 403 with the insufficient-access sentence when it merely tries to rename the channel, change its expiration settings, or remove a ban. The crate already has the exact helper and call shape these paths would need: four sibling handlers in this crate (`DeleteChannel`, `AssociateChannelFlow`, `DisassociateChannelFlow`, `ListSubChannels`) call `app_instance_admins(&*self.engine).lock().administers(&channel.app_instance_arn, &input.chime_bearer)` and OR it with `is_moderator`, so this is a check a sibling applies and these paths skip, not a feature the crate never attempts.

## Evidence

Side 1 — the rule as this crate states it, and the admin check that implements it for the delete:

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/delete_channel.rs:230-242
```
        // Deleting the channel is the channel's own configuration taken to its end, so it
        // is a moderator's action exactly as renaming it (`UpdateChannel`), setting its
        // expiry or lifting one of its bans is — and an administrator of the channel's app
        // instance holds every such action over the channels of the instance it
        // administers. Any other bearer — a plain member, a banned member, an identity with
        // no role on the channel, an identity of another app instance — is refused the
        // modelled 403, and the channel and its messages stay exactly as they were.
        let administers = admin_directory
            .lock()
            .administers(&channel.app_instance_arn, &input.chime_bearer);
        if !administers && !channel.is_moderator(&input.chime_bearer) {
            return Err(forbidden(crate::state::INSUFFICIENT_ACCESS_MESSAGE));
        }
```

Side 2 — the three actions that comment names, each gating on the moderator role alone, with no admin directory resolved anywhere in the file:

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/update_channel.rs:195-200
```
        // Editing the channel itself is a moderator's action, as creating a ban or
        // promoting a moderator is: the channel's own configuration is not a plain
        // member's to rewrite.
        if !channel.is_moderator(&input.chime_bearer) {
            return Err(forbidden(crate::state::INSUFFICIENT_ACCESS_MESSAGE));
        }
```

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/put_channel_expiration_settings.rs:199-203
```
        // When a channel expires is part of the channel's own configuration, so it is a
        // moderator's to set, exactly as `UpdateChannel`'s members are.
        if !channel.is_moderator(bearer) {
            return Err(forbidden(crate::state::INSUFFICIENT_ACCESS_MESSAGE));
        }
```

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/delete_channel_ban.rs:205-207
```
        if !channel.is_moderator(&input.chime_bearer) {
            return Err(forbidden(crate::state::INSUFFICIENT_ACCESS_MESSAGE));
        }
```

The helper and the OR-with-moderator shape already exist in four sibling handlers of this crate: delete_channel.rs:203/237-240, associate_channel_flow.rs:195/233-236, disassociate_channel_flow.rs:194/220-223, list_sub_channels.rs:184/230-233.

Test coverage: tests/all/channel_deletion_roles.rs:343-365 pins the admin-may-delete half (`("an identity recorded as an administrator of the channel's app instance", ADMIN, true)`). tests/all/channel_updates.rs contains no administrator case at all (grep for `admin`/`Admin` in that file: no matches), so nothing pins the current 403.

## Steps to Reproduce

1. Record an identity ADMIN as an `AppInstanceAdmin` of the app instance (the family's shared `AppInstanceAdminDirectory`, as tests/all/channel_deletion_roles.rs:345 does).
2. Create a channel as CREATOR under that app instance; ADMIN holds no membership or moderator record on it.
3. As ADMIN, call `UpdateChannel` with a new `Name` — observe HTTP 403 `ForbiddenException` with the insufficient-access sentence.
4. As ADMIN, call `PutChannelExpirationSettings` and `DeleteChannelBan` on the same channel — both also answer 403.
5. As the same ADMIN, call `DeleteChannel` on that channel — it answers 204 and destroys the channel and its whole message history, which is the action delete_channel.rs:230-236 says an administrator holds "exactly as" the three refused above.
