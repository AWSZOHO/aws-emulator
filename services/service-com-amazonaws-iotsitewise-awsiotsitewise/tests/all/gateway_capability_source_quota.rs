// SPDX-License-Identifier: CC0-1.0

//! The quota on how many data SOURCES one OPC UA collector capability document
//! lists, driven over HTTP through the same `MultiServiceRouter` the emulator
//! boots with.
//!
//! The rule this suite pins: the OPC UA data source collector capability accepts
//! at most the service quota of sources; a `capabilityConfiguration` listing more
//! is refused with the modelled `LimitExceededException` stating that quota, and
//! the gateway keeps the document it already held — nothing of the oversized one
//! is stored and the capability's sync status does not move. Only the collector
//! capability has sources to count, so a document of any other capability is
//! stored whatever it lists.
//!
//! The suite is a TABLE whose rows differ along what the rule generalises over:
//! the source count (none, one, the published bound, one past it, far past it),
//! the version of the collector capability the namespace names, and a capability
//! of another kind listing as many.
//!
//! The HTTP harness and the capability helpers live in
//! `super::asset_lifecycle` / `super::gateway_capability_configuration`.

use serde_json::{json, Value};

use service_com_amazonaws_iotsitewise_awsiotsitewise::state::MAX_OPC_UA_SOURCES;

use super::asset_lifecycle::{call, error_code, router};
use super::gateway_capability_configuration::{
    capability_read_uri, create_gateway, write_capability,
};

/// The OPC UA collector capability document listing `sources` data sources, in the
/// shape the IoT SiteWise User Guide documents for it: a `sources` array whose
/// entries each name one OPC UA server endpoint.
fn collector_document(sources: usize) -> String {
    let listed: Vec<Value> = (0..sources)
        .map(|at| {
            json!({
                "name": format!("source-{at}"),
                "endpoint": {
                    "certificateTrust": {"type": "TrustAny"},
                    "endpointUri": format!("opc.tcp://server-{at}:49320"),
                    "securityPolicy": "NONE",
                    "messageSecurityMode": "NONE",
                    "identityProvider": {"type": "Anonymous"},
                    "nodeFilterRules": [],
                },
                "measurementDataStreamPrefix": "",
            })
        })
        .collect();
    json!({ "sources": listed }).to_string()
}

/// The sentence a document over the quota is refused with: fixed text and the
/// quota, written out here rather than taken from the service.
fn quota_sentence() -> String {
    format!("Limit has been reached. Maximum allowed limit is : {MAX_OPC_UA_SOURCES}.")
}

#[tokio::test]
async fn an_opc_ua_collector_accepts_at_most_the_source_quota() {
    let router = router();
    let gateway_id = create_gateway(&router, "QuotaGateway").await;
    let namespace = "iotsitewise:opcuacollector:2";

    // Rows differ along the source count, around the published bound.
    // (case, how many sources the document lists, whether it is accepted)
    let rows: [(&str, usize, bool); 5] = [
        ("no source at all", 0, true),
        ("one source", 1, true),
        ("the published bound", MAX_OPC_UA_SOURCES, true),
        ("one past the bound", MAX_OPC_UA_SOURCES + 1, false),
        ("far past the bound", MAX_OPC_UA_SOURCES * 2, false),
    ];
    let mut stored = String::new();
    for (case, sources, accepted) in rows {
        let document = collector_document(sources);
        let (status, body) = write_capability(&router, &gateway_id, namespace, &document).await;
        if accepted {
            assert_eq!(status, 201, "case {case:?}: got {status} {body}");
            assert_eq!(
                body["capabilityNamespace"], namespace,
                "case {case:?}: expected the namespace written, got {body}"
            );
            stored = document;
        } else {
            assert_eq!(status, 410, "case {case:?}: got {status} {body}");
            assert_eq!(
                error_code(&body),
                "LimitExceededException",
                "case {case:?}: expected the modelled quota error, got {body}"
            );
            assert_eq!(
                body["message"],
                Value::String(quota_sentence()),
                "case {case:?}: expected the quota sentence, got {body}"
            );
        }

        // Whatever the verdict, the gateway holds the last document it ACCEPTED,
        // byte for byte: an over-quota write stores nothing.
        let (status, read) = call(
            &router,
            "GET",
            &capability_read_uri(&gateway_id, namespace),
            None,
        )
        .await;
        assert_eq!(status, 200, "case {case:?}: read got {status} {read}");
        assert_eq!(
            read["capabilityConfiguration"],
            Value::String(stored.clone()),
            "case {case:?}: expected the last accepted document, got {read}"
        );
    }
}

#[tokio::test]
async fn the_source_quota_binds_the_collector_capability_only() {
    let router = router();
    let gateway_id = create_gateway(&router, "NamespaceGateway").await;
    let over_quota = collector_document(MAX_OPC_UA_SOURCES + 1);

    // Rows differ along the capability the namespace names. The version is "the
    // version number of the capability. Option include 2 for Classic streams, V2
    // gateways, and 3 for MQTT-enabled, V3 gateways", so both versions of the
    // collector are bound by the same quota; `publisher` is the other capability
    // the model doc names and lists no sources.
    // (case, the namespace, whether the over-quota document is accepted)
    let rows: [(&str, &str, bool); 3] = [
        ("the V2 collector", "iotsitewise:opcuacollector:2", false),
        ("the V3 collector", "iotsitewise:opcuacollector:3", false),
        ("the publisher capability", "iotsitewise:publisher:2", true),
    ];
    for (case, namespace, accepted) in rows {
        let (status, body) = write_capability(&router, &gateway_id, namespace, &over_quota).await;
        if accepted {
            assert_eq!(status, 201, "case {case:?}: got {status} {body}");
        } else {
            assert_eq!(status, 410, "case {case:?}: got {status} {body}");
            assert_eq!(
                error_code(&body),
                "LimitExceededException",
                "case {case:?}: expected the modelled quota error, got {body}"
            );
            assert_eq!(
                body["message"],
                Value::String(quota_sentence()),
                "case {case:?}: expected the quota sentence, got {body}"
            );
        }

        // A refused write configures no namespace at all; an accepted one does.
        let (read_status, read) = call(
            &router,
            "GET",
            &capability_read_uri(&gateway_id, namespace),
            None,
        )
        .await;
        assert_eq!(
            read_status,
            if accepted { 200 } else { 404 },
            "case {case:?}: read got {read_status} {read}"
        );
    }
}
