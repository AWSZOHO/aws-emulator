// SPDX-License-Identifier: CC0-1.0

//! WHICH addresses of a replication group the membership of the user group attached to it
//! governs.
//!
//! The rule under test: the user groups a replication group holds are the access control of
//! the CACHE, read at authentication time, so every address that group publishes for a client
//! to connect to judges an `AUTH` by the membership of the moment — the shard's writer
//! address, its reader address and each member node's own read address alike. A credential
//! that authenticates a member of the attached group is accepted at every one of them, the
//! IDENTICAL credential is refused at every one of them once `ModifyUserGroup` has withdrawn
//! that member, and it is accepted at every one of them again once the group holds the member
//! once more.
//!
//! The rows span what the rule generalises over: WHICH published address the session is
//! opened on (`NodeGroup$PrimaryEndpoint`, "the endpoint of the primary node in this node
//! group"; `NodeGroup$ReaderEndpoint`, the reader address of the same shard; and each
//! `NodeGroupMember$ReadEndpoint`, "the information required for client programs to connect
//! to a node for read operations" — one per member, so a two-member group publishes two) and
//! WHICH phase the membership is in (held, withdrawn, restored). The recorded revocation flow
//! — one credential, observed at the primary address alone — is one row of that class;
//! [`crate::rbac_revocation_flow`] drives that row's waits, and this suite is about the
//! addresses the membership it converged on reaches.
//!
//! Every assertion goes over the wire: the `awsQuery` router for the control plane, and a TLS
//! RESP session for the data plane, because a cache governed by RBAC encrypts in transit.
//! Nothing here sleeps: the clock's owed changes are waited for by looking again
//! ([`crate::harness::poll_until`]) under a deadline far above the span.

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::cache_data_plane::{command, open_tls_in_vpc, Resp};
use crate::harness::{params, poll_until, Emulator, Reply, REGION};

/// The user group that governs the cache, the replication group it is attached to, and the
/// member whose access is withdrawn and restored. The built-in `default` user stays in the
/// group throughout, because a user group "needs to contain a user with the user name
/// default".
const GROUP: &str = "every-endpoint-group";
/// See [`GROUP`].
const REPLICATION_GROUP: &str = "every-endpoint-rg";
/// See [`GROUP`].
const MEMBER: &str = "every-endpoint-member";

/// The credential the member authenticates with: the SAME string before the withdrawal and
/// after the restore, so what decides each session is the membership rather than the secret.
/// The shape the recorded flow generates — a URL-safe string longer than the minimum a
/// password has — as a fixture of this suite.
const SECRET: &str = "a-url-safe_fixture-for-every-endpoint";

/// The node type the group runs on; this suite is not about node types.
const NODE_TYPE: &str = "cache.t3.micro";

/// How many members the group holds, so it publishes a reader address and a read address per
/// member beside its writer address.
const MEMBERS: usize = 2;

/// The wire code an engine answers an `AUTH` it did not accept with.
const AUTH_REJECTED: &str = "WRONGPASS";

/// One address the group publishes: what to call it, and the `(address, port)` a client
/// dials.
struct Published {
    what: String,
    address: String,
    port: String,
}

