// SPDX-License-Identifier: CC0-1.0

//! That the endpoint a domain PUBLISHES carries that domain's own authorization verdict back
//! to a client which simply dials the value it was handed.
//!
//! RULE, one level above the recorded case: **the value a control plane publishes as a
//! resource's data-plane endpoint is an address THIS emulator serves for that resource, so a
//! client that takes that value and sends its request to it reaches the resource's own
//! authorization boundary and is answered that boundary's verdict — on a domain with
//! fine-grained access control, the cluster's `403` carrying `error.type` `security_exception`
//! for a principal no role mapping binds, and the cluster's own data for one a mapping does
//! bind.** `DomainStatus$Endpoint` is "the domain-specific endpoint used to submit index,
//! search, and data upload requests to the domain", so a published value this emulator serves
//! nothing at answers such a client with a routing failure instead — a different and unhandled
//! error class, with no status, no error document and no verdict at all, while the control
//! plane keeps reporting the domain as up.
//!
//! The rows span what the rule generalises over: the identity grant the refused principal
//! carries (one scoped to the domain's own resource ARN, a service-wide one, and none at all
//! — so the verdict is the CLUSTER's wherever the IAM layer admits the request) and the
//! request it sends (a search of one index, a search of every index the cluster holds, and a
//! count), each sent to the value `DescribeDomain` published, dialled exactly as a client
//! dials it.
//!
//! The neighbouring rules stay where they are owned and are not re-asserted here: which
//! addresses the front door claims
//! ([`super::front_door_claims_every_published_domain_address`]), the FORM of every member a
//! descriptor publishes ([`super::published_endpoint_is_a_dns_host_name`]) and the GRAIN of a
//! role mapping ([`super::domain_rest_data_plane`]). The create body, the harness and the
//! session and policy seeding come from those suites; this one adds no second copy of them.

use serde_json::{json, Value};

use super::domain_lifecycle::{settled_domain, Answer, Emulator, DEFAULT_ACCESS_KEY_ID, REGION};
use super::domain_rest_data_plane::error_type;
use super::front_door_claims_every_published_domain_address::fgac_create;
use super::published_domain_address::{
    addresses_the_domains_plane, at_address, given_role_policy, given_session, published_endpoint,
    role_arn, split_address,
};

/// The domain every row is read on.
const DOMAIN: &str = "verdict-at-the-endpoint";

/// The index the routes read, created and seeded by the master user.
const INDEX: &str = "catalog";

/// The document the master seeds, which a served search must find.
const DOCUMENT: &str = "one";

/// The session name every seeded credential carries.
const SESSION: &str = "endpoint-session";

/// The security plugin's own all-permitting predefined role, which the last step binds one of
/// the refused principals to.
const ALL_ACCESS: &str = "all_access";

/// One principal the domain's cluster binds to no role: the role its session speaks for, the
/// access key id of that session, and the identity-based grant IAM holds for the role.
struct Principal {
    case: &'static str,
    role: &'static str,
    access_key_id: &'static str,
    /// `None` for a role carrying no identity policy at all.
    grant: Option<fn() -> Value>,
}

/// An identity-based policy allowing this service's data-plane actions on the domain's OWN
/// resource ARN — the grant a client writes for a role it means to reach one domain with.
fn grant_on_the_domain() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": "es:ESHttp*",
            "Resource": format!(
                "arn:aws:es:{REGION}:{}:domain/{DOMAIN}/*",
                ::engine::emulator_account_id()
            ),
        }],
    })
}

/// The same grant written service-wide, which is the other spelling of the same admission.
fn grant_on_every_resource() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": "es:ESHttp*", "Resource": "*" }],
    })
}

/// The table of principals: the grant the IAM layer reads is varied, and none of them is bound
/// by a role mapping, so each must be answered by the CLUSTER rather than by the IAM layer.
const PRINCIPALS: &[Principal] = &[
    Principal {
        case: "a role granted this service's data-plane actions on the domain's own ARN",
        role: "endpoint-scoped",
        access_key_id: "ASIAEXAMPLEENDPOINT1",
        grant: Some(grant_on_the_domain),
    },
    Principal {
        case: "a role granted them on every resource",
        role: "endpoint-wide",
        access_key_id: "ASIAEXAMPLEENDPOINT2",
        grant: Some(grant_on_every_resource),
    },
    Principal {
        case: "a role carrying no identity policy at all",
        role: "endpoint-ungranted",
        access_key_id: "ASIAEXAMPLEENDPOINT3",
        grant: None,
    },
];

/// The routes a principal is observed on, as `(case, method, path, body)`.
fn routes() -> Vec<(&'static str, &'static str, String, Option<Value>)> {
    vec![
        (
            "a search of one index",
            "POST",
            format!("/{INDEX}/_search"),
            Some(json!({})),
        ),
        (
            "a search of every index the cluster holds",
            "GET",
            "/_search".to_string(),
            None,
        ),
        (
            "a count",
            "GET",
            format!("/{INDEX}/_count"),
            None,
        ),
    ]
}

