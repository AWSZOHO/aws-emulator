// SPDX-License-Identifier: CC0-1.0

//! The tag map every MediaLive Anywhere resource response reports, end to end
//! over the restJson1 wire.
//!
//! RULE: a response that reports a Network, a Cluster or a ChannelPlacementGroup
//! reports THAT resource's stored tag set with it, as a map that is always
//! PRESENT — the empty map for a resource carrying none — on the create, the
//! describe, the update and the delete alike, read out of the store at the
//! instant of the answer. So it is per-resource, it agrees with
//! `ListTagsForResource`, it follows whatever `CreateTags` and `DeleteTags` have
//! since stored, and it is never the echo of the request that produced the body.
//!
//! The rows span the three resources and the tag sets one of them can carry, and
//! every row drives all four operations plus the tag writers, because the rule
//! generalises over the resource, over the set and over the path that reports it.

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{percent_encoded, resolved_network_ids};
use crate::wire::{call, medialive};

/// The URI the tag operations are bound to
/// (`smithy_query(query="operation", operation="CreateTags,DeleteTags,ListTagsForResource")`:
/// `POST`/`DELETE`/`GET /prod/tags/{ResourceArn}`).
const TAGS: &str = "/prod/tags";

/// The only `ClusterType` the model declares
/// (`smithy_query(query="shape", shape="ClusterType")`: ON_PREMISES).
const ON_PREMISES: &str = "ON_PREMISES";

/// Which Anywhere resource a row is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Resource {
    Network,
    Cluster,
    ChannelPlacementGroup,
}

/// One resource under test: the case name and the tag pairs its create carries
/// (`None` for a create naming no `Tags` member at all).
struct Row {
    case: &'static str,
    resource: Resource,
    tags: Option<&'static [(&'static str, &'static str)]>,
}

/// The rows: each resource with each shape of tag set — absent, empty, one pair,
/// several keys differing only in case, a non-ASCII key and value, and an empty
/// value — because the rule generalises over the resource and over the set.
const ROWS: &[Row] = &[
    Row {
        case: "a network created with no tags member",
        resource: Resource::Network,
        tags: None,
    },
    Row {
        case: "a network created with the empty map",
        resource: Resource::Network,
        tags: Some(&[]),
    },
    Row {
        case: "a network created with one pair",
        resource: Resource::Network,
        tags: Some(&[("sim2real", "anywhere")]),
    },
    Row {
        case: "a network created with keys differing only in case",
        resource: Resource::Network,
        tags: Some(&[("Tier", "gold"), ("tier", "silver")]),
    },
    Row {
        case: "a cluster created with no tags member",
        resource: Resource::Cluster,
        tags: None,
    },
    Row {
        case: "a cluster created with one pair",
        resource: Resource::Cluster,
        tags: Some(&[("owner", "news")]),
    },
    Row {
        case: "a cluster created with a non-ASCII key and value",
        resource: Resource::Cluster,
        tags: Some(&[("équipe", "diffusión")]),
    },
    Row {
        case: "a placement group created with no tags member",
        resource: Resource::ChannelPlacementGroup,
        tags: None,
    },
    Row {
        case: "a placement group created with an empty value",
        resource: Resource::ChannelPlacementGroup,
        tags: Some(&[("retired", "")]),
    },
    Row {
        case: "a placement group created with three pairs",
        resource: Resource::ChannelPlacementGroup,
        tags: Some(&[("a", "1"), ("b", "2"), ("c", "3")]),
    },
];

/// The tag map a row's pairs make, as the wire carries it.
fn tag_map(pairs: Option<&[(&str, &str)]>) -> Value {
    let mut map = Map::new();
    for (key, value) in pairs.unwrap_or_default() {
        map.insert((*key).to_string(), json!(value));
    }
    Value::Object(map)
}

/// The URIs one resource's four operations are bound to: the collection the
/// create posts to and the item the describe, update and delete address.
///
/// (`smithy_query(query="operation",
/// operation="CreateNetwork,CreateCluster,CreateChannelPlacementGroup")`: POST
/// /prod/networks, POST /prod/clusters, POST
/// /prod/clusters/{ClusterId}/channelplacementgroups.)
fn collection(resource: Resource, cluster: &str) -> String {
    match resource {
        Resource::Network => "/prod/networks".to_string(),
        Resource::Cluster => "/prod/clusters".to_string(),
        Resource::ChannelPlacementGroup => {
            format!("/prod/clusters/{cluster}/channelplacementgroups")
        }
    }
}

/// The create body a row sends, beside the tag map: every member the resource
/// needs to be stored.
async fn create_body(
    router: &MultiServiceRouter,
    resource: Resource,
    network: &str,
    tags: Option<&[(&str, &str)]>,
) -> Value {
    let mut body = match resource {
        Resource::Network => json!({ "name": "tagged-network", "ipPools": [{ "cidr": "10.9.0.0/16" }] }),
        Resource::Cluster => json!({
            "name": "tagged-cluster",
            "clusterType": ON_PREMISES,
            "networkSettings": {
                "interfaceMappings": [{ "logicalInterfaceName": "eth0", "networkId": network }],
            },
        }),
        Resource::ChannelPlacementGroup => json!({ "name": "tagged-group" }),
    };
    if let Some(pairs) = tags {
        body["tags"] = tag_map(Some(pairs));
    }
    resolved_network_ids(router, body).await
}

