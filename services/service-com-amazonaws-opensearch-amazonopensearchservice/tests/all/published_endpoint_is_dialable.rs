// SPDX-License-Identifier: CC0-1.0

//! A client that holds ONLY the value a domain published, dialling it: a TCP connection opened
//! to that address, the TLS handshake this emulator answers on it, and HTTP/1.1 written on the
//! decrypted stream. Nothing here goes through the emulator's front door.
//!
//! The rule under test: **the value a control plane publishes as the endpoint a client submits
//! index, search and data-upload requests to is an address a client on this machine can OPEN A
//! CONNECTION to — never a host Amazon Web Services serves, and never a name nothing on that
//! machine resolves to a port this process listens on — and the DATA-UPLOAD leg the member names
//! is served at the root of it.** A published value a client cannot reach leaves every documented
//! data-plane request unsendable while the control plane reports the domain as up, so the
//! workflows built on a domain — a bulk load, a search over what it carried, an alerting monitor
//! that renders a count from such a search — never start.
//!
//! The rows span the public access modes a domain publishes this member in (plain, and the
//! dual-stack one that publishes a second member beside it), and the legs driven on the published
//! value are the ones the member names: the cluster banner, an index create, a `_bulk` batch
//! published by its own refresh, and the count that proves the documents landed.
//!
//! What the sibling suites pin, and this one does not repeat: WHICH VALUE each reader of a
//! `DomainStatus` is handed ([`super::published_endpoint_whichever_host_read_it`]), WHOSE address
//! it carries and the names the record holds beside it
//! ([`super::published_endpoint_names_the_served_address`]), and the concurrent load one address
//! admits ([`super::published_plane_concurrent_load`], whose TLS handshake and HTTP/1.1 exchange
//! this suite SHARES rather than copying, as it shares the published value's split with
//! [`super::published_domain_address`]). Every wait is a poll for the CONDITION a domain reports;
//! nothing here sleeps for a span or asserts how long a step took.

use serde_json::json;

use super::domain_lifecycle::{settled_domain, Emulator};
use super::published_domain_address::split_address;
use super::published_plane_concurrent_load::{connect, exchange, Wire};

/// The index each row loads through the address its domain published.
const INDEX: &str = "probe";

/// The engine release every domain here runs.
const ENGINE_VERSION: &str = "OpenSearch_2.11";

/// One domain to publish an address for.
struct Row {
    case: &'static str,
    domain: &'static str,
    /// The `IPAddressType` the create names, if any — one of `ipv4` and `dualstack`
    /// (`smithy_query(query="shape",shape="IPAddressType")`). A `dualstack` domain publishes a
    /// second member beside the one dialled here.
    ip_address_type: Option<&'static str>,
}

/// The table.
const ROWS: &[Row] = &[
    Row {
        case: "a plain single-node domain",
        domain: "dialable-plain",
        ip_address_type: None,
    },
    Row {
        case: "a dual-stack domain, which publishes a second member beside this one",
        domain: "dialable-dualstack",
        ip_address_type: Some("dualstack"),
    },
];

/// The value `DomainStatus$Endpoint` publishes for `domain`, read the way a client reads it.
async fn published_endpoint(emulator: &Emulator, domain: &str, case: &str) -> String {
    let read = emulator.describe(domain).await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: expected 200 from DescribeDomain, got {} with {:?}",
        read.status, read.body
    );
    read.body["DomainStatus"]["Endpoint"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a published Endpoint once the domain is up, got {:?}",
                read.body["DomainStatus"]
            )
        })
        .to_string()
}

/// The newline-delimited stream one bulk batch loads: one document into [`INDEX`].
fn bulk_stream(marker: &str) -> String {
    format!(
        "{}\n{}\n",
        json!({ "index": { "_index": INDEX, "_id": "one" } }),
        json!({ "marker": marker })
    )
}

