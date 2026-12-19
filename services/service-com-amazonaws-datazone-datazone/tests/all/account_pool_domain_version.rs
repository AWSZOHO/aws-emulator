// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the DOMAIN-VERSION gate on the account-pool API family.
//!
//! The rule under test: an API family that exists only in the newer domain version is not a
//! capability of a domain created at any other version, so every call in the family — the
//! create, the reads, the update and the delete alike — is refused on such a domain with
//! HTTP 400 `ValidationException` and the fixed message for that error class, before the
//! request's own members are examined and without writing anything. `DomainVersion` has
//! exactly two members, V1 and V2 (SOURCE:
//! `smithy_query(query="shape", shape="DomainVersion")`), and account pools are the family
//! V2 adds, so the same request that is served on a V2 domain is refused on a V1 one.
//!
//! Every case drives the service the way a client does — a real `restJson1` request through
//! the router, with only the response body as evidence — and the table spans what the rule
//! generalises over: the version member the create names (V2, V1, and a create that names
//! none at all, which gets the older one), every operation of the family, both members of
//! the `AccountSource` union, and a body that is itself outside a modelled constraint.

use crate::harness::Emulator;
use serde_json::{json, Value};
use service_com_amazonaws_datazone_datazone::state::{
    API_NOT_SUPPORTED_FOR_DOMAIN_VERSION_MESSAGE, DOMAIN_VERSION_V2,
};
use std::sync::Arc;

/// A well-formed `AccountPoolId` naming no pool: what the family's single-resource calls
/// address on a domain that serves none, so the refusal under test cannot be a miss.
/// `AccountPoolId` is `^[a-zA-Z0-9_-]{1,36}$` (SOURCE:
/// `smithy_query(query="shape", shape="AccountPoolId")`).
const SOME_POOL_ID: &str = "0abcdefghij123";

/// A `CreateAccountPool` body whose `accountSource` is a static list of accounts.
fn static_source_body(name: &str) -> Value {
    json!({
        "name": name,
        "resolutionStrategy": "MANUAL",
        "accountSource": {
            "accounts": [
                { "awsAccountId": "111122223333", "supportedRegions": ["us-east-1"] }
            ]
        },
    })
}

/// A `CreateAccountPool` body whose `accountSource` is a custom Lambda handler — the other
/// member of the union, so the gate is shown not to follow the body's shape.
fn handler_source_body(name: &str) -> Value {
    json!({
        "name": name,
        "resolutionStrategy": "MANUAL",
        "accountSource": {
            "customAccountPoolHandler": {
                "lambdaFunctionArn":
                    "arn:aws:lambda:us-west-2:111122223333:function:resolve-accounts",
                "lambdaExecutionRoleArn":
                    "arn:aws:iam::111122223333:role/service-role/AccountPoolHandler",
            }
        },
    })
}

/// One call of the account-pool family, as a client issues it against a domain.
struct FamilyCall {
    operation: &'static str,
    method: &'static str,
    /// The path under `/v2/domains/{domain}/`.
    path: String,
    body: Option<Value>,
}

