// SPDX-License-Identifier: CC0-1.0

//! What CLIENT-BROKER ENCRYPTION a created cluster runs with when the create did not
//! name it.
//!
//! RULE under test: `EncryptionInTransit$ClientBroker` has TWO defaults, and which
//! one a cluster materialises is decided by whether the create SUPPLIED the
//! `EncryptionInTransit` structure at all:
//!
//! * a create that configured nothing in transit — no `EncryptionInfo` member, or
//!   one carrying only `EncryptionAtRest` — brings the cluster up on `TLS`, so it
//!   accepts no plaintext client connection and publishes only the TLS bootstrap
//!   string;
//! * a create that supplied `EncryptionInTransit` without naming `ClientBroker`
//!   asks for that member's OWN documented default, `TLS_PLAINTEXT`.
//!
//! `EncryptionInTransit$InCluster` documents `true` either way, and a create that
//! names `ClientBroker` gets exactly what it named.
//!
//! The rows differ along what the rule generalises over: which part of the
//! encryption configuration the create supplies (nothing, at-rest only, an empty
//! in-transit structure, each value of the member's own enum), and both creates (the
//! V1 one and the V2 one's provisioned body) — read back through both readers, which
//! report one record.
//!
//! The router, the `Reply` wrapper and the percent-encoder come from
//! [`crate::kafka_harness`].

use serde_json::{json, Value};
use service_com_amazonaws_kafka_kafka::state::{
    DEFAULT_CLIENT_BROKER, UNCONFIGURED_CLIENT_BROKER,
};

use crate::kafka_harness::{poll_until_active, Emulator, ACCOUNT, REGION};

/// One row: the `EncryptionInfo` the create carries (absent where the row supplies
/// none) and the `ClientBroker` the cluster must then run with.
struct Row {
    case: &'static str,
    encryption: Option<Value>,
    expected: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "no encryptionInfo at all",
            encryption: None,
            expected: UNCONFIGURED_CLIENT_BROKER,
        },
        Row {
            case: "an encryptionInfo carrying only the data-volume key",
            encryption: Some(json!({
                "encryptionAtRest": {
                    "dataVolumeKMSKeyId": format!(
                        "arn:aws:kms:{REGION}:{ACCOUNT}:key/11112222-3333-4444-5555-666677778888"
                    )
                }
            })),
            expected: UNCONFIGURED_CLIENT_BROKER,
        },
        Row {
            case: "an encryptionInTransit supplied with no member of its own",
            encryption: Some(json!({ "encryptionInTransit": {} })),
            expected: DEFAULT_CLIENT_BROKER,
        },
        Row {
            case: "an encryptionInTransit naming only inCluster",
            encryption: Some(json!({ "encryptionInTransit": { "inCluster": true } })),
            expected: DEFAULT_CLIENT_BROKER,
        },
        Row {
            case: "clientBroker named TLS",
            encryption: Some(json!({ "encryptionInTransit": { "clientBroker": "TLS" } })),
            expected: "TLS",
        },
        Row {
            case: "clientBroker named TLS_PLAINTEXT",
            encryption: Some(json!({ "encryptionInTransit": { "clientBroker": "TLS_PLAINTEXT" } })),
            expected: "TLS_PLAINTEXT",
        },
        Row {
            case: "clientBroker named PLAINTEXT",
            encryption: Some(json!({ "encryptionInTransit": { "clientBroker": "PLAINTEXT" } })),
            expected: "PLAINTEXT",
        },
    ]
}

/// The V1 create's body for `row`, under `name`.
fn v1_body(name: &str, encryption: Option<&Value>) -> Value {
    let mut body = json!({
        "clusterName": name,
        "kafkaVersion": "3.9.x",
        "numberOfBrokerNodes": 3,
        "brokerNodeGroupInfo": {
            "instanceType": "kafka.m5.large",
            "clientSubnets": ["subnet-a", "subnet-b", "subnet-c"],
        },
    });
    if let Some(encryption) = encryption {
        body["encryptionInfo"] = encryption.clone();
    }
    body
}

