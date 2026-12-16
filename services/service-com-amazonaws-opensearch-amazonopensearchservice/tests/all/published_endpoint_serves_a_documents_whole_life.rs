// SPDX-License-Identifier: CC0-1.0

//! The whole LIFE of a document, driven at the address a domain PUBLISHES for its data plane:
//! every request of it answered there, each out of the state the step before it left.
//!
//! RULE, one level above the recorded case: **the address a control plane publishes as the
//! endpoint a client submits index, search and data-upload requests to is served by that
//! domain's own data plane for EVERY request of a document's life — whatever HTTP method the
//! request carries, whichever route it addresses and whatever body form it sends — so a client
//! configured with that one value creates an index, writes a document, merges a partial update
//! into it, loads more in bulk, searches what it wrote, removes a document and removes the
//! index, and reads each answer out of the state the requests before it left.**
//! `DomainStatus$Endpoint` is "the domain-specific endpoint used to submit index, search, and
//! data upload requests to the domain" (`smithy_query(query="shape", shape="DomainStatus")`),
//! so an address that answers some of those requests and not others announces a data plane no
//! client can finish its work against, while the control plane keeps reporting the domain as
//! up.
//!
//! The rows span what the rule generalises over: the REQUEST — its method (`PUT`, `POST`,
//! `GET`, `DELETE`), its route (the index itself, a document, the partial-update API, the bulk
//! API, the search API) and the body it carries (one JSON document, a newline-delimited stream,
//! none at all) — and, around the whole walk, the ENGINE the domain runs (an OpenSearch release
//! and a legacy Elasticsearch one) and the domain's name across its modelled length
//! (`DomainName`, 3..28). The steps that READ assert what the steps that WROTE stored, and the
//! last two read the index the walk removed and the cluster that outlived it, so an address
//! that answered without reaching the domain's own state could pass no row.
//!
//! Every call travels the real wire path — an HTTP request through the multi-service router
//! into the mounted service — so what is asserted is what a client sees. The control-plane
//! harness is this crate's own ([`super::domain_lifecycle`]), the published address and the
//! request sent to it come from [`super::published_domain_address`] and the body that is not
//! one JSON document from [`super::domain_rest_data_plane`]; this suite adds no second copy of
//! any of them. The sibling suites read the same published value along other dimensions:
//! [`super::published_endpoint_is_the_domains_own_address`] reads its derivation,
//! [`super::published_domain_address`] the other members that publish one, and
//! [`super::data_plane_iam_authorization`] which of these methods a policy admits.

use serde_json::{json, Value};

use super::domain_lifecycle::{settled_domain, Answer, Emulator, DEFAULT_ACCESS_KEY_ID};
use super::domain_rest_data_plane::{error_type, rest_payload};
use super::published_domain_address::{
    at_address, published_endpoint, served_authority, split_address,
};

