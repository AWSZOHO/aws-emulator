// SPDX-License-Identifier: CC0-1.0

//! The AGGREGATED discovery documents a cluster's API server answers its two discovery
//! roots with, read over the address the cluster itself publishes.
//!
//! The RULE under test: **a client resolves this server's whole API surface in ONE answer
//! per discovery root when it asks for the aggregated kind in its `Accept` — `/api` for the
//! core group and `/apis` for the groups beside it — and the answer names that kind in its
//! own `Content-Type`, carries every group, every version of each group and every resource
//! of each version, with a resource's subresources under the resource they belong to; a
//! client that asks for no such document reads the legacy group list unchanged, and both
//! are the same surface the per-group documents report.**
//!
//! The rows differ along what the rule generalises over: which discovery root is addressed,
//! which version of the aggregated kind the client offers, whether it offers one at all,
//! and whether the resource read back is namespaced or belongs to the cluster.

use serde_json::{json, Value};

use crate::kubernetes_api::{account_bearer_token, dial, dial_bytes_with_headers, ApiAnswer};
use crate::kubernetes_cluster_resources::published_cluster;

/// The group and kind a client names in its `Accept` to be answered with the aggregated
/// document, and the versions of that kind this server answers.
const AGGREGATED_GROUP: &str = "apidiscovery.k8s.io";
const AGGREGATED_KIND: &str = "APIGroupDiscoveryList";

/// The `Accept` a client that reads `version` of the aggregated kind sends: the aggregated
/// range first and the plain document after it, which is what makes the answer negotiable
/// either way.
fn aggregated_accept(version: &str) -> String {
    format!(
        "application/json;g={AGGREGATED_GROUP};v={version};as={AGGREGATED_KIND},application/json"
    )
}

/// One discovery request carrying `accept`.
async fn discover(
    config: &crate::kubernetes_api::Kubeconfig,
    case: &str,
    path: &str,
    accept: &str,
) -> ApiAnswer {
    dial_bytes_with_headers(
        config,
        case,
        "GET",
        path,
        "application/json",
        Some(&account_bearer_token()),
        &[("Accept", accept)],
        &[],
    )
    .await
}

/// The item of `document` whose group is `group`, and `None` for a group it does not
/// report at all.
fn group_item<'a>(document: &'a ApiAnswer, group: &str) -> Option<&'a Value> {
    document.body["items"]
        .as_array()?
        .iter()
        .find(|item| item["metadata"]["name"] == json!(group))
}

/// The resource `resource` of the first version of that group's item.
fn resource_entry<'a>(item: &'a Value, resource: &str) -> Option<&'a Value> {
    item["versions"][0]["resources"]
        .as_array()?
        .iter()
        .find(|held| held["resource"] == json!(resource))
}

