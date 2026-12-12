// SPDX-License-Identifier: CC0-1.0

//! The address a domain publishes for its data plane, read on an emulator that IS served at an
//! address of its own.
//!
//! RULE, one level above the recorded case: **the value a control plane publishes as the
//! endpoint a client submits data-plane requests to carries an address THIS process is served
//! at — the socket this emulator opened for the domain itself, or the front door's own address
//! with the domain named behind it where no socket could be opened — and never a DNS name that
//! leads away from this process: neither the host AWS names that endpoint by nor the name this
//! emulator announces for it in its own zone.** `DomainStatus$Endpoint` is
//! "the domain-specific endpoint used to submit index, search, and data upload requests to the
//! domain", so whoever is handed it — a client, an indexer the emulator itself runs, a
//! deployment consumer reading the stack attribute that is filled from this very member —
//! DIALS the value as given. A published value whose host this process does not answer on is
//! refused before a request is sent, and then nothing layered on the domain's traffic (a
//! document indexed, a `_search`, a metric published off it, an alarm on that metric) can be
//! observed at all, while the control plane keeps reporting the domain as up.
//!
//! Its sibling [`super::published_endpoint_is_reachable`] pins the FORM of the published value
//! and that requests sent to it are answered, on a router that is served nowhere. This suite is
//! about the other half of the same rule — WHOSE address the value carries — which only an
//! emulator with an address of its own can show: the published authority has to be an address
//! THIS process answers the domain at, by the one reading of "an address a client of this
//! emulator can route to"
//! (`service_common::data_plane_addressing::authority_names_a_bound_socket`) — the listener this
//! emulator opened for that one domain where one could be opened, and the address the emulator
//! itself is served at, with the domain named in the path, where none could. It names ONE domain
//! per address, so two domains of one emulator never publish the same authority. The two names
//! the record ALSO holds for the same endpoint are read out of the store as the contrast, each
//! being a name this process answers on for nobody who has to resolve it.
//!
//! The rows span what the rule generalises over: the address this emulator is served at (a
//! loopback address with a port, and the loopback NAME with another port — so what is published
//! is an address this process answers the domain at instead of a constant), the domain name
//! across `DomainName`'s own 3..28 length, the engine release and the cluster size behind the
//! endpoint, and the document id dialled at the published address (one path segment, and one
//! that only travels percent-encoded, which is what an indexer keyed by an object key writes).
//!
//! Every call travels the real wire path — an HTTP request through the multi-service router
//! into the mounted service. The control-plane harness is this crate's own
//! ([`super::domain_lifecycle`]) and the published-address helpers come from
//! [`super::published_domain_address`]; this suite adds no second copy of either.

use serde_json::{json, Value};

use super::domain_lifecycle::{settled_domain, Emulator, DEFAULT_ACCESS_KEY_ID};
use super::published_domain_address::{at_address, published_endpoint, split_address};

/// One address this emulator is served at: the base URL its whole surface answers at, and the
/// `host:port` of it a published address carries where no listener of the domain's own could be
/// opened.
struct Served {
    case: &'static str,
    base: &'static str,
    authority: &'static str,
}

/// The two served addresses the rows are read on: a loopback address with a port, and the
/// loopback NAME with another port. Both are addresses a client on this machine routes to, and
/// they differ in every character a published value could have been pinned to.
const SERVED: &[Served] = &[
    Served {
        case: "served at a loopback address",
        base: "https://127.0.0.1:9297",
        authority: "127.0.0.1:9297",
    },
    Served {
        case: "served at the loopback name on another port",
        base: "https://localhost:40051",
        authority: "localhost:40051",
    },
];

/// One domain the rule is read on: the release it runs, the cluster behind its endpoint, and
/// the document the row writes through the published address.
struct Row {
    case: &'static str,
    /// Inside `DomainName`'s own 3..28 length and its `^[a-z][a-z0-9\-]+$` pattern.
    domain: &'static str,
    engine_version: &'static str,
    instance_count: u64,
    index: &'static str,
    /// The document id as the client means it, which is what the written document carries.
    document_id: &'static str,
    /// That id as it travels in the path: a character that would divide the path is
    /// percent-encoded, which is how an indexer keyed by an object key addresses it.
    wire_id: &'static str,
}

