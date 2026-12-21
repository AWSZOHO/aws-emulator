// SPDX-License-Identifier: CC0-1.0

//! Which service names one namespace may hold at once.
//!
//! RULE: two services of one namespace cannot share a name, and what counts as sharing one
//! depends on what the namespace names its services IN. A DNS namespace IS a hosted zone and
//! a service of it is a DNS name in that zone, and a DNS name is case-insensitive — Route 53
//! folds the letters a name is written with to one case — so a service name that differs from
//! a stored one only in case is the SAME name there and the create is refused
//! `ServiceAlreadyExists`, pointing at the service that already answers to it. An API-only
//! (HTTP) namespace publishes no DNS name at all: its services are reached only through
//! `DiscoverInstances`, by the name as it was written, so the same pair is two services
//! there.
//!
//! The two refusals are worded apart, because they report different conflicts: the name as it
//! was written is taken, or it is taken only once the letter case is set aside.
//!
//! The rows differ along what the rule generalises over: the namespace type (private DNS,
//! public DNS, API-only), which letters the second name changes the case of (the first, the
//! last, all of them), and names that merely resemble the stored one rather than colliding
//! with it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::cloud_map_core::{call, emulator, ok, HELD_VPCS};

/// The service name every row below creates first.
const STORED: &str = "Billing";

/// What a create of a colliding name must be answered with.
const SERVICE_ALREADY_EXISTS: &str = "ServiceAlreadyExists";

/// The sentence a name that is taken AS WRITTEN earns.
const SAME_NAME_MESSAGE: &str = "Service already exists.";

/// The sentence a name that is taken only once the letter case is set aside earns.
const CASE_COLLISION_MESSAGE: &str = "Service with the same case-insensitive name already exists.";

/// One row: the second name a create asks for, and the sentence it earns in a DNS namespace —
/// `None` when a DNS namespace accepts it.
struct Row {
    case: &'static str,
    name: &'static str,
    refused_with: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        case: "the stored name as it was written",
        name: STORED,
        refused_with: Some(SAME_NAME_MESSAGE),
    },
    Row {
        case: "the stored name with its first letter in the other case",
        name: "billing",
        refused_with: Some(CASE_COLLISION_MESSAGE),
    },
    Row {
        case: "the stored name in upper case throughout",
        name: "BILLING",
        refused_with: Some(CASE_COLLISION_MESSAGE),
    },
    Row {
        case: "the stored name with one letter in the middle recased",
        name: "BiLling",
        refused_with: Some(CASE_COLLISION_MESSAGE),
    },
    Row {
        case: "a name that merely starts with the stored one",
        name: "Billings",
        refused_with: None,
    },
    Row {
        case: "a name that merely ends with the stored one",
        name: "prebilling",
        refused_with: None,
    },
    Row {
        case: "a name the stored one shares no letters with",
        name: "shipping",
        refused_with: None,
    },
];

/// Create the namespace of `operation` and answer its id, as its own operation reports it.
async fn namespace(router: &MultiServiceRouter, operation: &str, body: Value) -> String {
    let created = ok(router, operation, body).await;
    let operation_id = created["OperationId"]
        .as_str()
        .unwrap_or_else(|| panic!("{operation} returns an OperationId, got {created}"))
        .to_string();
    let filed = ok(router, "GetOperation", json!({ "OperationId": operation_id })).await;
    filed["Operation"]["Targets"]["NAMESPACE"]
        .as_str()
        .unwrap_or_else(|| panic!("the CREATE_NAMESPACE operation targets a namespace: {filed}"))
        .to_string()
}

/// A service of `namespace_id` named `name`, as `CreateService` answers it.
async fn create_service(
    router: &MultiServiceRouter,
    namespace_id: &str,
    name: &str,
    dns: bool,
) -> (u16, Value) {
    let mut body = json!({ "Name": name, "NamespaceId": namespace_id });
    if dns {
        body["DnsConfig"] = json!({ "DnsRecords": [{ "Type": "A", "TTL": 60 }] });
    }
    call(router, "CreateService", body).await
}

