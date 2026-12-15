// SPDX-License-Identifier: CC0-1.0

//! WHAT answers at the address the CONTROL PLANE publishes for a domain's data plane.
//!
//! The rule under test: **an address a control-plane answer publishes for a resource's data
//! plane is an address this emulator itself serves, so a client that takes the published
//! value and sends the resource's own protocol there reaches THAT resource.**
//! `DomainStatus$Endpoint` is "the domain-specific endpoint used to submit index, search, and
//! data upload requests to the domain"
//! (`smithy_query(query="shape",shape="DomainStatus",\
//! model_path="services/service-com-amazonaws-opensearch-amazonopensearchservice/smithy-model/\
//! com-amazonaws-opensearch-amazonopensearchservice.json")`), so a client builds
//! `https://<published>/<index>/_mget` and opens a connection to it — which is only possible
//! when the published value names a host this process listens on. A name minted for the
//! domain in a zone nothing on the client's machine resolves to a port this emulator bound
//! would leave the control plane reporting a healthy domain at a dead address.
//!
//! The sibling data-plane suites address the domain at the host AWS NAMES its endpoint by
//! ([`super::domain_rest_data_plane::endpoint_of`], served host-style beside the published
//! address), so none of them observes the value a client is actually handed. This suite
//! drives the multi-get API — the API the published address was reported unreachable for —
//! at exactly that value, read back through `DescribeDomain` and `DescribeDomains` the way a
//! client reads it.
//!
//! The rows span what the rule generalises over: the reader that published the address, the
//! SCOPE the request is sent at (the global `/_mget` and the index-scoped `/{index}/_mget`),
//! the METHOD (both the engine registers the route under), the FORM the body names addresses
//! in (`docs` naming their own `_index`, `docs` defaulted by the path, and `ids`), how many
//! addresses one request carries and in what order, and what each address resolves to (a
//! document the index holds, an id it does not hold, and an index the cluster does not hold).
//! Two domains are driven, so an address that reached "a domain" could not be the one domain
//! a single-domain store leaves no choice about.
//!
//! Every case drives the real wire path — a signed HTTP request through the multi-service
//! router into the mounted service, dialled at the published value exactly as a client dials
//! it. The control-plane harness comes from [`super::domain_lifecycle`] and the
//! published-address helpers from [`super::published_domain_address`]; this suite adds no
//! second copy of either.

use std::net::ToSocketAddrs;

use serde_json::{json, Value};

use super::domain_lifecycle::{settled_domain, Emulator, DEFAULT_ACCESS_KEY_ID, PREFIX};
use super::published_domain_address::{
    addresses_the_domains_plane, at_address, created_index_at, published_endpoint, split_address,
};

/// The domains every case is driven on: two, so no case can pass by reaching "the" domain.
const DOMAINS: [&str; 2] = ["mget-published-first", "mget-published-second"];

/// The index the seeded documents are written into.
const INDEX: &str = "orders";

/// A second index, so an address naming its own `_index` is read from the index it names
/// rather than from the one the path or a sibling address named.
const OTHER_INDEX: &str = "invoices";

/// An index no case creates, so an address naming it is one the cluster cannot resolve.
const ABSENT_INDEX: &str = "ledgers";

/// An id no index of this suite holds a document under.
const UNHELD_ID: &str = "never-written";

/// The documents each index is seeded with, as `(id, source)` — written in an order that is
/// neither the order a case addresses them in nor the sorted one.
fn seeded() -> Vec<(&'static str, Value)> {
    vec![
        ("ord-2", json!({ "customer": "globex", "total": 240 })),
        ("ord-1", json!({ "customer": "acme", "total": 120 })),
        ("ord-3", json!({ "customer": "initech", "total": 360 })),
    ]
}

/// A `CreateDomain` body: a single-node public domain, so what a case observes is the
/// published ADDRESS and not an authorization decision or a placement.
fn create_body(domain: &str) -> Value {
    json!({
        "DomainName": domain,
        "EngineVersion": "OpenSearch_2.11",
        "ClusterConfig": {
            "InstanceType": "t3.small.search",
            "InstanceCount": 1,
            "DedicatedMasterEnabled": false,
            "ZoneAwarenessEnabled": false,
        },
        "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
    })
}

/// The address the BATCH reader of a `DomainStatus` publishes for `domain` —
/// `DescribeDomains`, the other operation a client reads the endpoint off.
async fn batch_published(emulator: &Emulator, domain: &str) -> String {
    let answer = emulator
        .call(
            "POST",
            &format!("{PREFIX}/opensearch/domain-info"),
            Some(json!({ "DomainNames": [domain] })),
        )
        .await;
    answer.body["DomainStatusList"][0]["Endpoint"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {domain:?}: expected DescribeDomains to publish an Endpoint, got {} with \
                 {:?}",
                answer.status, answer.body
            )
        })
        .to_string()
}

