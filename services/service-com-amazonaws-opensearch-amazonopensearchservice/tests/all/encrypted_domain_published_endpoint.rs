// SPDX-License-Identifier: CC0-1.0

//! That a domain whose data is encrypted at rest publishes a data-plane address a client can
//! really send to — and that the permission its storage holds on its key is readable BESIDE a
//! cluster that answers index and search requests there.
//!
//! RULE, one level above the recorded case: **whatever a domain's encryption-at-rest
//! configuration, the endpoint its control plane publishes once the domain is up is an address
//! a client of this emulator can open a connection to and is answered by that domain's own
//! cluster — `DomainStatus$Endpoint` is "the domain-specific endpoint used to submit index,
//! search, and data upload requests to the domain", so a client builds its requests on the
//! value it was handed and sends them there. Which key the data is encrypted under decides the
//! grant that domain's storage holds, and nothing about where the cluster is reached: a key
//! named by any of its spellings, the Amazon Web Services managed key of this service, or no
//! encryption at all all publish an address of this emulator's own.**
//!
//! What a case here asserts is that the published value is USED: every data-plane request below
//! is built from the value the control plane handed it, split the way a client splits a base
//! address it appends a path to ([`super::published_domain_address::split_address`]) — never
//! from the domain's name, its ARN or a host Amazon Web Services serves. The grant half is read
//! through KMS's OWN `ListGrants`, on the same shared engine, so the two halves of the story a
//! client of an encrypted domain cares about — the key its data depends on, and a cluster that
//! takes documents — are observed together.
//!
//! The rows span what the rule generalises over: which key the domain's data is encrypted under
//! and how the create spells it (a customer managed key by ARN, the same key by its bare key
//! id, a second key entirely), encryption enabled naming no key of its own (the Amazon Web
//! Services managed key), and a domain with no encryption container at all.
//!
//! Every call travels the real wire path — an HTTP request through the multi-service router
//! into the mounted service — so what is asserted is what a client sees. The control-plane
//! harness is this crate's own ([`super::domain_lifecycle`]), the published-address helpers come
//! from [`super::published_domain_address`] and the grant reading from
//! [`super::encryption_at_rest_key_grant`]; this suite adds no second copy of any of them.

use serde_json::{json, Value};

use super::domain_lifecycle::{settled_domain, Emulator, DEFAULT_ACCESS_KEY_ID, REGION};
use super::encryption_at_rest_key_grant::{for_domain, grants_on};
use super::published_domain_address::{
    addresses_the_domains_plane, at_address, published_endpoint, split_address,
};

/// Which key a row expects the domain's storage to hold its grant on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Grant {
    /// The customer managed key the row named, whichever spelling it used.
    OnTheNamedKey,
    /// A key this suite did not create: encryption is on, but under the key this service's
    /// own predefined alias names, so no grant of this domain's sits on either created key.
    ElsewhereOrNone,
}

/// One domain the rule is read on.
struct Row {
    case: &'static str,
    domain: &'static str,
    /// Which of the two created keys the row's grant belongs on, where it has one.
    key: Option<usize>,
    grant: Grant,
}

/// The table.
const ROWS: &[Row] = &[
    Row {
        case: "a customer managed key named by its ARN",
        domain: "cmk-endpoint-arn",
        key: Some(0),
        grant: Grant::OnTheNamedKey,
    },
    Row {
        case: "the same key named by its bare key id",
        domain: "cmk-endpoint-id",
        key: Some(0),
        grant: Grant::OnTheNamedKey,
    },
    Row {
        case: "another customer managed key entirely",
        domain: "cmk-endpoint-second",
        key: Some(1),
        grant: Grant::OnTheNamedKey,
    },
    Row {
        case: "encryption enabled naming no key of its own",
        domain: "cmk-endpoint-managed",
        key: None,
        grant: Grant::ElsewhereOrNone,
    },
    Row {
        case: "no encryption container at all",
        domain: "cmk-endpoint-plain",
        key: None,
        grant: Grant::ElsewhereOrNone,
    },
];

/// The key id of a key ARN — everything after `key/`, which is the second spelling an
/// `EncryptionAtRestOptions$KmsKeyId` names the same key by.
fn key_id_of(arn: &str) -> String {
    arn.rsplit_once("key/")
        .map(|(_, id)| id.to_string())
        .unwrap_or_else(|| panic!("a KMS key ARN names the key after \"key/\", got {arn:?}"))
}

/// The `EncryptionAtRestOptions` a row creates its domain with: the key spelled as that row
/// spells it, encryption on under no named key, or no container at all for the last row.
fn encryption_of(row: &Row, keys: &[String]) -> Option<Value> {
    match (row.case, row.key) {
        ("no encryption container at all", _) => None,
        ("the same key named by its bare key id", Some(index)) => Some(json!({
            "Enabled": true,
            "KmsKeyId": key_id_of(&keys[index]),
        })),
        (_, Some(index)) => Some(json!({ "Enabled": true, "KmsKeyId": keys[index] })),
        (_, None) => Some(json!({ "Enabled": true })),
    }
}

