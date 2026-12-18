// SPDX-License-Identifier: CC0-1.0

//! The ceiling this API's tagging front end puts on the `tags` map a request carries,
//! and WHERE in the order it is answered.
//!
//! RULE: the `tags` map of a request is judged by ONE tagging front end, whichever
//! operation carries it, so a map carrying more entries than the maximum the model
//! declares on `TagMap` (`@length {min: 1, max: 50}`, `smithy_query query="shape"
//! shape="TagMap"`) is refused HTTP 400 in that front end's own class
//! (`BadRequestException`) and its own sentence
//! ([`service_com_amazonaws_eks_awswesleyfrontend::state::tag_ceiling_message`]) —
//! BEFORE the cluster or the resource the request is addressed to is resolved, because
//! HOW MANY tags a request asks for is decided by that request alone and no cluster and
//! no stored record can change the count.
//!
//! The tables below span what the rule generalises over:
//!
//! * the OPERATION carrying the map — every operation of this API whose input declares
//!   `tags: TagMap`, from the account-scoped creates through the cluster-scoped ones to
//!   the tag plane's own `TagResource`;
//! * HOW FAR past the ceiling the map is — one entry past it, two, and multiples of it
//!   — against the counts inside it, which are served;
//! * WHETHER the resource the request is addressed to exists, which is the half that
//!   pins the ORDER: the same map is refused the same way on a cluster that resolves,
//!   and nothing is written there.
//!
//! The recorded corpus's requests are single rows of this.

use std::collections::BTreeMap;

use service_com_amazonaws_eks_awswesleyfrontend::state::{
    tag_ceiling_message, MAX_TAGS_PER_RESOURCE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::cluster_lifecycle::{access_entry_cluster_request, describe_when_active, REGION};
use crate::wire::{call, emulator, encode_label, error_code, Answer, TAG_MUTATION_STATUS};

/// The class the tagging front end of this API states its refusals in: the only 400
/// the two operations of that front end declare
/// (`smithy_query query="operation" operation="TagResource"`), and — recorded
/// behaviour — the class every other operation's over-ceiling map earns too.
const BAD_REQUEST: &str = "BadRequestException";

/// A cluster name no store here holds, so a request addressed to it resolves nothing.
const GHOST_CLUSTER: &str = "tag-ceiling-ghost";

/// A role of the account this emulator serves, so the pass-role authorization (403) is
/// never what answers a row that needs a well-formed role ARN.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{}:role/{name}", engine::emulator_account_id())
}

/// An ARN under this service in the Region the rows are signed for.
fn cluster_arn(cluster: &str) -> String {
    format!(
        "arn:aws:eks:{REGION}:{}:cluster/{cluster}",
        engine::emulator_account_id()
    )
}

/// A tag map of `count` distinct entries.
fn distinct_tags(count: usize) -> BTreeMap<String, String> {
    (0..count)
        .map(|index| (format!("key-{index:04}"), format!("value-{index:04}")))
        .collect()
}

/// One request, as a row of the tables: the operation it calls and the HTTP shape an
/// SDK would send for it (`OPERATIONS.md` carries each route).
struct Row {
    operation: &'static str,
    method: &'static str,
    uri: String,
    body: String,
}

