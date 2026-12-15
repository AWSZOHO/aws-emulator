// SPDX-License-Identifier: CC0-1.0

//! What `UpdateConnectivity` admits as a cluster's NETWORK TYPE, and how it words
//! refusing anything else — driven end to end over the same `MultiServiceRouter` the
//! emulator serves from (the shared `kafka_harness`).
//!
//! RULE under test: the one move this operation makes on that member is onto the
//! network type a cluster is NOT brought up on, so `DUAL` is the only value it
//! admits and every other — inside the model's `NetworkType` enum or outside it — is
//! refused on the VALUE with HTTP 400 `BadRequestException` and the fixed sentence
//! stating that one move, naming `networkType` at fault. The value is judged BEFORE
//! the cluster's kind, state or version, so the two refusal classes are told apart
//! by their message: a bad value earns that sentence, and a `CurrentVersion` the
//! cluster does not hold earns the service's generic parameter sentence, which a
//! fresh read and a retry fix. A refused call is INERT — the cluster stays as it
//! was, at the version it was at, with no cluster operation started — and the value
//! this operation does admit is applied to either kind of cluster, serverless
//! included, since the network type is the one part of that surface both kinds
//! carry.
//!
//! The rows differ along what the rule generalises over: the VALUE submitted (a
//! value the model's enum does not name, the enum's other value, the value the
//! cluster is already on, a lower-case spelling of the admitted one), the KIND of
//! cluster it is submitted to, and which `CurrentVersion` the request quotes.

use serde_json::{json, Value};
use service_com_amazonaws_kafka_kafka::state::{
    BAD_REQUEST_MESSAGE, DEFAULT_NETWORK_TYPE, NETWORK_TYPE_MEMBER, UPDATED_NETWORK_TYPE,
    UPDATE_NETWORK_TYPE_MESSAGE,
};

use crate::kafka_harness::{
    hold_until, pct, poll_until_active, ClusterRequest, Emulator, Owed, Reply,
};

/// The sentence Amazon MSK answers a network type this operation cannot move a
/// cluster to, written out here rather than read from the service so a drift in its
/// own constant fails this suite.
const NETWORK_TYPE_SENTENCE: &str =
    "You can change the network type from IPv4 to DUAL only. No other values are supported.";

/// The generic parameter sentence the service reserves for the OTHER refusal class —
/// a `CurrentVersion` the cluster does not hold — written out for the same reason.
const PARAMETER_SENTENCE: &str = "One or more of the parameters are not valid.";

/// `PUT /v1/clusters/{ClusterArn}/connectivity`.
async fn update(emulator: &Emulator, arn: &str, body: Value) -> Reply {
    emulator
        .call(
            "PUT",
            &format!("/v1/clusters/{}/connectivity", pct(arn)),
            Some(body),
        )
        .await
}

/// The status, wire code, sentence and member-at-fault of `reply`.
fn facets(reply: &Reply) -> (u16, &str, &str, Option<&str>) {
    (
        reply.status,
        reply.error_code(),
        reply.error_message(),
        reply.at("/invalidParameter").as_str(),
    )
}

/// How many cluster operations `ListClusterOperationsV2` reports for `arn` — what a
/// row reads to show a refused call started none.
async fn operation_count(emulator: &Emulator, arn: &str) -> usize {
    let reply = emulator
        .call(
            "GET",
            &format!("/api/v2/clusters/{}/operations", pct(arn)),
            None,
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "expected ListClusterOperationsV2 to be served, got {} {}",
        reply.status, reply.body
    );
    reply
        .at("/clusterOperationInfoList")
        .as_array()
        .map(Vec::len)
        .unwrap_or_default()
}

