// SPDX-License-Identifier: CC0-1.0

//! Which HOST a reader addressed the control plane at, and what the domain publishes because of
//! it.
//!
//! The rule under test: **the endpoint a domain publishes for its data plane is a property of
//! the DOMAIN, not of the request that read it — every reader is handed the one address this
//! emulator serves that domain at, whichever host it addressed the control plane at, and that
//! address is one a client on this machine can open a connection to.**
//! `DomainStatus$Endpoint` is the "Domain-specific endpoint used to submit index, search, and
//! data upload requests to the domain", so a client stores the value and dials it later: a value
//! derived from the host a reader happened to use would hand two callers of one domain two
//! different data planes, and a reader addressing the host AWS publishes this service at — which
//! every AWS SDK does unless it is pointed elsewhere — would be handed a name in a zone this
//! process answers nothing on.
//!
//! The rows span what the rule generalises over: the host the control-plane request reached this
//! emulator at (the address this process is served at, and the host AWS publishes this service's
//! control plane at), the reader of a `DomainStatus` (`DescribeDomain` and `DescribeDomains`),
//! and the domain's public access mode (plain, and the dual-stack one that publishes a second
//! member beside this address).
//!
//! This suite asks only WHICH VALUE each reader is handed; that the value is dialled and served
//! is its sibling [`super::published_endpoint_is_dialable`]'s case, and WHOSE address it carries
//! is [`super::published_endpoint_names_the_served_address`]'s. The published value's split into
//! the authority a client opens and the path prefix it appends comes from
//! [`super::published_domain_address`]; this suite adds no second copy of it. Every wait is a
//! poll for the CONDITION a domain reports.

use serde_json::{json, Value};

use super::domain_lifecycle::{
    settled_domain, Answer, Emulator, DEFAULT_ACCESS_KEY_ID, PREFIX, REGION,
};
use super::published_domain_address::split_address;

/// The address this emulator is served at, which is also the first host the rows read at.
const SERVED_AT: &str = "127.0.0.1:9297";

/// The host AWS publishes this service's control plane at for the Region every request here is
/// signed for — the host an AWS SDK addresses unless it is pointed elsewhere.
const SERVICE_HOST: &str = "es.us-east-1.amazonaws.com";

/// The engine release every domain here runs.
const ENGINE_VERSION: &str = "OpenSearch_2.11";

/// One domain the rule is read on.
struct Row {
    case: &'static str,
    domain: &'static str,
    /// The `IPAddressType` the create names, if any — one of `ipv4` and `dualstack`
    /// (`smithy_query(query="shape",shape="IPAddressType")`). A `dualstack` domain publishes a
    /// second member beside the address under test here.
    ip_address_type: Option<&'static str>,
}

/// The table.
const ROWS: &[Row] = &[
    Row {
        case: "a plain single-node domain",
        domain: "read-host-plain",
        ip_address_type: None,
    },
    Row {
        case: "a domain created as ipv4",
        domain: "read-host-ipv4",
        ip_address_type: Some("ipv4"),
    },
    Row {
        case: "a dual-stack domain, which publishes a second member beside this one",
        domain: "read-host-dualstack",
        ip_address_type: Some("dualstack"),
    },
];

/// One control-plane request, reaching this emulator at the `Host` the case names.
///
/// Written here because the crate's shared callers each pin the host they address — the
/// harness's own [`Emulator::call`] to the service's AWS host, and the published-address suite's
/// to the address this emulator is served at — and that host is exactly the axis this suite
/// varies.
async fn reached_at(
    emulator: &Emulator,
    host: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={DEFAULT_ACCESS_KEY_ID}/20260101/{REGION}/es/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .header("content-type", "application/json")
        .body(::bytes::Bytes::from(payload))
        .expect("the test request is well formed");
    emulator.dispatch(request).await
}