#[tokio::test]
async fn the_whole_api_surface_is_answered_in_one_document_per_discovery_root() {
    let (_router, _engine, config) = published_cluster("aggregated-discovery").await;

    // (the case, the discovery root, the version offered, the group the answer must
    // report, the resource read back of it, whether that resource is namespaced)
    let rows: [(&str, &str, &str, &str, &str, bool); 4] = [
        ("the core group", "/api", "v2", "", "pods", true),
        (
            "a resource of the cluster itself",
            "/api",
            "v2",
            "",
            "nodes",
            false,
        ),
        (
            "the groups beside it",
            "/apis",
            "v2",
            "autoscaling",
            "horizontalpodautoscalers",
            true,
        ),
        (
            // A client that reads only the earlier version of the kind is answered that
            // version, because the client's own offer decides.
            "an older client of the same surface",
            "/apis",
            "v2beta1",
            "apps",
            "deployments",
            true,
        ),
    ];
    for (case, root, version, group, resource, namespaced) in rows {
        let answered = discover(&config, case, root, &aggregated_accept(version)).await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: the discovery root must be served, got {answered:?}"
        );
        let media_type = answered.content_type.clone().unwrap_or_default();
        assert!(
            media_type.contains(AGGREGATED_KIND)
                && media_type.contains(AGGREGATED_GROUP)
                && media_type.contains(&format!("v={version}")),
            "case {case:?}: the answer must name the aggregated kind it is written in, got \
             {media_type:?}"
        );
        assert_eq!(
            answered.body["kind"],
            json!(AGGREGATED_KIND),
            "case {case:?}: expected the aggregated kind, got {answered:?}"
        );
        assert_eq!(
            answered.body["apiVersion"],
            json!(format!("{AGGREGATED_GROUP}/{version}")),
            "case {case:?}: expected the version the client asked for, got {answered:?}"
        );
        let item = group_item(&answered, group)
            .unwrap_or_else(|| panic!("case {case:?}: expected the group {group:?} to be reported, got {answered:?}"));
        let held = resource_entry(item, resource).unwrap_or_else(|| {
            panic!("case {case:?}: expected the resource {resource:?} of {group:?}, got {item:?}")
        });
        assert_eq!(
            held["scope"],
            json!(match namespaced {
                true => "Namespaced",
                false => "Cluster",
            }),
            "case {case:?}: expected the scope of {resource:?}, got {held:?}"
        );
        assert_eq!(
            held["responseKind"]["group"],
            json!(group),
            "case {case:?}: the kind it answers with belongs to its own group, got {held:?}"
        );
        assert!(
            held["verbs"]
                .as_array()
                .is_some_and(|verbs| verbs.contains(&json!("get"))),
            "case {case:?}: expected the verbs served on {resource:?}, got {held:?}"
        );
        assert!(
            held["singularResource"].is_string(),
            "case {case:?}: expected the singular name of {resource:?}, got {held:?}"
        );
        assert_eq!(
            item["versions"][0]["freshness"],
            json!("Current"),
            "case {case:?}: a group this server serves itself is read as it is answered, \
             got {item:?}"
        );
    }

    // A SUBRESOURCE belongs to the resource it is addressed under rather than standing
    // beside it, which is the one shape difference from the legacy list.
    let case = "a subresource of a resource";
    let answered = discover(&config, case, "/api", &aggregated_accept("v2")).await;
    let pods = group_item(&answered, "")
        .and_then(|item| resource_entry(item, "pods"))
        .unwrap_or_else(|| panic!("case {case:?}: expected the pods resource, got {answered:?}"));
    let subresources: Vec<String> = pods["subresources"]
        .as_array()
        .map(|held| {
            held.iter()
                .filter_map(|entry| entry["subresource"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    assert!(
        subresources.contains(&"log".to_string()),
        "case {case:?}: expected the log subresource under pods, got {subresources:?}"
    );
    assert!(
        pods["resource"] == json!("pods")
            && resource_entry(group_item(&answered, "").unwrap(), "pods/log").is_none(),
        "case {case:?}: a subresource stands under its resource rather than beside it, got \
         {answered:?}"
    );

    // The SAME surface the per-group document reports: the resources of one group version
    // read both ways name the same resources.
    let case = "the same surface as the per-group document";
    let legacy = dial(&config, case, "GET", "/apis/autoscaling/v2", None).await;
    let named: Vec<String> = legacy.body["resources"]
        .as_array()
        .map(|held| {
            held.iter()
                .filter_map(|entry| entry["name"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let answered = discover(&config, case, "/apis", &aggregated_accept("v2")).await;
    let aggregated: Vec<String> = group_item(&answered, "autoscaling")
        .and_then(|item| item["versions"][0]["resources"].as_array().cloned())
        .map(|held| {
            held.iter()
                .filter_map(|entry| entry["resource"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        aggregated, named,
        "case {case:?}: both readings must name the same resources, got {aggregated:?} and \
         {named:?}"
    );

    // And a client that asks for NO aggregated document reads the legacy documents
    // unchanged, whichever root it addresses.
    for (case, root, kind) in [
        ("the legacy core root", "/api", "APIVersions"),
        ("the legacy group list", "/apis", "APIGroupList"),
    ] {
        let answered = discover(&config, case, root, "application/json").await;
        assert_eq!(
            answered.body["kind"],
            json!(kind),
            "case {case:?}: expected the legacy document, got {answered:?}"
        );
    }
}
