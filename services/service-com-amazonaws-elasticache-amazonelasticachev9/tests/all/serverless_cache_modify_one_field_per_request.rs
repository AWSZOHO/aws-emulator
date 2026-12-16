// SPDX-License-Identifier: CC0-1.0

//! One change per `ModifyServerlessCache`, and the sentence a request that asks for two of
//! them is refused with.
//!
//! RULE: a modify carries out ONE change to the serverless cache it addresses, so a request
//! that names more than one of the cache's modifiable attributes is refused as the
//! incompatible combination it is — HTTP 400, `InvalidParameterCombination`, with
//! ElastiCache's own wholly fixed sentence — and that count is a fact about WHICH members the
//! request carries, so it is answered before the values those members hold and before the
//! configuration the cache is running are read. Each attribute named on its own is served, so
//! what the refusals below report is the count rather than the member.
//!
//! An attribute is a modifiable member of
//! `smithy_query(query="operation", operation="ModifyServerlessCache")` —
//! `Description`, `CacheUsageLimits`, `SecurityGroupIds`, `SnapshotRetentionLimit`,
//! `DailySnapshotTime`, `Engine`, `MajorEngineVersion`, `UserGroupId`, `RemoveUserGroup` —
//! except that two pairs name ONE attribute between them: `UserGroupId` with
//! `RemoveUserGroup` are the two ends of the cache's single user-group association (naming
//! both has its own sentence), and `Engine` with `MajorEngineVersion` are the one engine line
//! the cache runs.
//!
//! The rows span what the rule generalises over: which attributes are named together, how
//! many of them, whether a named value is one the service would otherwise refuse, and which
//! member of a grouped pair carries the change.
//!
//! Every assertion goes over the wire through the same router the production emulator mounts;
//! nothing waits for a span, the changes the clock owes being settled through the store the
//! handlers read.

use crate::harness::{assert_refusal, params, settle_pending_changes, Emulator, Reply};

/// The cache every row of this suite addresses.
const CACHE: &str = "one-attribute-cache";

/// The user group the rows that name one attach to it.
const GROUP: &str = "one-attribute-group";

/// The description the cache is created with, which every refused modify must leave on it.
const BASELINE_DESCRIPTION: &str = "the one-attribute baseline";

/// How ElastiCache words a request that asks to change more than one attribute. Written out
/// here rather than read from the handler, so the sentence a client matches on is asserted
/// and not merely restated.
const ONE_FIELD: &str = "Serverless Cache modifications only support modifying one field per request.";

/// How it words a request naming the two ends of the user-group association.
const BOTH_USER_GROUP_MEMBERS: &str =
    "Can't specify user-group-id and remove-user-group at the same time.";

/// How it words a removal from a cache that carries no association.
const NOTHING_TO_REMOVE: &str = "Serverless cache doesn't have any associated user group.";

/// One row: what it is called, and the members it names beside the cache's own name.
type Row = (&'static str, &'static [(&'static str, &'static str)]);

/// One row of the served table: a [`Row`] with the `(element suffix, text)` the cache must
/// report once that change has been carried out.
type ServedRow = (
    &'static str,
    &'static [(&'static str, &'static str)],
    &'static str,
    &'static str,
);

/// One row of the precedence table: a [`Row`] with the sentence it is refused with.
type RefusedRow = (
    &'static str,
    &'static [(&'static str, &'static str)],
    &'static str,
);

/// `ModifyServerlessCache` for [`CACHE`] with `extra` beside the name.
async fn modify(emulator: &Emulator, extra: &[(String, String)]) -> Reply {
    let mut pairs = params(&[("ServerlessCacheName", CACHE)]);
    pairs.extend(extra.iter().cloned());
    emulator.call("ModifyServerlessCache", &pairs).await
}

/// `DescribeServerlessCaches` for [`CACHE`].
async fn describe(emulator: &Emulator) -> Reply {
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
    described
}

