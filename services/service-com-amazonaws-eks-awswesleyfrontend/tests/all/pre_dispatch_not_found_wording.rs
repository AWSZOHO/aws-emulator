// SPDX-License-Identifier: CC0-1.0

//! The 404 this service answers BEFORE a handler runs, against the 404 that handler
//! answers itself.
//!
//! RULE: which `ResourceNotFoundException` payload an absent cluster earns follows
//! WHAT the operation addresses, never WHEN the answer was reached. An operation
//! addressed to a resource INSIDE a cluster addresses one `(cluster, child)` pair, so
//! it reports the miss generically — the fixed sentence and no identity member at all
//! ([`service_com_amazonaws_eks_awswesleyfrontend::state::RESOURCE_NOT_FOUND_MESSAGE`])
//! — whichever half is absent, while an operation that only validates the cluster
//! before creating in it or enumerating it reports the CLUSTER, with `clusterName` set
//! and the message that names the same cluster. The exception's identity members are
//! all optional (`smithy_query query="shape" shape="ResourceNotFoundException"`), which
//! is what lets one path carry none.
//!
//! This service resolves the cluster in two places — the pre-dispatch layer that
//! answers the earlier stages of a request ahead of a body the framework's own walk
//! would refuse, and the operation's own handler — so the same request can reach either
//! one depending ONLY on whether its body breaks a modelled constraint. That is not
//! something a caller can see, so both must answer the same body.
//!
//! The rows span what the rule divides and what reaches which resolver: both sides of
//! the division (the add-on operations addressed to a `(cluster, add-on)` pair against
//! the creates and listings that validate the cluster alone), a body the walk WOULD
//! refuse and one it accepts for the same operation, the HTTP shapes those operations
//! take, and whether the cluster was never created or merely holds no such child.