/// The status each create answers
/// (`smithy_query(query="operation", operation="CreateNetwork,CreateCluster,
/// CreateChannelPlacementGroup")`: code 201 on all three).
const CREATED: u16 = 201;

/// The status each delete answers: 202 for the network and the cluster, whose
/// models declare it, and 200 for the placement group's.
fn deleted_status(resource: Resource) -> u16 {
    match resource {
        Resource::Network | Resource::Cluster => 202,
        Resource::ChannelPlacementGroup => 200,
    }
}

/// The status an accepted update answers: 202 for a cluster (the recorded
/// service reports an accepted cluster update as accepted), 200 for the other
/// two.
fn updated_status(resource: Resource) -> u16 {
    match resource {
        Resource::Cluster => 202,
        Resource::Network | Resource::ChannelPlacementGroup => 200,
    }
}

/// What one row's update asks to change: a member that is not the tag map, so
/// the tags the response reports can only have come from the store.
///
/// A cluster's update re-states the interface mapping it is connected by,
/// because an update of an `ON_PREMISES` cluster has to name at least one (see
/// `crate::cluster_update`).
fn update_body(resource: Resource, network: &str) -> Value {
    match resource {
        Resource::Network => json!({ "name": "tagged-network-renamed" }),
        Resource::Cluster => json!({
            "name": "tagged-cluster-renamed",
            "networkSettings": {
                "interfaceMappings": [{ "logicalInterfaceName": "eth0", "networkId": network }],
            },
        }),
        Resource::ChannelPlacementGroup => json!({ "name": "tagged-group-renamed" }),
    }
}

/// The tags `ListTagsForResource` reports for `arn`.
async fn listed_tags(router: &MultiServiceRouter, case: &str, arn: &str) -> Value {
    let (status, body) = call(
        router,
        "GET",
        &format!("{TAGS}/{}", percent_encoded(arn)),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListTagsForResource: expected 200, got {status}: {body}"
    );
    body.get("tags").cloned().unwrap_or(Value::Null)
}

