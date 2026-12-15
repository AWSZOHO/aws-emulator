// SPDX-License-Identifier: CC0-1.0

//! The address a domain PUBLISHES for its data plane, held to across the configuration changes
//! a client makes to that domain.
//!
//! RULE, one level above the recorded case: **`DomainStatus$Endpoint` is "the domain-specific
//! endpoint used to submit index, search, and data upload requests to the domain"
//! (`smithy_query(query="shape",shape="DomainStatus")`), so the value a client reads is one it
//! opens a connection to — the address THIS emulator answers that one domain's OpenSearch REST
//! surface at — and it is a property of the DOMAIN rather than of the moment it was read: a
//! client that cached it before asking for a configuration change keeps reaching the same
//! domain at it while the change is in flight and once it has settled, and the index, search
//! and data-upload requests the member names are all answered there, out of the documents that
//! domain holds.**
//!
//! That is what a producer's client does: it reads the endpoint once, configures a delivery
//! against it, and keeps writing and reading there while the domain is reconfigured around it.
//! An address withdrawn or moved by a change would leave such a client talking to nothing while
//! the control plane went on reporting the domain as up.
//!
//! The rows span what the rule generalises over — the KIND of configuration change applied,
//! one per kind of value an option carries and over both deployment kinds the service applies
//! them by (a cluster reshape and a volume change, which re-provision the cluster; a settings
//! map, a structure and an enum, which are applied to the running one) — and each row drives
//! all three request kinds the member names at the published address, before and after its
//! change.
//!
//! The sibling suites span the ADDRESSES a domain is reached by
//! ([`super::published_endpoint_is_a_dns_host_name`]) and the ROUTES one serves
//! ([`super::published_endpoint_serves_the_delivery_client_walk`]); this one spans the
//! CHANGES a domain lives through. The control-plane harness is this crate's own
//! ([`super::domain_lifecycle`]), the published-address split and the signed data-plane
//! request come from [`super::published_domain_address`] and
//! [`super::domain_rest_data_plane`], and the bulk item reading from
//! [`super::domain_rest_bulk_and_index_apis`]; this suite adds no second copy of any of them.

use serde_json::{json, Value};

use super::domain_lifecycle::{settled_domain, Emulator, DEFAULT_ACCESS_KEY_ID};
use super::domain_rest_bulk_and_index_apis::items;
use super::domain_rest_data_plane::rest_payload;
use super::published_domain_address::{
    addresses_the_domains_plane, at_address, published_endpoint, split_address,
};

/// The index every row writes into, and the mapped fields it is created with — the schema a
/// later read of the mappings has to report back.
const INDEX: &str = "orders";

/// The documents written at the published address BEFORE the change, and the one written after
/// it, by the id each carries.
const WRITTEN_BEFORE: [&str; 2] = ["before-one", "before-two"];
const WRITTEN_AFTER: &str = "after-one";

/// One configuration change to make to a settled domain: the option it names and the container
/// the request carries for it.
struct Row {
    case: &'static str,
    domain: &'static str,
    option: &'static str,
    container: Value,
}

/// The table: one row per kind of value a `DomainConfig` option carries, over both ways the
/// service applies a change — a structure that re-provisions the cluster (`ClusterConfig`), a
/// volume change that does too (`EBSOptions`), a free-form settings map applied to the running
/// cluster (`AdvancedOptions`), a structure applied to it (`SnapshotOptions`), and an enum that
/// changes which address families the domain is reached over (`IPAddressType`).
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a cluster reshape",
            domain: "endpoint-held-cluster",
            option: "ClusterConfig",
            container: json!({ "InstanceType": "r6g.large.search", "InstanceCount": 2 }),
        },
        Row {
            case: "a volume change",
            domain: "endpoint-held-ebs",
            option: "EBSOptions",
            container: json!({ "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 40 }),
        },
        Row {
            case: "a settings map on the running cluster",
            domain: "endpoint-held-advanced",
            option: "AdvancedOptions",
            container: json!({ "rest.action.multi.allow_explicit_index": "false" }),
        },
        Row {
            case: "a snapshot window",
            domain: "endpoint-held-snapshot",
            option: "SnapshotOptions",
            container: json!({ "AutomatedSnapshotStartHour": 3 }),
        },
        Row {
            case: "a second address family",
            domain: "endpoint-held-dualstack",
            option: "IPAddressType",
            container: json!("dualstack"),
        },
    ]
}

