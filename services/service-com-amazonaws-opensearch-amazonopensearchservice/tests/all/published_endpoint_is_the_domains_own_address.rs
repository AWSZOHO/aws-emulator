// SPDX-License-Identifier: CC0-1.0

//! WHICH address a domain's descriptor publishes for its data plane, driven end to end over
//! the wire.
//!
//! RULE under test: **the member a control plane publishes as the endpoint a client submits
//! index, search and data-upload requests to carries an address that client can OPEN A
//! CONNECTION to on this emulator and that identifies ONE resource — the `host:port` of the
//! listener this emulator opened for that domain — dialled exactly as published, with no port
//! to guess, no path to graft on and no name to resolve.** `DomainStatus$Endpoint` is "the
//! domain-specific endpoint used to submit index, search, and data upload requests to the
//! domain", so a client is CONFIGURED with the value and sends there; a host AWS names the
//! endpoint by, and any name this emulator minted in a zone of its own, resolve to nothing on
//! the machine a client runs on, so publishing either would announce a data plane no client
//! could reach while the control plane reported the domain as up.
//!
//! The rows span what the rule generalises over: the domain name at both ends of its modelled
//! length (`DomainName`, 3..28), the engine the domain runs (an OpenSearch release and a
//! legacy Elasticsearch one) and several domains in one store — so the published value could
//! not be the one address a single-domain store leaves no choice about.
//!
//! What a case asserts of the value is its DERIVATION — the address the engine's own store
//! says this emulator serves that domain at ([`super::published_domain_address::served_authority`])
//! — and never one run's host or port, which are per-run values. The suites beside this one
//! take the same published value further: [`super::published_endpoint_is_reachable`] sends the
//! whole shape of what a configured client does to it, and [`super::domain_plane_address`]
//! opens a real socket to it.

use serde_json::{json, Value};

use super::domain_lifecycle::{settled_domain, Emulator, DEFAULT_ACCESS_KEY_ID};
use super::published_domain_address::{
    at_address, published_endpoint, served_authority, split_address,
};

/// One domain the rule is read on: the engine it runs and the name it is created under.
struct Row {
    case: &'static str,
    domain: &'static str,
    engine_version: &'static str,
}

/// The table: both engines a domain runs, at both ends of the modelled name length.
const ROWS: &[Row] = &[
    Row {
        case: "an OpenSearch domain at the shortest name",
        domain: "own",
        engine_version: "OpenSearch_2.11",
    },
    Row {
        case: "a legacy Elasticsearch domain at the longest name",
        domain: "own-address-published-domain",
        engine_version: "Elasticsearch_7.10",
    },
    Row {
        case: "a second OpenSearch domain of the same store",
        domain: "own-address-second",
        engine_version: "OpenSearch_2.11",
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

#[tokio::test]
async fn every_domain_publishes_the_address_this_emulator_serves_it_at() {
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

    let mut published_addresses: Vec<String> = Vec::new();
    for row in ROWS {
        let case = row.case;
        settled_domain(&emulator, row.domain).await;
        let address = published_endpoint(&emulator, row.domain, case).await;

        // The DERIVATION: the address the engine's own store says this emulator serves that
        // one domain at.
        let served = served_authority(&emulator, row.domain);
        assert_eq!(
            address, served,
            "case {case:?}: expected the address this emulator serves the domain at, got \
             {address:?}"
        );

        // The FORM a client dials: an authority and nothing else — no scheme, no path, and a
        // port the client does not have to guess.
        let (authority, path) = split_address(&address);
        assert_eq!(
            (path, address.contains("://")),
            ("", false),
            "case {case:?}: expected an authority dialled as published, got {address:?}"
        );
        let port = authority
            .rsplit_once(':')
            .and_then(|(_host, port)| port.parse::<u16>().ok());
        assert!(
            port.is_some_and(|port| port != 0),
            "case {case:?}: expected the port this emulator opened for the domain, got \
             {address:?}"
        );
        assert!(
            ::service_common::data_plane_addressing::names_the_loopback_interface(authority),
            "case {case:?}: expected an address of the interface this emulator bound, got \
             {address:?}"
        );
        assert!(
            !::service_common::data_plane_addressing::addresses_an_aws_endpoint(authority),
            "case {case:?}: a zone Amazon Web Services serves is never published, got \
             {address:?}"
        );

        // It is USED: the banner at the root of that very value is THIS domain's own cluster,
        // so the address names the domain rather than any domain.
        let banner = at_address(&emulator, &address, DEFAULT_ACCESS_KEY_ID, "GET", "/", None).await;
        assert_eq!(
            (banner.status, banner.body["cluster_name"].as_str()),
            (200, Some(format!("{account}:{}", row.domain).as_str())),
            "case {case:?}: expected {address:?} to answer this domain's own cluster, got {} \
             with {:?}",
            banner.status,
            banner.body
        );

        // A read does not move it: a client that stored the value keeps an address that still
        // answers.
        let again = published_endpoint(&emulator, row.domain, case).await;
        assert_eq!(
            again, address,
            "case {case:?}: expected two reads to publish one address, got {again:?}"
        );
        published_addresses.push(address);
    }

    // And no two domains publish one address: the address is what identifies the domain.
    let mut distinct = published_addresses.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(
        distinct.len(),
        ROWS.len(),
        "case \"every domain of the store\": expected one address per domain, got \
         {published_addresses:?}"
    );
}
