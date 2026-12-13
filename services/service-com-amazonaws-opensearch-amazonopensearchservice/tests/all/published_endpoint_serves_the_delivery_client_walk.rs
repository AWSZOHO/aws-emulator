// SPDX-License-Identifier: CC0-1.0

//! The WHOLE OpenSearch REST surface a delivery client walks at the address a fine-grained
//! access-control domain PUBLISHED — from the health poll it opens with to the mappings it
//! reads the delivered documents back through.
//!
//! RULE, one level above the recorded case: **every route of the OpenSearch REST API addressed
//! to an address the control plane published for a domain this store holds is answered by that
//! domain's own data plane and by nothing else — the principal the create named as master user
//! is served each of them out of the templates, indexes, documents and security records that
//! domain holds, and a principal no role mapping binds is refused the CLUSTER's own
//! `403 security_exception` on each of them — so no route of that surface is ever answered by
//! the front door's service-dispatch envelope, which names no domain and would tell an
//! authorization verdict as a routing fault.**
//!
//! `DomainStatus$Endpoint` is "the domain-specific endpoint used to submit index, search, and
//! data upload requests to the domain" (`smithy_query(query="shape", shape="DomainStatus")`),
//! so a route that address does not serve is a route no client of the domain can reach: the
//! whole walk below is what a producer's client does after reading that member.
//!
//! What these rows span is the ROUTES — the sibling suites span the ADDRESSES a domain is
//! reached by ([`super::front_door_claims_every_published_domain_address`]) and the forms the
//! master user may be NAMED by ([`super::fgac_master_role_probe`]) — one row per request of the
//! walk: the cluster health, the strict index template that decides which documents conform,
//! the security plugin's role and role-mapping API, the bulk write of a conforming and a
//! conflicting document, the `_cat` listing, the count, the search and the index mappings. Each
//! answer is then asserted against the state the walk itself wrote, so a route that answered
//! without reading the domain fails here.
//!
//! The harness is this crate's own ([`super::domain_lifecycle`]); the session, the identity
//! grant and the published-address split come from [`super::published_domain_address`], the
//! signed data-plane request and the bulk item reading from
//! [`super::domain_rest_data_plane`] and [`super::domain_rest_bulk_and_index_apis`], rather
//! than a second copy of any of them.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use super::domain_lifecycle::{error_code, settled_domain, Answer, Emulator};
use super::domain_rest_bulk_and_index_apis::items;
use super::domain_rest_data_plane::{error_type, rest_payload};
use super::published_domain_address::{given_role_policy, given_session, role_arn, split_address};

/// The engine release every domain here runs.
const ENGINE_VERSION: &str = "OpenSearch_2.11";

/// The role the create names as the domain's master user, the session a client of it reaches
/// the domain with, and that session's access key id.
const MASTER_ROLE: &str = "fgac-walk-master";
const MASTER_SESSION: &str = "walk-master-session";
const MASTER_KEY_ID: &str = "ASIAEXAMPLEWALKMSTR1";

/// The role a producer signs as, its session and that session's access key id — the principal
/// a role mapping has to bind before the cluster serves it anything.
const PRODUCER_ROLE: &str = "fgac-walk-producer";
const PRODUCER_SESSION: &str = "walk-producer-session";
const PRODUCER_KEY_ID: &str = "ASIAEXAMPLEWALKPROD1";

/// A role nothing here holds a session of: naming it as a domain's master user leaves every
/// principal below unmapped on that domain.
const ABSENT_MASTER_ROLE: &str = "fgac-walk-absent-master";

/// The two domains the tests below create.
const SERVED_DOMAIN: &str = "fgac-walk-served";
const GUARDED_DOMAIN: &str = "fgac-walk-guarded";

/// The dated index the walk writes into — the name a delivery rotating its index once a day
/// gives it — and the pattern the template below applies to.
const INDEX: &str = "events-2026-01-01";
const TEMPLATE_PATTERN: &str = "events-*";

/// The index template the walk installs, and the security role and mapping it creates.
const TEMPLATE: &str = "strict-events";
const SECURITY_ROLE: &str = "delivery-writer";

/// The two documents the bulk write carries: one the template's mappings take, one that
/// introduces a field they do not map.
const CONFORMING_ID: &str = "conforming";
const CONFLICTING_ID: &str = "conflicting";

