// SPDX-License-Identifier: CC0-1.0

//! The AGGREGATED discovery documents a cluster's API server answers `/api` and `/apis`
//! with: the whole API surface of the server in ONE answer, for a client that asked for it.
//!
//! # The rule this module implements
//!
//! Discovery is what every Kubernetes client does before it addresses anything, and the
//! legacy shape of it costs one request per GROUP VERSION: the client reads the group list
//! and then an `APIResourceList` for each group version in it. A server of this version
//! answers the same surface as ONE document instead — `APIGroupDiscoveryList`, "a single
//! aggregated discovery document" carrying every group, every version of each group and
//! every resource of each version, including each resource's subresources — and a client
//! asks for it by CONTENT NEGOTIATION, naming the aggregated kind in its `Accept`
//! ([`asked`]). A server that answers such a request with the legacy document instead is
//! one every client falls back from, resolving the surface request by request; the answer
//! is the same surface either way, so what the fallback costs is the client's time.
//!
//! The document is the SAME reading as the per-group documents this server serves
//! ([`super::kubernetes_api`]): it is built from those very `APIResourceList` values, so a
//! client that aggregates discovery and one that walks it group by group cannot be told
//! different things about what this server serves. Nothing here is a second table of the
//! surface.
//!
//! A subresource is not a resource of its own in this shape: `pods/log` is reported as the
//! `log` SUBRESOURCE of `pods`, which is how the aggregated kind carries one, while the
//! legacy list reports it as an entry whose name carries the slash.

use ::serde_json::{json, Value};

/// The group the aggregated discovery kinds belong to, and the kind itself.
pub const AGGREGATED_DISCOVERY_GROUP: &str = "apidiscovery.k8s.io";
/// See [`AGGREGATED_DISCOVERY_GROUP`].
pub const AGGREGATED_DISCOVERY_KIND: &str = "APIGroupDiscoveryList";

/// The versions of that kind this server answers with, newest FIRST: a client offers the
/// ones it can read and is answered with the first of these it offered.
const SERVED_VERSIONS: [&str; 2] = ["v2", "v2beta1"];

/// What a group version's entry reports about how current its reading is. Every group this
/// server reports is served by the server itself, so each one is read at the instant it is
/// answered rather than from a stale aggregation of another server's.
const FRESHNESS_CURRENT: &str = "Current";

/// The two scopes a resource is reported under: one that lives in a namespace and one that
/// belongs to the cluster.
const SCOPE_NAMESPACED: &str = "Namespaced";
/// See [`SCOPE_NAMESPACED`].
const SCOPE_CLUSTER: &str = "Cluster";

/// The version of the aggregated kind `accept` asks for, and `None` for an `Accept` that
/// asks for no aggregated document at all — which is every client that reads the legacy
/// shape.
///
/// The header is a list of media ranges, each with its own parameters; an aggregated one
/// names this module's group, kind and a version in its parameters
/// (`application/json;g=apidiscovery.k8s.io;v=v2;as=APIGroupDiscoveryList`). The client's
/// own ORDER decides, as content negotiation does: the first range it offered that this
/// server answers is the one answered.
#[must_use]
pub fn asked(accept: Option<&str>) -> Option<&'static str> {
    accept?.split(',').find_map(|range| {
        let mut group = None;
        let mut version = None;
        let mut kind = None;
        for parameter in range.split(';').skip(1) {
            match parameter.trim().split_once('=') {
                Some(("g", value)) => group = Some(value.trim()),
                Some(("v", value)) => version = Some(value.trim()),
                Some(("as", value)) => kind = Some(value.trim()),
                _ => {}
            }
        }
        if group != Some(AGGREGATED_DISCOVERY_GROUP) || kind != Some(AGGREGATED_DISCOVERY_KIND) {
            return None;
        }
        SERVED_VERSIONS
            .into_iter()
            .find(|served| Some(*served) == version)
    })
}

/// The media type an aggregated answer of `version` is written in, which is what tells the
/// client that negotiated it that it got the document it asked for rather than the legacy
/// one.
#[must_use]
pub fn media_type(version: &str) -> String {
    format!(
        "application/json;g={AGGREGATED_DISCOVERY_GROUP};v={version};as={AGGREGATED_DISCOVERY_KIND}"
    )
}