/// Every value this operation does NOT admit, as `(case, the value as the request
/// spells it)`: a value the model's enum does not name at all, the value every
/// cluster is brought up on (which asks for no move), and a lower-case spelling of
/// the admitted one (the enum's values are the upper-case tokens the model names).
fn refused_values() -> Vec<(&'static str, &'static str)> {
    vec![
        ("outside the enum", "IPV6"),
        ("outside the enum, lower case", "ipv6"),
        ("the network type the cluster is already on", DEFAULT_NETWORK_TYPE),
        ("the admitted value, lower case", "dual"),
        ("empty", ""),
    ]
}

/// RULE: every value but the admitted one is refused on the VALUE, in the member's
/// own sentence, on either kind of cluster — and the refusal is inert.
#[tokio::test]
async fn a_network_type_the_update_cannot_move_a_cluster_to_is_refused_on_the_value() {
    // The two sentences are requirements, so the rows assert them as written out
    // above and these assertions hold the service's own constants to them.
    assert_eq!(
        UPDATE_NETWORK_TYPE_MESSAGE, NETWORK_TYPE_SENTENCE,
        "the network-type sentence must stay the one AWS answers, got \
         {UPDATE_NETWORK_TYPE_MESSAGE:?}"
    );
    assert_eq!(
        BAD_REQUEST_MESSAGE, PARAMETER_SENTENCE,
        "the generic parameter sentence must stay the one AWS answers, got \
         {BAD_REQUEST_MESSAGE:?}"
    );

    let emulator = Emulator::new();
    let provisioned = emulator
        .create_ok(&ClusterRequest::named("network-type-provisioned"))
        .await;
    let provisioned_version =
        poll_until_active(&emulator, &provisioned, "the provisioned cluster").await;
    let serverless = emulator
        .create_serverless_ok(
            "network-type-serverless",
            &[vec!["subnet-0a1b2c3d", "subnet-1a2b3c4d"]],
            None,
        )
        .await;
    hold_until(&emulator, Owed::ClusterActivation(&serverless), std::time::Duration::ZERO);
    let serverless_version = emulator
        .describe_v2(&serverless)
        .await
        .at("/clusterInfo/currentVersion")
        .as_str()
        .unwrap_or_else(|| panic!("the serverless cluster reported no currentVersion"))
        .to_string();

    for (kind, arn, version) in [
        ("provisioned", &provisioned, &provisioned_version),
        ("serverless", &serverless, &serverless_version),
    ] {
        let operations_before = operation_count(&emulator, arn).await;
        for (value_case, value) in refused_values() {
            let case = format!("{kind}/{value_case}");
            let reply = update(
                &emulator,
                arn,
                json!({
                    "currentVersion": version,
                    "connectivityInfo": { NETWORK_TYPE_MEMBER: value },
                }),
            )
            .await;
            assert_eq!(
                facets(&reply),
                (
                    400,
                    "BadRequestException",
                    NETWORK_TYPE_SENTENCE,
                    Some(NETWORK_TYPE_MEMBER)
                ),
                "case {case:?}: expected the network-type refusal, got {} {}",
                reply.status,
                reply.body
            );
        }

        // INERT: the refusals changed nothing — the cluster is still ACTIVE at the
        // version it was at, still on the network type it came up on, and no
        // cluster operation was started.
        let described = emulator.describe_v2(arn).await;
        assert_eq!(
            (
                described.at("/clusterInfo/state").as_str(),
                described.at("/clusterInfo/currentVersion").as_str(),
            ),
            (Some("ACTIVE"), Some(version.as_str())),
            "case {kind:?}: the refusals must have left the cluster where it was, got {}",
            described.body
        );
        assert_eq!(
            reported_network_type(&described, kind),
            DEFAULT_NETWORK_TYPE,
            "case {kind:?}: the refusals must have left the network type where it was, got {}",
            described.body
        );
        assert_eq!(
            operation_count(&emulator, arn).await,
            operations_before,
            "case {kind:?}: a refused update must start no cluster operation"
        );
    }

    // The OTHER refusal class, told apart by its message: the value this operation
    // does admit, quoted against a version the cluster does not hold.
    for (kind, arn, version) in [
        ("provisioned", &provisioned, &provisioned_version),
        ("serverless", &serverless, &serverless_version),
    ] {
        let stale = update(
            &emulator,
            arn,
            json!({
                "currentVersion": format!("{version}0"),
                "connectivityInfo": { NETWORK_TYPE_MEMBER: UPDATED_NETWORK_TYPE },
            }),
        )
        .await;
        assert_eq!(
            (stale.status, stale.error_code(), stale.error_message()),
            (400, "BadRequestException", PARAMETER_SENTENCE),
            "case {kind:?}/a stale currentVersion: expected the generic parameter refusal, got \
             {} {}",
            stale.status,
            stale.body
        );
    }
}