/// The table: both ends of the modelled name length, two releases of the service's own
/// catalogue, a one- and a two-node cluster, and a document id of one segment beside one that
/// only travels percent-encoded.
const ROWS: &[Row] = &[
    Row {
        case: "a one-node domain at the shortest name",
        domain: "own",
        engine_version: "OpenSearch_2.11",
        instance_count: 1,
        index: "orders-v1",
        document_id: "1",
        wire_id: "1",
    },
    Row {
        case: "a two-node domain at the longest name, keyed by an object key",
        domain: "served-address-is-published",
        engine_version: "OpenSearch_2.19",
        instance_count: 2,
        index: "objects",
        document_id: "payloads/data.json",
        wire_id: "payloads%2Fdata.json",
    },
];

/// A `CreateDomain` body for one row: no access policy and no fine-grained access control, so
/// what a row observes is the published ADDRESS and not an authorization decision.
fn create_body(row: &Row) -> Value {
    json!({
        "DomainName": row.domain,
        "EngineVersion": row.engine_version,
        "ClusterConfig": {
            "InstanceType": "t3.small.search",
            "InstanceCount": row.instance_count,
        },
        "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
    })
}

/// The two NAMES the record also holds for this domain's endpoint: the host AWS names it by,
/// and the name this emulator announces for it in the zone it may announce its own names in.
///
/// Read out of the store the way a handler reads it, because neither name is published and the
/// contrast a case draws is against the values the record really holds rather than against a
/// shape spelled out here.
fn held_names(emulator: &Emulator, domain: &str) -> (String, String) {
    let store = emulator.store();
    let held = store.lock();
    let record = held
        .domains
        .get(domain)
        .unwrap_or_else(|| panic!("expected the store to hold the domain {domain:?}"));
    (record.endpoint.clone(), record.announced_host())
}

/// The authority of the data-plane listener this emulator opened for `domain`, or `None` when
/// no socket could be opened for it.
///
/// Read out of the store the way a handler reads it, so the case below compares the published
/// value against the address a socket this process really holds answers on rather than against
/// a shape spelled out here.
fn opened_plane_authority(emulator: &Emulator, domain: &str) -> Option<String> {
    let store = emulator.store();
    let held = store.lock();
    held.domains
        .get(domain)
        .unwrap_or_else(|| panic!("expected the store to hold the domain {domain:?}"))
        .plane_authority
        .clone()
}

