// SPDX-License-Identifier: CC0-1.0

//! WHERE IN THE STORE'S HISTORY an answer of the cluster's Kubernetes API stands, read
//! over the address the cluster itself publishes.
//!
//! The RULE under test: **every COLLECTION answer carries `metadata.resourceVersion`, the
//! revision the collection was read at, and it moves as the cluster's objects are written;
//! and a client that asks for the collection itself on the stream (`sendInitialEvents`) is
//! sent what is already there as `ADDED` events followed by a `BOOKMARK` event carrying
//! that revision and the `k8s.io/initial-events-end` annotation, after which the stream
//! reports what changes.**
//!
//! Those two members are the whole of what a stock Kubernetes client builds its cache
//! from: it lists a collection, reads the revision off the list and watches from it, or it
//! asks for the state on the stream and waits for the bookmark that ends it. An answer
//! without them leaves such a client waiting for a signal that never comes — so every
//! command built on that cache (a rollout it waits for, a condition it waits on) never
//! ends, which is worse than an error.
//!
//! The rows differ along what the rule generalises over: which collection is read (the
//! pods and the ConfigMaps of a namespace, the Deployments of another group, and a
//! cluster-wide collection), and whether the client asked for the initial state at all.
//!
//! The client is the raw one the Kubernetes API suite dials with
//! ([`crate::kubernetes_api::dial`] and the watch reader of
//! [`crate::kubernetes_watch_stream`]). Every wait is for a CONDITION, read again until it
//! holds or a generous deadline passes; nothing here measures elapsed time.

use serde_json::{json, Value};

use crate::kubernetes_api::dial;
use crate::kubernetes_watch_stream::{cluster_with_a_node, until, Watching};

/// The namespace these objects live in — the one Kubernetes creates with the cluster.
const NAMESPACE: &str = "default";

/// The annotation the bookmark that ends the initial state carries, as Kubernetes
/// documents it ("the bookmark event … will have the `k8s.io/initial-events-end`
/// annotation set to true").
const INITIAL_EVENTS_END: &str = "k8s.io/initial-events-end";

/// The revision the answer `read` states it was taken at, and `None` for an answer that
/// states none at all.
fn revision_of(read: &Value) -> Option<u64> {
    read["metadata"]["resourceVersion"]
        .as_str()?
        .parse::<u64>()
        .ok()
}

#[tokio::test]
async fn every_collection_answer_carries_the_revision_it_was_read_at() {
    let config = cluster_with_a_node("k8s-collection-revisions").await;
    let case = "the collections of a cluster";

    // The collections read, across the groups this server serves them in.
    let collections = [
        format!("/api/v1/namespaces/{NAMESPACE}/pods"),
        format!("/api/v1/namespaces/{NAMESPACE}/configmaps"),
        format!("/apis/apps/v1/namespaces/{NAMESPACE}/deployments"),
        "/api/v1/namespaces".to_string(),
    ];
    let mut before: Vec<u64> = Vec::new();
    for path in &collections {
        let read = dial(&config, case, "GET", path, None).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: {path:?} must be served, got {read:?}"
        );
        let revision = revision_of(&read.body).unwrap_or_else(|| {
            panic!("case {case:?}: {path:?} must state the revision it was read at, got {read:?}")
        });
        before.push(revision);
    }

    // A WRITE moves the store on, so the revision every later collection answer states is
    // above the one it stated before: that is what a client tells a stale read from a
    // current one by.
    let created = dial(
        &config,
        case,
        "POST",
        &format!("/api/v1/namespaces/{NAMESPACE}/configmaps"),
        Some(&json!({
            "metadata": { "name": "revision-marker" },
            "data": { "mode": "first" },
        })),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: the ConfigMap must be created, got {created:?}"
    );
    let written = revision_of(&json!({ "metadata": created.body["metadata"].clone() }))
        .unwrap_or_else(|| panic!("case {case:?}: a stored object carries a revision, got {created:?}"));
    for (path, earlier) in collections.iter().zip(before) {
        let read = dial(&config, case, "GET", path, None).await;
        let now = revision_of(&read.body).unwrap_or_else(|| {
            panic!("case {case:?}: {path:?} must state the revision it was read at, got {read:?}")
        });
        assert!(
            now >= written && now > earlier,
            "case {case:?}: {path:?} must state a revision at or past the write's \
             ({written}), got {now} where it stated {earlier} before"
        );
    }
}