#[tokio::test]
async fn a_dns_namespace_holds_one_service_per_case_insensitive_name() {
    // (the namespace kind, its create, the body that creates it)
    let namespaces: [(&str, &str, Value); 2] = [
        (
            "a private DNS namespace",
            "CreatePrivateDnsNamespace",
            json!({ "Name": "case-private.example.com", "Vpc": HELD_VPCS[0] }),
        ),
        (
            "a public DNS namespace",
            "CreatePublicDnsNamespace",
            json!({ "Name": "case-public.example.com" }),
        ),
    ];

    for (kind, operation, body) in namespaces {
        let router = emulator();
        let namespace_id = namespace(&router, operation, body).await;
        let stored = ok(
            &router,
            "CreateService",
            json!({
                "Name": STORED,
                "NamespaceId": namespace_id.clone(),
                "DnsConfig": { "DnsRecords": [{ "Type": "A", "TTL": 60 }] },
            }),
        )
        .await;
        let stored_id = stored["Service"]["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("{kind}: expected the stored service's Id, got {stored}"))
            .to_string();
        let stored_arn = stored["Service"]["Arn"]
            .as_str()
            .unwrap_or_else(|| panic!("{kind}: expected the stored service's Arn, got {stored}"))
            .to_string();

        for row in ROWS {
            let case = format!("{kind}: {}", row.case);
            let (status, json) = create_service(&router, &namespace_id, row.name, true).await;
            let Some(message) = row.refused_with else {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected {} to be created, got {status} with {json}",
                    row.name
                );
                assert_eq!(
                    json["Service"]["Name"].as_str(),
                    Some(row.name),
                    "case {case:?}: expected the service to keep the name it was created \
                     with, got {json}"
                );
                continue;
            };
            assert_eq!(
                (status, json["__type"].as_str(), json["Message"].as_str()),
                (400, Some(SERVICE_ALREADY_EXISTS), Some(message)),
                "case {case:?}: expected the name to be taken, got {status} with {json}"
            );
            // The refusal points at the service that already answers to the name, through
            // the two members the error shape declares for exactly that.
            assert_eq!(
                (
                    json["ServiceId"].as_str(),
                    json["ServiceArn"].as_str()
                ),
                (Some(stored_id.as_str()), Some(stored_arn.as_str())),
                "case {case:?}: expected the refusal to name the stored service, got {json}"
            );
        }
    }
}

#[tokio::test]
async fn an_api_only_namespace_holds_one_service_per_name_as_written() {
    let router = emulator();
    let namespace_id = namespace(
        &router,
        "CreateHttpNamespace",
        json!({ "Name": "case-http-namespace" }),
    )
    .await;
    ok(
        &router,
        "CreateService",
        json!({ "Name": STORED, "NamespaceId": namespace_id.clone() }),
    )
    .await;

    for row in ROWS {
        let case = format!("an API-only namespace: {}", row.case);
        let (status, json) = create_service(&router, &namespace_id, row.name, false).await;
        // Only the name as it was WRITTEN is taken here: a name differing in case publishes
        // no DNS name to collide in, so it is a service of its own.
        if row.name == STORED {
            assert_eq!(
                (status, json["__type"].as_str(), json["Message"].as_str()),
                (400, Some(SERVICE_ALREADY_EXISTS), Some(SAME_NAME_MESSAGE)),
                "case {case:?}: expected the name as written to be taken, got {status} with \
                 {json}"
            );
            continue;
        }
        assert_eq!(
            status, 200,
            "case {case:?}: expected {} to be created, got {status} with {json}",
            row.name
        );
        assert_eq!(
            json["Service"]["Name"].as_str(),
            Some(row.name),
            "case {case:?}: expected the service to keep the name it was created with, got \
             {json}"
        );
    }
}