/// The error the engine refuses a document that introduces an unmapped field under
/// `dynamic: strict` with (`crate::state::ingest`).
const STRICT_MAPPING_ERROR: &str = "strict_dynamic_mapping_exception";

/// The identity-based grant in force on a role a test signs as: this service's data-plane
/// actions on every domain, so what is left to decide is the cluster's own part.
fn data_plane_policy() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": "es:ESHttp*", "Resource": "*" }]
    })
}

/// The domain's own `AccessPolicies`: the account root delegation a client writes, which hands
/// the decision to the identity policies in force on the signing principal.
fn access_policies() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": format!("arn:aws:iam::{}:root", ::engine::emulator_account_id()) },
            "Action": "es:ESHttp*",
            "Resource": "*"
        }]
    })
    .to_string()
}

/// The index template the walk installs: the mappings a delivered document is judged by, with
/// `dynamic` set to `strict` so a document carrying a field they do not map is refused.
fn template_body() -> Value {
    json!({
        "index_patterns": [TEMPLATE_PATTERN],
        "template": {
            "mappings": {
                "dynamic": "strict",
                "properties": {
                    "event": { "type": "keyword" },
                    "amount": { "type": "long" }
                }
            }
        }
    })
}

/// The security role the walk creates for the producer: the cluster and index actions holding
/// it is worth.
fn security_role_body() -> Value {
    json!({
        "cluster_permissions": ["cluster_composite_ops"],
        "index_permissions": [{
            "index_patterns": [TEMPLATE_PATTERN],
            "allowed_actions": ["crud", "create_index"]
        }]
    })
}

/// The bulk stream the walk writes: the action line and the source line of each document,
/// joined and terminated by the newline the API delimits them with.
fn bulk_payload() -> String {
    let lines = [
        json!({ "index": { "_index": INDEX, "_id": CONFORMING_ID } }),
        json!({ "event": "checkout", "amount": 42 }),
        json!({ "index": { "_index": INDEX, "_id": CONFLICTING_ID } }),
        json!({ "event": "checkout", "amount": 7, "unmapped": "a field the template never maps" }),
    ];
    let mut payload = String::new();
    for line in lines {
        payload.push_str(&line.to_string());
        payload.push('\n');
    }
    payload
}

/// One request of the walk: what it is, and the request a client makes for it.
struct Step {
    case: &'static str,
    method: &'static str,
    path: String,
    /// The body as the client sends it — one JSON document for most routes, the
    /// newline-delimited stream the bulk API takes for the write, nothing for a plain read.
    payload: String,
}

impl Step {
    fn new(case: &'static str, method: &'static str, path: String, payload: String) -> Self {
        Self {
            case,
            method,
            path,
            payload,
        }
    }
}

/// The walk, in the order a client makes it: each row is one route of the REST surface the
/// published address has to serve, and the rows after the write read what it wrote.
fn walk() -> Vec<Step> {
    vec![
        Step::new(
            "the cluster health a client polls for readiness",
            "GET",
            "/_cluster/health".to_string(),
            String::new(),
        ),
        Step::new(
            "the strict index template that decides which documents conform",
            "PUT",
            format!("/_index_template/{TEMPLATE}"),
            template_body().to_string(),
        ),
        Step::new(
            "the security plugin's role for the producer",
            "PUT",
            format!("/_plugins/_security/api/roles/{SECURITY_ROLE}"),
            security_role_body().to_string(),
        ),
        Step::new(
            "the role mapping that binds the producer's role",
            "PUT",
            format!("/_plugins/_security/api/rolesmapping/{SECURITY_ROLE}"),
            json!({ "backend_roles": [role_arn(PRODUCER_ROLE)] }).to_string(),
        ),
        Step::new(
            "the bulk write of a conforming and a conflicting document",
            "POST",
            "/_bulk".to_string(),
            bulk_payload(),
        ),
        Step::new(
            "the index listing a client reads the delivery back from",
            "GET",
            format!("/_cat/indices/{TEMPLATE_PATTERN}?format=json"),
            String::new(),
        ),
        Step::new(
            "the document count of the dated index",
            "GET",
            format!("/{INDEX}/_count"),
            String::new(),
        ),
        Step::new(
            "the search that reads what the cluster took",
            "POST",
            format!("/{INDEX}/_search"),
            json!({}).to_string(),
        ),
        Step::new(
            "the mappings the delivered documents were judged by",
            "GET",
            format!("/{INDEX}/_mapping"),
            String::new(),
        ),
    ]
}

