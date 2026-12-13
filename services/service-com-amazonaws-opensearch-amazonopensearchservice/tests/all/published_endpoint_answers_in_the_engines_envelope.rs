// SPDX-License-Identifier: CC0-1.0

//! WHAT a request sent to the address a domain publishes is answered IN: the engine's own JSON
//! envelope, and never the front door's AWS-protocol error document.
//!
//! RULE, one level above the recorded case: **a request a client sends to the address the
//! control plane published for a domain's data plane is answered BY THAT DOMAIN'S OpenSearch
//! REST surface, so every answer carries the engine's own JSON — the document that route
//! answers with on a success, and the engine's error object (`error.type`, `error.reason`, the
//! `root_cause` repeating it and the status restated in the body) on a refusal — whatever the
//! route and whatever the outcome. The front door's own envelope, which names an AWS error
//! shape in `__type` and announces it in `x-amzn-errortype`, is never what a client of that
//! address is answered with: a client configured with `DomainStatus$Endpoint` parses the
//! engine's envelope, so an AWS-protocol document there cannot be read at all — not even to
//! tell "my request was invalid" from "the domain does not exist".**
//!
//! `DomainStatus$Endpoint` is the "domain-specific endpoint used to submit index, search, and
//! data upload requests to the domain" (`smithy_query(query="shape", shape="DomainStatus")`),
//! which is what makes the OpenSearch REST API the thing that must answer there; the WIRE
//! SHAPES of that API are recorded behaviour, since this service's Smithy model covers the
//! control plane and not the engine behind it.
//!
//! The rows span what the rule generalises over: the route class asked at the root of the
//! published address (the cluster banner, the health a client polls, an index create, a
//! document write, a search) and the REFUSAL classes beside them (a search body the engine
//! cannot read, a search of an index the domain does not hold, a path the surface serves no
//! handler for) — successes and refusals, each with the envelope that class answers in. Every
//! row is read on two domains in one store, on two releases of the engine, so an answer could
//! not be the one domain a single-domain store leaves no choice about.
//!
//! Every call travels the real wire path — an HTTP request through the multi-service router
//! into the mounted service, addressed at the published value exactly as a client dials it. The
//! control-plane harness is this crate's own ([`super::domain_lifecycle`]) and the
//! published-address helpers come from [`super::published_domain_address`]; this suite adds no
//! second copy of either.

use serde_json::{json, Value};

use super::domain_lifecycle::{settled_domain, Answer, Emulator, DEFAULT_ACCESS_KEY_ID};
use super::published_domain_address::{at_address, published_endpoint};

/// The tagline an OpenSearch cluster states in the cluster-info document it answers `GET /`
/// with. Recorded behaviour of the engine, as the whole shape of this surface is.
const TAGLINE: &str = "The OpenSearch Project: https://opensearch.org/";

/// The index every row's domain holds, created by the row that creates it.
const INDEX: &str = "envelope";

/// An index no domain of this store holds, so a read addressed to it is the engine's
/// missing-index class.
const ABSENT_INDEX: &str = "envelope-absent";

/// The domains the rows are read on: two in one store, on two releases of the engine.
const DOMAINS: [(&str, &str); 2] = [
    ("envelope-first-domain", "OpenSearch_2.11"),
    ("envelope-second-domain", "OpenSearch_2.19"),
];

/// WHICH envelope the engine answers a route class in.
enum Envelope {
    /// A document: the members the engine's answer for this route carries, none of which a
    /// served answer leaves out.
    Document(&'static [&'static str]),
    /// The engine's error object, of this type: `error.type`, a reason, the `root_cause`
    /// repeating the type, and the status restated in the body.
    EngineError(&'static str),
    /// The one error the engine states as a SENTENCE rather than an object: a path it has no
    /// handler registered for.
    UnroutedSentence,
}

