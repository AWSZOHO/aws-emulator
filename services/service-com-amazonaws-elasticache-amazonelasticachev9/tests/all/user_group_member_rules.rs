// SPDX-License-Identifier: CC0-1.0

//! Which users a user group may hold: one user name per membership, and one ENGINE across it.
//!
//! RULE 1 — a user NAME is what the engine's ACL calls a member of a group by, so a membership
//! that would hold one name twice names no single member and is refused: HTTP 400,
//! `DuplicateUserName`, with the sentence ElastiCache words for the GROUP-level conflict, whose
//! one variable part is the shared user name ("User group can't contain users with the same user
//! name. Found conflict for <user name>."). It is the membership the call would LEAVE that is
//! judged, so the create that builds one and the modify that changes one answer the same
//! sentence, and the group is left exactly as it was.
//!
//! RULE 2 — a user group lists ONE engine (`CreateUserGroup$Engine`, "the options are valkey or
//! redis") and so does every user (`CreateUser$Engine`); the access control of one engine does
//! not carry the users of the other, so a member whose engine is not the group's is refused:
//! HTTP 400, `InvalidParameterValue`, naming the member's engine, the offending user id and the
//! group's engine. Again on the create and on the modify, and again the group is left untouched
//! — the refused create leaves no group at all and the refused modify leaves the member list it
//! found.
//!
//! The rows span what each rule generalises over: WHICH name is the shared one (a name of the
//! caller's choosing and the `default` name every group must carry), which POSITION in the
//! member list carries it, whether the same user is named twice or two users share one name, and
//! — for rule 2 — which engine the group lists and which engine the member carries, each way
//! round, beside the matching pairs that must be accepted.
//!
//! Every assertion goes over the wire through the same router the production emulator mounts.

use crate::harness::{assert_refusal, params, settle_pending_changes, Emulator, Reply};

/// A password long enough for the published length rule; its only role here is to be a password.
const PASSWORD: &str = "aVeryLongPassword1";

/// How ElastiCache words the group-level user-name conflict. Written out rather than read from
/// the handler's own helper, so the sentence a client matches on is asserted and not merely
/// restated.
fn duplicate_user_name(user_name: &str) -> String {
    format!("User group can't contain users with the same user name. Found conflict for {user_name}.")
}

/// How it words a member whose engine is not the group's.
fn cross_engine(user_engine: &str, user_id: &str, group_engine: &str) -> String {
    format!("{user_engine} user {user_id} cannot be added to user group with engine {group_engine}")
}