/// One step of the walk, dialled exactly as a client dials it: the AUTHORITY of the published
/// value is the host the request carries and signs, and whatever that value carries after it is
/// the prefix of the request path.
async fn asked(emulator: &Emulator, access_key_id: &str, address: &str, step: &Step) -> Answer {
    let (authority, prefix) = split_address(address);
    rest_payload(
        emulator,
        access_key_id,
        authority,
        step.method,
        &format!("{prefix}{}", step.path),
        step.payload.clone(),
    )
    .await
}

/// Create a fine-grained-access-control domain whose master user is `master_arn`, wait for the
/// condition a client waits on — the domain reporting itself created with nothing in flight —
/// and answer the address `DomainStatus$Endpoint` published for it.
async fn published_fgac_domain(emulator: &Emulator, name: &str, master_arn: &str) -> String {
    let created = emulator
        .create(json!({
            "DomainName": name,
            "EngineVersion": ENGINE_VERSION,
            "EncryptionAtRestOptions": { "Enabled": true },
            "NodeToNodeEncryptionOptions": { "Enabled": true },
            "DomainEndpointOptions": { "EnforceHTTPS": true },
            "AdvancedSecurityOptions": {
                "Enabled": true,
                "InternalUserDatabaseEnabled": false,
                "MasterUserOptions": { "MasterUserARN": master_arn }
            },
            "AccessPolicies": access_policies(),
        }))
        .await;
    assert_eq!(
        created.status, 200,
        "case \"CreateDomain({name:?}) with fine-grained access control\": expected 200, got {} \
         with {:?}",
        created.status, created.body
    );
    let status = settled_domain(emulator, name).await;
    status["Endpoint"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case \"DescribeDomain({name:?})\": expected a published Endpoint, got {status:?}")
        })
        .to_string()
}

/// The cluster a domain's own data plane names itself by, so a served answer is read as THAT
/// domain's and not as any 200.
fn cluster_name(domain: &str) -> String {
    format!("{}:{domain}", ::engine::emulator_account_id())
}

