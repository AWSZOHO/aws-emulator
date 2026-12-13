// SPDX-License-Identifier: CC0-1.0

//! What a client that holds ONLY the value a domain publishes is served when it DIALS that
//! value: a TCP connection opened to the published address, the TLS handshake this emulator
//! answers on it, and HTTP/1.1 written on the decrypted stream. Nothing here goes through the
//! emulator's front door, and nothing here reads the address out of the store — the published
//! value itself is what is dialled.
//!
//! The rule under test: **the value the control plane publishes for a domain's data plane is an
//! address a client on this machine can OPEN A CONNECTION to — never a host Amazon Web Services
//! serves, and never a name nothing on that machine resolves to a port this process listens on
//! — and the domain's own OpenSearch REST surface answers the index, search and data-upload
//! requests the member documents at the root of it.** `DomainStatus$Endpoint` is the
//! "Domain-specific endpoint used to submit index, search, and data upload requests to the
//! domain" (`smithy_query(query="shape",shape="DomainStatus")`), so a client is CONFIGURED with
//! it: it resolves it, dials it and sends. A value it cannot reach leaves every documented
//! data-plane request unsendable while the control plane reports the domain as up.
//!
//! What the domain was CREATED with decides nothing about that, which is what the rows span:
//! a plain single-node domain, one publishing its indexing slow log, search slow log and
//! application log into granted CloudWatch Logs groups, one with HTTPS enforced and both
//! encryptions on, a dual-stack domain that publishes a second address beside this one, and a
//! domain whose name is the shortest `DomainName` admits (length 3..28). Each row is asserted
//! on the address IT published, and the legs driven on it are the ones the member names: the
//! cluster banner, the cluster health a readiness poll reads, an index create, a document
//! write, and the search that reads it back.
//!
//! What the sibling suites pin, and this one does not repeat: the FORM of every published
//! member and the surface reached through the front door
//! ([`super::published_domain_address`], [`super::domain_plane_address`]), and the concurrent
//! load one address admits ([`super::published_plane_concurrent_load`], whose TLS handshake and
//! HTTP/1.1 exchange this suite SHARES rather than copying).
//!
//! Every wait is a poll for the CONDITION ([`settled_domain`]); nothing here sleeps for a span
//! or asserts how long a step took.

use serde_json::{json, Value};

use super::domain_lifecycle::{log_group_arn, settled_domain, Emulator};
use super::published_domain_address::split_address;
use super::published_plane_concurrent_load::{connect, exchange, Wire};

/// The CloudWatch Logs groups the log-publishing row delivers into, one per `LogType` it
/// enables: each is created, and granted to this service, through that service's own API
/// ([`Emulator::created_log_group`]).
const INDEX_SLOW_GROUP: &str = "/aws/opensearch/dialled/index-slow";
const SEARCH_SLOW_GROUP: &str = "/aws/opensearch/dialled/search-slow";
const APPLICATION_GROUP: &str = "/aws/opensearch/dialled/application";

/// The index every row creates on its own domain through the address it published.
const INDEX: &str = "catalog";

/// One domain to publish an address for: the configuration it is created with, which the rule
/// generalises over.
struct Row {
    case: &'static str,
    domain: &'static str,
    /// Whether the create enables log publishing into the granted groups above.
    logs: bool,
    /// Whether the create asks for HTTPS and both encryptions.
    secure: bool,
    /// The `IPAddressType` the create names, if any — one of `ipv4` and `dualstack`
    /// (`smithy_query(query="shape",shape="IPAddressType")`). A `dualstack` domain publishes a
    /// second address beside the one under test here.
    ip_address_type: Option<&'static str>,
}