/// Every operation of the family this emulator serves, each addressing `pool`.
///
/// SOURCE for each method and path:
/// `smithy_query(query="operation", operation="CreateAccountPool,ListAccountPools,GetAccountPool,UpdateAccountPool,DeleteAccountPool")`.
/// `ListAccountsInAccountPool` belongs to the family too and is still a scaffold (HTTP 501),
/// so it is not driven here.
fn family_calls(pool: &str) -> Vec<FamilyCall> {
    vec![
        FamilyCall {
            operation: "CreateAccountPool",
            method: "POST",
            path: "account-pools".to_string(),
            body: Some(static_source_body("version gate pool")),
        },
        FamilyCall {
            operation: "CreateAccountPool with a custom handler source",
            method: "POST",
            path: "account-pools".to_string(),
            body: Some(handler_source_body("handler pool")),
        },
        FamilyCall {
            operation: "CreateAccountPool outside a modelled constraint",
            method: "POST",
            path: "account-pools".to_string(),
            // `AccountInfoList` is 1..25 (SOURCE:
            // `smithy_query(query="shape", shape="AccountInfoList")`), so an empty list is
            // outside it: the family gate still decides the answer, because the version
            // refusal comes before the body's own members are examined.
            body: Some(json!({
                "name": "empty source pool",
                "resolutionStrategy": "MANUAL",
                "accountSource": { "accounts": [] },
            })),
        },
        FamilyCall {
            operation: "ListAccountPools",
            method: "GET",
            path: "account-pools".to_string(),
            body: None,
        },
        FamilyCall {
            operation: "GetAccountPool",
            method: "GET",
            path: format!("account-pools/{pool}"),
            body: None,
        },
        FamilyCall {
            operation: "UpdateAccountPool",
            method: "PATCH",
            path: format!("account-pools/{pool}"),
            body: Some(json!({ "description": "a pool the domain cannot host" })),
        },
        FamilyCall {
            operation: "DeleteAccountPool",
            method: "DELETE",
            path: format!("account-pools/{pool}"),
            body: None,
        },
    ]
}

/// Put the stored domain `domain` at `version`, as though it had been created there.
///
/// A FIXTURE seam, needed by exactly one assertion: that a refused create wrote NOTHING. A
/// domain's version is fixed at its create and no operation moves it, and every read of the
/// family is refused on the older version, so no sequence of wire calls can look at the pools
/// of a domain the refusal applies to. Nothing is asserted from the store — the listing that
/// follows is still an HTTP answer.
fn park_domain_version(engine: &Arc<engine::InMemoryEngine>, domain: &str, version: &str) {
    let state = service_com_amazonaws_datazone_datazone::state::service_state(&**engine)
        .expect("the DataZone store is reachable");
    let mut store = state.lock();
    let stored = store
        .domains
        .get_mut(domain)
        .expect("the fixture's domain is stored");
    stored.domain_version = version.to_string();
}

/// Assert `answer` is the modelled refusal for an API the addressed domain's version does not
/// serve: HTTP 400, `ValidationException`, and the fixed message for that error class.
fn assert_version_refusal(case: &str, answer: &crate::harness::Answer) {
    assert_eq!(
        (answer.status, answer.error_code.as_str()),
        (400, "ValidationException"),
        "case {case:?}: expected the modelled version refusal, got {} {:?}",
        answer.status,
        answer.body
    );
    assert_eq!(
        answer.s("message"),
        API_NOT_SUPPORTED_FOR_DOMAIN_VERSION_MESSAGE,
        "case {case:?}: expected the fixed message for this error class, got {:?}",
        answer.body
    );
}

#[tokio::test]
async fn every_account_pool_call_is_refused_on_a_domain_version_that_does_not_serve_them() {
    let (dz, engine) = Emulator::with_engine();

    // The two ways a client ends up on the older version: naming it, and naming no version
    // at all.
    let rows: [(&str, Value); 2] = [
        (
            "domainVersion V1",
            json!({ "name": "pool-gate-v1", "domainVersion": "V1" }),
        ),
        (
            "no domainVersion member",
            json!({ "name": "pool-gate-default" }),
        ),
    ];

    for (label, body) in rows {
        let created = dz.create_domain(body).await;
        assert_eq!(
            created.status, 201,
            "case {label:?}: creating the domain: expected 201, got {} {:?}",
            created.status, created.body
        );
        let domain = created.s("id");
        dz.await_domain_status(&domain, "AVAILABLE").await;

        for call in family_calls(SOME_POOL_ID) {
            let answer = dz
                .call(
                    call.method,
                    &format!("/v2/domains/{domain}/{}", call.path),
                    call.body.clone(),
                )
                .await;
            let case = format!("{label}: {}", call.operation);
            assert_version_refusal(&case, &answer);
            // The message is fixed text for the error class: nothing the request carried is
            // interpolated into it.
            let message = answer.s("message");
            assert!(
                !message.contains(&domain) && !message.contains("pool"),
                "case {case:?}: the refusal must interpolate nothing from the request, got {message:?}"
            );
        }

        // Nothing was created: once the stored domain is parked at the version that serves
        // the family, its listing answers with no pools at all.
        park_domain_version(&engine, &domain, DOMAIN_VERSION_V2);
        let listed = dz
            .call("GET", &format!("/v2/domains/{domain}/account-pools"), None)
            .await;
        assert_eq!(
            listed.status, 200,
            "case {label:?}: expected 200 from ListAccountPools once the domain serves the family, got {} {:?}",
            listed.status, listed.body
        );
        assert_eq!(
            listed.body["items"].as_array().map(Vec::len),
            Some(0),
            "case {label:?}: a refused create must store nothing, got {:?}",
            listed.body
        );
    }
}