/// The V2 create's body for the same row: the same provisioned configuration, one
/// level down.
fn v2_body(name: &str, encryption: Option<&Value>) -> Value {
    let mut provisioned = v1_body(name, encryption);
    let object = provisioned
        .as_object_mut()
        .expect("the provisioned block is a JSON object");
    let _ = object.remove("clusterName");
    json!({ "clusterName": name, "provisioned": provisioned })
}

/// RULE: the in-transit encryption a cluster materialises follows whether the create
/// configured any, and both readers report the same record.
#[tokio::test]
async fn an_unconfigured_transit_encryption_materialises_tls() {
    let emulator = Emulator::new();
    let rows = rows();

    // Created first, together: the move out of `CREATING` is one the CLOCK owes
    // each cluster, so the rows serve their spans alongside each other rather than
    // one after another.
    let mut built: Vec<(String, String, &Row)> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        for (operation, uri, body) in [
            (
                "CreateCluster",
                "/v1/clusters",
                v1_body(&format!("transit-v1-{index}"), row.encryption.as_ref()),
            ),
            (
                "CreateClusterV2",
                "/api/v2/clusters",
                v2_body(&format!("transit-v2-{index}"), row.encryption.as_ref()),
            ),
        ] {
            let case = format!("{operation}/{}", row.case);
            let created = emulator.call("POST", uri, Some(body)).await;
            assert_eq!(
                created.status, 200,
                "case {case}: expected the create to answer 200, got {} {}",
                created.status, created.body
            );
            let cluster_arn = created
                .at("/clusterArn")
                .as_str()
                .unwrap_or_else(|| panic!("case {case}: the create returned no clusterArn"))
                .to_string();
            built.push((case, cluster_arn, row));
        }
    }

    for (case, cluster_arn, row) in &built {
        let (case, cluster_arn) = (case.as_str(), cluster_arn.as_str());
        poll_until_active(&emulator, cluster_arn, case).await;

        // Both readers report the one stored record.
        for (reader, reply, pointer) in [
            (
                "DescribeCluster",
                emulator.describe(cluster_arn).await,
                "/clusterInfo/encryptionInfo/encryptionInTransit",
            ),
            (
                "DescribeClusterV2",
                emulator.describe_v2(cluster_arn).await,
                "/clusterInfo/provisioned/encryptionInfo/encryptionInTransit",
            ),
        ] {
            let in_transit = reply.at(pointer).clone();
            assert_eq!(
                in_transit,
                json!({ "clientBroker": row.expected, "inCluster": true }),
                "case {case}: {reader} must report clientBroker {:?} and inCluster true, got {}",
                row.expected,
                reply.body
            );
        }

        // The bootstrap strings follow that setting: a cluster that admits no
        // plaintext client publishes no plaintext address at all.
        let published = emulator.bootstrap_brokers(cluster_arn).await;
        let plaintext = published.at("/bootstrapBrokerString").as_str();
        let tls = published.at("/bootstrapBrokerStringTls").as_str();
        match row.expected {
            "TLS" => {
                assert_eq!(
                    plaintext, None,
                    "case {case}: a TLS-only cluster publishes no plaintext string, got {}",
                    published.body
                );
                assert!(
                    tls.is_some_and(|tls| tls.contains(':')),
                    "case {case}: a TLS cluster publishes host:port TLS pairs, got {}",
                    published.body
                );
            }
            "PLAINTEXT" => assert!(
                plaintext.is_some() && tls.is_none(),
                "case {case}: a plaintext-only cluster publishes the plaintext string alone, got \
                 {}",
                published.body
            ),
            _ => assert!(
                plaintext.is_some() && tls.is_some(),
                "case {case}: a cluster admitting both transports publishes both strings, got {}",
                published.body
            ),
        }
    }
}
