// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what the MEMBERSHIP readers answer once a membership the channel
//! HELD has been removed again.
//!
//! RULE under test: after the channel has been resolved for the bearer and the bearer may
//! read it, a membership the channel does not hold at that instant — whether it never
//! existed or `DeleteChannelMembership` has just removed it — is refused as ACCESS, not
//! reported as an absent sub-resource: HTTP 403, `x-amzn-errortype` `ForbiddenException`,
//! `Code` `Forbidden` and this service's one access sentence, which interpolates nothing
//! from the request or the store. `DescribeChannelMembership` models both
//! `ForbiddenException` (403) and `NotFoundException` (404)
//! (`smithy_query(query="operation", operation="DescribeChannelMembership")`), so the model
//! bounds neither branch and the recorded answer settles which one a non-held membership
//! takes. `absent_channel_sub_resource.rs` pins the never-existed half of the same rule;
//! this suite pins the REMOVED half, where the very same read answered 200 moments before,
//! so the refusal has to be computed from the store rather than fixed to the path.
//!
//! Every case drives real HTTP through the production router — restJson1 both ways — and
//! the table spans what the rule generalises over: the channel's mode and privacy, the
//! removed membership's `Type`, the identity kind removed (a named app instance user, a
//! numbered one, an `AppInstanceBot`), who removed it (a moderator, or the member leaving
//! on its own account) and who reads it back (the creator-moderator or a remaining plain
//! member).

// ONE bearer-aware harness and ONE percent-encoder per test binary: this suite drives
// `channel_membership.rs`'s `Emulator` and `channel_messaging.rs`'s `@httpLabel` encoder
// rather than copying either.
use crate::channel_membership::{
    listed_members, Emulator, APP_INSTANCE, BOT, CREATOR, INSUFFICIENT_ACCESS, MEMBER, OUTSIDER,
};

/// One row: the channel the membership lives on, whose membership of which `Type` is
/// removed, who removes it and who reads it back afterwards.
struct Removal {
    label: &'static str,
    mode: &'static str,
    privacy: &'static str,
    /// The identity whose membership is added and then removed.
    leaver: String,
    /// `DEFAULT` or `HIDDEN` — the removed membership's `ChannelMembershipType`.
    kind: &'static str,
    /// `true` when the leaver removes its own membership, `false` when the
    /// creator-moderator removes it.
    self_removal: bool,
    /// The bearer the read-back is made as: a caller that may still read the channel.
    reader: &'static str,
}

