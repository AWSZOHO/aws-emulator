// SPDX-License-Identifier: CC0-1.0

//! `UpdateCluster`, end to end over the restJson1 wire.
//!
//! Every test drives the service the way a client does — through
//! `MultiServiceRouter::dispatch` with real HTTP requests — so what is asserted
//! is the emulator's wire behaviour, not an internal function's return value.
//!
//! The clusters the rows change are created through `CreateCluster`, so every id
//! here is an id the store really minted.
//!
//! The rules these suites assert, each over a table that spans its class:
//!
//! 1. An update writes exactly the members the request CARRIES and leaves every
//!    other stored member — "Include this parameter only if you want to change
//!    the current ..." on `Name` and on `NetworkSettings$DefaultRoute` —
//!    answers HTTP 202, and what it answers is what a later `DescribeCluster`
//!    reports back out of the store.
//! 2. A request the service cannot apply is refused with the modelled error for
//!    its class and NOTHING is written: a `ClusterId` the store holds no cluster
//!    for is the modelled 400 `BadRequestException` (this operation models no
//!    404), a `Name` another cluster of the account holds is 409
//!    `ConflictException`, a `Name` or an `InterfaceMappings` list outside
//!    the lengths the store keeps is 400 `BadRequestException`, and a request
//!    that names no interface network mapping for an `ON_PREMISES` cluster is
//!    400 `BadRequestException` with the fixed sentence of that class.

use serde_json::{json, Value};
use service_com_amazonaws_medialive_medialive::state::{
    CLUSTER_NEEDS_AN_INTERFACE_MAPPING_MESSAGE, MAX_CLUSTER_INTERFACE_MAPPINGS,
    MAX_RESOURCE_NAME_LEN,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::channel_lifecycle::wait_for_the_clock;
use crate::support::resolved_network_ids;
use crate::wire::{
    call, chosen_length_message, error_code, error_message, medialive, ACCOUNT,
};

/// The cluster collection URI `CreateCluster` is bound to
/// (`smithy_query(query="operation",operation="CreateCluster")`: POST
/// /prod/clusters).
const CLUSTERS: &str = "/prod/clusters";

/// The only `ClusterType` the model declares
/// (`smithy_query(query="shape",shape="ClusterType")`: ON_PREMISES).
const ON_PREMISES: &str = "ON_PREMISES";

/// The `ClusterState` a cluster has reached once the clock has made its creation
/// due (`smithy_query(query="shape",shape="ClusterState")`: ACTIVE among them).
const ACTIVE: &str = "ACTIVE";

/// `CreateCluster` with `body`, asserted to have been accepted, answering the
/// created cluster.
async fn create(router: &MultiServiceRouter, case: &str, body: Value) -> Value {
    let (status, cluster) = call(router, "POST", CLUSTERS, Some(body)).await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateCluster: expected 201, got {status}: {cluster}"
    );
    cluster
}

/// One `UpdateCluster` call
/// (`smithy_query(query="operation",operation="UpdateCluster")`: `PUT
/// /prod/clusters/{ClusterId}`).
async fn update(router: &MultiServiceRouter, id: &str, body: Value) -> (u16, Value) {
    call(router, "PUT", &format!("{CLUSTERS}/{id}"), Some(body)).await
}

/// The cluster an update reports, with the update itself asserted to have
/// succeeded. `202 Accepted` is the status the recorded service answers an
/// accepted cluster update with: the update is asynchronous, so the caller is
/// told it was accepted rather than done.
async fn updated(router: &MultiServiceRouter, case: &str, id: &str, body: Value) -> Value {
    let (status, cluster) = update(router, id, body).await;
    assert_eq!(
        status, 202,
        "case {case:?}: UpdateCluster: expected 202, got {status}: {cluster}"
    );
    cluster
}

/// The cluster `DescribeCluster` reports, asserted to be readable.
async fn described(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let (status, cluster) = call(router, "GET", &format!("{CLUSTERS}/{id}"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeCluster: expected 200, got {status}: {cluster}"
    );
    cluster
}

/// The `Id` a cluster response reports, which the store minted.
fn id_of(case: &str, cluster: &Value) -> String {
    cluster["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a minted cluster id, got {cluster}"))
        .to_string()
}

