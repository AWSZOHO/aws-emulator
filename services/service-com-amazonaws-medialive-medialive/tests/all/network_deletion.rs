// SPDX-License-Identifier: CC0-1.0

//! `DeleteNetwork` — the deletion half of the MediaLive Anywhere network's
//! lifecycle — end to end over the restJson1 wire.
//!
//! Every test drives the service the way a client does, through
//! `MultiServiceRouter::dispatch` with real HTTP requests, so what is asserted is
//! the emulator's wire behaviour, not an internal function's return value.
//!
//! The create and read side of the resource lives in `networks`, whose request
//! helpers these suites reuse so the two cannot disagree about how a network
//! request reaches the emulator.
//!
//! The suites are TABLES: the issue's own reproduction — one `DeleteNetwork` call
//! on a created network — is ONE row of the first of them.

use serde_json::{json, Value};
use service_com_amazonaws_medialive_medialive::state::NETWORK_IN_USE_MESSAGE;
use smithy_server_runtime::MultiServiceRouter;

use crate::channel_lifecycle::wait_for_the_clock;
use crate::networks::{
    cluster_body, created, created_cluster, describe, id_of, list, list_member, summaries,
    ClusterSpec, NETWORKS, STRAY_NETWORK_ID,
};
use crate::wire::{call, error_code, error_message, medialive};

/// `DeleteNetwork` on `id`.
async fn delete(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    call(router, "DELETE", &format!("{NETWORKS}/{id}"), None).await
}

/// `DeleteNetwork` on `id`, answering the network it reports, with the call
/// itself asserted to have answered the modelled 202 and to report the network in
/// `state`.
async fn accepted(router: &MultiServiceRouter, case: &str, id: &str, state: &str) -> Value {
    let (status, network) = delete(router, id).await;
    assert_eq!(
        status, 202,
        "case {case:?}: expected DeleteNetwork to answer 202, got {status}: {network}"
    );
    assert_eq!(
        network["state"],
        json!(state),
        "case {case:?}: expected the delete to report {state}, got {:?}",
        network["state"]
    );
    network
}

/// Every member a network response carries beside the `State` the lifecycle owns
/// (`smithy_query(query="operation", operation="DeleteNetwork")`).
const CONFIGURATION: [&str; 6] = [
    "arn",
    "id",
    "name",
    "ipPools",
    "routes",
    "associatedClusterIds",
];

/// Assert every member but `state` reads back in `after` exactly as it did in
/// `before`: a deletion changes the lifecycle member and nothing else.
fn configuration_is_unchanged(case: &str, step: &str, before: &Value, after: &Value) {
    for member in CONFIGURATION {
        assert_eq!(
            after.get(member).cloned().unwrap_or(Value::Null),
            before.get(member).cloned().unwrap_or(Value::Null),
            "case {case:?}: {step}: expected {member} to be unchanged, got {:?}",
            after.get(member)
        );
    }
}

/// The one network `ListNetworks` reports, asserted to be the only one stored.
async fn only_listed(router: &MultiServiceRouter, case: &str) -> Value {
    let (status, body) = list(router, "").await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListNetworks to answer 200, got {status}: {body}"
    );
    let mut page = summaries(case, &body);
    assert_eq!(
        page.len(),
        1,
        "case {case:?}: expected the deleted network to still be listed, got {body}"
    );
    page.remove(0)
}

/// A network response without the tag map the LISTING's own summary shape does
/// not carry, so a listed summary can be compared with a flat response member
/// for member.
fn without_tags(network: &Value) -> Value {
    let mut without = network.clone();
    if let Some(object) = without.as_object_mut() {
        object.remove("tags");
    }
    without
}

/// One row of the deletion table: the create the row deletes, when the delete is
/// called and how many times.
struct Deletion {
    case: &'static str,
    /// The `CreateNetwork` body the row stores.
    body: fn() -> Value,
    /// Whether the row lets the clock run between the create and the delete.
    /// A network is provisioned nothing, so it is settled either way — the row
    /// varies the delay to assert exactly that.
    settle_before_delete: bool,
    /// How many `DeleteNetwork` calls the row makes. A row with more than one
    /// asserts the delete is idempotent.
    calls: usize,
}