/// The aggregated document of `version` over the `APIResourceList` documents `lists`:
/// every group they belong to, with the versions and resources each of them serves.
///
/// Group versions of the SAME group are reported as versions of one group, in the order
/// they are given, because that is what a group's entry carries.
#[must_use]
pub fn document(version: &str, lists: &[Value]) -> Value {
    let mut groups: Vec<(String, Vec<Value>)> = Vec::new();
    for list in lists {
        let Some((group, discovered)) = discovered_version(list) else {
            continue;
        };
        match groups.iter_mut().find(|(held, _)| *held == group) {
            Some((_, versions)) => versions.push(discovered),
            None => groups.push((group, vec![discovered])),
        }
    }
    let items: Vec<Value> = groups
        .into_iter()
        .map(|(group, versions)| {
            json!({
                "metadata": { "name": group },
                "versions": versions,
            })
        })
        .collect();
    json!({
        "kind": AGGREGATED_DISCOVERY_KIND,
        "apiVersion": format!("{AGGREGATED_DISCOVERY_GROUP}/{version}"),
        "metadata": {},
        "items": items,
    })
}

/// The group one `APIResourceList` belongs to and that list as ONE version entry of it,
/// and `None` for a document that is no resource list at all.
///
/// The group and the version are the list's own `groupVersion`, which is `<group>/<version>`
/// outside the core group and the bare version inside it — so the core group is reported
/// under the empty name, as the aggregated kind reports it.
#[must_use]
fn discovered_version(list: &Value) -> Option<(String, Value)> {
    let group_version = list.get("groupVersion")?.as_str()?;
    let (group, version) = match group_version.split_once('/') {
        Some((group, version)) => (group, version),
        None => ("", group_version),
    };
    let mut resources: Vec<Value> = Vec::new();
    for entry in list.get("resources")?.as_array()? {
        let Some(name) = entry.get("name").and_then(Value::as_str) else {
            continue;
        };
        let kind = entry.get("kind").and_then(Value::as_str).unwrap_or_default();
        let response_kind = json!({ "group": group, "version": version, "kind": kind });
        let verbs = entry.get("verbs").cloned().unwrap_or_else(|| json!([]));
        // An entry whose name carries a slash is a SUBRESOURCE of the resource before the
        // slash, which this shape reports under that resource rather than beside it.
        if let Some((parent, subresource)) = name.split_once('/') {
            let held = resources.iter_mut().find(|resource| {
                resource.get("resource").and_then(Value::as_str) == Some(parent)
            });
            if let Some(held) = held {
                let entry = json!({
                    "subresource": subresource,
                    "responseKind": response_kind,
                    "verbs": verbs,
                });
                match held.get_mut("subresources").and_then(Value::as_array_mut) {
                    Some(subresources) => subresources.push(entry),
                    None => held["subresources"] = json!([entry]),
                }
            }
            continue;
        }
        let mut resource = json!({
            "resource": name,
            "responseKind": response_kind,
            "scope": match entry.get("namespaced").and_then(Value::as_bool) {
                Some(true) => SCOPE_NAMESPACED,
                _ => SCOPE_CLUSTER,
            },
            "singularResource": entry
                .get("singularName")
                .and_then(Value::as_str)
                .unwrap_or_default(),
            "verbs": verbs,
        });
        if let Some(short_names) = entry.get("shortNames") {
            resource["shortNames"] = short_names.clone();
        }
        resources.push(resource);
    }
    Some((
        group.to_string(),
        json!({
            "version": version,
            "resources": resources,
            "freshness": FRESHNESS_CURRENT,
        }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the version answered is the first aggregated range the CLIENT offered that
    /// this server serves, and an `Accept` naming no aggregated document at all asks for
    /// none.
    #[test]
    fn the_aggregated_version_answered_is_the_one_the_client_asked_for() {
        // (the case, the Accept header, the version answered)
        let rows: &[(&str, Option<&str>, Option<&str>)] = &[
            ("no header at all", None, None),
            ("the plain document", Some("application/json"), None),
            (
                "the newest version, as a client of this server offers it",
                Some(
                    "application/json;g=apidiscovery.k8s.io;v=v2;as=APIGroupDiscoveryList,\
                     application/json;g=apidiscovery.k8s.io;v=v2beta1;as=APIGroupDiscoveryList,\
                     application/json",
                ),
                Some("v2"),
            ),
            (
                "an older client, which offers the earlier version alone",
                Some(
                    "application/json;g=apidiscovery.k8s.io;v=v2beta1;as=APIGroupDiscoveryList,\
                     application/json",
                ),
                Some("v2beta1"),
            ),
            (
                "a version this server does not answer",
                Some("application/json;g=apidiscovery.k8s.io;v=v1;as=APIGroupDiscoveryList"),
                None,
            ),
            (
                "another group's kind",
                Some("application/json;g=example.com;v=v2;as=APIGroupDiscoveryList"),
                None,
            ),
            (
                "the group with no kind named",
                Some("application/json;g=apidiscovery.k8s.io;v=v2"),
                None,
            ),
            (
                "the protobuf encoding of an object",
                Some("application/vnd.kubernetes.protobuf"),
                None,
            ),
        ];
        for (case, accept, expected) in rows {
            let answered = asked(*accept);
            assert_eq!(
                answered, *expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }

    /// RULE: the aggregated document reports the SAME surface the per-group resource lists
    /// report — every group under its own name, every resource under its scope, singular
    /// name, verbs and short names, and every subresource under the resource it belongs to.
    #[test]
    fn the_aggregated_document_reports_the_surface_the_resource_lists_report() {
        let core = json!({
            "kind": "APIResourceList",
            "apiVersion": "v1",
            "groupVersion": "v1",
            "resources": [
                {
                    "name": "pods",
                    "singularName": "pod",
                    "namespaced": true,
                    "kind": "Pod",
                    "shortNames": ["po"],
                    "verbs": ["create", "delete", "get", "list"],
                },
                {
                    "name": "pods/log",
                    "singularName": "pod",
                    "namespaced": true,
                    "kind": "Pod",
                    "verbs": ["get"],
                },
                {
                    "name": "nodes",
                    "singularName": "node",
                    "namespaced": false,
                    "kind": "Node",
                    "verbs": ["get", "list"],
                },
            ],
        });
        let grouped = json!({
            "kind": "APIResourceList",
            "apiVersion": "v1",
            "groupVersion": "autoscaling/v2",
            "resources": [{
                "name": "horizontalpodautoscalers",
                "singularName": "horizontalpodautoscaler",
                "namespaced": true,
                "kind": "HorizontalPodAutoscaler",
                "shortNames": ["hpa"],
                "verbs": ["create", "get"],
            }],
        });
        let document = document("v2", &[core, grouped]);
        assert_eq!(
            document["apiVersion"],
            json!("apidiscovery.k8s.io/v2"),
            "case \"the document itself\": expected the aggregated group version, got \
             {document:?}"
        );
        assert_eq!(
            document["kind"],
            json!(AGGREGATED_DISCOVERY_KIND),
            "case \"the document itself\": expected the aggregated kind, got {document:?}"
        );
        // (the case, the item, the group name, the version, how many resources)
        let rows: &[(&str, usize, &str, &str, usize)] = &[
            ("the core group", 0, "", "v1", 2),
            ("a group of its own", 1, "autoscaling", "v2", 1),
        ];
        for (case, item, group, version, resources) in rows {
            let held = &document["items"][*item];
            assert_eq!(
                held["metadata"]["name"],
                json!(group),
                "case {case:?}: expected the group {group:?}, got {held:?}"
            );
            assert_eq!(
                held["versions"][0]["version"],
                json!(version),
                "case {case:?}: expected the version {version:?}, got {held:?}"
            );
            assert_eq!(
                held["versions"][0]["freshness"],
                json!(FRESHNESS_CURRENT),
                "case {case:?}: a group this server serves is read as it is answered, got \
                 {held:?}"
            );
            let held = held["versions"][0]["resources"]
                .as_array()
                .map(Vec::len)
                .unwrap_or_default();
            assert_eq!(
                held, *resources,
                "case {case:?}: expected {resources} resources, got {held}"
            );
        }
        let pods = &document["items"][0]["versions"][0]["resources"][0];
        assert_eq!(
            pods["resource"],
            json!("pods"),
            "case \"a namespaced resource\": expected the resource itself, got {pods:?}"
        );
        assert_eq!(
            pods["scope"],
            json!(SCOPE_NAMESPACED),
            "case \"a namespaced resource\": expected its scope, got {pods:?}"
        );
        assert_eq!(
            pods["singularResource"],
            json!("pod"),
            "case \"a namespaced resource\": expected its singular name, got {pods:?}"
        );
        assert_eq!(
            pods["shortNames"],
            json!(["po"]),
            "case \"a namespaced resource\": expected its short names, got {pods:?}"
        );
        assert_eq!(
            pods["responseKind"],
            json!({ "group": "", "version": "v1", "kind": "Pod" }),
            "case \"a namespaced resource\": expected the kind it answers with, got {pods:?}"
        );
        assert_eq!(
            pods["subresources"],
            json!([{
                "subresource": "log",
                "responseKind": { "group": "", "version": "v1", "kind": "Pod" },
                "verbs": ["get"],
            }]),
            "case \"a subresource\": it belongs to the resource before the slash, got \
             {pods:?}"
        );
        let nodes = &document["items"][0]["versions"][0]["resources"][1];
        assert_eq!(
            nodes["scope"],
            json!(SCOPE_CLUSTER),
            "case \"a resource of the cluster\": expected its scope, got {nodes:?}"
        );
        assert!(
            nodes.get("shortNames").is_none(),
            "case \"a resource of the cluster\": one the list names no short name for \
             reports none, got {nodes:?}"
        );
    }
}