/// An emulator holding [`CACHE`] settled and usable, and a user group the rows can attach.
///
/// The CREATE takes every attribute at once — the one-change rule is the MODIFY's — so the
/// cache the rows are measured against carries a value for each of them.
async fn settled_cache() -> Emulator {
    let emulator = Emulator::new();
    let group = emulator
        .call(
            "CreateUserGroup",
            &params(&[
                ("UserGroupId", GROUP),
                ("Engine", "redis"),
                ("UserIds.member.1", "default"),
            ]),
        )
        .await;
    assert_eq!(
        group.status, 200,
        "setup: CreateUserGroup must answer 200, got {} {}",
        group.status, group.body
    );
    let created = emulator
        .call(
            "CreateServerlessCache",
            &params(&[
                ("ServerlessCacheName", CACHE),
                ("Engine", "valkey"),
                ("MajorEngineVersion", "8"),
                ("Description", BASELINE_DESCRIPTION),
                ("CacheUsageLimits.DataStorage.Unit", "GB"),
                ("CacheUsageLimits.DataStorage.Minimum", "1"),
                ("CacheUsageLimits.DataStorage.Maximum", "10"),
                ("CacheUsageLimits.ECPUPerSecond.Minimum", "1000"),
                ("CacheUsageLimits.ECPUPerSecond.Maximum", "5000"),
                ("SnapshotRetentionLimit", "7"),
                ("DailySnapshotTime", "03:00"),
            ]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "setup: CreateServerlessCache must answer 200, got {} {}",
        created.status, created.body
    );
    settle_pending_changes(&emulator);
    emulator
}

#[tokio::test]
async fn a_modify_naming_two_attributes_is_refused_for_the_count_and_changes_nothing() {
    let emulator = settled_cache().await;

    // The axis: which attributes are named together — settings, capacity, the engine line,
    // the user-group association — how many of them, and whether one of the values named is
    // itself one the service would refuse (the count is decided before any value is read, so
    // it answers that request too).
    let rows: &[Row] = &[
        (
            "the description with the user-group removal",
            &[
                ("Description", "a second description"),
                ("RemoveUserGroup", "true"),
            ],
        ),
        (
            "the user-group attach with the daily snapshot time",
            &[("UserGroupId", GROUP), ("DailySnapshotTime", "04:30")],
        ),
        (
            "the description with the retention limit",
            &[
                ("Description", "a second description"),
                ("SnapshotRetentionLimit", "1"),
            ],
        ),
        (
            "the two snapshot members, which are two attributes",
            &[
                ("SnapshotRetentionLimit", "35"),
                ("DailySnapshotTime", "23:59"),
            ],
        ),
        (
            "the capacity envelope with the daily snapshot time",
            &[
                ("CacheUsageLimits.ECPUPerSecond.Maximum", "9000"),
                ("DailySnapshotTime", "23:59"),
            ],
        ),
        (
            "the engine line with the description",
            &[
                ("Engine", "redis"),
                ("MajorEngineVersion", "7"),
                ("Description", "a second description"),
            ],
        ),
        (
            "the engine alone with the capacity envelope",
            &[
                ("Engine", "redis"),
                ("CacheUsageLimits.ECPUPerSecond.Maximum", "9000"),
            ],
        ),
        (
            "three attributes at once",
            &[
                ("Description", "a second description"),
                ("SnapshotRetentionLimit", "1"),
                ("DailySnapshotTime", "23:59"),
            ],
        ),
        (
            "a second attribute named with a value the service would refuse on its own",
            &[
                ("Description", "a second description"),
                // One past the documented maximum retention, which a modify naming it ALONE
                // is refused for as a bad parameter VALUE.
                ("SnapshotRetentionLimit", "36"),
            ],
        ),
    ];

    for (case, extra) in rows {
        let refused = modify(&emulator, &params(extra)).await;
        assert_refusal(case, &refused, 400, "InvalidParameterCombination", ONE_FIELD);
    }

    // The security group list is an attribute too, and its ids are Amazon EC2's to mint, so
    // this row asks that service for one rather than writing an id out.
    let group_id = emulator.security_group_named("one-attribute-group").await;
    let mut with_security_groups = params(&[("Description", "a second description")]);
    with_security_groups.push((
        "SecurityGroupIds.SecurityGroupId.1".to_string(),
        group_id.clone(),
    ));
    let refused = modify(&emulator, &with_security_groups).await;
    assert_refusal(
        "the security group list with the description",
        &refused,
        400,
        "InvalidParameterCombination",
        ONE_FIELD,
    );

    // And the same pair with a group id Amazon EC2 does NOT hold: the count is answered
    // before the groups another service holds are asked about, so this is the count's
    // refusal and not the bad-value one a list naming that group ALONE earns.
    let mut with_unknown_group = params(&[("Description", "a second description")]);
    with_unknown_group.push((
        "SecurityGroupIds.SecurityGroupId.1".to_string(),
        // An id of the shape EC2 mints, for a group this account never created.
        "sg-00000000000000000".to_string(),
    ));
    let refused = modify(&emulator, &with_unknown_group).await;
    assert_refusal(
        "the description with a security group no account holds",
        &refused,
        400,
        "InvalidParameterCombination",
        ONE_FIELD,
    );

    // Nothing any of those requests asked for happened: the cache still runs every value it
    // was created with, and carries no user group.
    let described = describe(&emulator).await;
    for (member, expected) in [
        ("Description", BASELINE_DESCRIPTION),
        ("Engine", "valkey"),
        ("MajorEngineVersion", "8"),
        ("SnapshotRetentionLimit", "7"),
        ("DailySnapshotTime", "03:00"),
        ("ECPUPerSecond/Maximum", "5000"),
    ] {
        assert_eq!(
            described.text(member),
            Some(expected),
            "a refused modify must leave {member} at {expected:?}, got {:?} ({})",
            described.text(member),
            described.body
        );
    }
    assert!(
        described.text("UserGroupId").is_none(),
        "a refused modify must not attach a user group, got {:?}",
        described.text("UserGroupId")
    );
    assert!(
        !described
            .all("SecurityGroupId")
            .contains(&group_id.as_str()),
        "a refused modify must not attach the security group it named, got {:?}",
        described.all("SecurityGroupId")
    );
}

#[tokio::test]
async fn each_attribute_named_on_its_own_is_served() {
    let emulator = settled_cache().await;

    // The counterpart of the table above: every attribute it names in a pair is served when
    // it is the ONLY one a request names, so those refusals report the count and not the
    // member. The rows walk one cache in sequence, each judged against what the one before
    // left; the engine line and the two user-group members are each ONE attribute, so each is
    // one row.
    let rows: &[ServedRow] = &[
        (
            "the description alone",
            &[("Description", "a second description")],
            "Description",
            "a second description",
        ),
        (
            "the retention limit alone",
            &[("SnapshotRetentionLimit", "35")],
            "SnapshotRetentionLimit",
            "35",
        ),
        (
            "the daily snapshot time alone",
            &[("DailySnapshotTime", "23:59")],
            "DailySnapshotTime",
            "23:59",
        ),
        (
            "the capacity envelope alone",
            &[("CacheUsageLimits.ECPUPerSecond.Maximum", "9000")],
            "ECPUPerSecond/Maximum",
            "9000",
        ),
        (
            "the engine line, which is one attribute",
            &[("Engine", "redis"), ("MajorEngineVersion", "7")],
            "MajorEngineVersion",
            "7",
        ),
        (
            "the user group attached",
            &[("UserGroupId", GROUP)],
            "UserGroupId",
            GROUP,
        ),
    ];

    for (case, extra, member, expected) in rows {
        let served = modify(&emulator, &params(extra)).await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: the modify must be served, got {} {}",
            served.status, served.body
        );
        settle_pending_changes(&emulator);
        let described = describe(&emulator).await;
        assert_eq!(
            described.text(member),
            Some(*expected),
            "case {case:?}: expected {member} {expected:?} read back, got {:?} ({})",
            described.text(member),
            described.body
        );
    }

    // The security group list, with the id its owner minted.
    let group_id = emulator.security_group_named("served-attribute-group").await;
    let only_security_groups = vec![(
        "SecurityGroupIds.SecurityGroupId.1".to_string(),
        group_id.clone(),
    )];
    let served = modify(&emulator, &only_security_groups).await;
    assert_eq!(
        served.status, 200,
        "case \"the security group list alone\": the modify must be served, got {} {}",
        served.status, served.body
    );
    settle_pending_changes(&emulator);
    assert_eq!(
        describe(&emulator).await.text("SecurityGroupId"),
        Some(group_id.as_str()),
        "case \"the security group list alone\": expected the group read back"
    );

    // And the removal of the group the attach above left on the cache.
    let served = modify(&emulator, &params(&[("RemoveUserGroup", "true")])).await;
    assert_eq!(
        served.status, 200,
        "case \"the user group removed\": the modify must be served, got {} {}",
        served.status, served.body
    );
    settle_pending_changes(&emulator);
    assert!(
        describe(&emulator).await.text("UserGroupId").is_none(),
        "case \"the user group removed\": the cache must carry no group afterwards"
    );
}