/// The `CreateDomain` body every row is created with: a public domain with neither an access
/// policy nor fine-grained access control, so what a row observes is the ADDRESS and not an
/// authorization decision.
fn create_body(domain: &str) -> Value {
    json!({
        "DomainName": domain,
        "ClusterConfig": { "InstanceType": "t3.small.search", "InstanceCount": 1 },
        "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
    })
}

/// The index each row creates at its published address: the mappings a later read has to
/// report, which is also what makes the documents below conform.
fn index_body() -> Value {
    json!({
        "mappings": {
            "properties": {
                "order": { "type": "keyword" },
                "amount": { "type": "long" }
            }
        }
    })
}

/// The newline-delimited stream the bulk API takes for the documents `ids` names — the
/// "data upload" request kind the published endpoint is documented for.
fn bulk_payload(ids: &[&str]) -> String {
    let mut payload = String::new();
    for (position, id) in ids.iter().enumerate() {
        payload.push_str(&json!({ "index": { "_index": INDEX, "_id": id } }).to_string());
        payload.push('\n');
        payload.push_str(&json!({ "order": id, "amount": position as i64 + 1 }).to_string());
        payload.push('\n');
    }
    payload
}

/// One bulk write at the ADDRESS the control plane published, dialled as a client dials it: the
/// authority of the published value is the host the request carries and signs, and whatever that
/// value carries after it is the prefix of the request path.
async fn uploaded(emulator: &Emulator, address: &str, ids: &[&str]) -> Vec<(i64, Option<String>)> {
    let (authority, prefix) = split_address(address);
    let answer = rest_payload(
        emulator,
        DEFAULT_ACCESS_KEY_ID,
        authority,
        "POST",
        &format!("{prefix}/_bulk"),
        bulk_payload(ids),
    )
    .await;
    assert!(
        (200..300).contains(&answer.status),
        "case \"the bulk upload at {address:?}\": expected the stream to be taken, got {} with \
         {:?}",
        answer.status,
        answer.body
    );
    items(&answer)
        .iter()
        .map(|(_, status, _, error)| (*status, error.clone()))
        .collect()
}

/// The ids a search at the published address reports, in the order the answer carries them,
/// sorted so the assertion is about WHICH documents the cluster holds.
async fn searched(emulator: &Emulator, address: &str, case: &str) -> Vec<String> {
    let answer = at_address(
        emulator,
        address,
        DEFAULT_ACCESS_KEY_ID,
        "POST",
        &format!("/{INDEX}/_search"),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected the search at {address:?} to be answered, got {} with {:?}",
        answer.status, answer.body
    );
    let mut found: Vec<String> = answer.body["hits"]["hits"]
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .filter_map(|hit| hit["_id"].as_str().map(str::to_owned))
        .collect();
    found.sort();
    found
}

/// The address `DomainStatus$Endpoint` publishes for `domain` right now, or the reason it
/// publishes none.
async fn endpoint_now(emulator: &Emulator, domain: &str, case: &str) -> String {
    let read = emulator.describe(domain).await;
    read.body["DomainStatus"]["Endpoint"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the domain to keep publishing an Endpoint, got {} with \
                 {:?}",
                read.status, read.body
            )
        })
        .to_string()
}

