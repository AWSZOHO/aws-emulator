// SPDX-License-Identifier: CC0-1.0

//! The user-group fields of `ModifyServerlessCache`, and the sentences their combinations are
//! refused with.
//!
//! RULE: `RemoveUserGroup` ("if true, removes the user group associated with the serverless
//! cache") and `UserGroupId` ask for opposite ends of ONE association, so a request that names
//! both is refused as the incompatible combination it is — HTTP 400,
//! `InvalidParameterCombination` — and so is a removal from a cache that carries no association
//! at all, there being nothing for it to remove. Each refusal carries the sentence ElastiCache
//! words for it, which is wholly fixed text: the message is the whole difference a client
//! matching on the refusal sees. A refused modify leaves the cache exactly as it was, and the
//! removal of a group the cache DOES carry is served.
//!
//! The rows span what the rule generalises over: which of the two members is named, whether the
//! cache carries a group when the removal arrives, and the order the two are asked in — the
//! attach and the remove are walked in sequence over one cache, so each row is judged against
//! the association the one before it left.
//!
//! Every assertion goes over the wire through the same router the production emulator mounts;
//! nothing waits for a span, the changes the clock owes being settled through the store the
//! handlers read.

use crate::harness::{assert_refusal, params, settle_pending_changes, Emulator, Reply};

/// The cache every row of this suite modifies.
const CACHE: &str = "user-group-combination-cache";

/// The user group it is attached to.
const GROUP: &str = "combination-group";

/// How ElastiCache words a request that names both members. Written out rather than read from
/// the handler, so the sentence a client matches on is asserted and not merely restated.
const BOTH_AT_ONCE: &str = "Can't specify user-group-id and remove-user-group at the same time.";

/// How it words a removal from a cache that carries no association.
const NOTHING_TO_REMOVE: &str = "Serverless cache doesn't have any associated user group.";

/// `ModifyServerlessCache` for [`CACHE`] with `extra` beside the name.
async fn modify(emulator: &Emulator, extra: &[(&str, &str)]) -> Reply {
    let mut pairs = params(&[("ServerlessCacheName", CACHE)]);
    pairs.extend(params(extra));
    emulator.call("ModifyServerlessCache", &pairs).await
}

/// The user group [`CACHE`] carries, as `DescribeServerlessCaches` reports it.
async fn attached_group(emulator: &Emulator) -> Option<String> {
    let described = emulator
        .call(
            "DescribeServerlessCaches",
            &params(&[("ServerlessCacheName", CACHE)]),
        )
        .await;
    assert_eq!(
        described.status, 200,
        "DescribeServerlessCaches must answer 200, got {} {}",
        described.status, described.body
    );
    described.text("UserGroupId").map(str::to_string)
}

#[tokio::test]
async fn the_user_group_fields_of_a_modify_are_refused_in_the_services_own_words() {
    let emulator = Emulator::new();
    // A `default`-named user is what every user group needs, and the group is what the cache is
    // attached to.
    let created = emulator
        .call(
            "CreateUser",
            &params(&[
                ("UserId", "combination-default"),
                ("UserName", "default"),
                ("Engine", "redis"),
                ("AccessString", "on ~* +@all"),
                ("NoPasswordRequired", "true"),
            ]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "setup: CreateUser must answer 200, got {} {}",
        created.status, created.body
    );
    let created = emulator
        .call(
            "CreateUserGroup",
            &params(&[
                ("UserGroupId", GROUP),
                ("Engine", "redis"),
                ("UserIds.member.1", "combination-default"),
            ]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "setup: CreateUserGroup must answer 200, got {} {}",
        created.status, created.body
    );
    let created = emulator
        .call(
            "CreateServerlessCache",
            &params(&[("ServerlessCacheName", CACHE), ("Engine", "valkey")]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "setup: CreateServerlessCache must answer 200, got {} {}",
        created.status, created.body
    );
    settle_pending_changes(&emulator);

    /// One step: the case, what the modify names, and either the refusal it earns or the group
    /// the cache carries once it is served.
    type Step = (
        &'static str,
        &'static [(&'static str, &'static str)],
        Result<Option<&'static str>, &'static str>,
    );
    let steps: &[Step] = &[
        (
            "a removal from a cache that carries no group",
            &[("RemoveUserGroup", "true")],
            Err(NOTHING_TO_REMOVE),
        ),
        (
            "both members named on a cache that carries no group",
            &[("RemoveUserGroup", "true"), ("UserGroupId", GROUP)],
            Err(BOTH_AT_ONCE),
        ),
        (
            "the group attached",
            &[("UserGroupId", GROUP)],
            Ok(Some(GROUP)),
        ),
        (
            "both members named on a cache that carries one",
            &[("UserGroupId", GROUP), ("RemoveUserGroup", "true")],
            Err(BOTH_AT_ONCE),
        ),
        (
            "the removal the cache has something to serve",
            &[("RemoveUserGroup", "true")],
            Ok(None),
        ),
        (
            "the removal again, now that there is nothing to remove",
            &[("RemoveUserGroup", "true")],
            Err(NOTHING_TO_REMOVE),
        ),
    ];

    for (case, pairs, expected) in steps {
        let before = attached_group(&emulator).await;
        let reply = modify(&emulator, pairs).await;
        match expected {
            Err(message) => {
                assert_refusal(case, &reply, 400, "InvalidParameterCombination", message);
                assert_eq!(
                    attached_group(&emulator).await,
                    before,
                    "case {case:?}: a refused modify must leave the association it found"
                );
            }
            Ok(attached) => {
                assert_eq!(
                    reply.status, 200,
                    "case {case:?}: the modify must be served, got {} {}",
                    reply.status, reply.body
                );
                settle_pending_changes(&emulator);
                assert_eq!(
                    attached_group(&emulator).await.as_deref(),
                    *attached,
                    "case {case:?}: expected the cache to carry {attached:?}"
                );
            }
        }
    }
}