use service_com_amazonaws_eks_awswesleyfrontend::state::{
    cluster_not_found_message, RESOURCE_NOT_FOUND_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::cluster_lifecycle::{access_entry_cluster_request, describe_when_active, REGION};
use crate::not_found_payload::IDENTITY_MEMBERS;
use crate::wire::{call, emulator, encode_label, error_code, read_until, Answer};

/// A cluster name no store here holds.
const GHOST_CLUSTER: &str = "wording-ghost-cluster";

/// A value no member of the modelled `ResolveConflicts` enum carries
/// (`smithy_query query="shape" shape="ResolveConflicts"`), so a request supplying it
/// is one the framework's validating walk would refuse — which is what sends the
/// request to the pre-dispatch resolver rather than to the handler.
const UNDEFINED_RESOLVE_CONFLICTS: &str = "RESOLVE_EVERYTHING";

/// A value the enum DOES carry, so the same request reaches the handler instead.
const DEFINED_RESOLVE_CONFLICTS: &str = "OVERWRITE";

/// One request, as a row of the tables.
struct Row {
    case: String,
    method: &'static str,
    uri: String,
    body: String,
}

/// `UpdateAddon` on `(cluster, add-on)`, once with a body the walk would refuse and
/// once with one it accepts — the one operation of this service whose `resolveConflicts`
/// can be driven either way while everything else about the request stays put.
///
/// The row whose body the walk refuses is only a 404 row where the CLUSTER is absent:
/// on a cluster that resolves, the `resolveConflicts` complaint is this API's own
/// answer and comes after the resolution, which is the order the add-on member keeps.
fn pair_resolving(cluster: &str, cluster_exists: bool) -> Vec<Row> {
    let name = encode_label(cluster);
    let mut rows = vec![
        Row {
            case: format!("UpdateAddon with a resolveConflicts the walk accepts, on {cluster:?}"),
            method: "POST",
            uri: format!("/clusters/{name}/addons/vpc-cni/update"),
            body: serde_json::json!({ "resolveConflicts": DEFINED_RESOLVE_CONFLICTS }).to_string(),
        },
        Row {
            case: format!("UpdateAddon with no body at all, on {cluster:?}"),
            method: "POST",
            uri: format!("/clusters/{name}/addons/vpc-cni/update"),
            body: serde_json::json!({}).to_string(),
        },
        Row {
            case: format!("DescribeAddon, on {cluster:?}"),
            method: "GET",
            uri: format!("/clusters/{name}/addons/vpc-cni"),
            body: String::new(),
        },
        Row {
            case: format!("DeleteAddon, on {cluster:?}"),
            method: "DELETE",
            uri: format!("/clusters/{name}/addons/vpc-cni"),
            body: String::new(),
        },
    ];
    if !cluster_exists {
        rows.push(Row {
            case: format!("UpdateAddon with a resolveConflicts the walk refuses, on {cluster:?}"),
            method: "POST",
            uri: format!("/clusters/{name}/addons/vpc-cni/update"),
            body: serde_json::json!({ "resolveConflicts": UNDEFINED_RESOLVE_CONFLICTS })
                .to_string(),
        });
    }
    rows
}

/// The other side of the division: operations that only validate the cluster, each
/// reached once through the pre-dispatch resolver (a body the walk would refuse) and
/// once through its own handler.
fn cluster_resolving(cluster: &str) -> Vec<Row> {
    let name = encode_label(cluster);
    let principal = format!("arn:aws:iam::{}:role/probe", engine::emulator_account_id());
    vec![
        Row {
            case: format!("CreateAddon with a resolveConflicts the walk refuses, on {cluster:?}"),
            method: "POST",
            uri: format!("/clusters/{name}/addons"),
            body: serde_json::json!({
                "addonName": "vpc-cni",
                "resolveConflicts": UNDEFINED_RESOLVE_CONFLICTS,
            })
            .to_string(),
        },
        Row {
            case: format!("CreateAddon with a resolveConflicts the walk accepts, on {cluster:?}"),
            method: "POST",
            uri: format!("/clusters/{name}/addons"),
            body: serde_json::json!({
                "addonName": "vpc-cni",
                "resolveConflicts": DEFINED_RESOLVE_CONFLICTS,
            })
            .to_string(),
        },
        Row {
            case: format!("CreateAccessEntry, on {cluster:?}"),
            method: "POST",
            uri: format!("/clusters/{name}/access-entries"),
            body: serde_json::json!({ "principalArn": principal }).to_string(),
        },
        Row {
            case: format!("ListAddons, on {cluster:?}"),
            method: "GET",
            uri: format!("/clusters/{name}/addons"),
            body: String::new(),
        },
    ]
}

async fn send(router: &MultiServiceRouter, request: &Row) -> Answer {
    call(router, REGION, request.method, &request.uri, &request.body).await
}

/// The 404 every row must answer with: the status and the modelled error code.
fn assert_not_found(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 404,
        "case {case:?}: expected HTTP 404, got {answer:?}"
    );
    assert_eq!(
        error_code(answer),
        "ResourceNotFoundException",
        "case {case:?}: expected the not-found class, got {answer:?}"
    );
}

/// Create `name` and wait out the span the clock owes it, so it is `ACTIVE`: a real
/// cluster that holds no add-on, so a miss below is about the CHILD.
async fn active_cluster(router: &MultiServiceRouter, name: &str) {
    let created = call(
        router,
        REGION,
        "POST",
        "/clusters",
        &access_entry_cluster_request(name).to_string(),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "setup: creating cluster {name:?} must succeed, got {created:?}"
    );
    let active = describe_when_active(router, name).await;
    assert_eq!(
        active.cluster()["status"],
        serde_json::json!("ACTIVE"),
        "setup: {name:?} must become ACTIVE, got {active:?}"
    );
}