/// Every operation of this API that carries a `tags` map targeting `TagMap`, each with
/// `tags` set to `tags` and every other required member supplied, so the map is the only
/// thing a row can be refused for.
///
/// The list is the model's own: `smithy_query query="operation"
/// operation="CreateCluster,RegisterCluster,CreateNodegroup,CreateFargateProfile,
/// CreateAddon,CreateAccessEntry,CreateCapability,CreatePodIdentityAssociation,
/// AssociateIdentityProviderConfig,CreateEksAnywhereSubscription,TagResource"` reports a
/// `tags: TagMap` member on each, and they are every input shape of this service that
/// declares one.
fn tagged_requests(cluster: &str, suffix: &str, tags: &BTreeMap<String, String>) -> Vec<Row> {
    let name = encode_label(cluster);
    let tags = serde_json::to_value(tags).expect("a tag map serializes");
    vec![
        Row {
            operation: "CreateCluster",
            method: "POST",
            uri: "/clusters".to_string(),
            body: serde_json::json!({
                "name": format!("tag-ceiling-cluster-{suffix}"),
                "roleArn": role_arn("eksClusterRole"),
                "resourcesVpcConfig": { "subnetIds": ["subnet-aaaa1111", "subnet-bbbb2222"] },
                "tags": tags,
            })
            .to_string(),
        },
        Row {
            operation: "RegisterCluster",
            method: "POST",
            uri: "/cluster-registrations".to_string(),
            body: serde_json::json!({
                "name": format!("tag-ceiling-registered-{suffix}"),
                "connectorConfig": { "roleArn": role_arn("eksConnectorRole"), "provider": "OTHER" },
                "tags": tags,
            })
            .to_string(),
        },
        Row {
            operation: "CreateEksAnywhereSubscription",
            method: "POST",
            uri: "/eks-anywhere-subscriptions".to_string(),
            body: serde_json::json!({
                "name": format!("tag-ceiling-subscription-{suffix}"),
                "term": { "duration": 12, "unit": "MONTHS" },
                "tags": tags,
            })
            .to_string(),
        },
        Row {
            operation: "CreateAccessEntry",
            method: "POST",
            uri: format!("/clusters/{name}/access-entries"),
            body: serde_json::json!({
                "principalArn": role_arn("tag-ceiling-principal"),
                "tags": tags,
            })
            .to_string(),
        },
        Row {
            operation: "CreateCapability",
            method: "POST",
            uri: format!("/clusters/{name}/capabilities"),
            body: serde_json::json!({
                "capabilityName": "tag-ceiling-capability",
                "type": "KRO",
                "roleArn": role_arn("eksCapabilityRole"),
                "deletePropagationPolicy": "RETAIN",
                "tags": tags,
            })
            .to_string(),
        },
        Row {
            operation: "CreatePodIdentityAssociation",
            method: "POST",
            uri: format!("/clusters/{name}/pod-identity-associations"),
            body: serde_json::json!({
                "namespace": "default",
                "serviceAccount": "tag-ceiling-probe",
                "roleArn": role_arn("eksPodIdentityRole"),
                "tags": tags,
            })
            .to_string(),
        },
        Row {
            operation: "CreateNodegroup",
            method: "POST",
            uri: format!("/clusters/{name}/node-groups"),
            body: serde_json::json!({
                "nodegroupName": "tag-ceiling-nodegroup",
                "nodeRole": role_arn("eksNodeRole"),
                "subnets": ["subnet-aaaa1111", "subnet-bbbb2222"],
                "tags": tags,
            })
            .to_string(),
        },
        Row {
            operation: "CreateFargateProfile",
            method: "POST",
            uri: format!("/clusters/{name}/fargate-profiles"),
            body: serde_json::json!({
                "fargateProfileName": "tag-ceiling-profile",
                "podExecutionRoleArn": role_arn("eksFargateRole"),
                "tags": tags,
            })
            .to_string(),
        },
        Row {
            operation: "CreateAddon",
            method: "POST",
            uri: format!("/clusters/{name}/addons"),
            body: serde_json::json!({ "addonName": "vpc-cni", "tags": tags }).to_string(),
        },
        Row {
            operation: "AssociateIdentityProviderConfig",
            method: "POST",
            uri: format!("/clusters/{name}/identity-provider-configs/associate"),
            body: serde_json::json!({
                "oidc": {
                    "identityProviderConfigName": "tag-ceiling-oidc",
                    "issuerUrl": "https://oidc.example.com/tag-ceiling",
                    "clientId": "tag-ceiling-client",
                },
                "tags": tags,
            })
            .to_string(),
        },
        Row {
            operation: "TagResource",
            method: "POST",
            uri: format!("/tags/{}", encode_label(&cluster_arn(cluster))),
            body: serde_json::json!({ "tags": tags }).to_string(),
        },
    ]
}

async fn send(router: &MultiServiceRouter, request: &Row) -> Answer {
    call(router, REGION, request.method, &request.uri, &request.body).await
}

/// The one answer a map past the ceiling earns, whichever operation carried it.
fn assert_refused(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {answer:?}"
    );
    assert_eq!(
        error_code(answer),
        BAD_REQUEST,
        "case {case:?}: expected the {BAD_REQUEST} class, got {answer:?}"
    );
    assert_eq!(
        answer.body["message"].as_str(),
        Some(tag_ceiling_message(MAX_TAGS_PER_RESOURCE).as_str()),
        "case {case:?}: expected the tag-ceiling sentence, got {:?}",
        answer.body["message"]
    );
}

/// How far past the ceiling a refused row's map is: one entry past it, two, and
/// multiples of it.
fn over_the_ceiling() -> Vec<(&'static str, usize)> {
    vec![
        ("one entry past the ceiling", MAX_TAGS_PER_RESOURCE + 1),
        ("two entries past the ceiling", MAX_TAGS_PER_RESOURCE + 2),
        ("twice the ceiling", MAX_TAGS_PER_RESOURCE * 2),
        ("four times the ceiling", MAX_TAGS_PER_RESOURCE * 4),
    ]
}

/// Create `name` and wait out the span the clock owes it, so it is `ACTIVE`: a real
/// cluster for the rows that need one to resolve.
///
/// The body asks for an `authenticationMode` that serves the access-entry API, since
/// one row creates an access entry on it.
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
// RULE: the count is the request's own, so the ceiling is answered before the cluster
// the request is addressed to is resolved.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_map_past_the_ceiling_is_refused_before_the_request_is_resolved() {
    let router = emulator();

    for (why, count) in over_the_ceiling() {
        let tags = distinct_tags(count);
        for request in tagged_requests(GHOST_CLUSTER, &format!("absent-{count}"), &tags) {
            let case = format!("{why} / {} / no such cluster", request.operation);
            let answer = send(&router, &request).await;
            assert_refused(&case, &answer);
        }
    }
}