/// Rule: `DeleteNetwork` deletes a stored network — it answers 202 with that
/// network in the TERMINAL `DELETED` state, which the record then keeps, and
/// every other member it reports is the stored network read back, which
/// `DescribeNetwork` and `ListNetworks` go on reporting rather than losing.
/// Nothing is provisioned for a network, so there is nothing to tear down and no
/// transitional state to poll for. A repeated delete is accepted on the same
/// terms: it changes nothing and revives nothing.
///
/// The rows differ along WHAT the create stored (nothing but a name, no name at
/// all, pools and routes of several sizes), along WHEN the delete is called
/// (straight after the create and after the clock has run) and along
/// HOW MANY deletes are called, because that is what the rule generalises over.
#[tokio::test]
async fn a_deleted_network_reports_the_terminal_deleted_and_stays_readable() {
    let table = [
        Deletion {
            case: "nothing but a name, deleted straight after the create",
            body: || json!({ "name": "doomed" }),
            settle_before_delete: false,
            calls: 1,
        },
        Deletion {
            case: "no name at all, deleted once the clock has run",
            body: || json!({}),
            settle_before_delete: true,
            calls: 1,
        },
        Deletion {
            case: "one pool, deleted once the clock has run",
            body: || json!({ "name": "one-pool", "ipPools": [{ "cidr": "192.0.2.0/24" }] }),
            settle_before_delete: true,
            calls: 1,
        },
        Deletion {
            case: "pools and routes, deleted three times over",
            body: || {
                json!({
                    "name": "pools-and-routes",
                    "ipPools": [
                        { "cidr": "192.0.2.0/24" },
                        { "cidr": "198.51.100.128/25" },
                    ],
                    "routes": [
                        { "cidr": "0.0.0.0/0", "gateway": "192.0.2.1" },
                        { "cidr": "203.0.113.0/24" },
                    ],
                })
            },
            settle_before_delete: true,
            calls: 3,
        },
        Deletion {
            case: "empty lists, deleted twice straight after the create",
            body: || json!({ "name": "empty-lists", "ipPools": [], "routes": [] }),
            settle_before_delete: false,
            calls: 2,
        },
    ];

    for Deletion {
        case,
        body,
        settle_before_delete,
        calls,
    } in table
    {
        let router = medialive();
        let network = created(&router, case, body()).await;
        let id = id_of(case, &network);

        if settle_before_delete {
            wait_for_the_clock();
        }

        // What the network looks like one instant before the delete, read back
        // out of the store through its own reader. Nothing is attached to it, so
        // it reads `IDLE` however long the clock has run.
        let (status, before) = describe(&router, &id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeNetwork to answer 200, got {status}: {before}"
        );
        assert_eq!(
            before["state"],
            json!("IDLE"),
            "case {case:?}: expected the unattached network to be IDLE before the delete, got {:?}",
            before["state"]
        );

        for index in 0..calls {
            let step = format!("delete {index}");
            // The delete reports the network in the terminal state as of this
            // call, and changes nothing else about it.
            let answered = accepted(&router, case, &id, "DELETED").await;
            configuration_is_unchanged(case, &step, &before, &answered);

            // Both readers answer from the one stored record, so each reports
            // exactly what the delete just answered.
            let (status, described) = describe(&router, &id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: {step}: expected the deleted record to stay readable, \
                 got {status}: {described}"
            );
            assert_eq!(
                described, answered,
                "case {case:?}: {step}: expected DescribeNetwork to report what the delete did"
            );
            assert_eq!(
                only_listed(&router, case).await,
                without_tags(&answered),
                "case {case:?}: {step}: expected the listing to report what the delete did"
            );
        }

        wait_for_the_clock();

        // The clock owes a deleted network nothing: the record is still there, in
        // the terminal state it keeps, with every other member as it was.
        let (status, after) = describe(&router, &id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the deleted record to stay readable, got {status}: {after}"
        );
        assert_eq!(
            after["state"],
            json!("DELETED"),
            "case {case:?}: expected the network to stay deleted, got {:?}",
            after["state"]
        );
        configuration_is_unchanged(case, "once the clock has run", &before, &after);
        assert_eq!(
            only_listed(&router, case).await,
            without_tags(&after),
            "case {case:?}: expected the listing to agree with DescribeNetwork"
        );

        // A delete of a network already in the terminal state is accepted and
        // revives nothing: the state the caller is asking for is the stored one.
        let again = accepted(&router, case, &id, "DELETED").await;
        configuration_is_unchanged(case, "a delete after the terminal state", &before, &again);
        let (status, reread) = describe(&router, &id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the record to stay readable, got {status}: {reread}"
        );
        assert_eq!(
            reread["state"],
            json!("DELETED"),
            "case {case:?}: expected the repeat to change nothing, got {:?}",
            reread["state"]
        );
    }
}