/// RULE: the published endpoint carries the address this emulator is served at — an address a
/// client routes to, naming one domain — and neither of the names the record holds for the same
/// endpoint; and a document written through that value reads back and is found by `_search`
/// through it.
#[tokio::test]
async fn the_published_endpoint_carries_the_address_this_emulator_is_served_at() {
    use ::service_common::data_plane_addressing as addressing;

    let account = ::engine::emulator_account_id();
    for served in SERVED {
        let emulator = Emulator::served_at(served.base);
        // Every domain is created before the first wait, so the provisioning spans the clock
        // owes the rows overlap instead of running end to end.
        for row in ROWS {
            let created = emulator.create(create_body(row)).await;
            assert_eq!(
                created.status, 200,
                "case {:?} / {:?}: expected 200 from CreateDomain, got {} with {:?}",
                served.case, row.case, created.status, created.body
            );
        }

        // Every authority published on this emulator, so the rows can be held to naming one
        // domain per address rather than only to being dialable one at a time.
        let mut published: Vec<(&str, String)> = Vec::new();
        for row in ROWS {
            let case = format!("{} / {}", served.case, row.case);
            settled_domain(&emulator, row.domain).await;
            let address = published_endpoint(&emulator, row.domain, &case).await;
            let (authority, prefix) = split_address(&address);
            published.push((row.case, authority.to_string()));

            // WHOSE address it is: the address THIS process answers this domain at — the
            // listener it opened for that one domain where one could be opened, and the
            // address it is itself served at where none could. Both are addresses a client of
            // this emulator routes to; neither is a name that leads away from this process.
            let opened = opened_plane_authority(&emulator, row.domain);
            let answers_at = opened
                .clone()
                .unwrap_or_else(|| served.authority.to_string());
            assert_eq!(
                authority, answers_at,
                "case {case:?}: expected the published address to carry the authority this \
                 emulator answers this domain at, got {address:?}"
            );
            assert!(
                addressing::authority_names_a_bound_socket(authority),
                "case {case:?}: expected an authority a client can open a connection to, got \
                 {address:?}"
            );
            assert!(
                !addressing::addresses_an_aws_endpoint(authority),
                "case {case:?}: a zone Amazon Web Services serves is never published, got \
                 {address:?}"
            );
            // WHICH domain the address names: a listener opened for one domain answers that
            // domain's whole surface at its root, so the published value is that authority
            // alone; the front-door fallback names the domain in the path instead.
            match &opened {
                Some(_) => assert!(
                    prefix.is_empty(),
                    "case {case:?}: the listener opened for this one domain answers it at its \
                     root, so the published value is that authority alone, got {address:?}"
                ),
                None => assert!(
                    !prefix.is_empty(),
                    "case {case:?}: expected the published address to name the domain behind \
                     that authority, got {address:?}"
                ),
            }

            // And it is NEITHER name the record holds for the same endpoint: each of those is a
            // name whoever was handed it would have to resolve, and this process answers on
            // neither — which is what publishing one of them would hand a client.
            let (aws_host, announced_host) = held_names(&emulator, row.domain);
            for (which, name) in [("AWS's own host", &aws_host), ("the announced name", &announced_host)] {
                assert_ne!(
                    &address, name,
                    "case {case:?}: expected {which} not to be published, got {address:?}"
                );
                assert!(
                    !addressing::host_names_the_bound_interface(name),
                    "case {case:?}: expected {which} {name:?} to be a name this process answers \
                     on for nobody that resolves it, which is why it is not published"
                );
            }

            // A second read publishes the same address: what a caller stored keeps working.
            let again = published_endpoint(&emulator, row.domain, &case).await;
            assert_eq!(
                again, address,
                "case {case:?}: expected two reads to publish one address, got {again:?} after \
                 {address:?}"
            );

            // And the value is USED: every request below is built from it alone, the way a
            // client appends a path to the base address it was handed.
            let banner =
                at_address(&emulator, &address, DEFAULT_ACCESS_KEY_ID, "GET", "/", None).await;
            assert_eq!(
                (banner.status, banner.body["cluster_name"].as_str()),
                (200, Some(format!("{account}:{}", row.domain).as_str())),
                "case {case:?}: expected {address:?} to answer this domain's own cluster, got {} \
                 with {:?}",
                banner.status,
                banner.body
            );
            let indexed = at_address(
                &emulator,
                &address,
                DEFAULT_ACCESS_KEY_ID,
                "PUT",
                &format!("/{}/_doc/{}?refresh=true", row.index, row.wire_id),
                Some(json!({ "key": row.document_id })),
            )
            .await;
            assert!(
                matches!(indexed.status, 200 | 201),
                "case {case:?}: expected the document write at {address:?} to be taken, got {} \
                 with {:?}",
                indexed.status,
                indexed.body
            );
            let read = at_address(
                &emulator,
                &address,
                DEFAULT_ACCESS_KEY_ID,
                "GET",
                &format!("/{}/_doc/{}", row.index, row.wire_id),
                None,
            )
            .await;
            assert_eq!(
                (read.status, read.body["_source"]["key"].as_str()),
                (200, Some(row.document_id)),
                "case {case:?}: expected the document to read back through {address:?}, got {} \
                 with {:?}",
                read.status,
                read.body
            );
            let searched = at_address(
                &emulator,
                &address,
                DEFAULT_ACCESS_KEY_ID,
                "POST",
                &format!("/{}/_search", row.index),
                Some(json!({ "query": { "match_all": {} } })),
            )
            .await;
            assert_eq!(
                (
                    searched.body["hits"]["total"]["value"].as_i64(),
                    searched.body["hits"]["hits"][0]["_source"]["key"].as_str(),
                ),
                (Some(1), Some(row.document_id)),
                "case {case:?}: expected the search at {address:?} to find the written document, \
                 got {} with {:?}",
                searched.status,
                searched.body
            );
        }

        // One domain per address: each domain of this emulator publishes an authority of its
        // own, so a published value names WHICH domain a client reaches rather than only this
        // process.
        for (index, (case, authority)) in published.iter().enumerate() {
            for (other_case, other) in published.iter().skip(index + 1) {
                assert_ne!(
                    authority, other,
                    "case {:?}: expected {case:?} and {other_case:?} to publish authorities of \
                     their own, got {authority:?} for both",
                    served.case
                );
            }
        }
    }
}