/// RULE: the master user is served every route of the walk at the published address, each out
/// of the state that domain holds.
#[tokio::test]
async fn the_published_endpoint_serves_the_master_every_route_of_the_walk() {
    let emulator = Emulator::new();
    // The session a client of the master role reaches the domain with, and the role's own
    // identity grant of this service's data-plane actions.
    given_session(&emulator, MASTER_ROLE, MASTER_SESSION, MASTER_KEY_ID);
    given_role_policy(&emulator, MASTER_ROLE, data_plane_policy());
    let address = published_fgac_domain(&emulator, SERVED_DOMAIN, &role_arn(MASTER_ROLE)).await;

    let mut answers: BTreeMap<&'static str, Answer> = BTreeMap::new();
    for step in walk() {
        let answer = asked(&emulator, MASTER_KEY_ID, &address, &step).await;
        assert!(
            (200..300).contains(&answer.status),
            "case {:?}: expected the domain's data plane to serve the master user, got {} with \
             {:?}",
            step.case,
            answer.status,
            answer.body
        );
        // …and by the DOMAIN, never by the front door's service dispatch, which answers an
        // envelope of its own for a request it resolves no service for.
        assert!(
            answer.body["__type"].is_null() && error_code(&answer).is_empty(),
            "case {:?}: expected the cluster's own answer, got {} with {:?}",
            step.case,
            answer.status,
            answer.body
        );
        answers.insert(step.case, answer);
    }
    let answer = |case: &str| -> &Answer {
        answers
            .get(case)
            .unwrap_or_else(|| panic!("case {case:?}: the walk answered every step"))
    };

    // The health names THIS domain's cluster and reports the nodes its configuration
    // provisions, both read off the domain record.
    let health = answer("the cluster health a client polls for readiness");
    assert_eq!(
        health.body["cluster_name"].as_str(),
        Some(cluster_name(SERVED_DOMAIN).as_str()),
        "case \"the cluster health\": expected this domain's own cluster, got {:?}",
        health.body
    );
    assert!(
        health.body["number_of_nodes"].as_i64().unwrap_or_default() > 0,
        "case \"the cluster health\": expected the nodes the domain provisions, got {:?}",
        health.body
    );

    // The template and the two security records are taken as written.
    assert_eq!(
        answer("the strict index template that decides which documents conform").body
            ["acknowledged"]
            .as_bool(),
        Some(true),
        "case \"the index template\": expected it acknowledged, got {:?}",
        answer("the strict index template that decides which documents conform").body
    );
    for case in [
        "the security plugin's role for the producer",
        "the role mapping that binds the producer's role",
    ] {
        assert_eq!(
            answer(case).body["status"].as_str(),
            Some("CREATED"),
            "case {case:?}: expected the plugin to report the record created, got {} with {:?}",
            answer(case).status,
            answer(case).body
        );
    }

    // The bulk write is judged by the template's mappings: the conforming document is taken
    // and the conflicting one is refused as the strict mapping conflict it is, each reported
    // per item while the request itself answers 200.
    let bulk = answer("the bulk write of a conforming and a conflicting document");
    assert_eq!(
        bulk.body["errors"].as_bool(),
        Some(true),
        "case \"the bulk write\": expected the refused document to be reported, got {:?}",
        bulk.body
    );
    let reported = items(bulk);
    let outcomes: Vec<(i64, Option<String>)> = reported
        .iter()
        .map(|(_, status, _, error)| (*status, error.clone()))
        .collect();
    assert_eq!(
        outcomes,
        vec![
            (201, None),
            (400, Some(STRICT_MAPPING_ERROR.to_string())),
        ],
        "case \"the bulk write\": expected the conforming document taken and the conflicting \
         one refused, got {reported:?}"
    );

    // Every read of the walk then reports exactly the one document the cluster took.
    let listing = answer("the index listing a client reads the delivery back from");
    let no_rows: Vec<Value> = Vec::new();
    let rows: Vec<(Option<&str>, Option<&str>)> = listing
        .body
        .as_array()
        .unwrap_or(&no_rows)
        .iter()
        .map(|row| (row["index"].as_str(), row["docs.count"].as_str()))
        .collect();
    assert_eq!(
        rows,
        vec![(Some(INDEX), Some("1"))],
        "case \"the index listing\": expected one row for the dated index holding the taken \
         document, got {:?}",
        listing.body
    );
    assert_eq!(
        answer("the document count of the dated index").body["count"].as_i64(),
        Some(1),
        "case \"the count\": expected the one taken document, got {:?}",
        answer("the document count of the dated index").body
    );
    let search = answer("the search that reads what the cluster took");
    assert_eq!(
        (
            search.body["hits"]["total"]["value"].as_i64(),
            search.body["hits"]["hits"][0]["_id"].as_str()
        ),
        (Some(1), Some(CONFORMING_ID)),
        "case \"the search\": expected the conforming document alone, got {:?}",
        search.body
    );
    let mapping = answer("the mappings the delivered documents were judged by");
    assert_eq!(
        (
            mapping.body[INDEX]["mappings"]["dynamic"].as_str(),
            mapping.body[INDEX]["mappings"]["properties"]["amount"]["type"].as_str()
        ),
        (Some("strict"), Some("long")),
        "case \"the mappings\": expected the template's own mappings on the index it created, \
         got {:?}",
        mapping.body
    );
}

/// RULE, the other half: on the same surface and the same published address, a principal no
/// role mapping binds is refused the CLUSTER's own `403 security_exception` on every route of
/// the walk — an authorization verdict, never a routing fault.
#[tokio::test]
async fn a_principal_no_mapping_binds_is_refused_every_route_of_the_walk() {
    let emulator = Emulator::new();
    given_session(&emulator, PRODUCER_ROLE, PRODUCER_SESSION, PRODUCER_KEY_ID);
    given_role_policy(&emulator, PRODUCER_ROLE, data_plane_policy());
    // The master is a role nothing here holds a session of, so the producer below is the
    // position a delivery role is in before a mapping binds it.
    let address =
        published_fgac_domain(&emulator, GUARDED_DOMAIN, &role_arn(ABSENT_MASTER_ROLE)).await;

    for step in walk() {
        let answer = asked(&emulator, PRODUCER_KEY_ID, &address, &step).await;
        assert_eq!(
            (answer.status, error_type(&answer)),
            (403, "security_exception".to_string()),
            "case {:?}: expected the cluster's own refusal of an unmapped principal, got {} \
             with {:?}",
            step.case,
            answer.status,
            answer.body
        );
    }
}