/// What ONE entry of a multi-get answer must report: the address it was asked for, and either
/// the presence of the document at it or the exception the cluster could not resolve its index
/// with.
struct Entry {
    index: &'static str,
    id: &'static str,
    /// `Some(found)` where the cluster holds the entry's index — `true` when it holds the
    /// document too. `None` where it holds no such index, which makes the entry carry the
    /// engine's own index-not-found exception instead of a `found` flag.
    found: Option<bool>,
}

/// One multi-get request to the published address: how it is sent, what it addresses, and
/// what the rule says each entry of the answer reports.
struct Row {
    case: &'static str,
    method: &'static str,
    path: String,
    body: Value,
    entries: Vec<Entry>,
}

/// The table: both scopes, both methods, all three forms a body names addresses in, and every
/// kind of address — held, unheld, and one whose index the cluster does not hold, alone and
/// beside addresses it does.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the global route, docs naming their own index, mixed indexes and ids",
            method: "POST",
            path: "/_mget".to_string(),
            body: json!({
                "docs": [
                    { "_index": INDEX, "_id": "ord-3" },
                    { "_index": OTHER_INDEX, "_id": "ord-1" },
                    { "_index": INDEX, "_id": UNHELD_ID },
                    { "_index": INDEX, "_id": "ord-2" },
                ]
            }),
            entries: vec![
                Entry { index: INDEX, id: "ord-3", found: Some(true) },
                Entry { index: OTHER_INDEX, id: "ord-1", found: Some(true) },
                Entry { index: INDEX, id: UNHELD_ID, found: Some(false) },
                Entry { index: INDEX, id: "ord-2", found: Some(true) },
            ],
        },
        Row {
            case: "the index-scoped route under GET, ids defaulted by the path",
            method: "GET",
            path: format!("/{INDEX}/_mget"),
            body: json!({ "ids": ["ord-2", UNHELD_ID, "ord-1"] }),
            entries: vec![
                Entry { index: INDEX, id: "ord-2", found: Some(true) },
                Entry { index: INDEX, id: UNHELD_ID, found: Some(false) },
                Entry { index: INDEX, id: "ord-1", found: Some(true) },
            ],
        },
        Row {
            case: "the index-scoped route on the second index, one docs address",
            method: "POST",
            path: format!("/{OTHER_INDEX}/_mget"),
            body: json!({ "docs": [{ "_id": "ord-3" }] }),
            entries: vec![Entry { index: OTHER_INDEX, id: "ord-3", found: Some(true) }],
        },
        Row {
            case: "the index-scoped route against an index the cluster does not hold",
            method: "POST",
            path: format!("/{ABSENT_INDEX}/_mget"),
            body: json!({ "ids": ["ord-1", UNHELD_ID] }),
            entries: vec![
                Entry { index: ABSENT_INDEX, id: "ord-1", found: None },
                Entry { index: ABSENT_INDEX, id: UNHELD_ID, found: None },
            ],
        },
        Row {
            case: "the global route, an address whose index is not held beside one that is",
            method: "GET",
            path: "/_mget".to_string(),
            body: json!({
                "docs": [
                    { "_index": ABSENT_INDEX, "_id": "ord-1" },
                    { "_index": INDEX, "_id": "ord-1" },
                ]
            }),
            entries: vec![
                Entry { index: ABSENT_INDEX, id: "ord-1", found: None },
                Entry { index: INDEX, id: "ord-1", found: Some(true) },
            ],
        },
    ]
}

/// Create `domain`, wait until it reports itself settled, and answer the address its control
/// plane publishes for its data plane.
///
/// The published value is asserted to be an address a client can USE before anything is sent
/// to it: the address this emulator serves that one domain at, whose authority resolves to a
/// socket on this machine and names no host Amazon Web Services serves.
async fn published_address(emulator: &Emulator, domain: &str) -> String {
    settled_domain(emulator, domain).await;
    let address = published_endpoint(emulator, domain, domain).await;
    assert!(
        addresses_the_domains_plane(emulator, &address, domain),
        "case {domain:?}: expected the address this emulator serves the domain at, got \
         {address:?}"
    );
    let (authority, _prefix) = split_address(&address);
    let resolved = authority.to_socket_addrs().map(|addrs| addrs.count());
    assert!(
        matches!(resolved, Ok(count) if count > 0),
        "case {domain:?}: expected the published authority {authority:?} to be one a client can \
         open a connection to, got {resolved:?}"
    );
    assert!(
        !::service_common::data_plane_addressing::addresses_an_aws_endpoint(authority),
        "case {domain:?}: a host Amazon Web Services serves is never published, got {address:?}"
    );
    assert_eq!(
        batch_published(emulator, domain).await,
        address,
        "case {domain:?}: expected every reader of a DomainStatus to publish one address"
    );
    address
}