/// RULE: the published endpoint is the address this emulator answers the domain at, it does not
/// move when the domain's configuration changes — not while the change is in flight and not
/// once it has settled — and index, search and data-upload requests are all answered there,
/// out of the documents that domain holds, on both sides of the change.
#[tokio::test]
async fn the_published_endpoint_is_held_to_across_every_configuration_change() {
    let emulator = Emulator::new();
    let table = rows();

    // Every domain is created before the first wait, so the provisioning spans the clock owes
    // them overlap instead of running end to end.
    for row in &table {
        let created = emulator.create(create_body(row.domain)).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: expected 200 from CreateDomain, got {} with {:?}",
            row.case, created.status, created.body
        );
    }

    // What each row's client cached: the address the control plane published once the cluster
    // behind it was up, which is the condition the wait is on rather than a span.
    let mut published: Vec<String> = Vec::new();
    for row in &table {
        settled_domain(&emulator, row.domain).await;
        let address = published_endpoint(&emulator, row.domain, row.case).await;
        assert!(
            addresses_the_domains_plane(&emulator, &address, row.domain),
            "case {:?}: expected the address this emulator answers the domain at, got \
             {address:?}",
            row.case
        );

        // The index and the documents a client writes THROUGH that address before it asks for
        // any change: the index create and the data upload the member names.
        let created_index = at_address(
            &emulator,
            &address,
            DEFAULT_ACCESS_KEY_ID,
            "PUT",
            &format!("/{INDEX}"),
            Some(index_body()),
        )
        .await;
        assert_eq!(
            (created_index.status, created_index.body["acknowledged"].as_bool()),
            (200, Some(true)),
            "case {:?}: expected the index create at {address:?} to be acknowledged, got {} \
             with {:?}",
            row.case,
            created_index.status,
            created_index.body
        );
        assert_eq!(
            uploaded(&emulator, &address, &WRITTEN_BEFORE).await,
            vec![(201, None), (201, None)],
            "case {:?}: expected both documents taken at {address:?}",
            row.case
        );
        assert_eq!(
            searched(&emulator, &address, row.case).await,
            WRITTEN_BEFORE.to_vec(),
            "case {:?}: expected the written documents to read back at {address:?}",
            row.case
        );
        published.push(address);
    }

    // Each row then asks for its change, and is answered at the SAME address while it is in
    // flight: a client that cached the endpoint is not cut off by a reconfiguration.
    for (row, address) in table.iter().zip(&published) {
        let asked = emulator
            .update_config(
                row.domain,
                json!({ "DomainName": row.domain, row.option: row.container.clone() }),
            )
            .await;
        assert_eq!(
            asked.status, 200,
            "case {:?}: expected 200 from UpdateDomainConfig({}), got {} with {:?}",
            row.case, row.option, asked.status, asked.body
        );
        assert_eq!(
            &endpoint_now(&emulator, row.domain, row.case).await,
            address,
            "case {:?}: expected the published address to stand while the change is in flight",
            row.case
        );
        assert_eq!(
            searched(&emulator, address, row.case).await,
            WRITTEN_BEFORE.to_vec(),
            "case {:?}: expected the documents to still read back at {address:?} while the \
             change is in flight",
            row.case
        );
    }

    // And once each change has settled, the address is still the one published, still serves
    // the documents written before the change, still takes a data upload, and still reports
    // the mappings the index was created with.
    for (row, address) in table.iter().zip(&published) {
        settled_domain(&emulator, row.domain).await;
        assert_eq!(
            &endpoint_now(&emulator, row.domain, row.case).await,
            address,
            "case {:?}: expected the published address to stand once the change has settled",
            row.case
        );
        assert_eq!(
            uploaded(&emulator, address, &[WRITTEN_AFTER]).await,
            vec![(201, None)],
            "case {:?}: expected a data upload after the change to be taken at {address:?}",
            row.case
        );
        let mut expected: Vec<String> = WRITTEN_BEFORE.iter().map(|id| id.to_string()).collect();
        expected.push(WRITTEN_AFTER.to_string());
        expected.sort();
        assert_eq!(
            searched(&emulator, address, row.case).await,
            expected,
            "case {:?}: expected every document written at {address:?} to read back there",
            row.case
        );
        let mapping = at_address(
            &emulator,
            address,
            DEFAULT_ACCESS_KEY_ID,
            "GET",
            &format!("/{INDEX}/_mapping"),
            None,
        )
        .await;
        assert_eq!(
            (
                mapping.body[INDEX]["mappings"]["properties"]["order"]["type"].as_str(),
                mapping.body[INDEX]["mappings"]["properties"]["amount"]["type"].as_str(),
            ),
            (Some("keyword"), Some("long")),
            "case {:?}: expected the index's own mappings at {address:?}, got {} with {:?}",
            row.case,
            mapping.status,
            mapping.body
        );
    }

    // No two domains were ever reached at one address: the address names the domain it
    // reaches, which is what makes caching it safe.
    let distinct: std::collections::BTreeSet<&String> = published.iter().collect();
    assert_eq!(
        distinct.len(),
        published.len(),
        "case \"every row\": expected one published address per domain, got {published:?}"
    );
}
