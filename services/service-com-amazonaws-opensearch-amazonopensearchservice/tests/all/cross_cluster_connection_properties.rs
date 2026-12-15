// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `ConnectionProperties` a cross-cluster connection HOLDS.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees. The harness comes from [`super::domain_lifecycle`] and the connection helpers
//! from [`super::cross_cluster_connections`]; this suite adds no second copy of either.
//!
//! RULE: a connection in the mode cross-cluster search runs over carries a
//! `CrossClusterSearch.SkipUnavailable` setting — whether a search over it tolerates the
//! remote cluster being down is a property OF the connection, so every report of such a
//! connection carries it whether or not the create named one, at `ENABLED` where it named
//! none. A property the create DID name is kept exactly as given, and a connection in the
//! other mode holds the properties it was created with and no more: `Endpoint` is
//! "applicable for VPC_ENDPOINT connection mode".
//!
//! So the assertions span a TABLE of creates: both connection modes and the mode omitted,
//! properties absent / an endpoint alone / each documented `SkipUnavailable` value / both
//! properties at once / an empty container, each asserted on the create's own answer and
//! on the report a later read gives — the two are one record.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    CONNECTION_MODE_DIRECT, CONNECTION_MODE_VPC_ENDPOINT, SKIP_UNAVAILABLE_DISABLED,
    SKIP_UNAVAILABLE_ENABLED,
};

use super::cross_cluster_connections::{
    create_connection, created_domain, describe_connections, domain_info, reported,
};
use super::domain_lifecycle::Emulator;

/// The source domain every row connects FROM, and the destination it connects TO.
const SOURCE: &str = "prop-source";

/// See [`SOURCE`].
const DESTINATION: &str = "prop-destination";

/// One create to make: what makes it differ from its siblings, the `ConnectionMode` to
/// send (absent where `None`), the `ConnectionProperties` to send (absent where `None`)
/// and the properties the connection then holds.
struct Row {
    case: &'static str,
    alias: &'static str,
    mode: Option<&'static str>,
    sent: Option<Value>,
    held: Value,
}

/// The cross-cluster-search container with `SkipUnavailable` at `setting`.
///
/// `SkipUnavailableStatus` is `ENABLED | DISABLED` and `ConnectionProperties` carries
/// `Endpoint` and `CrossClusterSearch`, from this service's Smithy model
/// (`smithy_query(query="shape",shape="ConnectionProperties,SkipUnavailableStatus")`).
fn skipping(setting: &str) -> Value {
    json!({ "CrossClusterSearch": { "SkipUnavailable": setting } })
}

/// One row per way a create can name — or not name — the properties of the connection
/// it asks for, in each of the two connection modes.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the cross-cluster-search mode, no properties at all",
            alias: "prop-direct-bare",
            mode: Some(CONNECTION_MODE_DIRECT),
            sent: None,
            held: skipping(SKIP_UNAVAILABLE_ENABLED),
        },
        Row {
            case: "no mode named, so the cross-cluster-search mode, no properties",
            alias: "prop-default-mode",
            mode: None,
            sent: None,
            held: skipping(SKIP_UNAVAILABLE_ENABLED),
        },
        Row {
            case: "an empty properties container",
            alias: "prop-empty-container",
            mode: Some(CONNECTION_MODE_DIRECT),
            sent: Some(json!({})),
            held: skipping(SKIP_UNAVAILABLE_ENABLED),
        },
        Row {
            case: "the setting named at the value it defaults to",
            alias: "prop-named-enabled",
            mode: Some(CONNECTION_MODE_DIRECT),
            sent: Some(skipping(SKIP_UNAVAILABLE_ENABLED)),
            held: skipping(SKIP_UNAVAILABLE_ENABLED),
        },
        Row {
            case: "the setting named at the other documented value",
            alias: "prop-named-disabled",
            mode: Some(CONNECTION_MODE_DIRECT),
            sent: Some(skipping(SKIP_UNAVAILABLE_DISABLED)),
            held: skipping(SKIP_UNAVAILABLE_DISABLED),
        },
        Row {
            case: "an endpoint alone, in the mode that property is for",
            alias: "prop-vpc-endpoint",
            mode: Some(CONNECTION_MODE_VPC_ENDPOINT),
            sent: Some(json!({ "Endpoint": "vpc-peer.eu-west-1.es.amazonaws.com" })),
            held: json!({ "Endpoint": "vpc-peer.eu-west-1.es.amazonaws.com" }),
        },
        Row {
            case: "no properties in the mode an endpoint is for",
            alias: "prop-vpc-bare",
            mode: Some(CONNECTION_MODE_VPC_ENDPOINT),
            sent: None,
            held: Value::Null,
        },
        Row {
            case: "both properties at once, in the cross-cluster-search mode",
            alias: "prop-direct-both",
            mode: Some(CONNECTION_MODE_DIRECT),
            sent: Some(json!({
                "Endpoint": "peer.eu-west-1.es.amazonaws.com",
                "CrossClusterSearch": { "SkipUnavailable": SKIP_UNAVAILABLE_DISABLED },
            })),
            held: json!({
                "Endpoint": "peer.eu-west-1.es.amazonaws.com",
                "CrossClusterSearch": { "SkipUnavailable": SKIP_UNAVAILABLE_DISABLED },
            }),
        },
    ]
}

/// The create body a row asks for.
fn create_body(row: &Row) -> Value {
    let mut body = json!({
        "ConnectionAlias": row.alias,
        "LocalDomainInfo": domain_info(SOURCE, None, None),
        "RemoteDomainInfo": domain_info(DESTINATION, None, None),
    });
    if let Some(mode) = row.mode {
        body["ConnectionMode"] = json!(mode);
    }
    if let Some(sent) = &row.sent {
        body["ConnectionProperties"] = sent.clone();
    }
    body
}

#[tokio::test]
async fn a_connection_reports_the_properties_it_holds_to_both_its_owners() {
    let emulator = Emulator::new();
    created_domain(&emulator, SOURCE).await;
    created_domain(&emulator, DESTINATION).await;

    let table = rows();
    let mut created: Vec<(&str, String)> = Vec::new();
    for row in &table {
        let answer = create_connection(&emulator, create_body(row)).await;
        assert_eq!(
            answer.status, 200,
            "case {}: expected CreateOutboundConnection to answer 200, got {} with {:?}",
            row.case, answer.status, answer.body
        );
        assert_eq!(
            answer.body["ConnectionProperties"], row.held,
            "case {}: expected the connection to hold {:?}, got {:?}",
            row.case, row.held, answer.body["ConnectionProperties"]
        );
        let id = answer.body["ConnectionId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {}: expected a ConnectionId, got {:?}",
                    row.case, answer.body
                )
            })
            .to_string();
        created.push((row.case, id));
    }

    // The create ANSWERED from the stored record; the report of it is the same record,
    // so the properties a later read gives cannot differ from the ones the create gave.
    let report = describe_connections(&emulator, json!({})).await;
    assert_eq!(
        report.status, 200,
        "case DescribeOutboundConnections(unfiltered): expected 200, got {} with {:?}",
        report.status, report.body
    );
    for (row, (case, id)) in table.iter().zip(created.iter()) {
        let described = reported(&report, case, id).unwrap_or_else(|| {
            panic!(
                "case {case}: the connection {id:?} must be reported, got {:?}",
                report.body
            )
        });
        assert_eq!(
            described["ConnectionProperties"], row.held,
            "case {case}: expected the report to carry the same {:?}, got {:?}",
            row.held, described["ConnectionProperties"]
        );
    }
}