/// RULE: every response that reports one of these resources carries that
/// resource's stored tag map, on all four operations, and that map agrees with
/// `ListTagsForResource` and follows the tag writers.
#[tokio::test]
async fn every_anywhere_resource_response_reports_its_stored_tags() {
    for Row {
        case,
        resource,
        tags,
    } in ROWS
    {
        let (case, resource, tags) = (*case, *resource, *tags);
        let router = medialive();

        // The network a cluster's mapping needs, and the cluster a placement
        // group lives in, so every resource under test is one the store really
        // holds.
        let network = {
            let body = json!({ "name": "carrier", "ipPools": [{ "cidr": "10.8.0.0/16" }] });
            let (status, created) = call(&router, "POST", "/prod/networks", Some(body)).await;
            assert_eq!(
                status, CREATED,
                "case {case:?}: CreateNetwork (carrier): expected {CREATED}, got {status}: \
                 {created}"
            );
            created["id"].as_str().unwrap_or_default().to_string()
        };
        let cluster = {
            let body = json!({
                "name": "carrier-cluster",
                "clusterType": ON_PREMISES,
                "networkSettings": {
                    "interfaceMappings": [
                        { "logicalInterfaceName": "eth0", "networkId": network },
                    ],
                },
            });
            let (status, created) = call(&router, "POST", "/prod/clusters", Some(body)).await;
            assert_eq!(
                status, CREATED,
                "case {case:?}: CreateCluster (carrier): expected {CREATED}, got {status}: \
                 {created}"
            );
            created["id"].as_str().unwrap_or_default().to_string()
        };

        let expected = tag_map(tags);
        let body = create_body(&router, resource, &network, tags).await;
        let (status, created) =
            call(&router, "POST", &collection(resource, &cluster), Some(body)).await;
        assert_eq!(
            status, CREATED,
            "case {case:?}: the create: expected {CREATED}, got {status}: {created}"
        );
        assert_eq!(
            created["tags"], expected,
            "case {case:?}: expected the create to report the tag map it stored, got {:?}",
            created["tags"]
        );
        let id = created["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a minted id, got {created}"))
            .to_string();
        let arn = created["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a minted ARN, got {created}"))
            .to_string();
        let item = format!("{}/{id}", collection(resource, &cluster));

        // The create's own map is the one the tag operations report, so there is
        // one stored copy rather than two that could drift.
        assert_eq!(
            listed_tags(&router, case, &arn).await,
            expected,
            "case {case:?}: expected ListTagsForResource to agree with the create"
        );

        // The describe reports it too.
        let (status, described) = call(&router, "GET", &item, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the describe: expected 200, got {status}: {described}"
        );
        assert_eq!(
            described["tags"], expected,
            "case {case:?}: expected the describe to report the stored tag map, got {:?}",
            described["tags"]
        );

        // A tag write lands on that one map, and the resource's own responses
        // follow it: the map a response reports is READ at the instant of the
        // answer rather than echoed from the create.
        let added = json!({ "added-by": "the tag writer" });
        let (status, body) = call(
            &router,
            "POST",
            &format!("{TAGS}/{}", percent_encoded(&arn)),
            Some(json!({ "tags": added })),
        )
        .await;
        assert_eq!(
            status, 204,
            "case {case:?}: CreateTags: expected 204, got {status}: {body}"
        );
        let mut after_write = expected.clone();
        if let (Some(map), Some(object)) = (after_write.as_object_mut(), added.as_object()) {
            for (key, value) in object {
                map.insert(key.clone(), value.clone());
            }
        }

        // The update reports the map the writer left — and the update itself
        // carries no tag member at all, so what it reports can only be the
        // store's.
        let (status, updated) = call(
            &router,
            "PUT",
            &item,
            Some(update_body(resource, &network)),
        )
        .await;
        assert_eq!(
            status,
            updated_status(resource),
            "case {case:?}: the update: expected {}, got {status}: {updated}",
            updated_status(resource)
        );
        assert_eq!(
            updated["tags"], after_write,
            "case {case:?}: expected the update to report the tags the writer left, got {:?}",
            updated["tags"]
        );

        // So does a removal, through the delete's own body — the last view of
        // the resource.
        let (status, body) = call(
            &router,
            "DELETE",
            &format!(
                "{TAGS}/{}?tagKeys={}",
                percent_encoded(&arn),
                percent_encoded("added-by")
            ),
            None,
        )
        .await;
        assert_eq!(
            status, 204,
            "case {case:?}: DeleteTags: expected 204, got {status}: {body}"
        );
        assert_eq!(
            listed_tags(&router, case, &arn).await,
            expected,
            "case {case:?}: expected the removal to leave the create's own map"
        );

        let (status, deleted) = call(&router, "DELETE", &item, None).await;
        assert_eq!(
            status,
            deleted_status(resource),
            "case {case:?}: the delete: expected {}, got {status}: {deleted}",
            deleted_status(resource)
        );
        assert_eq!(
            deleted["tags"], expected,
            "case {case:?}: expected the delete to report the stored tag map, got {:?}",
            deleted["tags"]
        );
    }
}

/// RULE, on the other axis: the map a response reports is THAT resource's, so
/// two resources of one account report their own sets and a tag write to one
/// leaves the other's alone.
#[tokio::test]
async fn each_resource_reports_its_own_tag_set() {
    let router = medialive();
    let case = "two networks of one account";

    let mut arns: Vec<String> = Vec::new();
    let mut items: Vec<String> = Vec::new();
    for (index, pairs) in [
        [("owner", "first")].as_slice(),
        [("owner", "second"), ("extra", "yes")].as_slice(),
    ]
    .into_iter()
    .enumerate()
    {
        let (status, created) = call(
            &router,
            "POST",
            "/prod/networks",
            Some(json!({
                "name": format!("network-{index}"),
                "tags": tag_map(Some(pairs)),
            })),
        )
        .await;
        assert_eq!(
            status, CREATED,
            "case {case:?}: CreateNetwork: expected {CREATED}, got {status}: {created}"
        );
        assert_eq!(
            created["tags"],
            tag_map(Some(pairs)),
            "case {case:?}: network {index}: expected its own tag map, got {:?}",
            created["tags"]
        );
        arns.push(created["arn"].as_str().unwrap_or_default().to_string());
        items.push(format!(
            "/prod/networks/{}",
            created["id"].as_str().unwrap_or_default()
        ));
    }

    // A write to the FIRST network's tags leaves the second's exactly as it was.
    let (status, body) = call(
        &router,
        "POST",
        &format!("{TAGS}/{}", percent_encoded(&arns[0])),
        Some(json!({ "tags": { "owner": "rewritten" } })),
    )
    .await;
    assert_eq!(
        status, 204,
        "case {case:?}: CreateTags: expected 204, got {status}: {body}"
    );

    let (status, first) = call(&router, "GET", &items[0], None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the first describe: expected 200, got {status}: {first}"
    );
    assert_eq!(
        first["tags"],
        json!({ "owner": "rewritten" }),
        "case {case:?}: expected the first network to report the overwritten value, got {:?}",
        first["tags"]
    );

    let (status, second) = call(&router, "GET", &items[1], None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the second describe: expected 200, got {status}: {second}"
    );
    assert_eq!(
        second["tags"],
        json!({ "owner": "second", "extra": "yes" }),
        "case {case:?}: expected the second network's own map to be untouched, got {:?}",
        second["tags"]
    );
}