/// Every address `described` publishes for a client to connect to: the shard's writer and
/// reader addresses, and each member's own read address.
fn published_endpoints(described: &Reply) -> Vec<Published> {
    let mut endpoints = Vec::new();
    for (what, element) in [
        ("the shard's primary endpoint", "NodeGroup/PrimaryEndpoint"),
        ("the shard's reader endpoint", "NodeGroup/ReaderEndpoint"),
    ] {
        let address = described
            .text(&format!("{element}/Address"))
            .unwrap_or_else(|| panic!("the group must publish {element}/Address, got {}", described.body))
            .to_string();
        let port = described
            .text(&format!("{element}/Port"))
            .unwrap_or_else(|| panic!("the group must publish {element}/Port, got {}", described.body))
            .to_string();
        endpoints.push(Published {
            what: what.to_string(),
            address,
            port,
        });
    }
    let members = described.all("NodeGroupMember/CacheClusterId");
    let addresses = described.all("NodeGroupMember/ReadEndpoint/Address");
    let ports = described.all("NodeGroupMember/ReadEndpoint/Port");
    assert_eq!(
        (members.len(), addresses.len(), ports.len()),
        (MEMBERS, MEMBERS, MEMBERS),
        "the group must publish a read endpoint for each of its {MEMBERS} members, got {}",
        described.body
    );
    for ((member, address), port) in members.iter().zip(addresses).zip(ports) {
        endpoints.push(Published {
            what: format!("the read endpoint of the member {member}"),
            address: address.to_string(),
            port: port.to_string(),
        });
    }
    endpoints
}

/// Read the user group back until the clock has carried it to `active` and its membership is
/// what `holds_the_member` says.
async fn user_group_settled(emulator: &Emulator, case: &str, holds_the_member: bool) {
    let described = poll_until(
        emulator,
        REGION,
        case,
        "the user group settling at active with the membership the change left",
        "DescribeUserGroups",
        &params(&[("UserGroupId", GROUP)]),
        |reply| {
            reply.text("member/Status") == Some(state::USER_STATUS_ACTIVE)
                && reply.all("UserIds/member").contains(&MEMBER) == holds_the_member
        },
    )
    .await;
    assert_eq!(
        described.text("member/Status"),
        Some(state::USER_STATUS_ACTIVE),
        "case {case:?}: the group must settle at {:?}, got {}",
        state::USER_STATUS_ACTIVE,
        described.body
    );
}

/// Open a TLS RESP session on `endpoint` and answer what `AUTH <member> <credential>` is
/// answered with there.
async fn authenticate(emulator: &Emulator, case: &str, endpoint: &Published, credential: &str) -> Resp {
    let what = format!("{case}: {}", endpoint.what);
    let mut session = open_tls_in_vpc(emulator, &what, &endpoint.address, &endpoint.port).await;
    let answered = command(&what, &mut session, &["AUTH", MEMBER, credential]).await;
    if answered == Resp::Status("OK".to_string()) {
        // An accepted session is a session that SERVES the member, which is what being
        // admitted means: the address answers its commands.
        let pinged = command(&what, &mut session, &["PING"]).await;
        assert_eq!(
            pinged,
            Resp::Status("PONG".to_string()),
            "case {case:?}: the session {} accepted must serve the member, got {pinged:?}",
            endpoint.what
        );
    }
    answered
}