/// One row of the association table: the clusters created against the row's two
/// networks, each as the interfaces it maps. Each entry names the row's network
/// at that index; a repeated index is a second interface of the same cluster
/// mapped onto one network.
///
/// Every entry names a network the row CREATED, because a mapping may only name
/// a network this account holds (`cluster_network_resolution` has the table for
/// the refusal of one that does not).
///
/// The bodies themselves are built by the create suite's own
/// [`crate::networks::cluster_body`], so the two suites cannot disagree about how
/// a cluster is mapped onto a network.
struct Association {
    case: &'static str,
    clusters: &'static [&'static [usize]],
}

/// Rule: a network is deleted only once nothing is associated with it — "Delete a
/// Network. The Network must have no resources associated with it" — so a network
/// a cluster's own `NetworkSettings` still hold is refused with the operation's
/// modelled `ConflictException` (409) and left exactly as it was. That holding is
/// NOT what a read of the network reports: `AssociatedClusterIds` reports no
/// cluster whatever maps the network, and the refusal is what tells a caller the
/// network is still held.
///
/// The rows differ along the COUNT of clusters attached to the network under test
/// and the FORM of the mapping that attaches them (none at all, one cluster, two
/// clusters, two interfaces of one cluster, a cluster on the other network only,
/// a cluster with no mapping, a cluster across both networks), because that is
/// what the rule generalises over. Which
/// outcome each row expects is read off the REQUESTS, not off the emulator.
#[tokio::test]
async fn a_network_an_associated_resource_still_uses_is_not_deleted() {
    let table = [
        Association {
            case: "no cluster at all",
            clusters: &[],
        },
        Association {
            case: "one cluster on the network",
            clusters: &[&[0]],
        },
        Association {
            case: "two clusters on the network",
            clusters: &[&[0], &[0]],
        },
        Association {
            case: "two interfaces of one cluster on the network",
            clusters: &[&[0, 0]],
        },
        Association {
            case: "one cluster on the other network only",
            clusters: &[&[1]],
        },
        Association {
            case: "a cluster with no mapping at all",
            clusters: &[&[]],
        },
        Association {
            case: "a cluster across both networks",
            clusters: &[&[0, 1]],
        },
    ];

    for Association { case, clusters } in table {
        let router = medialive();

        // Two networks, so a row can attach a cluster to one and leave the other
        // alone. The network under test is the first.
        let mut network_ids: Vec<String> = Vec::new();
        for index in 0..2usize {
            let network = created(
                &router,
                case,
                json!({ "name": format!("network-{index}") }),
            )
            .await;
            network_ids.push(id_of(case, &network));
        }

        // What the rule says is attached to the network under test, read off the
        // requests: the clusters one of whose mappings names it, in create order.
        let mut attached: Vec<String> = Vec::new();
        for (index, mappings) in clusters.iter().enumerate() {
            let spec = ClusterSpec {
                settings: true,
                mappings,
                default_route: None,
            };
            let body = cluster_body(format!("cluster-{index}"), &spec, &network_ids);
            let cluster_id = created_cluster(&router, case, body).await;
            if mappings.contains(&0) {
                attached.push(cluster_id);
            }
        }

        wait_for_the_clock();

        let id = network_ids[0].clone();
        let (status, before) = describe(&router, &id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeNetwork to answer 200, got {status}: {before}"
        );
        // The holding the delete is decided on is NOT reported by the read: the
        // member is empty whatever maps the network. The STATE is not that
        // holding either: a network reads `IDLE` whether or not a cluster maps
        // it, which is why the delete is decided on the cluster's own settings.
        assert_eq!(
            list_member(&before, "associatedClusterIds"),
            json!([]),
            "case {case:?}: expected no associated cluster to be reported, got {:?}",
            before["associatedClusterIds"]
        );
        assert_eq!(
            before["state"],
            json!("IDLE"),
            "case {case:?}: expected a network {} cluster(s) hold to still read IDLE, \
             got {:?}",
            attached.len(),
            before["state"]
        );

        if attached.is_empty() {
            let answered = accepted(&router, case, &id, "DELETED").await;
            configuration_is_unchanged(case, "an unheld network", &before, &answered);
            continue;
        }

        let (status, refused) = delete(&router, &id).await;
        assert_eq!(
            status, 409,
            "case {case:?}: expected a network with {} associated resource(s) to be refused, \
             got {status}: {refused}",
            attached.len()
        );
        assert_eq!(
            error_code(status, &refused),
            "ConflictException",
            "case {case:?}: expected ConflictException, got {refused}"
        );
        // The refusal of this class is a FIXED sentence: it names neither the
        // network, nor the clusters holding it, nor how many there are.
        assert_eq!(
            error_message(&refused),
            NETWORK_IN_USE_MESSAGE,
            "case {case:?}: expected the fixed in-use wording, got {:?}",
            error_message(&refused)
        );

        // The refusal wrote nothing: the network is still exactly what it was,
        // the delete having been taken before any state was touched.
        let (status, after) = describe(&router, &id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeNetwork to answer 200, got {status}: {after}"
        );
        assert_eq!(
            after, before,
            "case {case:?}: expected the refused delete to leave the network alone"
        );
    }
}