/// The `Endpoint` one reader published, or a failure naming what it answered instead.
fn endpoint_of(status: &Value, case: &str, reader: &str, answered: u16) -> String {
    status["Endpoint"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a published Endpoint from {reader} once the domain is \
                 up, got {answered} with {status:?}"
            )
        })
        .to_string()
}

/// Every `(which reader at which host, published Endpoint)` pair for one domain: both readers of
/// a `DomainStatus`, each addressed at both hosts.
async fn published_by_every_reader(emulator: &Emulator, row: &Row) -> Vec<(String, String)> {
    let mut published = Vec::new();
    for host in [SERVED_AT, SERVICE_HOST] {
        let reader = format!("DescribeDomain addressed at {host}");
        let read = reached_at(
            emulator,
            host,
            "GET",
            &format!("{PREFIX}/opensearch/domain/{}", row.domain),
            None,
        )
        .await;
        let endpoint = endpoint_of(
            &read.body["DomainStatus"],
            row.case,
            &reader,
            read.status,
        );
        published.push((reader, endpoint));

        let reader = format!("DescribeDomains addressed at {host}");
        let batch = reached_at(
            emulator,
            host,
            "POST",
            &format!("{PREFIX}/opensearch/domain-info"),
            Some(json!({ "DomainNames": [row.domain] })),
        )
        .await;
        let endpoint = endpoint_of(
            &batch.body["DomainStatusList"][0],
            row.case,
            &reader,
            batch.status,
        );
        published.push((reader, endpoint));
    }
    published
}

/// RULE: every reader of a domain publishes the one address this emulator serves that domain at,
/// whichever host it addressed the control plane at, and that address is one a client on this
/// machine can open a connection to.
#[tokio::test]
async fn every_reader_publishes_the_one_address_whichever_host_it_read_at() {
    use ::service_common::data_plane_addressing as addressing;

    let emulator = Emulator::served_at(&format!("https://{SERVED_AT}"));

    // Every row is created before any is waited on, so the provisioning the clock owes them falls
    // due together rather than once per row. The create is addressed at the service's AWS host,
    // so what a row observes cannot come from the host its READS used either.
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
        let created = reached_at(
            &emulator,
            SERVICE_HOST,
            "POST",
            &format!("{PREFIX}/opensearch/domain"),
            Some(body),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {:?}: expected 200 from CreateDomain, got {} with {:?}",
            row.case, created.status, created.body
        );
    }

    let mut addresses: Vec<(&str, String)> = Vec::new();
    for row in ROWS {
        let case = row.case;
        settled_domain(&emulator, row.domain).await;

        let published = published_by_every_reader(&emulator, row).await;
        let (first_reader, address) = published
            .first()
            .cloned()
            .expect("every row is read by at least one reader");
        for (reader, answered) in &published {
            assert_eq!(
                answered, &address,
                "case {case:?}: expected {reader} to publish what {first_reader} published, got \
                 {answered:?} after {address:?}"
            );
        }

        // And the value every reader agreed on is an address a client on this machine can open a
        // connection to, by the tree's one reading of that question — never a host Amazon Web
        // Services serves, which a client handed one would leave this emulator to reach.
        let (authority, _prefix) = split_address(&address);
        assert!(
            addressing::authority_names_a_bound_socket(authority),
            "case {case:?}: expected an authority a client can open a connection to, got \
             {address:?}"
        );
        assert!(
            !addressing::addresses_an_aws_endpoint(authority),
            "case {case:?}: a host Amazon Web Services serves is never published, got {address:?}"
        );
        addresses.push((case, address));
    }

    // And the agreement is per DOMAIN, not one address for all of them: a reader is handed the
    // address of the domain it asked about.
    for (index, (case, address)) in addresses.iter().enumerate() {
        for (other_case, other) in addresses.iter().skip(index + 1) {
            assert_ne!(
                address, other,
                "case {case:?}: expected {case:?} and {other_case:?} to publish addresses of \
                 their own, got {address:?} for both"
            );
        }
    }
}
