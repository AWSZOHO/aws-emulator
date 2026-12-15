Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 950f0384c63ed882f855d48287c6633e0dc7d8a4

# CreateChannel checks MemberArns against the identity directory but writes ModeratorArns into the channel with no such check, in the same handler

_Filed: 2026-12-15T00:48:06Z_
_Operation: CreateChannel | Class: validation_

> _Note: this issue was identified against the code base at commit `950f0384c63ed882f855d48287c6633e0dc7d8a4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateChannel` resolves the family's shared identity directory and asks `crate::state::unregistered_member_refusal` of EVERY entry of `MemberArns` before the channel is minted, refusing the whole create when one of them names no `AppInstanceUser`/`AppInstanceBot` this emulator holds. Fourteen lines later the same handler walks `ModeratorArns` and pushes a `ChannelModeratorRecord` for each entry with no directory read at all — the `names` guard taken for the member loop is already dropped.

So one and the same request is held to two different standards: `MemberArns: [ghost]` is refused 403, while `ModeratorArns: [ghost]` is accepted and the channel is created with `ghost` as a moderator. The only check `ModeratorArns` passes is the GRAMMAR check `input_arn_refusal` / `ArnMember::Identity` runs at lines 251-262, which asks `names_app_instance_identity` and nothing about whether the identity exists.

A moderator record is the crate's authorization gate (`ChannelRecord::is_moderator` decides `UpdateChannel`, `CreateChannelBan`, `DeleteChannelBan`, `CreateChannelModerator`, `DeleteChannelModerator`, `PutChannelExpirationSettings`, `AssociateChannelFlow`, `DisassociateChannelFlow`, `ListSubChannels`, `RedactChannelMessage` and the send gate), so the create hands channel-moderator powers to an ARN no identity backs, and `ListChannelModerators`/`DescribeChannelModerator`/`ListChannelsModeratedByAppInstanceUser` then project it through `identity_of` as a real principal.

This is the MODERATOR half of the create, which is neither what the fixed `CreateChannel`/validation issue addressed (that one was `MemberArns`, now checked) nor what the open `CreateChannelModerator`/validation issue addresses (that one is the separate single-moderator route): `grep -n 'unregistered_member_refusal' src/ops/create_channel.rs` matches only the member loop.

## Evidence

The check this handler DOES run, on members — `src/ops/create_channel.rs:391-406`:
```
        // A seeded member that names no registered app instance identity is refused before
        // the membership write — the SAME decision the single-member add and the batch add
        // make ([`crate::state::unregistered_member_refusal`]): there is no identity to make
        // a member of the channel, so nothing is written into the roster ...
        {
            let names = names.lock();
            for member_arn in input.member_arns.iter().flatten() {
                if let Some(refusal) = crate::state::unregistered_member_refusal(&names, member_arn)
                {
                    return Err(membership_refused(refusal));
                }
            }
        }
```

The moderator loop in the SAME handler that skips it — `src/ops/create_channel.rs:418-437`:
```
        // `ModeratorArns` are the moderators the channel starts with, so each becomes the
        // same record `CreateChannelModerator` would have created, readable through
        // `DescribeChannelModerator` / `ListChannelModerators`. ...
        for moderator_arn in input.moderator_arns.into_iter().flatten() {
            if moderators.iter().any(|m| m.moderator_arn == moderator_arn) {
                continue;
            }
            if moderators.len() >= crate::state::MAX_MODERATORS_PER_CHANNEL {
                ...
            }
            moderators.push(crate::state::ChannelModeratorRecord {
                moderator_arn,
                created_by_arn: creator.clone(),
                created_millis: now,
            });
        }
```

The helper the crate already owns, and the reason it states for refusing rather than writing — `src/state.rs:2514-2537`:
```
/// The refusal a member that names no identity this emulator holds owes, and `None` for a
/// member the family's identity directory resolves.
/// ... So a `MemberArn` inside the identity grammar
/// ([`names_app_instance_identity`]) that the directory holds no entry for names no identity
/// at all ... it is refused rather than written into the roster, where every later read ...
/// would be computed against a member that does not exist.
pub fn unregistered_member_refusal(
    names: &IdentityNameDirectory,
    member_arn: &str,
) -> Option<MembershipRefusal> {
    (!names.holds(member_arn)).then_some(MembershipRefusal::UnregisteredMember)
}
```

That the only gate `ModeratorArns` passes is grammar — `src/ops/create_channel.rs:251-262` builds `ArnMember::Identity` for `member_arns.iter().chain(input.moderator_arns.iter())` and hands them to `input_arn_refusal`, whose Identity arm checks `names_app_instance_identity` alone (`src/state.rs:1122` `pub fn names_app_instance_identity(arn: &str) -> bool`).

The gate the record then becomes — `src/state.rs:1829-1831`:
```
    pub fn is_moderator(&self, moderator_arn: &str) -> bool {
        self.moderator(moderator_arn).is_some()
    }
```

Test coverage: `tests/all/unregistered_channel_members.rs:3-12` states the rule under test as "A channel admits only members that ARE app instance identities" and drives it through the membership writes and the create's `MemberArns`; no case there seeds an unregistered `ModeratorArns` entry, so nothing pins the current acceptance.

## Steps to Reproduce

1. chime-sdk-identity: CreateAppInstance, then CreateAppInstanceUser for alice only.
2. chime-sdk-messaging: POST /channels as alice with {"AppInstanceArn":..., "Name":"c", "ClientRequestToken":"t1", "ModeratorArns":["<app-instance-arn>/user/ghost"]} — an ARN inside the identity grammar that CreateAppInstanceUser never minted.
3. Observe HTTP 201 and a ChannelArn.
4. GET /channels/{ChannelArn}/moderators as alice — the ghost is listed as a moderator; GET /channels/{ChannelArn}/moderators/{ghost} reports it too.
5. Contrast the same request with the ghost in MemberArns instead: refused 403 Forbidden, 'An invalid app instance user ARN was supplied for the input parameter.' (src/ops/create_channel.rs:391-406 via src/state.rs:2504).
6. PUT /channels/{ChannelArn} with x-amz-chime-bearer = the ghost ARN: the is_moderator gate at src/ops/update_channel.rs:198 now passes for a principal no identity backs.
7. Regression check: a create whose ModeratorArns all name registered identities must keep succeeding and keep listing them (tests/all/channel_updates.rs, tests/all/moderated_channels_for_app_instance_user.rs).