#[tokio::test]
async fn the_count_is_answered_before_the_state_of_the_association_it_names() {
    let emulator = settled_cache().await;

    // One association, three different faults, in the order the service decides them: naming
    // both of its members is a request about ONE attribute and keeps its own sentence; a
    // removal named ALONE is judged against the association the cache carries; and a removal
    // named BESIDE another attribute is refused for the count, before the association is
    // looked at at all. The cache carries no user group throughout, so the association-state
    // fault is owed by every one of these requests and only the second one reports it.
    let steps: &[RefusedRow] = &[
        (
            "both ends of the association",
            &[("UserGroupId", GROUP), ("RemoveUserGroup", "true")],
            BOTH_USER_GROUP_MEMBERS,
        ),
        (
            "the removal alone, with no group to remove",
            &[("RemoveUserGroup", "true")],
            NOTHING_TO_REMOVE,
        ),
        (
            "the removal beside the description",
            &[
                ("RemoveUserGroup", "true"),
                ("Description", "a second description"),
            ],
            ONE_FIELD,
        ),
        (
            "the removal beside the retention limit",
            &[("RemoveUserGroup", "true"), ("SnapshotRetentionLimit", "1")],
            ONE_FIELD,
        ),
        (
            "the attach beside the description, on a group the cache does not carry",
            &[
                ("UserGroupId", GROUP),
                ("Description", "a second description"),
            ],
            ONE_FIELD,
        ),
    ];

    for (case, extra, message) in steps {
        let refused = modify(&emulator, &params(extra)).await;
        assert_refusal(case, &refused, 400, "InvalidParameterCombination", message);
        let described = describe(&emulator).await;
        assert_eq!(
            described.text("Description"),
            Some(BASELINE_DESCRIPTION),
            "case {case:?}: a refused modify must leave the description it found, got {:?}",
            described.text("Description")
        );
        assert!(
            described.text("UserGroupId").is_none(),
            "case {case:?}: a refused modify must leave the cache without a group, got {:?}",
            described.text("UserGroupId")
        );
    }
}