#[tokio::test]
async fn a_watch_asked_for_the_initial_state_ends_it_with_a_bookmark() {
    let config = cluster_with_a_node("k8s-initial-events").await;
    let case = "a watch asked for the collection itself";

    // An object that is already there when the watch is opened, which is what the initial
    // state carries.
    let standing = "initial-state";
    let created = dial(
        &config,
        case,
        "POST",
        &format!("/api/v1/namespaces/{NAMESPACE}/configmaps"),
        Some(&json!({
            "metadata": { "name": standing },
            "data": { "mode": "first" },
        })),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: the ConfigMap that is already there must be created, got {created:?}"
    );

    let mut watching = Watching::open(
        &config,
        case,
        &format!(
            "/api/v1/namespaces/{NAMESPACE}/configmaps\
             ?watch=true&sendInitialEvents=true&resourceVersionMatch=NotOlderThan\
             &allowWatchBookmarks=true&timeoutSeconds=30"
        ),
    )
    .await;
    let read = until(
        &mut watching,
        case,
        "the bookmark that ends the initial state",
        |event| {
            event["type"] == json!("BOOKMARK")
                && event["object"]["metadata"]["annotations"][INITIAL_EVENTS_END] == json!("true")
        },
    )
    .await;
    // What came BEFORE it is the collection as it stood: the object that was already
    // there, reported as added.
    let added: Vec<&Value> = read
        .iter()
        .take_while(|event| event["type"] != json!("BOOKMARK"))
        .collect();
    assert!(
        added
            .iter()
            .any(|event| event["type"] == json!("ADDED")
                && event["object"]["metadata"]["name"] == json!(standing)),
        "case {case:?}: the initial state carries the object that is already there, got \
         {read:?}"
    );
    let bookmark = read
        .iter()
        .find(|event| event["type"] == json!("BOOKMARK"))
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        bookmark["object"]["kind"],
        json!("ConfigMap"),
        "case {case:?}: the bookmark is an object of the collection's own kind, got \
         {bookmark:?}"
    );
    assert!(
        bookmark["object"]["metadata"]["resourceVersion"]
            .as_str()
            .and_then(|revision| revision.parse::<u64>().ok())
            .is_some_and(|revision| revision > 0),
        "case {case:?}: the bookmark states the revision the stream has reached, got \
         {bookmark:?}"
    );

    // And the stream goes on reporting what CHANGES after it.
    let later = "after-the-bookmark";
    let created = dial(
        &config,
        case,
        "POST",
        &format!("/api/v1/namespaces/{NAMESPACE}/configmaps"),
        Some(&json!({
            "metadata": { "name": later },
            "data": { "mode": "second" },
        })),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: the ConfigMap created after the bookmark must be created, got \
         {created:?}"
    );
    until(&mut watching, case, "the change after the bookmark", |event| {
        event["type"] == json!("ADDED") && event["object"]["metadata"]["name"] == json!(later)
    })
    .await;
}

#[tokio::test]
async fn a_watch_that_asked_for_no_initial_state_is_sent_no_bookmark() {
    let config = cluster_with_a_node("k8s-no-initial-events").await;
    let case = "a watch that asked for no initial state";
    let standing = "no-bookmark";
    let created = dial(
        &config,
        case,
        "POST",
        &format!("/api/v1/namespaces/{NAMESPACE}/configmaps"),
        Some(&json!({
            "metadata": { "name": standing },
            "data": { "mode": "first" },
        })),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: the ConfigMap must be created, got {created:?}"
    );
    let mut watching = Watching::open(
        &config,
        case,
        &format!("/api/v1/namespaces/{NAMESPACE}/configmaps?watch=true&timeoutSeconds=3"),
    )
    .await;
    // The object that is already there is still reported, because a watch opened without
    // a revision reads what is there — and the stream carries no bookmark, because nothing
    // asked for the end of an initial state to be marked.
    let read = until(&mut watching, case, "the object that is already there", |event| {
        event["type"] == json!("ADDED") && event["object"]["metadata"]["name"] == json!(standing)
    })
    .await;
    assert!(
        read.iter().all(|event| event["type"] != json!("BOOKMARK")),
        "case {case:?}: expected no bookmark on a watch that asked for none, got {read:?}"
    );
}