/// One route a client sends to the published address, and what its answer must be.
struct Row {
    case: &'static str,
    method: &'static str,
    /// The path as the CLIENT writes it: the whole path belongs to the client, so no row
    /// carries a prefix of its own.
    path: String,
    body: Option<Value>,
    status: u16,
    envelope: Envelope,
    /// Members of the answer whose value the route decides, as `(JSON pointer, value)` — so a
    /// row asserts the answer is THIS domain's and about THIS request, not merely well shaped.
    exact: Vec<(&'static str, Value)>,
}

/// The table, in the order a client drives it: the index the later rows read is created by the
/// row that creates it.
fn rows(domain: &str) -> Vec<Row> {
    let cluster = format!("{}:{domain}", ::engine::emulator_account_id());
    vec![
        Row {
            case: "the cluster banner at the root of the published address",
            method: "GET",
            path: "/".to_string(),
            body: None,
            status: 200,
            // The cluster-info document: what this cluster is, which release it runs and the
            // engine's own tagline.
            envelope: Envelope::Document(&["name", "cluster_name", "cluster_uuid", "version"]),
            exact: vec![
                ("/name", json!(domain)),
                ("/cluster_name", json!(cluster)),
                ("/tagline", json!(TAGLINE)),
            ],
        },
        Row {
            case: "the cluster health a client polls",
            method: "GET",
            path: "/_cluster/health".to_string(),
            body: None,
            status: 200,
            envelope: Envelope::Document(&["cluster_name", "status", "number_of_nodes"]),
            exact: vec![("/cluster_name", json!(cluster))],
        },
        Row {
            case: "an index create carrying settings and mappings",
            method: "PUT",
            path: format!("/{INDEX}"),
            body: Some(json!({
                "settings": { "index": { "number_of_shards": 1, "number_of_replicas": 0 } },
                "mappings": { "properties": { "rank": { "type": "integer" } } },
            })),
            status: 200,
            envelope: Envelope::Document(&["acknowledged", "shards_acknowledged", "index"]),
            exact: vec![
                ("/acknowledged", json!(true)),
                ("/shards_acknowledged", json!(true)),
                ("/index", json!(INDEX)),
            ],
        },
        Row {
            case: "a document write",
            method: "PUT",
            path: format!("/{INDEX}/_doc/1?refresh=true"),
            body: Some(json!({ "rank": 7 })),
            status: 201,
            envelope: Envelope::Document(&["_index", "_id", "_version", "result", "_shards"]),
            exact: vec![
                ("/_index", json!(INDEX)),
                ("/_id", json!("1")),
                ("/result", json!("created")),
            ],
        },
        Row {
            case: "a search over the index",
            method: "POST",
            path: format!("/{INDEX}/_search"),
            body: Some(json!({ "query": { "match_all": {} } })),
            status: 200,
            envelope: Envelope::Document(&["timed_out", "_shards", "hits"]),
            exact: vec![
                ("/hits/total/value", json!(1)),
                ("/hits/hits/0/_source/rank", json!(7)),
            ],
        },
        Row {
            case: "a search body the engine cannot read",
            method: "POST",
            path: format!("/{INDEX}/_search"),
            body: Some(json!({ "querry": { "match_all": {} } })),
            status: 400,
            envelope: Envelope::EngineError("parsing_exception"),
            exact: Vec::new(),
        },
        Row {
            case: "a search of an index the domain does not hold",
            method: "POST",
            path: format!("/{ABSENT_INDEX}/_search"),
            body: Some(json!({ "query": { "match_all": {} } })),
            status: 404,
            envelope: Envelope::EngineError("index_not_found_exception"),
            exact: vec![("/error/index", json!(ABSENT_INDEX))],
        },
        Row {
            case: "a path the surface serves no handler for",
            method: "GET",
            path: "/_not_a_route_of_this_surface".to_string(),
            body: None,
            status: 400,
            envelope: Envelope::UnroutedSentence,
            exact: Vec::new(),
        },
    ]
}

/// Assert `answer` is the engine's own envelope for `row`, and not the front door's.
fn assert_engine_envelope(case: &str, row: &Row, answer: &Answer) {
    assert_eq!(
        answer.status, row.status,
        "case {case:?}: expected HTTP {}, got {} with {:?}",
        row.status, answer.status, answer.body
    );
    // Whatever the outcome, the answer is the CLUSTER's: the front door's own envelope names an
    // AWS error shape in `__type` and announces it in `x-amzn-errortype`, and a client
    // configured with a domain endpoint parses neither.
    assert!(
        answer.body["__type"].is_null() && answer.error.is_none(),
        "case {case:?}: expected the engine's own envelope, got the front door's \
         (x-amzn-errortype {:?}) with {:?}",
        answer.error,
        answer.body
    );
    match row.envelope {
        Envelope::Document(members) => {
            for member in members {
                assert!(
                    !answer.body[*member].is_null(),
                    "case {case:?}: expected the engine's document to carry {member:?}, got {:?}",
                    answer.body
                );
            }
        }
        Envelope::EngineError(error_type) => {
            assert_eq!(
                answer.body["error"]["type"].as_str(),
                Some(error_type),
                "case {case:?}: expected the engine's {error_type} object, got {:?}",
                answer.body
            );
            assert!(
                answer.body["error"]["reason"]
                    .as_str()
                    .is_some_and(|reason| !reason.is_empty()),
                "case {case:?}: expected a reason on the engine's error, got {:?}",
                answer.body
            );
            assert_eq!(
                answer.body["error"]["root_cause"][0]["type"].as_str(),
                Some(error_type),
                "case {case:?}: expected the root cause to repeat the type, got {:?}",
                answer.body
            );
            // Every OpenSearch error object restates the status in the body, which is what a
            // client reads it off when the transport does not hand it the status.
            assert_eq!(
                answer.body["status"].as_u64(),
                Some(u64::from(row.status)),
                "case {case:?}: expected the status restated in the body, got {:?}",
                answer.body
            );
        }
        Envelope::UnroutedSentence => {
            let sentence = answer.body["error"].as_str().unwrap_or_default();
            assert!(
                sentence.contains("no handler found for uri"),
                "case {case:?}: expected the engine's own wording for a path it serves no \
                 handler for, got {:?}",
                answer.body
            );
        }
    }
    for (pointer, expected) in &row.exact {
        assert_eq!(
            answer.body.pointer(pointer),
            Some(expected),
            "case {case:?}: expected {pointer} to be {expected}, got {:?}",
            answer.body
        );
    }
}

/// A `CreateDomain` body: the smallest cluster the model admits and no access policy, so what a
/// row observes is the ENVELOPE the published address answers in and not an authorization
/// decision.
fn create_body(domain: &str, engine_version: &str) -> Value {
    json!({
        "DomainName": domain,
        "EngineVersion": engine_version,
        "ClusterConfig": { "InstanceType": "t3.small.search", "InstanceCount": 1 },
        "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
    })
}

/// RULE: every route a client sends to the address a domain publishes is answered by that
/// domain's own OpenSearch surface, in the engine's envelope — never in the front door's.
#[tokio::test]
async fn the_published_endpoint_answers_every_route_in_the_engines_own_envelope() {
    let emulator = Emulator::new();

    // Both domains are created before the first wait, so the provisioning spans the clock owes
    // them overlap instead of running end to end.
    for (domain, engine_version) in DOMAINS {
        let created = emulator.create(create_body(domain, engine_version)).await;
        assert_eq!(
            created.status, 200,
            "case \"CreateDomain({domain:?})\": expected 200, got {} with {:?}",
            created.status, created.body
        );
    }

    for (domain, _engine_version) in DOMAINS {
        settled_domain(&emulator, domain).await;
        // The value the control plane publishes for this domain, dialled exactly as a client
        // dials it: nothing below is built from the domain's name or its ARN.
        let address = published_endpoint(&emulator, domain, domain).await;
        for row in rows(domain) {
            let answer = at_address(
                &emulator,
                &address,
                DEFAULT_ACCESS_KEY_ID,
                row.method,
                &row.path,
                row.body.clone(),
            )
            .await;
            let case = format!("{} at {address:?} ({domain})", row.case);
            assert_engine_envelope(&case, &row, &answer);
        }
    }
}