#[tokio::test]
async fn a_removed_membership_is_refused_as_access_by_every_caller_that_may_read_the_channel() {
    let emulator = Emulator::new();
    // A numbered identity the shared harness registers, so one row names an app instance
    // user other than the two the suite's constants do.
    let numbered = format!("{APP_INSTANCE}/user/member1");

    let cases = [
        Removal {
            label: "a DEFAULT user removed by the creator from an unrestricted public channel",
            mode: "UNRESTRICTED",
            privacy: "PUBLIC",
            leaver: OUTSIDER.to_string(),
            kind: "DEFAULT",
            self_removal: false,
            reader: CREATOR,
        },
        Removal {
            label: "a HIDDEN numbered user removed by the creator from a restricted private \
                    channel, read back by a remaining member",
            mode: "RESTRICTED",
            privacy: "PRIVATE",
            leaver: numbered.clone(),
            kind: "HIDDEN",
            self_removal: false,
            reader: MEMBER,
        },
        Removal {
            label: "a bot that leaves an unrestricted private channel on its own account",
            mode: "UNRESTRICTED",
            privacy: "PRIVATE",
            leaver: BOT.to_string(),
            kind: "DEFAULT",
            self_removal: true,
            reader: CREATOR,
        },
        Removal {
            label: "a DEFAULT user that leaves a restricted public channel on its own account, \
                    read back by a remaining member",
            mode: "RESTRICTED",
            privacy: "PUBLIC",
            leaver: OUTSIDER.to_string(),
            kind: "DEFAULT",
            self_removal: true,
            reader: MEMBER,
        },
        Removal {
            label: "a HIDDEN bot removed by the creator from an unrestricted public channel",
            mode: "UNRESTRICTED",
            privacy: "PUBLIC",
            leaver: BOT.to_string(),
            kind: "HIDDEN",
            self_removal: false,
            reader: CREATOR,
        },
    ];

    for (index, case) in cases.iter().enumerate() {
        let label = case.label;
        let channel = emulator
            .channel(
                label,
                &format!("removed-member-chan-{index}"),
                case.mode,
                case.privacy,
            )
            .await;

        // The channel holds the creator (its first member and moderator), a plain member
        // that stays, and the leaver: so after the removal the channel still holds
        // memberships, and the refusal below cannot be the answer the path always gives.
        let stayer = emulator.add_member(CREATOR, &channel, MEMBER, "DEFAULT").await;
        assert_eq!(
            stayer.status, 201,
            "case {label:?}: seeding the remaining member must answer 201, got {} {:?}",
            stayer.status, stayer.body
        );
        let added = emulator
            .add_member(CREATOR, &channel, &case.leaver, case.kind)
            .await;
        assert_eq!(
            added.status, 201,
            "case {label:?}: seeding the leaver must answer 201, got {} {:?}",
            added.status, added.body
        );

        // Before the removal the same read is SERVED, with the membership's own `Type`.
        let before = emulator
            .describe_membership(case.reader, &channel, &case.leaver)
            .await;
        assert_eq!(
            before.status, 200,
            "case {label:?}: the held membership must answer 200, got {} {:?}",
            before.status, before.body
        );
        assert_eq!(
            before.body["ChannelMembership"]["Type"].as_str(),
            Some(case.kind),
            "case {label:?}: expected membership Type {:?}, got {:?}",
            case.kind,
            before.body["ChannelMembership"]
        );

        // A DEFAULT membership is listed by the unfiltered roster, a HIDDEN one only by the
        // roster that asks for that type: whichever lists the leaver must list it now.
        let filter = (case.kind == "HIDDEN").then_some("HIDDEN");
        let roster_before = emulator
            .list_memberships(case.reader, &channel, filter)
            .await;
        assert_eq!(
            roster_before.status, 200,
            "case {label:?}: ListChannelMemberships must answer 200, got {} {:?}",
            roster_before.status, roster_before.body
        );
        assert!(
            listed_members(&roster_before).contains(&case.leaver),
            "case {label:?}: the roster must list the leaver before the removal, got {:?}",
            listed_members(&roster_before)
        );

        let remover = if case.self_removal {
            case.leaver.as_str()
        } else {
            CREATOR
        };
        let removed = emulator.remove_member(remover, &channel, &case.leaver).await;
        assert_eq!(
            removed.status, 204,
            "case {label:?}: DeleteChannelMembership must answer 204, got {} {:?}",
            removed.status, removed.body
        );

        // The roster drops the leaver and keeps everyone else.
        let roster_after = emulator
            .list_memberships(case.reader, &channel, filter)
            .await;
        assert!(
            !listed_members(&roster_after).contains(&case.leaver),
            "case {label:?}: the roster must drop the leaver after the removal, got {:?}",
            listed_members(&roster_after)
        );

        // And the read of the membership the channel no longer holds is refused as ACCESS,
        // by a caller that may still read the channel.
        let after = emulator
            .describe_membership(case.reader, &channel, &case.leaver)
            .await;
        assert_eq!(
            after.status, 403,
            "case {label:?}: expected status 403, got {} {:?}",
            after.status, after.body
        );
        assert_eq!(
            after.error_type, "ForbiddenException",
            "case {label:?}: expected x-amzn-errortype \"ForbiddenException\", got {:?}",
            after.error_type
        );
        assert_eq!(
            after.error_code(),
            "ForbiddenException",
            "case {label:?}: expected __type \"ForbiddenException\", got {:?}",
            after.body
        );
        assert_eq!(
            after.body["Code"].as_str(),
            Some("Forbidden"),
            "case {label:?}: expected Code \"Forbidden\", got {:?}",
            after.body["Code"]
        );
        assert_eq!(
            after.error_message(),
            INSUFFICIENT_ACCESS,
            "case {label:?}: expected Message {INSUFFICIENT_ACCESS:?}, got {:?}",
            after.body
        );

        // The other half of the rule: the memberships the channel still holds are still
        // served to the same reader, so the 403 above is a decision made from the store.
        for still_held in [CREATOR, MEMBER] {
            let held = emulator
                .describe_membership(case.reader, &channel, still_held)
                .await;
            assert_eq!(
                held.status, 200,
                "case {label:?}: the membership of {still_held:?} must still answer 200, got {} \
                 {:?}",
                held.status, held.body
            );
        }
    }
}