/// RULE: the value this operation DOES admit is applied to either kind of cluster —
/// the network type is the one part of the connectivity surface both kinds carry —
/// and the reader reports it once the clock makes the operation due.
#[tokio::test]
async fn the_admitted_network_type_is_applied_to_either_kind_of_cluster() {
    let emulator = Emulator::new();
    let provisioned = emulator
        .create_ok(&ClusterRequest::named("network-type-applied-provisioned"))
        .await;
    let provisioned_version =
        poll_until_active(&emulator, &provisioned, "the provisioned cluster").await;
    let serverless = emulator
        .create_serverless_ok(
            "network-type-applied-serverless",
            &[vec!["subnet-0a1b2c3d"]],
            None,
        )
        .await;
    hold_until(&emulator, Owed::ClusterActivation(&serverless), std::time::Duration::ZERO);
    let serverless_version = emulator
        .describe_v2(&serverless)
        .await
        .at("/clusterInfo/currentVersion")
        .as_str()
        .unwrap_or_else(|| panic!("the serverless cluster reported no currentVersion"))
        .to_string();

    for (kind, arn, version) in [
        ("provisioned", &provisioned, &provisioned_version),
        ("serverless", &serverless, &serverless_version),
    ] {
        let accepted = update(
            &emulator,
            arn,
            json!({
                "currentVersion": version,
                "connectivityInfo": { NETWORK_TYPE_MEMBER: UPDATED_NETWORK_TYPE },
            }),
        )
        .await;
        assert_eq!(
            accepted.status, 200,
            "case {kind:?}: expected the admitted network type to be accepted, got {} {}",
            accepted.status, accepted.body
        );
        assert!(
            accepted.at("/clusterOperationArn").as_str().is_some(),
            "case {kind:?}: an accepted update must answer with the operation it started, got {}",
            accepted.body
        );

        // Nothing waits out the span: the instant the change comes due is a stored
        // field, so the row makes it due and the next read materialises it.
        hold_until(&emulator, Owed::ClusterUpdate(arn), std::time::Duration::ZERO);
        let described = emulator.describe_v2(arn).await;
        assert_eq!(
            reported_network_type(&described, kind),
            UPDATED_NETWORK_TYPE,
            "case {kind:?}: the applied network type must read back, got {}",
            described.body
        );
        assert_eq!(
            described.at("/clusterInfo/state").as_str(),
            Some("ACTIVE"),
            "case {kind:?}: the cluster must be ACTIVE once the change has landed, got {}",
            described.body
        );
    }
}

/// The network type `DescribeClusterV2` reports for a cluster of `kind`: each kind
/// carries the member under its own arm of the `Cluster` shape.
///
/// A reader that carries no member for it reports a cluster running the documented
/// default ("By default, a cluster uses the IPv4 network type"), so that is what
/// this reads such an answer as; whether every read spells the default out is
/// another suite's subject.
fn reported_network_type(described: &Reply, kind: &str) -> String {
    let pointer = match kind {
        "serverless" => "/clusterInfo/serverless/connectivityInfo/networkType",
        _ => "/clusterInfo/provisioned/brokerNodeGroupInfo/connectivityInfo/networkType",
    };
    described
        .at(pointer)
        .as_str()
        .unwrap_or(DEFAULT_NETWORK_TYPE)
        .to_string()
}