/// A `CreateDomain` body for one row: the smallest cluster the model admits and the row's
/// encryption — no access policy and no fine-grained access control, so what a row observes is
/// the published address and the grant rather than an authorization decision (which the
/// sibling data-plane suites read).
fn create_body(row: &Row, keys: &[String]) -> Value {
    let mut body = json!({
        "DomainName": row.domain,
        "EngineVersion": "OpenSearch_2.11",
        "ClusterConfig": { "InstanceType": "t3.small.search", "InstanceCount": 1 },
        "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
    });
    if let Some(options) = encryption_of(row, keys) {
        body["EncryptionAtRestOptions"] = options;
    }
    body
}

/// RULE: a domain encrypted at rest publishes an address this emulator answers it at, that
/// address takes and serves documents, and the grant its storage holds on its key is readable
/// beside it.
#[tokio::test]
async fn an_encrypted_domain_publishes_a_reachable_address_and_serves_search_there() {
    let emulator = Emulator::with_kms();
    let keys = vec![
        emulator.created_key(REGION).await,
        emulator.created_key(REGION).await,
    ];

    // Every domain is created before the first wait, so the provisioning spans the clock owes
    // the rows overlap instead of running end to end.
    let mut arns = Vec::new();
    for row in ROWS {
        let created = emulator.create(create_body(row, &keys)).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: expected 200 from CreateDomain, got {} with {:?}",
            row.case, created.status, created.body
        );
        arns.push(
            created.body["DomainStatus"]["ARN"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?}: expected the domain's ARN, got {:?}",
                        row.case, created.body
                    )
                })
                .to_string(),
        );
    }

    let account = ::engine::emulator_account_id();
    let mut published = Vec::new();
    for (row, domain_arn) in ROWS.iter().zip(&arns) {
        let case = row.case;
        settled_domain(&emulator, row.domain).await;
        let address = published_endpoint(&emulator, row.domain, case).await;

        // The FORM: the address this emulator answers THIS domain at — one a client opens a
        // connection to, and never a name a resolver on the client's machine answers with no
        // port this process bound.
        assert!(
            addresses_the_domains_plane(&emulator, &address, row.domain),
            "case {case:?}: expected the address this emulator answers the domain at, got \
             {address:?}"
        );
        assert!(
            !::service_common::data_plane_addressing::addresses_an_aws_endpoint(
                split_address(&address).0
            ),
            "case {case:?}: a zone Amazon Web Services serves is never published, got {address:?}"
        );

        // And it is USED: every request below is built from that value alone.
        let banner = at_address(&emulator, &address, DEFAULT_ACCESS_KEY_ID, "GET", "/", None).await;
        assert_eq!(
            (banner.status, banner.body["cluster_name"].as_str()),
            (200, Some(format!("{account}:{}", row.domain).as_str())),
            "case {case:?}: expected the published address to answer this domain's own cluster, \
             got {} with {:?}",
            banner.status,
            banner.body
        );

        let index = "encrypted";
        let written = at_address(
            &emulator,
            &address,
            DEFAULT_ACCESS_KEY_ID,
            "PUT",
            &format!("/{index}/_doc/1?refresh=true"),
            Some(json!({ "domain": row.domain })),
        )
        .await;
        assert!(
            matches!(written.status, 200 | 201),
            "case {case:?}: expected the write at {address:?} to be taken, got {} with {:?}",
            written.status,
            written.body
        );
        let searched = at_address(
            &emulator,
            &address,
            DEFAULT_ACCESS_KEY_ID,
            "POST",
            &format!("/{index}/_search"),
            Some(json!({ "query": { "match_all": {} } })),
        )
        .await;
        assert_eq!(
            (
                searched.body["hits"]["total"]["value"].as_i64(),
                searched.body["hits"]["hits"][0]["_source"]["domain"].as_str(),
            ),
            (Some(1), Some(row.domain)),
            "case {case:?}: expected the search at {address:?} to select the document written \
             there, got {} with {:?}",
            searched.status,
            searched.body
        );

        // The other half of the story: which key this domain's storage depends on is readable
        // through KMS's own listing, for a cluster that just took a document.
        for (slot, key) in keys.iter().enumerate() {
            let held = for_domain(&grants_on(&emulator, key, case).await, domain_arn);
            let expected = row.grant == Grant::OnTheNamedKey && row.key == Some(slot);
            assert_eq!(
                held.len(),
                usize::from(expected),
                "case {case:?}: expected {} grant for {domain_arn} on {key}, got {held:?}",
                if expected { "exactly one" } else { "no" }
            );
        }

        published.push((row.domain, address));
    }

    // No two domains publish one address: the address names the domain it reaches, whatever
    // each domain's data is encrypted under.
    for (first_index, (first_domain, first)) in published.iter().enumerate() {
        for (second_domain, second) in published.iter().skip(first_index + 1) {
            assert_ne!(
                first, second,
                "case \"{first_domain:?} and {second_domain:?}\": expected each domain to publish \
                 its own address, got {first:?}"
            );
        }
    }
}