/// `count` `InterfaceMapping` entries, each naming its own logical interface and
/// network, for the rows that vary the length of the list.
///
/// The network each entry names is SPELLED here and turned into a network this
/// account really holds by [`resolved_network_ids`], because a mapping may only
/// name a network of the account.
fn mappings(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| {
                json!({
                    "logicalInterfaceName": format!("if-{index}"),
                    "networkId": format!("net-{index}"),
                })
            })
            .collect(),
    )
}

/// The IAM role every row stores, so the member `UpdateClusterResponse` does not
/// declare can be shown to survive an update.
fn role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/MediaLiveAnywhere")
}

/// A `CreateCluster` body for a cluster named `name` that is mapped onto a
/// network of this account.
///
/// A cluster of type `ON_PREMISES` keeps at least one interface network mapping
/// (see [`an_update_keeps_an_on_premises_cluster_mapped`]), so a row whose rule
/// is about something else — a name's uniqueness, a name's length — starts from
/// a cluster that has one.
async fn mapped_cluster_body(router: &MultiServiceRouter, name: &str) -> Value {
    resolved_network_ids(
        router,
        json!({
            "name": name,
            "clusterType": ON_PREMISES,
            "networkSettings": { "interfaceMappings": mappings(1) },
        }),
    )
    .await
}

/// An update body that renames the cluster to `name` and re-states the one
/// interface mapping a `mapped_cluster_body` cluster was created with.
///
/// An update of an `ON_PREMISES` cluster has to NAME at least one interface
/// network mapping (see [`an_update_keeps_an_on_premises_cluster_mapped`]), so a
/// row whose rule is about something else — a name's uniqueness, a name's
/// length — carries the mapping list beside the member it is really about.
async fn renaming(router: &MultiServiceRouter, name: &str) -> Value {
    resolved_network_ids(
        router,
        json!({
            "name": name,
            "networkSettings": { "interfaceMappings": mappings(1) },
        }),
    )
    .await
}