// ---------------------------------------------------------------------------
// RULE (the other half): the ceiling is about the COUNT, not about what is missing, so
// a cluster that resolves earns the same refusal — and nothing is written on it.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_same_map_is_refused_on_a_cluster_that_resolves() {
    let router = emulator();
    let cluster = "tag-ceiling-real";
    active_cluster(&router, cluster).await;

    for (why, count) in over_the_ceiling() {
        let tags = distinct_tags(count);
        for request in tagged_requests(cluster, &format!("present-{count}"), &tags) {
            let case = format!("{why} / {} / a cluster that resolves", request.operation);
            let answer = send(&router, &request).await;
            assert_refused(&case, &answer);
        }
    }

    // Nothing the refused creates asked for reached the store: each listing of the
    // cluster still names none of the resources those bodies asked to create.
    for (member, resource, uri) in [
        (
            "accessEntries",
            "tag-ceiling-principal",
            format!("/clusters/{cluster}/access-entries"),
        ),
        (
            "nodegroups",
            "tag-ceiling-nodegroup",
            format!("/clusters/{cluster}/node-groups"),
        ),
        (
            "fargateProfileNames",
            "tag-ceiling-profile",
            format!("/clusters/{cluster}/fargate-profiles"),
        ),
        (
            "capabilities",
            "tag-ceiling-capability",
            format!("/clusters/{cluster}/capabilities"),
        ),
        (
            "associations",
            "tag-ceiling-probe",
            format!("/clusters/{cluster}/pod-identity-associations"),
        ),
        (
            "identityProviderConfigs",
            "tag-ceiling-oidc",
            format!("/clusters/{cluster}/identity-provider-configs"),
        ),
    ] {
        let listed = call(&router, REGION, "GET", &uri, "").await;
        assert_eq!(
            listed.status, 200,
            "case {member:?}: the listing of a cluster that resolves must answer 200, \
             got {listed:?}"
        );
        let rendered = listed.body[member].to_string();
        assert!(
            !rendered.contains(resource),
            "case {member:?}: a refused create must write no {resource:?}, got {rendered}"
        );
    }

    // And the cluster carries none of the tags a refused request asked for.
    let tags = call(
        &router,
        REGION,
        "GET",
        &format!("/tags/{}", encode_label(&cluster_arn(cluster))),
        "",
    )
    .await;
    assert_eq!(
        tags.status, 200,
        "reading the cluster's tags must answer 200, got {tags:?}"
    );
    assert_eq!(
        tags.body["tags"]["key-0000"],
        serde_json::Value::Null,
        "a refused TagResource must leave the stored map alone, got {tags:?}"
    );
}

// ---------------------------------------------------------------------------
// POSITIVE CONTROL: the rule is a CEILING, so every count inside it is served — and a
// map at the ceiling itself reads back off the resource it was written to.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_map_inside_the_ceiling_is_served_and_reads_back() {
    let router = emulator();
    let cluster = "tag-ceiling-accepted";
    active_cluster(&router, cluster).await;

    // (case, how many entries) — each published end of the modelled bound and a count
    // between them.
    let accepted: Vec<(&str, usize)> = vec![
        ("the modelled minimum", 1),
        ("a count well inside the bound", 2),
        ("one entry below the ceiling", MAX_TAGS_PER_RESOURCE - 1),
        ("the ceiling itself", MAX_TAGS_PER_RESOURCE),
    ];

    for (case, count) in accepted {
        let tags = distinct_tags(count);
        let principal = role_arn(&format!("tag-ceiling-ok-{count}"));
        let created = call(
            &router,
            REGION,
            "POST",
            &format!("/clusters/{cluster}/access-entries"),
            &serde_json::json!({
                "principalArn": principal,
                "tags": serde_json::to_value(&tags).expect("a tag map serializes"),
            })
            .to_string(),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: a map of {count} entries must be served, got {created:?}"
        );

        // ROUND TRIP: the map is read back off the stored entry.
        let read = call(
            &router,
            REGION,
            "GET",
            &format!(
                "/clusters/{cluster}/access-entries/{}",
                encode_label(&principal)
            ),
            "",
        )
        .await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the stored access entry must read back, got {read:?}"
        );
        assert_eq!(
            read.body["accessEntry"]["tags"],
            serde_json::to_value(&tags).expect("a tag map serializes"),
            "case {case:?}: the entry must carry the map it was created with, got {read:?}"
        );
    }

    // The tag plane itself takes a map at the ceiling on the same resource.
    let at_ceiling = distinct_tags(MAX_TAGS_PER_RESOURCE);
    let tagged = call(
        &router,
        REGION,
        "POST",
        &format!("/tags/{}", encode_label(&cluster_arn(cluster))),
        &serde_json::json!({ "tags": serde_json::to_value(&at_ceiling).expect("serializes") })
            .to_string(),
    )
    .await;
    assert_eq!(
        tagged.status, TAG_MUTATION_STATUS,
        "a map at the ceiling must be served by the tag plane, got {tagged:?}"
    );
}