/// The table: the create configurations a client reaches a domain's data plane with.
const ROWS: &[Row] = &[
    Row {
        case: "a plain single-node domain",
        domain: "dialled-plain",
        logs: false,
        secure: false,
        ip_address_type: None,
    },
    Row {
        case: "a domain publishing its slow and application logs",
        domain: "dialled-logged",
        logs: true,
        secure: false,
        ip_address_type: None,
    },
    Row {
        case: "a domain with HTTPS enforced and both encryptions on",
        domain: "dialled-secured",
        logs: false,
        secure: true,
        ip_address_type: Some("ipv4"),
    },
    Row {
        case: "a dual-stack domain, which publishes a second address beside this one",
        domain: "dialled-dualstack",
        logs: false,
        secure: false,
        ip_address_type: Some("dualstack"),
    },
    Row {
        // `DomainName` is 3..28 (`smithy_query(query="shape",shape="DomainName")`), so this is
        // the shortest name a domain can publish an address under.
        case: "a domain with the shortest name DomainName admits",
        domain: "osd",
        logs: false,
        secure: false,
        ip_address_type: None,
    },
];

/// A `CreateDomain` body for one row: a single-node, EBS-backed topology, plus whatever that
/// row adds. No access policy, so what each case observes is the ADDRESS rather than an
/// authorization decision.
fn create_body(row: &Row) -> Value {
    let mut body = json!({
        "DomainName": row.domain,
        "ClusterConfig": { "InstanceType": "t3.small.search", "InstanceCount": 1 },
        "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
    });
    if let Some(ip_address_type) = row.ip_address_type {
        body["IPAddressType"] = json!(ip_address_type);
    }
    if row.secure {
        body["DomainEndpointOptions"] = json!({ "EnforceHTTPS": true });
        body["EncryptionAtRestOptions"] = json!({ "Enabled": true });
        body["NodeToNodeEncryptionOptions"] = json!({ "Enabled": true });
    }
    if row.logs {
        body["LogPublishingOptions"] = json!({
            "INDEX_SLOW_LOGS": {
                "Enabled": true,
                "CloudWatchLogsLogGroupArn": log_group_arn(INDEX_SLOW_GROUP),
            },
            "SEARCH_SLOW_LOGS": {
                "Enabled": true,
                "CloudWatchLogsLogGroupArn": log_group_arn(SEARCH_SLOW_GROUP),
            },
            "ES_APPLICATION_LOGS": {
                "Enabled": true,
                "CloudWatchLogsLogGroupArn": log_group_arn(APPLICATION_GROUP),
            },
        });
    }
    body
}

/// The value `DomainStatus$Endpoint` publishes for `domain`, read through `DescribeDomain` the
/// way a client reads it.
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

/// Assert `published` is an address a client on this machine can dial, and answer the two
/// halves a client sends on: the AUTHORITY it opens the connection to and signs, and whatever
/// the value carries after it, which is the prefix of every request path
/// ([`split_address`]).
///
/// Three things make a published value dialable, and a name in a zone of this service's own
/// fails all three: the authority must name no host Amazon Web Services serves (a client handed
/// one leaves this emulator carrying the credentials it holds), it must carry the port this
/// process listens on, and it must RESOLVE on this machine — which is what the socket-address
/// lookup below asks, with no connection made.
fn assert_dialable(case: &str, published: &str) -> (String, String) {
    use std::net::ToSocketAddrs as _;

    let (authority, prefix) = split_address(published);
    assert!(
        !published.contains("://"),
        "case {case:?}: expected an address to open a connection to rather than a URL, got \
         {published:?}"
    );
    assert!(
        !::service_common::data_plane_addressing::addresses_an_aws_endpoint(authority),
        "case {case:?}: a host Amazon Web Services serves is never published, got {published:?}"
    );
    let port = authority.rsplit(':').next().unwrap_or_default();
    assert!(
        port.parse::<u16>().is_ok_and(|port| port != 0),
        "case {case:?}: expected the published address to carry the port it is served on, got \
         {published:?}"
    );
    let resolved: Vec<std::net::SocketAddr> = authority
        .to_socket_addrs()
        .map(Iterator::collect)
        .unwrap_or_default();
    assert!(
        !resolved.is_empty(),
        "case {case:?}: expected an address this machine resolves to a socket, got {published:?}"
    );
    (authority.to_string(), prefix.to_string())
}