/// Rule: a `DeleteNetwork` whose `NetworkId` names no network this store holds
/// answers the operation's modelled `NotFoundException` (404) naming that id, and
/// deletes nothing — each resource type's ids come from a range of its own, so
/// another type's id names no network either.
///
/// The rows differ along the FORM of the id: one in the network id range nothing
/// minted, a channel's id, a non-numeric string and the empty-ish spellings a
/// client can put in the path.
#[tokio::test]
async fn a_delete_of_a_network_id_nothing_minted_is_not_found() {
    let router = medialive();
    let network = created(&router, "the bystander", json!({ "name": "bystander" })).await;
    let bystander = id_of("the bystander", &network);

    let (status, channel) = call(
        &router,
        "POST",
        "/prod/channels",
        Some(json!({
            "name": "neighbour",
            "encoderSettings": crate::support::channel_encoder_settings(),
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup: expected CreateChannel to answer 201, got {status}: {channel}"
    );
    let channel_id = id_of("a channel's id", &channel["channel"]);

    for case in [
        STRAY_NETWORK_ID,
        channel_id.as_str(),
        "not-an-id",
        "8000000000",
        "-1",
    ] {
        let (status, body) = delete(&router, case).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected 404 for a network id nothing minted, got {status}: {body}"
        );
        assert_eq!(
            error_code(status, &body),
            "NotFoundException",
            "case {case:?}: expected NotFoundException, got {body}"
        );
        assert!(
            error_message(&body).contains(case),
            "case {case:?}: expected the refusal to name the id, got {body}"
        );
    }

    // Every refusal above deleted nothing: the one stored network is still there
    // and still has the lifecycle of a network nobody deleted.
    let listed = only_listed(&router, "after the refusals").await;
    assert_eq!(
        listed["id"],
        json!(bystander),
        "expected the bystander to still be the one stored network, got {listed}"
    );
    assert_ne!(
        listed["state"],
        json!("DELETING"),
        "expected the refused deletes to have started no deletion, got {listed}"
    );
    assert_ne!(
        listed["state"],
        json!("DELETED"),
        "expected the refused deletes to have deleted nothing, got {listed}"
    );
}

/// Rule: a deleted network is out of the account, so the `Name` it held —
/// "unique in the AWS account" — is free for the next create, and the
/// `RequestId` that minted it stops answering, while the deleted record itself
/// stays readable under the name it was created with.
///
/// The rows differ along WHEN the name and the token are reused: as of the
/// delete itself and once the clock has run past it, because a network's delete
/// is complete when the call returns and neither answer may change afterwards.
#[tokio::test]
async fn a_deleted_network_releases_the_name_it_held() {
    for (case, settle_after_delete) in [
        ("as of the delete itself", false),
        ("once the clock has run", true),
    ] {
        let router = medialive();
        let first = created(
            &router,
            case,
            json!({ "name": "shared", "requestId": "token-1" }),
        )
        .await;
        let first_id = id_of(case, &first);

        accepted(&router, case, &first_id, "DELETED").await;
        if settle_after_delete {
            wait_for_the_clock();
        }

        // The name is free again, so a second network takes it rather than being
        // refused the conflict a live namesake earns.
        let second = created(&router, case, json!({ "name": "shared" })).await;
        let second_id = id_of(case, &second);
        assert_ne!(
            second_id, first_id,
            "case {case:?}: expected the reused name to mint a second network"
        );

        // And the deleted record still reports the name it was created under:
        // releasing the name does not rewrite the record.
        let (status, deleted_record) = describe(&router, &first_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the deleted record to stay readable, \
             got {status}: {deleted_record}"
        );
        assert_eq!(
            deleted_record["name"],
            json!("shared"),
            "case {case:?}: expected the deleted record to keep its name, got {:?}",
            deleted_record["name"]
        );

        // The token's idempotency window is over as of the delete: a token never
        // outlives the network it minted, so the retry mints a new one.
        let retried = created(
            &router,
            case,
            json!({ "name": "token-retry", "requestId": "token-1" }),
        )
        .await;
        let retried_id = id_of(case, &retried);
        assert!(
            retried_id != first_id && retried_id != second_id,
            "case {case:?}: expected a retry past the delete to mint a new network, \
             got {retried_id}"
        );
    }
}