/// One request the MASTER user makes at the published address — every case's setup, and the
/// control that the address serves the domain at all.
async fn as_master(
    emulator: &Emulator,
    address: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> Answer {
    at_address(emulator, address, DEFAULT_ACCESS_KEY_ID, method, path, body).await
}

/// Assert `answered` is the CLUSTER's own refusal: the status and error type the security
/// plugin states, in the engine's own document rather than the front door's envelope or the
/// IAM layer's sentence.
fn assert_refused_by_the_cluster(answered: &Answer, case: &str) {
    assert_eq!(
        (answered.status, error_type(answered)),
        (403, "security_exception".to_string()),
        "case {case:?}: expected the cluster's own refusal at the published address, got {} \
         with {:?}",
        answered.status,
        answered.body
    );
    assert_eq!(
        answered.body["status"].as_i64(),
        Some(403),
        "case {case:?}: every error of this surface repeats its status in the body, got {:?}",
        answered.body
    );
    // The published address is answered by the DOMAIN: the front door's own envelope would
    // mean no service claimed the address the control plane told the client to use.
    assert_eq!(
        answered.body["__type"],
        Value::Null,
        "case {case:?}: the published address must be answered by the domain itself, got {} \
         with {:?}",
        answered.status,
        answered.body
    );
    // And the refusal is the cluster's rather than the IAM layer's, whose own refusal carries
    // a `Message` sentence and none of the engine's document.
    assert_eq!(
        answered.body["Message"],
        Value::Null,
        "case {case:?}: the IAM layer admits this request, so the refusal must be the \
         cluster's, got {:?}",
        answered.body
    );
}

/// RULE: every principal the domain's cluster binds to no role is refused `403
/// security_exception` AT THE PUBLISHED ADDRESS, whatever the IAM layer grants it, and binding
/// a mapping is the one change that makes those same requests serve — so the address carries
/// the domain's verdict instead of failing to be reached.
#[tokio::test]
async fn the_published_endpoint_answers_every_principal_with_the_clusters_verdict() {
    let emulator = Emulator::new();
    let created = emulator.create(fgac_create(DOMAIN, &json!({}))).await;
    assert_eq!(
        created.status, 200,
        "case \"CreateDomain with fine-grained access control\": expected 200, got {} with {:?}",
        created.status, created.body
    );
    settled_domain(&emulator, DOMAIN).await;

    // The value a client is CONFIGURED with, read where a client reads it.
    let address = published_endpoint(&emulator, DOMAIN, DOMAIN).await;
    assert!(
        addresses_the_domains_plane(&emulator, &address, DOMAIN),
        "case {DOMAIN:?}: expected the address this emulator answers the domain at, got \
         {address:?}"
    );
    assert!(
        !::service_common::data_plane_addressing::addresses_an_aws_endpoint(
            split_address(&address).0
        ),
        "case {DOMAIN:?}: a zone Amazon Web Services serves is never published, got {address:?}"
    );

    // The master user is the identity the domain names, so it is served at that address: the
    // index the rows read, and one document in it.
    let index = as_master(
        &emulator,
        &address,
        "PUT",
        &format!("/{INDEX}"),
        Some(json!({ "mappings": { "properties": { "title": { "type": "keyword" } } } })),
    )
    .await;
    assert_eq!(
        index.status, 200,
        "case \"the master creating the index at the published address\": expected 200, got {} \
         with {:?}",
        index.status, index.body
    );
    let seeded = as_master(
        &emulator,
        &address,
        "PUT",
        &format!("/{INDEX}/_doc/{DOCUMENT}"),
        Some(json!({ "title": "seeded" })),
    )
    .await;
    assert_eq!(
        (seeded.status, seeded.body["result"].as_str()),
        (201, Some("created")),
        "case \"the master seeding the index at the published address\": expected the engine's \
         own answer, got {} with {:?}",
        seeded.status,
        seeded.body
    );

    for principal in PRINCIPALS {
        given_session(
            &emulator,
            principal.role,
            SESSION,
            principal.access_key_id,
        );
        if let Some(grant) = principal.grant {
            given_role_policy(&emulator, principal.role, grant());
        }
        for (route, method, path, body) in routes() {
            let case = format!("{route} for {}", principal.case);
            let answered = at_address(
                &emulator,
                &address,
                principal.access_key_id,
                method,
                &path,
                body,
            )
            .await;
            assert_refused_by_the_cluster(&answered, &case);
        }
    }

    // Binding ONE of them to a role is the single change that makes its identical requests
    // serve at that identical address — so every refusal above is the cluster's decision and
    // not an address that answers nothing.
    let bound = PRINCIPALS.first().expect("the table holds a principal");
    let mapped = as_master(
        &emulator,
        &address,
        "PUT",
        &format!("/_plugins/_security/api/rolesmapping/{ALL_ACCESS}"),
        Some(json!({ "backend_roles": [role_arn(bound.role)], "users": [], "hosts": [] })),
    )
    .await;
    assert_eq!(
        mapped.status, 201,
        "case \"the master binding the role\": expected 201, got {} with {:?}",
        mapped.status, mapped.body
    );
    for (route, method, path, body) in routes() {
        let case = format!("{route} once a mapping binds {}", bound.case);
        let served = at_address(
            &emulator,
            &address,
            bound.access_key_id,
            method,
            &path,
            body,
        )
        .await;
        assert!(
            (200..300).contains(&served.status),
            "case {case:?}: expected the mapped principal to be served at the published \
             address, got {} with {:?}",
            served.status,
            served.body
        );
    }

    // And what it is served is the cluster's own data: the document the master seeded.
    let searched = at_address(
        &emulator,
        &address,
        bound.access_key_id,
        "POST",
        &format!("/{INDEX}/_search"),
        Some(json!({})),
    )
    .await;
    let ids: Vec<&str> = searched.body["hits"]["hits"]
        .as_array()
        .map(|hits| hits.iter().filter_map(|hit| hit["_id"].as_str()).collect())
        .unwrap_or_default();
    assert_eq!(
        ids,
        vec![DOCUMENT],
        "case \"the mapped principal's search at the published address\": expected the document \
         the master seeded, got {} with {:?}",
        searched.status,
        searched.body
    );
}