/// One request a client sends by DIALLING the published value: a connection to its authority,
/// and the path appended to whatever the value carries after that authority.
async fn dialled(
    case: &str,
    authority: &str,
    prefix: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> Wire {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    exchange(
        connect(authority).await,
        case,
        authority,
        method,
        &format!("{prefix}{path}"),
        "application/json",
        payload.as_bytes(),
    )
    .await
}

/// RULE: every domain publishes an address a client can dial, and the requests
/// `DomainStatus$Endpoint` names are served at the root of it by that domain's own cluster —
/// whatever the domain was created with.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_client_dialling_the_published_endpoint_is_served_that_domains_rest_surface() {
    let emulator = Emulator::with_log_groups();
    for group in [INDEX_SLOW_GROUP, SEARCH_SLOW_GROUP, APPLICATION_GROUP] {
        emulator.created_log_group(group).await;
    }
    let account = ::engine::emulator_account_id();

    // Every row is created before any is waited on, so the provisioning the clock owes them
    // falls due together rather than once per row.
    for row in ROWS {
        let created = emulator.create(create_body(row)).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: expected 200 from CreateDomain, got {} with {:?}",
            row.case, created.status, created.body
        );
    }

    for row in ROWS {
        let case = row.case;
        settled_domain(&emulator, row.domain).await;
        let published = published_endpoint(&emulator, row.domain, case).await;
        let (authority, prefix) = assert_dialable(case, &published);

        // The cluster banner at the ROOT of the published address, which is what an
        // OpenSearch client asks first — and it names THIS domain's cluster, so the address
        // reaches the domain that published it rather than some domain.
        let banner = dialled(case, &authority, &prefix, "GET", "/", None).await;
        assert_eq!(
            (banner.status, banner.body["cluster_name"].as_str()),
            (200, Some(format!("{account}:{}", row.domain).as_str())),
            "case {case:?}: expected the banner of this domain's cluster at {published:?}, got \
             {} with {:?}",
            banner.status,
            banner.text
        );

        // The cluster health a readiness poll reads before it sends anything.
        let health = dialled(case, &authority, &prefix, "GET", "/_cluster/health", None).await;
        assert_eq!(
            (health.status, health.body["cluster_name"].as_str()),
            (200, Some(format!("{account}:{}", row.domain).as_str())),
            "case {case:?}: expected this domain's cluster health at {published:?}, got {} with \
             {:?}",
            health.status,
            health.text
        );

        // An index create, as a client sends one to the published address.
        let created = dialled(
            case,
            &authority,
            &prefix,
            "PUT",
            &format!("/{INDEX}"),
            Some(json!({ "settings": { "index": { "number_of_shards": 1 } } })),
        )
        .await;
        assert_eq!(
            (
                created.status,
                created.body["acknowledged"].as_bool(),
                created.body["index"].as_str(),
            ),
            (200, Some(true), Some(INDEX)),
            "case {case:?}: expected the index create to be served at {published:?}, got {} with \
             {:?}",
            created.status,
            created.text
        );

        // A document written through the address...
        let marker = format!("{}-marker", row.domain);
        let written = dialled(
            case,
            &authority,
            &prefix,
            "PUT",
            &format!("/{INDEX}/_doc/one"),
            Some(json!({ "marker": marker })),
        )
        .await;
        assert_eq!(
            (written.status, written.body["result"].as_str()),
            (201, Some("created")),
            "case {case:?}: expected the document write to be served at {published:?}, got {} \
             with {:?}",
            written.status,
            written.text
        );

        // ... is searchable through the same address once the index is refreshed, which is the
        // whole journey the member exists for: index, then search.
        let refreshed = dialled(
            case,
            &authority,
            &prefix,
            "POST",
            &format!("/{INDEX}/_refresh"),
            None,
        )
        .await;
        assert_eq!(
            refreshed.status, 200,
            "case {case:?}: expected the refresh to be served at {published:?}, got {} with {:?}",
            refreshed.status, refreshed.text
        );
        let searched = dialled(
            case,
            &authority,
            &prefix,
            "POST",
            &format!("/{INDEX}/_search"),
            Some(json!({ "query": { "match": { "marker": marker } } })),
        )
        .await;
        let hits = searched.body["hits"]["hits"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            (
                searched.status,
                hits.len(),
                hits.first()
                    .and_then(|hit| hit["_source"]["marker"].as_str()),
            ),
            (200, 1, Some(marker.as_str())),
            "case {case:?}: expected the written document to be found through {published:?}, got \
             {} with {:?}",
            searched.status,
            searched.text
        );
    }
}