#[tokio::test]
async fn the_same_calls_are_served_on_a_domain_whose_version_offers_the_family() {
    let dz = Emulator::new();
    let domain = dz.available_v2_domain("pool-gate-v2").await;
    let pools_uri = format!("/v2/domains/{domain}/account-pools");

    // The control for the refusals above: the identical bodies, on a domain at the version
    // that serves the family, are answered by the operations themselves.
    for body in [
        static_source_body("served pool"),
        handler_source_body("served handler pool"),
    ] {
        let created = dz.call("POST", &pools_uri, Some(body.clone())).await;
        assert_eq!(
            created.status, 201,
            "creating {:?}: expected 201, got {} {:?}",
            body["name"], created.status, created.body
        );
        let pool = created.s("id");

        let got = dz.call("GET", &format!("{pools_uri}/{pool}"), None).await;
        assert_eq!(
            (got.status, got.s("id").as_str()),
            (200, pool.as_str()),
            "GetAccountPool on {pool:?}: expected the stored pool, got {} {:?}",
            got.status,
            got.body
        );
        assert_eq!(
            got.body.get("accountSource"),
            body.get("accountSource"),
            "GetAccountPool on {pool:?} must report the stored accountSource, got {:?}",
            got.body.get("accountSource")
        );

        let listed = dz.call("GET", &pools_uri, None).await;
        assert_eq!(
            listed.status, 200,
            "ListAccountPools: expected 200, got {} {:?}",
            listed.status, listed.body
        );
        assert!(
            listed.body["items"]
                .as_array()
                .is_some_and(|items| items
                    .iter()
                    .any(|item| item.get("id").and_then(Value::as_str) == Some(pool.as_str()))),
            "ListAccountPools must report pool {pool:?}, got {:?}",
            listed.body
        );

        let updated = dz
            .call(
                "PATCH",
                &format!("{pools_uri}/{pool}"),
                Some(json!({ "description": "served on this domain version" })),
            )
            .await;
        assert_eq!(
            (updated.status, updated.s("description").as_str()),
            (200, "served on this domain version"),
            "UpdateAccountPool on {pool:?}: expected the updated pool, got {} {:?}",
            updated.status,
            updated.body
        );

        let deleted = dz
            .call("DELETE", &format!("{pools_uri}/{pool}"), None)
            .await;
        assert_eq!(
            deleted.status, 204,
            "DeleteAccountPool on {pool:?}: expected the modelled success status, got {} {:?}",
            deleted.status, deleted.body
        );
    }

    // And the control for the refusals' fixture: the version the domain was created at is
    // what it reports, so the gate reads the same value a client does.
    let read_domain = dz.call("GET", &format!("/v2/domains/{domain}"), None).await;
    assert_eq!(
        (read_domain.status, read_domain.s("domainVersion").as_str()),
        (200, DOMAIN_VERSION_V2),
        "GetDomain must report the version the domain was created at, got {} {:?}",
        read_domain.status,
        read_domain.body
    );
}