#[tokio::test]
async fn every_address_the_group_publishes_judges_an_auth_by_the_attached_groups_membership() {
    let emulator = Emulator::new();

    let created = emulator
        .call(
            "CreateUser",
            &params(&[
                ("UserId", MEMBER),
                ("UserName", MEMBER),
                ("Engine", "redis"),
                ("AccessString", "on ~* +@all"),
                ("Passwords.member.1", SECRET),
            ]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "setup: CreateUser must answer 200, got {} {}",
        created.status, created.body
    );
    let grouped = emulator
        .call(
            "CreateUserGroup",
            &params(&[
                ("UserGroupId", GROUP),
                ("Engine", "redis"),
                ("UserIds.member.1", state::DEFAULT_USER_ID),
                ("UserIds.member.2", MEMBER),
            ]),
        )
        .await;
    assert_eq!(
        grouped.status, 200,
        "setup: CreateUserGroup must answer 200, got {} {}",
        grouped.status, grouped.body
    );
    user_group_settled(&emulator, "the group being created", true).await;

    // The replication group the client reaches the cache through, governed by that group and
    // encrypting in transit, with a second member so it publishes a reader address and a read
    // address per member beside its writer address.
    let group = emulator
        .call(
            "CreateReplicationGroup",
            &params(&[
                ("ReplicationGroupId", REPLICATION_GROUP),
                ("ReplicationGroupDescription", "an RBAC-governed group"),
                ("Engine", "redis"),
                ("CacheNodeType", NODE_TYPE),
                ("NumCacheClusters", &MEMBERS.to_string()),
                ("TransitEncryptionEnabled", "true"),
                ("UserGroupIds.member.1", GROUP),
            ]),
        )
        .await;
    assert_eq!(
        group.status, 200,
        "setup: CreateReplicationGroup must answer 200, got {} {}",
        group.status, group.body
    );
    let described = poll_until(
        &emulator,
        REGION,
        "the replication group being created",
        "the group settling at available with its members published",
        "DescribeReplicationGroups",
        &params(&[("ReplicationGroupId", REPLICATION_GROUP)]),
        |reply| {
            reply.text("ReplicationGroup/Status") == Some(state::STATUS_AVAILABLE)
                && reply.all("NodeGroupMember/ReadEndpoint/Address").len() == MEMBERS
        },
    )
    .await;
    assert!(
        described.all("UserGroupIds/member").contains(&GROUP),
        "setup: the group must report the user group it was created with, got {}",
        described.body
    );
    let endpoints = published_endpoints(&described);

    // Phase 1: the group holds the member, so every address it publishes admits that
    // member's credential — and refuses one the member does not hold, which is what makes
    // phase 2 about the membership rather than about the address answering nothing.
    for endpoint in &endpoints {
        let accepted = authenticate(&emulator, "the group holding the member", endpoint, SECRET).await;
        assert_eq!(
            accepted,
            Resp::Status("OK".to_string()),
            "case the group holding the member: {} must admit a member of the attached group, \
             got {accepted:?}",
            endpoint.what
        );
        let wrong = authenticate(
            &emulator,
            "a credential the member does not hold",
            endpoint,
            &format!("not-{SECRET}"),
        )
        .await;
        assert_eq!(
            wrong.error_code(),
            Some(AUTH_REJECTED),
            "case a credential the member does not hold: {} must refuse it {AUTH_REJECTED}, got \
             {wrong:?}",
            endpoint.what
        );
    }

    // Phase 2: the member is withdrawn from the group, and the IDENTICAL credential reaches
    // none of those addresses.
    let withdrawn = emulator
        .call(
            "ModifyUserGroup",
            &params(&[("UserGroupId", GROUP), ("UserIdsToRemove.member.1", MEMBER)]),
        )
        .await;
    assert_eq!(
        withdrawn.status, 200,
        "ModifyUserGroup must answer 200, got {} {}",
        withdrawn.status, withdrawn.body
    );
    user_group_settled(&emulator, "the member being withdrawn", false).await;
    for endpoint in &endpoints {
        let refused = authenticate(&emulator, "the member withdrawn", endpoint, SECRET).await;
        assert_eq!(
            refused.error_code(),
            Some(AUTH_REJECTED),
            "case the member withdrawn: {} must refuse the identical credential \
             {AUTH_REJECTED}, got {refused:?}",
            endpoint.what
        );
    }

    // Phase 3: the member is restored, and the IDENTICAL credential reaches every one of them
    // again.
    let restored = emulator
        .call(
            "ModifyUserGroup",
            &params(&[("UserGroupId", GROUP), ("UserIdsToAdd.member.1", MEMBER)]),
        )
        .await;
    assert_eq!(
        restored.status, 200,
        "ModifyUserGroup must answer 200, got {} {}",
        restored.status, restored.body
    );
    user_group_settled(&emulator, "the member being restored", true).await;
    for endpoint in &endpoints {
        let accepted = authenticate(&emulator, "the member restored", endpoint, SECRET).await;
        assert_eq!(
            accepted,
            Resp::Status("OK".to_string()),
            "case the member restored: {} must admit the identical credential again, got \
             {accepted:?}",
            endpoint.what
        );
    }
}