/// Create one user, listed for `engine` and carrying `name` as its user name.
async fn create_user(emulator: &Emulator, id: &str, name: &str, engine: &str) -> Reply {
    let created = emulator
        .call(
            "CreateUser",
            &params(&[
                ("UserId", id),
                ("UserName", name),
                ("Engine", engine),
                ("AccessString", "on ~* +@all"),
                ("Passwords.member.1", PASSWORD),
            ]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "setup: CreateUser {id} must answer 200, got {} {}",
        created.status, created.body
    );
    created
}

/// `CreateUserGroup` for `group_id`, listed for `engine`, over the members `user_ids` in order.
async fn create_group(emulator: &Emulator, group_id: &str, engine: &str, user_ids: &[&str]) -> Reply {
    let mut request = params(&[("UserGroupId", group_id), ("Engine", engine)]);
    for (index, user_id) in user_ids.iter().enumerate() {
        request.extend(params(&[(
            format!("UserIds.member.{}", index + 1).as_str(),
            user_id,
        )]));
    }
    emulator.call("CreateUserGroup", &request).await
}

/// The members `DescribeUserGroups` reports for `group_id`, and `None` for a group it holds none
/// of at all.
async fn members_of(emulator: &Emulator, group_id: &str) -> Option<Vec<String>> {
    let described = emulator
        .call("DescribeUserGroups", &params(&[("UserGroupId", group_id)]))
        .await;
    (described.status == 200).then(|| {
        described
            .all("UserIds/member")
            .into_iter()
            .map(str::to_string)
            .collect()
    })
}

/// Settle the change the clock owes a just-created group and read it back `active`, which is
/// the status a modify is admitted in. Nothing waits for a span: the outstanding change is made
/// due and materialised through the same store the handlers read.
async fn active_group(emulator: &Emulator, case: &str, group_id: &str) -> Reply {
    settle_pending_changes(emulator);
    let described = emulator
        .call("DescribeUserGroups", &params(&[("UserGroupId", group_id)]))
        .await;
    assert_eq!(
        described.text("Status"),
        Some("active"),
        "case {case:?}: the user group {group_id} must settle at active, got {} {}",
        described.status,
        described.body
    );
    described
}

#[tokio::test]
async fn two_members_sharing_one_user_name_are_refused_as_a_group_level_conflict() {
    let emulator = Emulator::new();
    // The users: two pairs that share a name — one a name of the caller's choosing, one the
    // `default` name every group has to carry — and one member that shares with nobody.
    for (id, name) in [
        ("own-default", "default"),
        ("second-default", "default"),
        ("shared-one", "orders-reader"),
        ("shared-two", "orders-reader"),
        ("unique-one", "unique-name"),
    ] {
        create_user(&emulator, id, name, "redis").await;
    }

    // Each row: the case, the members a create names, and the user name the refusal must report.
    let rows: &[(&str, &[&str], &str)] = &[
        (
            "two users sharing a name of the caller's choosing",
            &["own-default", "shared-one", "shared-two"],
            "orders-reader",
        ),
        (
            "the shared name in the first two positions",
            &["shared-one", "shared-two", "own-default"],
            "orders-reader",
        ),
        (
            "two users sharing the default name",
            &["own-default", "second-default"],
            "default",
        ),
        (
            "one user named twice",
            &["own-default", "unique-one", "unique-one"],
            "unique-name",
        ),
        (
            "one user named twice in another letter case",
            &["own-default", "Unique-One", "unique-one"],
            "unique-name",
        ),
    ];

    for (index, (case, members, shared)) in rows.iter().enumerate() {
        let group_id = format!("conflict-{index}");
        let reply = create_group(&emulator, &group_id, "redis", members).await;
        assert_refusal(
            case,
            &reply,
            400,
            "DuplicateUserName",
            &duplicate_user_name(shared),
        );
        assert_eq!(
            members_of(&emulator, &group_id).await,
            None,
            "case {case:?}: a refused create must leave no group behind"
        );
    }

    // The boundary: a membership in which every name is held once is accepted, and reads back
    // with the members it was given.
    let accepted = create_group(
        &emulator,
        "no-conflict",
        "redis",
        &["own-default", "shared-one", "unique-one"],
    )
    .await;
    assert_eq!(
        accepted.status, 200,
        "a membership with one name each must be accepted, got {} {}",
        accepted.status, accepted.body
    );
    assert_eq!(
        members_of(&emulator, "no-conflict").await,
        Some(vec![
            "own-default".to_string(),
            "shared-one".to_string(),
            "unique-one".to_string()
        ]),
        "the stored membership must be the one the create was given"
    );

    // And the modify answers the same conflict over the membership it would LEAVE, with the
    // group's member list unchanged.
    active_group(&emulator, "the group settling", "no-conflict").await;
    let modified = emulator
        .call(
            "ModifyUserGroup",
            &params(&[
                ("UserGroupId", "no-conflict"),
                ("UserIdsToAdd.member.1", "shared-two"),
            ]),
        )
        .await;
    assert_refusal(
        "adding a user whose name the group already holds",
        &modified,
        400,
        "DuplicateUserName",
        &duplicate_user_name("orders-reader"),
    );
    assert_eq!(
        members_of(&emulator, "no-conflict").await,
        Some(vec![
            "own-default".to_string(),
            "shared-one".to_string(),
            "unique-one".to_string()
        ]),
        "a refused modify must leave the membership it found"
    );
}

#[tokio::test]
async fn a_member_of_another_engine_is_refused_on_the_create_and_on_the_modify() {
    let emulator = Emulator::new();
    // One `default`-named user per engine, because every group needs one, plus a plain member of
    // each engine to cross with the other engine's group.
    for (id, name, engine) in [
        ("redis-default", "default", "redis"),
        ("valkey-default", "default", "valkey"),
        ("redis-member", "redis-member", "redis"),
        ("valkey-member", "valkey-member", "valkey"),
    ] {
        create_user(&emulator, id, name, engine).await;
    }

    // Each row: the case, the group's engine, its members, and the refusal — the member's engine
    // in prose, the offending id and the group's engine — or `None` for a membership whose
    // engines all agree.
    struct Row {
        case: &'static str,
        group_id: &'static str,
        engine: &'static str,
        members: &'static [&'static str],
        refused: Option<(&'static str, &'static str, &'static str)>,
    }
    let rows: &[Row] = &[
        Row {
            case: "a valkey user in a redis group",
            group_id: "redis-group-crossed",
            engine: "redis",
            members: &["redis-default", "valkey-member"],
            refused: Some(("Valkey", "valkey-member", "Redis")),
        },
        Row {
            case: "a redis user in a valkey group",
            group_id: "valkey-group-crossed",
            engine: "valkey",
            members: &["valkey-default", "redis-member"],
            refused: Some(("Redis", "redis-member", "Valkey")),
        },
        Row {
            case: "the crossed member first in the list",
            group_id: "redis-group-crossed-first",
            engine: "redis",
            members: &["valkey-member", "redis-default"],
            refused: Some(("Valkey", "valkey-member", "Redis")),
        },
        Row {
            case: "a redis group of redis users",
            group_id: "redis-group",
            engine: "redis",
            members: &["redis-default", "redis-member"],
            refused: None,
        },
        Row {
            case: "a valkey group of valkey users",
            group_id: "valkey-group",
            engine: "valkey",
            members: &["valkey-default", "valkey-member"],
            refused: None,
        },
    ];

    for row in rows {
        let reply = create_group(&emulator, row.group_id, row.engine, row.members).await;
        match row.refused {
            Some((user_engine, user_id, group_engine)) => {
                assert_refusal(
                    row.case,
                    &reply,
                    400,
                    "InvalidParameterValue",
                    &cross_engine(user_engine, user_id, group_engine),
                );
                assert_eq!(
                    members_of(&emulator, row.group_id).await,
                    None,
                    "case {:?}: a refused create must leave no group behind",
                    row.case
                );
            }
            None => assert_eq!(
                reply.status, 200,
                "case {:?}: a membership of the group's own engine must be accepted, got {} {}",
                row.case, reply.status, reply.body
            ),
        }
    }

    // The boundary of rule 2: the BUILT-IN `default` user is not a user created for an engine of
    // the caller's choosing — it is the `default`-named member a group gets when the caller
    // brings none of its own — so a user group of EITHER engine may hold it.
    for (case, group_id, engine) in [
        ("the built-in user in a redis group", "built-in-redis", "redis"),
        (
            "the built-in user in a valkey group",
            "built-in-valkey",
            "valkey",
        ),
    ] {
        let reply = create_group(&emulator, group_id, engine, &["default"]).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: the built-in user must be admitted, got {} {}",
            reply.status, reply.body
        );
        assert_eq!(
            members_of(&emulator, group_id).await,
            Some(vec!["default".to_string()]),
            "case {case:?}: the group must hold the built-in user"
        );
    }

    // And the modify refuses the same crossing, leaving the member list it found.
    for (case, group_id, add, refusal) in [
        (
            "adding a valkey user to a redis group",
            "redis-group",
            "valkey-member",
            ("Valkey", "valkey-member", "Redis"),
        ),
        (
            "adding a redis user to a valkey group",
            "valkey-group",
            "redis-member",
            ("Redis", "redis-member", "Valkey"),
        ),
    ] {
        let before = members_of(&emulator, group_id).await;
        active_group(&emulator, case, group_id).await;
        let modified = emulator
            .call(
                "ModifyUserGroup",
                &params(&[
                    ("UserGroupId", group_id),
                    ("UserIdsToAdd.member.1", add),
                ]),
            )
            .await;
        let (user_engine, user_id, group_engine) = refusal;
        assert_refusal(
            case,
            &modified,
            400,
            "InvalidParameterValue",
            &cross_engine(user_engine, user_id, group_engine),
        );
        assert_eq!(
            members_of(&emulator, group_id).await,
            before,
            "case {case:?}: a refused modify must leave the membership it found"
        );
    }
}