/// One row of the update table: the case, the `networkSettings` the cluster is
/// created with, the update's request body, and the `name` and `networkSettings`
/// expected afterwards.
type UpdateRow = (&'static str, Value, Value, Value, Value);

/// Rule: an update writes exactly the members the request carries and leaves
/// every other stored member — including the ones no update request can name at
/// all — and what the update answers is what a later describe reports.
///
/// The rows differ along WHICH members the request carries beside the mapping
/// list every accepted update names (the name, the default route, both, neither)
/// and along the length of the mapping list the update stores (kept, grown,
/// shortened), because that is what the rule generalises over; the members
/// themselves are the model's own
/// (`smithy_query(query="shape",shape="ClusterNetworkSettingsUpdateRequest")`).
#[tokio::test]
async fn an_update_writes_the_members_it_carries() {
    let one_mapping = json!([{ "logicalInterfaceName": "primary", "networkId": "net-1" }]);
    let rows: [UpdateRow; 8] = [
        (
            "a rename beside the mappings the update re-states",
            json!({ "defaultRoute": "net-1", "interfaceMappings": one_mapping }),
            json!({
                "name": "renamed",
                "networkSettings": { "interfaceMappings": one_mapping },
            }),
            json!("renamed"),
            json!({ "defaultRoute": "net-1", "interfaceMappings": one_mapping }),
        ),
        (
            "the default route beside them",
            json!({ "defaultRoute": "net-1", "interfaceMappings": one_mapping }),
            json!({
                "networkSettings": {
                    "defaultRoute": "net-2",
                    "interfaceMappings": one_mapping,
                }
            }),
            json!("under-test"),
            json!({ "defaultRoute": "net-2", "interfaceMappings": one_mapping }),
        ),
        (
            "a longer mapping list",
            json!({ "defaultRoute": "net-1", "interfaceMappings": one_mapping }),
            json!({ "networkSettings": { "interfaceMappings": mappings(3) } }),
            json!("under-test"),
            json!({ "defaultRoute": "net-1", "interfaceMappings": mappings(3) }),
        ),
        (
            // An `ON_PREMISES` cluster keeps at least one interface mapping, so
            // a shorter list is what an update may ask for — emptying it is
            // refused (see `an_update_keeps_an_on_premises_cluster_mapped`).
            "a shorter mapping list",
            json!({ "defaultRoute": "net-1", "interfaceMappings": mappings(2) }),
            json!({ "networkSettings": { "interfaceMappings": mappings(1) } }),
            json!("under-test"),
            json!({ "defaultRoute": "net-1", "interfaceMappings": mappings(1) }),
        ),
        (
            "both network members at once",
            json!({ "defaultRoute": "net-1", "interfaceMappings": one_mapping }),
            json!({
                "networkSettings": {
                    "defaultRoute": "net-7",
                    "interfaceMappings": mappings(2),
                }
            }),
            json!("under-test"),
            json!({ "defaultRoute": "net-7", "interfaceMappings": mappings(2) }),
        ),
        (
            "a name and the network settings at once",
            json!({ "defaultRoute": "net-1", "interfaceMappings": one_mapping }),
            json!({
                "name": "renamed-and-rewired",
                "networkSettings": { "defaultRoute": "net-3", "interfaceMappings": mappings(1) },
            }),
            json!("renamed-and-rewired"),
            json!({ "defaultRoute": "net-3", "interfaceMappings": mappings(1) }),
        ),
        (
            // The smallest accepted request: it re-states the mapping list the
            // cluster already carries and names nothing else, so nothing moves.
            "the stored mappings re-stated and nothing else",
            json!({ "defaultRoute": "net-1", "interfaceMappings": one_mapping }),
            json!({ "networkSettings": { "interfaceMappings": one_mapping } }),
            json!("under-test"),
            json!({ "defaultRoute": "net-1", "interfaceMappings": one_mapping }),
        ),
        (
            // A cluster created without network settings GAINS the members the
            // update names, rather than keeping none: the request asked to be
            // connected by them. It has to name a mapping, because an
            // `ON_PREMISES` cluster keeps at least one (see
            // `an_update_keeps_an_on_premises_cluster_mapped`).
            "network settings where there were none",
            Value::Null,
            json!({
                "networkSettings": { "defaultRoute": "net-9", "interfaceMappings": mappings(1) },
            }),
            json!("under-test"),
            json!({ "defaultRoute": "net-9", "interfaceMappings": mappings(1) }),
        ),
    ];

    for (case, created_settings, request, name, settings) in rows {
        let router = medialive();
        let mut create_body = json!({
            "name": "under-test",
            "clusterType": ON_PREMISES,
            "instanceRoleArn": role_arn(),
        });
        if !created_settings.is_null() {
            create_body["networkSettings"] = created_settings;
        }
        // Every network the row spells is put in the account first, and the
        // request, the update and the settings the row expects back are all
        // resolved through the same call, so the three name the same networks.
        let create_body = resolved_network_ids(&router, create_body).await;
        let request = resolved_network_ids(&router, request).await;
        let settings = resolved_network_ids(&router, settings).await;
        let cluster = create(&router, case, create_body).await;
        let id = id_of(case, &cluster);
        // Start from a settled cluster, so the state the update reports is the
        // one the store had reached rather than one left over from the create.
        wait_for_the_clock();

        let after = updated(&router, case, &id, request).await;

        assert_eq!(
            after["name"], name,
            "case {case:?}: expected name {name}, got {:?}",
            after["name"]
        );
        assert_eq!(
            after["networkSettings"], settings,
            "case {case:?}: expected networkSettings {settings}, got {:?}",
            after["networkSettings"]
        );
        // An update neither mints a new cluster nor re-mints its ARN, and neither
        // the hardware type nor the derived channel list is something it can
        // move.
        assert_eq!(
            after["id"],
            json!(id),
            "case {case:?}: expected the same cluster, got {:?}",
            after["id"]
        );
        assert_eq!(
            after["arn"], cluster["arn"],
            "case {case:?}: expected the ARN to be untouched, got {:?}",
            after["arn"]
        );
        assert_eq!(
            after["clusterType"],
            json!(ON_PREMISES),
            "case {case:?}: expected the hardware type to be untouched, got {:?}",
            after["clusterType"]
        );
        assert_eq!(
            after["channelIds"],
            json!([]),
            "case {case:?}: expected no channel to be associated, got {:?}",
            after["channelIds"]
        );
        assert_eq!(
            after["state"],
            json!(ACTIVE),
            "case {case:?}: expected the settled state, got {:?}",
            after["state"]
        );
        // `UpdateClusterResponse` declares no `InstanceRoleArn` member, so the
        // update does not report one.
        assert!(
            after.get("instanceRoleArn").is_none(),
            "case {case:?}: UpdateClusterResponse carries no instanceRoleArn, got {after}"
        );

        // The round trip: what the update answered is what the store holds, and
        // the member the update's own shape does not carry is still there.
        let read = described(&router, case, &id).await;
        for member in [
            "id",
            "arn",
            "name",
            "clusterType",
            "networkSettings",
            "channelIds",
        ] {
            assert_eq!(
                read.get(member),
                after.get(member),
                "case {case:?}: expected the describe to report the {member} the update wrote, \
                 got {:?} after {:?}",
                read.get(member),
                after.get(member)
            );
        }
        assert_eq!(
            read["instanceRoleArn"],
            json!(role_arn()),
            "case {case:?}: expected the stored role to survive the update, got {:?}",
            read["instanceRoleArn"]
        );
    }
}

/// Rule: an update reaches only a cluster this store holds, so a `ClusterId` that
/// names none is refused — with the modelled 400 `BadRequestException`, because
/// this operation models no 404 — and nothing in the store changes.
///
/// The rows differ along the SHAPE of the id that misses (an id in no resource's
/// range, an id of another resource's id space, a non-numeric one), because that
/// is what the rule generalises over: resolution is by what the store holds, not
/// by what an id looks like.
#[tokio::test]
async fn an_update_only_reaches_a_cluster_the_store_holds() {
    let router = medialive();
    let case = "scoping";
    let body = resolved_network_ids(
        &router,
        json!({
            "name": "the-only-cluster",
            "clusterType": ON_PREMISES,
            "instanceRoleArn": role_arn(),
            "networkSettings": { "defaultRoute": "net-1", "interfaceMappings": mappings(1) },
        }),
    )
    .await;
    let cluster = create(&router, case, body).await;
    let id = id_of(case, &cluster);
    wait_for_the_clock();
    let before = described(&router, case, &id).await;

    // A channel, so one of the rows can ask for a cluster under an id another
    // resource of this service really holds.
    let (status, channel) = call(
        &router,
        "POST",
        "/prod/channels",
        Some(json!({
            "name": "elsewhere",
            "encoderSettings": crate::support::channel_encoder_settings(),
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateChannel: expected 201, got {status}: {channel}"
    );
    let channel_id = channel["channel"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a minted channel id, got {channel}"))
        .to_string();

    let misses: [(&str, &str); 4] = [
        ("an id no cluster has", "8999999"),
        ("a channel's id", &channel_id),
        ("a non-numeric id", "not-a-cluster"),
        ("the cluster's id with a digit appended", "89999990"),
    ];

    for (case, missing) in misses {
        let (status, body) = update(&router, missing, json!({ "name": "renamed" })).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status}: {body}"
        );
        assert_eq!(
            error_code(status, &body),
            "BadRequestException",
            "case {case:?}: expected BadRequestException, got {body}"
        );
        assert!(
            error_message(&body).contains(missing),
            "case {case:?}: expected the refusal to name the id asked for, got {}",
            error_message(&body)
        );
    }

    // None of those refusals touched the cluster the store does hold.
    let after = described(&router, "after the refusals", &id).await;
    assert_eq!(
        after, before,
        "case {case:?}: expected the stored cluster to be unchanged, got {after}"
    );
}

/// Rule: an update holds a changed cluster to the same bounds a create holds a
/// stored one to — `Name` is unique in the AWS account and case-sensitive, and
/// both `Name` and `InterfaceMappings` are held to the lengths this emulator
/// stores — refusing with the modelled error for each class and writing nothing.
///
/// The name rows span the clashes around uniqueness (another cluster's name, that
/// name in another case, this cluster's own name, a name nobody holds), the
/// length rows span each published bound and one past it, and the mapping rows
/// span the list lengths around `MAX_CLUSTER_INTERFACE_MAPPINGS`, because that is
/// what the rule generalises over.
#[tokio::test]
async fn an_update_is_held_to_the_bounds_a_create_is() {
    // (case, the name the update asks for, accepted)
    let name_rows: [(&str, &str, bool); 4] = [
        ("another cluster's name", "taken", false),
        ("that name in another case", "Taken", true),
        ("the cluster's own name", "under-test", true),
        ("a name nobody holds", "free", true),
    ];

    for (case, name, accepted) in name_rows {
        let router = medialive();
        let holder = create(
            &router,
            case,
            mapped_cluster_body(&router, "taken").await,
        )
        .await;
        let cluster = create(
            &router,
            case,
            mapped_cluster_body(&router, "under-test").await,
        )
        .await;
        let id = id_of(case, &cluster);
        let holder_id = id_of(case, &holder);

        let request = renaming(&router, name).await;
        let (status, body) = update(&router, &id, request).await;

        if accepted {
            assert_eq!(
                status, 202,
                "case {case:?}: expected the update to be accepted, got {status}: {body}"
            );
            assert_eq!(
                body["name"],
                json!(name),
                "case {case:?}: expected the name the request asked for, got {:?}",
                body["name"]
            );
            // An accepted rename is PERSISTED, not just reported.
            let read = described(&router, case, &id).await;
            assert_eq!(
                read["name"],
                json!(name),
                "case {case:?}: expected the accepted name to be stored, got {:?}",
                read["name"]
            );
        } else {
            assert_eq!(
                status, 409,
                "case {case:?}: expected 409, got {status}: {body}"
            );
            assert_eq!(
                error_code(status, &body),
                "ConflictException",
                "case {case:?}: expected ConflictException, got {body}"
            );
            let read = described(&router, case, &id).await;
            assert_eq!(
                read["name"],
                json!("under-test"),
                "case {case:?}: expected the refused update to leave the name alone, got {:?}",
                read["name"]
            );
        }

        // The cluster that holds the name is never written to either way.
        let other = described(&router, case, &holder_id).await;
        assert_eq!(
            other["name"],
            json!("taken"),
            "case {case:?}: expected the cluster holding the name to keep it, got {:?}",
            other["name"]
        );
    }

    // (case, the length in characters the row gives `Name`, accepted)
    let length_rows: [(&str, usize, bool); 4] = [
        ("one character long", 1, true),
        ("at the bound", MAX_RESOURCE_NAME_LEN, true),
        ("one past the bound", MAX_RESOURCE_NAME_LEN + 1, false),
        ("below the minimum", 0, false),
    ];

    for (case, length, accepted) in length_rows {
        let router = medialive();
        let cluster = create(
            &router,
            case,
            mapped_cluster_body(&router, "under-test").await,
        )
        .await;
        let id = id_of(case, &cluster);
        let value = "c".repeat(length);

        let request = renaming(&router, &value).await;
        let (status, body) = update(&router, &id, request).await;

        if accepted {
            assert_eq!(
                status, 202,
                "case {case:?}: expected the update to be accepted, got {status}: {body}"
            );
            let read = described(&router, case, &id).await;
            assert_eq!(
                read["name"],
                json!(value),
                "case {case:?}: expected the stored name of {length} characters, got {:?}",
                read["name"]
            );
            continue;
        }

        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status}: {body}"
        );
        assert_eq!(
            error_code(status, &body),
            "BadRequestException",
            "case {case:?}: expected BadRequestException, got {body}"
        );
        // The message is built from the request, so its content IS the rule: it
        // names the member, the bound it broke and the length that broke it.
        // `Name` targets bare `__string`, so the bound is this emulator's own
        // and the sentence is this service's.
        let expected = chosen_length_message("name", 1, MAX_RESOURCE_NAME_LEN, length);
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            error_message(&body)
        );
        let read = described(&router, case, &id).await;
        assert_eq!(
            read["name"],
            json!("under-test"),
            "case {case:?}: expected the refused update to store nothing, got {:?}",
            read["name"]
        );
    }

    // (case, how many mappings the update asks to store, accepted)
    let mapping_rows: [(&str, usize, bool); 4] = [
        ("one mapping", 1, true),
        ("two mappings", 2, true),
        ("at the bound", MAX_CLUSTER_INTERFACE_MAPPINGS, true),
        (
            "one past the bound",
            MAX_CLUSTER_INTERFACE_MAPPINGS + 1,
            false,
        ),
    ];

    for (case, count, accepted) in mapping_rows {
        let router = medialive();
        let body = resolved_network_ids(
            &router,
            json!({
                "name": "under-test",
                "clusterType": ON_PREMISES,
                "networkSettings": { "defaultRoute": "net-1", "interfaceMappings": mappings(1) },
            }),
        )
        .await;
        let cluster = create(&router, case, body).await;
        let id = id_of(case, &cluster);
        let before = described(&router, case, &id).await;
        let asked = resolved_network_ids(&router, mappings(count)).await;

        let (status, body) = update(
            &router,
            &id,
            json!({ "networkSettings": { "interfaceMappings": asked.clone() } }),
        )
        .await;

        if accepted {
            assert_eq!(
                status, 202,
                "case {case:?}: expected the update to be accepted, got {status}: {body}"
            );
            let read = described(&router, case, &id).await;
            assert_eq!(
                read["networkSettings"]["interfaceMappings"], asked,
                "case {case:?}: expected the accepted mappings to be stored, got {:?}",
                read["networkSettings"]["interfaceMappings"]
            );
            continue;
        }

        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status}: {body}"
        );
        assert_eq!(
            error_code(status, &body),
            "BadRequestException",
            "case {case:?}: expected BadRequestException, got {body}"
        );
        let message = error_message(&body);
        for expected in [
            MAX_CLUSTER_INTERFACE_MAPPINGS.to_string(),
            count.to_string(),
        ] {
            assert!(
                message.contains(&expected),
                "case {case:?}: expected the message to carry {expected:?}, got {message:?}"
            );
        }
        let read = described(&router, case, &id).await;
        assert_eq!(
            read["networkSettings"], before["networkSettings"],
            "case {case:?}: expected the refused update to store nothing, got {:?}",
            read["networkSettings"]
        );
    }
}