// ---------------------------------------------------------------------------
// RULE (half one): an operation addressed to a `(cluster, add-on)` pair reports the
// miss generically — whichever resolver answered it.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_pair_resolving_404_is_generic_whichever_resolver_answers_it() {
    let router = emulator();
    // A real cluster holding no add-on, beside one that was never created: the two
    // reasons a `(cluster, add-on)` pair cannot be resolved.
    active_cluster(&router, "wording-present").await;

    for (cluster, exists) in [(GHOST_CLUSTER, false), ("wording-present", true)] {
        for request in pair_resolving(cluster, exists) {
            let answer = send(&router, &request).await;
            let case = request.case.as_str();
            assert_not_found(case, &answer);
            assert_eq!(
                answer.body["message"].as_str(),
                Some(RESOURCE_NOT_FOUND_MESSAGE),
                "case {case:?}: expected the generic not-found sentence, got {:?}",
                answer.body["message"]
            );
            for member in IDENTITY_MEMBERS {
                assert_eq!(
                    answer.body[member],
                    serde_json::Value::Null,
                    "case {case:?}: the payload must not carry {member}, got {:?}",
                    answer.body[member]
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// RULE (half two): an operation that only validates the cluster still reports the
// CLUSTER — also whichever resolver answered it. The two halves differ by WHAT the
// operation addresses and by nothing else.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_cluster_resolving_404_names_the_cluster_whichever_resolver_answers_it() {
    let router = emulator();

    for request in cluster_resolving(GHOST_CLUSTER) {
        let answer = send(&router, &request).await;
        let case = request.case.as_str();
        assert_not_found(case, &answer);
        assert_eq!(
            answer.body["clusterName"].as_str(),
            Some(GHOST_CLUSTER),
            "case {case:?}: expected clusterName to name the missing cluster, got {:?}",
            answer.body["clusterName"]
        );
        assert_eq!(
            answer.body["message"].as_str(),
            Some(cluster_not_found_message(GHOST_CLUSTER).as_str()),
            "case {case:?}: expected the message that names the cluster, got {:?}",
            answer.body["message"]
        );
    }
}

// ---------------------------------------------------------------------------
// CONTROL: the wording is about ABSENCE, not a fixed answer — the same add-on update
// is served once the pair resolves.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_same_update_is_served_once_the_pair_resolves() {
    let router = emulator();
    let cluster = "wording-roundtrip";
    active_cluster(&router, cluster).await;

    let created = call(
        &router,
        REGION,
        "POST",
        &format!("/clusters/{cluster}/addons"),
        &serde_json::json!({ "addonName": "vpc-cni" }).to_string(),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "creating the add-on on a real cluster must succeed, got {created:?}"
    );

    // A new add-on reports `CREATING` until the clock owes it `ACTIVE`, and an update
    // of one still creating is refused for that state: wait for the CONDITION.
    let addon_uri = format!("/clusters/{cluster}/addons/vpc-cni");
    read_until(
        "the add-on reaching ACTIVE",
        "the add-on reports ACTIVE",
        || call(&router, REGION, "GET", &addon_uri, ""),
        |answer| answer.addon()["status"] == serde_json::json!("ACTIVE"),
    )
    .await;

    let updated = call(
        &router,
        REGION,
        "POST",
        &format!("/clusters/{cluster}/addons/vpc-cni/update"),
        &serde_json::json!({ "resolveConflicts": DEFINED_RESOLVE_CONFLICTS }).to_string(),
    )
    .await;
    assert_eq!(
        updated.status, 200,
        "the update of an add-on the cluster holds must be served, got {updated:?}"
    );
    assert_eq!(
        updated.body["update"]["type"],
        serde_json::json!("AddonUpdate"),
        "the accepted update must report its type, got {updated:?}"
    );

    // And the body the walk refuses is still refused on the same pair — as a complaint
    // about that member, not as a missing resource.
    let refused = call(
        &router,
        REGION,
        "POST",
        &format!("/clusters/{cluster}/addons/vpc-cni/update"),
        &serde_json::json!({ "resolveConflicts": UNDEFINED_RESOLVE_CONFLICTS }).to_string(),
    )
    .await;
    assert_eq!(
        refused.status, 400,
        "an undefined resolveConflicts on a resolvable pair must be refused 400, \
         got {refused:?}"
    );
}