/// The body one step of the walk carries, in the form a client sends it.
enum Body {
    /// None at all: a read, or a delete that names everything it needs in its path.
    Empty,
    /// One JSON document, as the text a client sends.
    Json(&'static str),
    /// The newline-delimited stream the bulk API takes, which is not one JSON document.
    Stream(&'static str),
}

/// What a step asserts of the answer the published address gave it, beside its status.
enum Expect {
    /// The acknowledgement an index create or an index delete answers with.
    Acknowledged,
    /// The `result` a document write, update or delete reports for what it did.
    Result(&'static str),
    /// A bulk load that took every action its stream carried.
    BulkTaken,
    /// The number of documents a search selected.
    Hits(i64),
    /// The `_source` a document read reports, as the JSON text it must equal.
    Source(&'static str),
    /// The engine's own error document, named by its `error.type`.
    Failure(&'static str),
}

/// One request of the walk: what the client sends, and what the domain must answer it.
struct Step {
    case: &'static str,
    method: &'static str,
    /// The path appended to the address the control plane published.
    path: &'static str,
    body: Body,
    status: u16,
    expect: Expect,
}

/// The walk: one step per request of a document's life, in the order a client makes them, each
/// reading the state the steps before it left.
const WALK: &[Step] = &[
    Step {
        case: "the index create the client opens with",
        method: "PUT",
        path: "/lifecycle",
        body: Body::Json(r#"{"settings":{"index":{"number_of_shards":1,"number_of_replicas":0}}}"#),
        status: 200,
        expect: Expect::Acknowledged,
    },
    Step {
        case: "the first document written into it",
        method: "PUT",
        path: "/lifecycle/_doc/1?refresh=true",
        body: Body::Json(r#"{"title":"first","revision":1}"#),
        status: 201,
        expect: Expect::Result("created"),
    },
    Step {
        case: "a partial update merged into that document",
        method: "POST",
        path: "/lifecycle/_update/1?refresh=true",
        body: Body::Json(r#"{"doc":{"revision":2}}"#),
        status: 200,
        expect: Expect::Result("updated"),
    },
    Step {
        case: "the document read back after the merge",
        method: "GET",
        path: "/lifecycle/_doc/1",
        body: Body::Empty,
        status: 200,
        expect: Expect::Source(r#"{"title":"first","revision":2}"#),
    },
    Step {
        case: "a second document loaded in bulk",
        method: "POST",
        path: "/_bulk?refresh=true",
        body: Body::Stream(concat!(
            r#"{"index":{"_index":"lifecycle","_id":"2"}}"#,
            "\n",
            r#"{"title":"second","revision":1}"#,
            "\n",
        )),
        status: 200,
        expect: Expect::BulkTaken,
    },
    Step {
        case: "the bulk-loaded document read back",
        method: "GET",
        path: "/lifecycle/_doc/2",
        body: Body::Empty,
        status: 200,
        expect: Expect::Source(r#"{"title":"second","revision":1}"#),
    },
    Step {
        case: "a search over everything the walk wrote",
        method: "POST",
        path: "/lifecycle/_search",
        body: Body::Json(r#"{"query":{"match_all":{}}}"#),
        status: 200,
        expect: Expect::Hits(2),
    },
    Step {
        case: "the delete of the bulk-loaded document",
        method: "DELETE",
        path: "/lifecycle/_doc/2?refresh=true",
        body: Body::Empty,
        status: 200,
        expect: Expect::Result("deleted"),
    },
    Step {
        case: "the same search once that document is gone",
        method: "POST",
        path: "/lifecycle/_search",
        body: Body::Json(r#"{"query":{"match_all":{}}}"#),
        status: 200,
        expect: Expect::Hits(1),
    },
    Step {
        case: "the delete of the index itself",
        method: "DELETE",
        path: "/lifecycle",
        body: Body::Empty,
        status: 200,
        expect: Expect::Acknowledged,
    },
    Step {
        case: "a search of the index the walk removed",
        method: "POST",
        path: "/lifecycle/_search",
        body: Body::Json(r#"{"query":{"match_all":{}}}"#),
        status: 404,
        expect: Expect::Failure("index_not_found_exception"),
    },
];

/// One domain the walk is driven on: the engine it runs and the name it is created under.
struct Row {
    case: &'static str,
    domain: &'static str,
    engine_version: &'static str,
}

/// The table: both engines a domain runs, at both ends of the modelled name length.
const ROWS: &[Row] = &[
    Row {
        case: "an OpenSearch domain at the shortest name",
        domain: "doc",
        engine_version: "OpenSearch_2.11",
    },
    Row {
        case: "a legacy Elasticsearch domain at the longest name",
        domain: "published-document-lifecycle",
        engine_version: "Elasticsearch_7.10",
    },
];

/// A `CreateDomain` body for one row: the smallest cluster the model admits, so what a row
/// observes is the published address and not a placement decision.
fn create_body(row: &Row) -> Value {
    json!({
        "DomainName": row.domain,
        "EngineVersion": row.engine_version,
        "ClusterConfig": { "InstanceType": "t3.small.search", "InstanceCount": 1 },
        "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
    })
}

/// One of this suite's own JSON texts, as the value a client sends.
fn json_text(text: &str) -> Value {
    serde_json::from_str(text)
        .unwrap_or_else(|failed| panic!("a body of this suite is JSON: {text:?} ({failed})"))
}

/// Send one step of the walk to the address the control plane published, dialled exactly as
/// published: a body that is one JSON document through the published-address request helper,
/// and the bulk stream as the bytes the client sent.
async fn step_at(emulator: &Emulator, address: &str, step: &Step) -> Answer {
    match step.body {
        Body::Stream(stream) => {
            let (authority, prefix) = split_address(address);
            rest_payload(
                emulator,
                DEFAULT_ACCESS_KEY_ID,
                authority,
                step.method,
                &format!("{prefix}{}", step.path),
                stream.to_string(),
            )
            .await
        }
        Body::Json(document) => {
            at_address(
                emulator,
                address,
                DEFAULT_ACCESS_KEY_ID,
                step.method,
                step.path,
                Some(json_text(document)),
            )
            .await
        }
        Body::Empty => {
            at_address(
                emulator,
                address,
                DEFAULT_ACCESS_KEY_ID,
                step.method,
                step.path,
                None,
            )
            .await
        }
    }
}

/// What the domain must have answered one step of the walk.
fn assert_step(case: &str, address: &str, step: &Step, answer: &Answer) {
    assert_eq!(
        answer.status, step.status,
        "case {case:?}: expected HTTP {} from {} {} at {address:?}, got {} with {:?}",
        step.status, step.method, step.path, answer.status, answer.body
    );
    match step.expect {
        Expect::Acknowledged => assert_eq!(
            answer.body["acknowledged"].as_bool(),
            Some(true),
            "case {case:?}: expected {} {} at {address:?} to be acknowledged, got {:?}",
            step.method,
            step.path,
            answer.body
        ),
        Expect::Result(result) => assert_eq!(
            answer.body["result"].as_str(),
            Some(result),
            "case {case:?}: expected {} {} at {address:?} to report the result {result:?}, got \
             {:?}",
            step.method,
            step.path,
            answer.body
        ),
        Expect::BulkTaken => assert_eq!(
            answer.body["errors"].as_bool(),
            Some(false),
            "case {case:?}: expected the bulk load at {address:?} to take every action it \
             carried, got {:?}",
            answer.body
        ),
        Expect::Hits(hits) => assert_eq!(
            answer.body["hits"]["total"]["value"].as_i64(),
            Some(hits),
            "case {case:?}: expected the search at {address:?} to select {hits} document(s), got \
             {:?}",
            answer.body
        ),
        Expect::Source(source) => assert_eq!(
            answer.body["_source"],
            json_text(source),
            "case {case:?}: expected the read at {address:?} to report the stored document, got \
             {:?}",
            answer.body
        ),
        Expect::Failure(error) => assert_eq!(
            error_type(answer),
            error,
            "case {case:?}: expected {} {} at {address:?} to be refused as {error:?}, got {:?}",
            step.method,
            step.path,
            answer.body
        ),
    }
}

/// RULE: the address the control plane publishes as a domain's endpoint is served by that
/// domain's own data plane for every request of a document's life — the index create, the
/// write, the partial update, the bulk load, the search, the document delete and the index
/// delete — each answered out of the state the requests before it left.
#[tokio::test]
async fn the_published_endpoint_serves_every_request_of_a_documents_life() {
    let emulator = Emulator::new();
    let account = ::engine::emulator_account_id();

    // Every domain is created before the first wait, so the provisioning spans the clock owes
    // the rows overlap instead of running end to end.
    for row in ROWS {
        let created = emulator.create(create_body(row)).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: expected 200 from CreateDomain, got {} with {:?}",
            row.case, created.status, created.body
        );
    }

    for row in ROWS {
        settled_domain(&emulator, row.domain).await;
        let address = published_endpoint(&emulator, row.domain, row.case).await;

        // The DERIVATION of the value the whole walk is sent to: the address the engine's own
        // store says this emulator serves that one domain at, never a name a resolver on the
        // client's machine would have to answer.
        assert_eq!(
            address,
            served_authority(&emulator, row.domain),
            "case {:?}: expected the address this emulator serves the domain at, got {address:?}",
            row.case
        );

        for step in WALK {
            let case = format!("{} — {}", row.case, step.case);
            let answer = step_at(&emulator, &address, step).await;
            assert_step(&case, &address, step, &answer);
        }

        // And the address outlives the index the walk removed: it still answers for THIS
        // domain's own cluster, so a client keeps the value it was handed.
        let banner = at_address(&emulator, &address, DEFAULT_ACCESS_KEY_ID, "GET", "/", None).await;
        assert_eq!(
            (banner.status, banner.body["cluster_name"].as_str()),
            (200, Some(format!("{account}:{}", row.domain).as_str())),
            "case {:?}: expected {address:?} to keep answering this domain's own cluster, got {} \
             with {:?}",
            row.case,
            banner.status,
            banner.body
        );
    }
}