/// Seed both indexes of `domain` with [`seeded`], writing through the PUBLISHED address: a
/// write that lands there is what makes the reads below a round trip rather than a fixture.
async fn given_documents(emulator: &Emulator, address: &str, domain: &str) {
    for index in [INDEX, OTHER_INDEX] {
        created_index_at(emulator, address, domain, index, json!({})).await;
        for (id, source) in seeded() {
            let case = format!("{domain:?}: PUT /{index}/_doc/{id} at {address:?}");
            let written = at_address(
                emulator,
                address,
                DEFAULT_ACCESS_KEY_ID,
                "PUT",
                &format!("/{index}/_doc/{id}"),
                Some(source),
            )
            .await;
            assert!(
                written.status == 200 || written.status == 201,
                "case {case}: expected the write to be accepted, got {} with {:?}",
                written.status,
                written.body
            );
        }
    }
}

/// RULE: the address the control plane publishes for a domain's data plane is an address this
/// emulator serves that domain at, and the domain's own OpenSearch REST surface — a document
/// write, a single-document read and the multi-get API at both the scopes it is registered at
/// — answers at the ROOT of it, out of the documents that domain holds.
#[tokio::test]
async fn the_multi_get_api_answers_at_the_address_the_control_plane_publishes() {
    let emulator = Emulator::new();
    // Both domains are created before the first wait, so the provisioning the clock owes them
    // runs concurrently rather than one span after another.
    for domain in DOMAINS {
        let created = emulator.create(create_body(domain)).await;
        assert_eq!(
            created.status, 200,
            "case {domain:?}: expected 200 from CreateDomain, got {} with {:?}",
            created.status, created.body
        );
    }

    let mut addresses = Vec::new();
    for domain in DOMAINS {
        let address = published_address(&emulator, domain).await;
        given_documents(&emulator, &address, domain).await;
        addresses.push((domain, address));
    }

    // No two domains publish one address: the address is what tells the two clusters apart.
    assert_ne!(
        addresses[0].1, addresses[1].1,
        "case \"two domains\": expected each to publish its own address, got {addresses:?}"
    );

    for (domain, address) in &addresses {
        // A single-document read answers at the published address too — the other half of the
        // route the member names — for an index the cluster holds and for one it does not.
        let read = at_address(
            &emulator,
            address,
            DEFAULT_ACCESS_KEY_ID,
            "GET",
            &format!("/{INDEX}/_doc/ord-1"),
            None,
        )
        .await;
        assert_eq!(
            (read.status, read.body["found"].as_bool(), read.body["_source"]["customer"].as_str()),
            (200, Some(true), Some("acme")),
            "case {domain:?}: expected GET /{INDEX}/_doc/ord-1 at {address:?} to answer the \
             document, got {} with {:?}",
            read.status,
            read.body
        );
        let missing = at_address(
            &emulator,
            address,
            DEFAULT_ACCESS_KEY_ID,
            "GET",
            &format!("/{ABSENT_INDEX}/_doc/ord-1"),
            None,
        )
        .await;
        assert_eq!(
            (missing.status, missing.body["error"]["type"].as_str()),
            (404, Some("index_not_found_exception")),
            "case {domain:?}: expected GET /{ABSENT_INDEX}/_doc/ord-1 at {address:?} to report \
             the index it could not resolve, got {} with {:?}",
            missing.status,
            missing.body
        );

        for row in rows() {
            let case = format!("{domain:?}: {} ({})", row.case, row.method);
            let answer = at_address(
                &emulator,
                address,
                DEFAULT_ACCESS_KEY_ID,
                row.method,
                &row.path,
                Some(row.body),
            )
            .await;
            assert_eq!(
                answer.status, 200,
                "case {case}: expected the multi-get at {address:?}{} to be answered, got {} \
                 with {:?}",
                row.path, answer.status, answer.body
            );
            let served = answer.body["docs"].as_array().cloned().unwrap_or_default();
            assert_eq!(
                served.len(),
                row.entries.len(),
                "case {case}: expected one entry per address in request order, got {:?}",
                answer.body
            );
            for (at, want) in row.entries.iter().enumerate() {
                let entry = served.get(at).cloned().unwrap_or(Value::Null);
                match want.found {
                    Some(found) => assert_eq!(
                        (
                            entry["_index"].as_str(),
                            entry["_id"].as_str(),
                            entry["found"].as_bool(),
                            entry["_source"].is_object(),
                            entry["error"].is_null(),
                        ),
                        (Some(want.index), Some(want.id), Some(found), found, true),
                        "case {case}: entry {at} must report {:?} of {:?} as found={found} with \
                         its source iff found, got {entry:?}",
                        want.id,
                        want.index
                    ),
                    None => assert_eq!(
                        (
                            entry["_index"].as_str(),
                            entry["_id"].as_str(),
                            entry["error"]["type"].as_str(),
                            entry["found"].is_null(),
                        ),
                        (
                            Some(want.index),
                            Some(want.id),
                            Some("index_not_found_exception"),
                            true
                        ),
                        "case {case}: entry {at} must name the index it could not resolve, got \
                         {entry:?}"
                    ),
                }
            }
        }
    }
}