/// Rule: an update is a WRITE to the cluster it names and to nothing else — a
/// sibling cluster is left exactly as it was, and the updated cluster's
/// `ChannelIds` stays derived from the channel store rather than being replaced
/// by the update.
#[tokio::test]
async fn an_update_touches_only_the_cluster_it_names() {
    let router = medialive();
    let case = "one cluster at a time";
    let target_body = resolved_network_ids(
        &router,
        json!({
            "name": "target",
            "clusterType": ON_PREMISES,
            "networkSettings": { "defaultRoute": "net-1", "interfaceMappings": mappings(1) },
        }),
    )
    .await;
    let target = create(&router, case, target_body).await;
    let sibling_body = resolved_network_ids(
        &router,
        json!({
            "name": "sibling",
            "clusterType": ON_PREMISES,
            "networkSettings": { "defaultRoute": "net-5", "interfaceMappings": mappings(2) },
        }),
    )
    .await;
    let sibling = create(&router, case, sibling_body).await;
    let id = id_of(case, &target);
    let sibling_id = id_of(case, &sibling);

    // A channel running in the target cluster, so `ChannelIds` is non-empty and
    // can be shown to survive the update. Its `anywhereSettings` names the
    // cluster alone: every id a channel configuration names has to resolve, and
    // this assertion is about the cluster's own derivation.
    let (status, channel) = call(
        &router,
        "POST",
        "/prod/channels",
        Some(json!({
            "name": "placed",
            "anywhereSettings": { "clusterId": id },
            "encoderSettings": crate::support::channel_encoder_settings(),
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateChannel: expected 201, got {status}: {channel}"
    );
    let placed = channel["channel"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a minted channel id, got {channel}"))
        .to_string();

    wait_for_the_clock();
    let before_sibling = described(&router, case, &sibling_id).await;

    let request = resolved_network_ids(
        &router,
        json!({
            "name": "target-renamed",
            "networkSettings": { "defaultRoute": "net-2", "interfaceMappings": mappings(3) },
        }),
    )
    .await;
    let after = updated(&router, case, &id, request).await;
    assert_eq!(
        after["channelIds"],
        json!([placed]),
        "case {case:?}: expected the channel in the cluster to still be reported, got {:?}",
        after["channelIds"]
    );

    let read_sibling = described(&router, case, &sibling_id).await;
    assert_eq!(
        read_sibling, before_sibling,
        "case {case:?}: expected the sibling cluster to be untouched, got {read_sibling}"
    );
}

/// Rule: an `UpdateCluster` addressed to a cluster whose delete this service has
/// carried out answers 404 `NotFoundException` — the resource is GONE rather
/// than the request malformed — with the cluster named by its ARN, and writes
/// nothing.
///
/// The rows differ along the PHASE the delete is in (as accepted, and once the
/// clock has settled it into the terminal state) and along what the refused
/// update asks for (a rename, new network settings, both), because that is what
/// the rule generalises over.
#[tokio::test]
async fn an_update_on_a_deleted_cluster_is_not_found() {
    // (case, whether the clock settles the delete, the update's body)
    let rows: [(&str, bool, Value); 4] = [
        ("a rename as of the delete", false, json!({ "name": "late" })),
        (
            "a rename once the delete settled",
            true,
            json!({ "name": "late" }),
        ),
        (
            "network settings once the delete settled",
            true,
            json!({ "networkSettings": { "defaultRoute": "net-1" } }),
        ),
        (
            "a rename and network settings at once",
            true,
            json!({
                "name": "late",
                "networkSettings": { "interfaceMappings": mappings(1) },
            }),
        ),
    ];

    for (case, settle, request) in rows {
        let router = medialive();
        let body = resolved_network_ids(
            &router,
            json!({
                "name": "doomed",
                "clusterType": ON_PREMISES,
                "networkSettings": { "interfaceMappings": mappings(1) },
            }),
        )
        .await;
        let cluster = create(&router, case, body).await;
        let id = id_of(case, &cluster);
        let arn = cluster["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a minted ARN, got {cluster}"))
            .to_string();

        let (status, deleted) = call(&router, "DELETE", &format!("{CLUSTERS}/{id}"), None).await;
        assert_eq!(
            status, 202,
            "case {case:?}: DeleteCluster: expected 202, got {status}: {deleted}"
        );
        if settle {
            wait_for_the_clock();
        }
        let before = described(&router, case, &id).await;

        let request = resolved_network_ids(&router, request).await;
        let (status, refusal) = update(&router, &id, request).await;

        assert_eq!(
            status, 404,
            "case {case:?}: expected 404, got {status}: {refusal}"
        );
        assert_eq!(
            error_code(status, &refusal),
            "NotFoundException",
            "case {case:?}: expected NotFoundException, got {refusal}"
        );
        // The message names the cluster by its ARN, which is the form a caller
        // can feed back to IAM or to a cross-service reference.
        assert_eq!(
            error_message(&refusal),
            format!("Cluster {arn} already deleted"),
            "case {case:?}: expected the refusal to name the cluster's ARN, got {:?}",
            error_message(&refusal)
        );

        // Nothing was written: the tombstone reads back exactly as it did.
        let after = described(&router, case, &id).await;
        assert_eq!(
            after, before,
            "case {case:?}: expected the refused update to write nothing, got {after}"
        );
    }
}

/// Rule: a cluster of type `ON_PREMISES` is connected to the account's networks
/// by its interface mappings, so every update of one has to NAME at least one
/// interface network mapping: a request that names none — an empty
/// `InterfaceMappings` list, `NetworkSettings` that spell no mappings at all, or
/// no `NetworkSettings` member — is refused with 400 `BadRequestException`
/// carrying the fixed sentence of that class, and nothing the request named is
/// applied: a `Name` sent in the same call included.
///
/// The rows differ along HOW the request names no mapping (an empty list, a
/// `NetworkSettings` object carrying only a default route, an empty one, no
/// `NetworkSettings` at all, an empty request), along what the request carries
/// beside it (nothing, a rename, a default route, both) and along how many
/// mappings the cluster already had, because that is what the rule generalises
/// over: the refusal is about the list the REQUEST names, not about the one the
/// store holds.
#[tokio::test]
async fn an_update_keeps_an_on_premises_cluster_mapped() {
    // (case, how many mappings the cluster is created with, the update's body)
    let rows: [(&str, usize, Value); 8] = [
        (
            "the empty list alone",
            1,
            json!({ "networkSettings": { "interfaceMappings": [] } }),
        ),
        (
            "the empty list with a rename in the same call",
            1,
            json!({
                "name": "renamed",
                "networkSettings": { "interfaceMappings": [] },
            }),
        ),
        (
            "the empty list with a default route in the same call",
            2,
            json!({
                "networkSettings": { "defaultRoute": "net-9", "interfaceMappings": [] },
            }),
        ),
        (
            "the empty list with a rename and a default route at once",
            3,
            json!({
                "name": "renamed",
                "networkSettings": { "defaultRoute": "net-9", "interfaceMappings": [] },
            }),
        ),
        (
            "network settings that name only a default route",
            1,
            json!({ "networkSettings": { "defaultRoute": "net-9" } }),
        ),
        (
            "network settings that name nothing",
            2,
            json!({ "name": "renamed", "networkSettings": {} }),
        ),
        (
            "a rename with no network settings at all",
            3,
            json!({ "name": "renamed" }),
        ),
        ("a request that names nothing", 1, json!({})),
    ];

    for (case, created_count, request) in rows {
        let router = medialive();
        let body = resolved_network_ids(
            &router,
            json!({
                "name": "under-test",
                "clusterType": ON_PREMISES,
                "instanceRoleArn": role_arn(),
                "networkSettings": {
                    "defaultRoute": "net-1",
                    "interfaceMappings": mappings(created_count),
                },
            }),
        )
        .await;
        let cluster = create(&router, case, body).await;
        let id = id_of(case, &cluster);
        wait_for_the_clock();
        let before = described(&router, case, &id).await;

        let request = resolved_network_ids(&router, request).await;
        let (status, refusal) = update(&router, &id, request).await;

        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status}: {refusal}"
        );
        assert_eq!(
            error_code(status, &refusal),
            "BadRequestException",
            "case {case:?}: expected BadRequestException, got {refusal}"
        );
        assert_eq!(
            error_message(&refusal),
            CLUSTER_NEEDS_AN_INTERFACE_MAPPING_MESSAGE,
            "case {case:?}: expected the fixed wording of that refusal, got {:?}",
            error_message(&refusal)
        );

        // Nothing was applied: the cluster is exactly what it was, the name the
        // same call asked to change included.
        let after = described(&router, case, &id).await;
        assert_eq!(
            after, before,
            "case {case:?}: expected the refused update to write nothing, got {after}"
        );
    }

    // The same rule from the other side: a cluster that has no stored mapping at
    // all is still held to it, because what counts is the list the REQUEST
    // names — so a bare rename of one is refused too.
    let case = "a cluster that never had a mapping, renamed";
    let router = medialive();
    let cluster = create(
        &router,
        case,
        json!({ "name": "unmapped", "clusterType": ON_PREMISES }),
    )
    .await;
    let id = id_of(case, &cluster);
    let before = described(&router, case, &id).await;

    let (status, refusal) = update(&router, &id, json!({ "name": "unmapped-renamed" })).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400, got {status}: {refusal}"
    );
    assert_eq!(
        error_message(&refusal),
        CLUSTER_NEEDS_AN_INTERFACE_MAPPING_MESSAGE,
        "case {case:?}: expected the fixed wording of that refusal, got {:?}",
        error_message(&refusal)
    );
    let after = described(&router, case, &id).await;
    assert_eq!(
        after, before,
        "case {case:?}: expected the refused update to write nothing, got {after}"
    );
}