/// One request a client sends by DIALLING the published value: a connection to its authority, and
/// the path appended to whatever the value carries after that authority.
async fn dialled(
    case: &str,
    authority: &str,
    prefix: &str,
    method: &str,
    path: &str,
    content_type: &str,
    payload: &[u8],
) -> Wire {
    exchange(
        connect(authority).await,
        case,
        authority,
        method,
        &format!("{prefix}{path}"),
        content_type,
        payload,
    )
    .await
}

/// RULE: a client holding only the published value opens a connection to it and is served that
/// domain's own cluster, loads a batch into it and counts what it carried.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_client_dialling_the_published_endpoint_is_served_the_data_upload_surface() {
    use ::service_common::data_plane_addressing as addressing;

    let emulator = Emulator::new();
    let account = ::engine::emulator_account_id();

    // Every row is created before any is waited on, so the provisioning the clock owes them falls
    // due together rather than once per row.
    for row in ROWS {
        let mut body = json!({
            "DomainName": row.domain,
            "EngineVersion": ENGINE_VERSION,
            "ClusterConfig": { "InstanceType": "t3.small.search", "InstanceCount": 1 },
            "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
        });
        if let Some(ip_address_type) = row.ip_address_type {
            body["IPAddressType"] = json!(ip_address_type);
        }
        let created = emulator.create(body).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: expected 200 from CreateDomain, got {} with {:?}",
            row.case, created.status, created.body
        );
    }

    for row in ROWS {
        let case = row.case;
        settled_domain(&emulator, row.domain).await;
        let address = published_endpoint(&emulator, row.domain, case).await;

        // The FORM a client can act on at all: an address it opens a connection to, by the
        // tree's one reading of that question, and no host Amazon Web Services serves — a client
        // handed one of those would leave this emulator to reach it.
        let (authority, prefix) = split_address(&address);
        assert!(
            addressing::authority_names_a_bound_socket(authority),
            "case {case:?}: expected an authority a client can open a connection to, got \
             {address:?}"
        );
        assert!(
            !addressing::addresses_an_aws_endpoint(authority),
            "case {case:?}: a host Amazon Web Services serves is never published, got {address:?}"
        );

        // Dialled as published: the cluster behind it is this domain's own.
        let banner = dialled(
            case,
            authority,
            prefix,
            "GET",
            "/",
            "application/json",
            &[],
        )
        .await;
        assert_eq!(
            (banner.status, banner.body["cluster_name"].as_str()),
            (200, Some(format!("{account}:{}", row.domain).as_str())),
            "case {case:?}: expected the banner of this domain's cluster at {address:?}, got {} \
             with {:?}",
            banner.status,
            banner.text
        );

        // ... and the data-upload leg the member names: an index create, then a bulk batch
        // published by its own refresh, then the count that proves it landed.
        let created = dialled(
            case,
            authority,
            prefix,
            "PUT",
            &format!("/{INDEX}"),
            "application/json",
            json!({ "settings": { "index": { "number_of_shards": 1 } } })
                .to_string()
                .as_bytes(),
        )
        .await;
        assert_eq!(
            (created.status, created.body["acknowledged"].as_bool()),
            (200, Some(true)),
            "case {case:?}: expected the index create at {address:?} to be acknowledged, got {} \
             with {:?}",
            created.status,
            created.text
        );
        let marker = format!("{}-marker", row.domain);
        let loaded = dialled(
            case,
            authority,
            prefix,
            "POST",
            "/_bulk?refresh=true",
            "application/x-ndjson",
            bulk_stream(&marker).as_bytes(),
        )
        .await;
        assert_eq!(
            (loaded.status, loaded.body["errors"].as_bool()),
            (200, Some(false)),
            "case {case:?}: expected the bulk load at {address:?} to report no item error, got {} \
             with {:?}",
            loaded.status,
            loaded.text
        );
        let counted = dialled(
            case,
            authority,
            prefix,
            "GET",
            &format!("/{INDEX}/_count"),
            "application/json",
            &[],
        )
        .await;
        assert_eq!(
            (counted.status, counted.body["count"].as_u64()),
            (200, Some(1)),
            "case {case:?}: expected the loaded document to be in the index, got {} with {:?}",
            counted.status,
            counted.text
        );
    }
}
