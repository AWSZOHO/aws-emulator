// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the TLS security policies a REST API may be CONFIGURED with:
//! `CreateRestApi`'s `securityPolicy` member and `UpdateRestApi`'s `/securityPolicy` patch.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The emulator, the request builder, the page helper and
//! the PATCH wrappers are this crate's existing harness, reused from `rest_api_lifecycle`
//! and `patch_updates`.
//!
//! The RULE under test: the modelled `SecurityPolicy` catalog
//! (`smithy_query(query="shape", shape="SecurityPolicy")`) is shared by the two resources
//! whose TLS configuration a caller writes — a `RestApi` and a custom `DomainName` — and a
//! REST API is configured only with the policies its own surface offers: the
//! `SecurityPolicy_…` family (the ones `endpointAccessMode` documents as "security policies
//! that start with `SecurityPolicy_`") and the legacy policy every API carries until one
//! asks for another. A request asking an API for any other modelled policy — the legacy
//! MINIMUM TLS VERSION of a custom domain name — is refused 400 `BadRequestException`
//! naming the policy it asked for, and nothing is stored: the create makes no API, and the
//! patch leaves the stored policy as it was. (A value OUTSIDE the catalog earns the other
//! refusal, which the sibling `invalid_security_policy` suite states.)
//!
//! The rows are the modelled catalog itself rather than a list this suite invented, so every
//! declared policy is driven — the one the recorded case named and the ones it did not — and
//! the request that names NO policy is a row too: such an API carries the service's default.

use serde_json::json;
use service_com_amazonaws_apigateway_backplanecontrolservice::ops::types::SECURITY_POLICY_VALUES;
use service_com_amazonaws_apigateway_backplanecontrolservice::state::{
    rest_api_supports_security_policy, unsupported_security_policy, DEFAULT_SECURITY_POLICY,
};

use crate::patch_updates::{patch, replace};
use crate::rest_api_lifecycle::{assert_failure, page_items, string_member, Gateway};

/// The code every refusal below carries.
const BAD_REQUEST: &str = "BadRequestException";

/// Whether the account holds an API named `name`.
async fn an_api_is_named(gateway: &Gateway, name: &str, case: &str) -> bool {
    let listed = gateway.call("GET", "/restapis?limit=500", None).await;
    assert_eq!(
        listed.status, 200,
        "case {case}: expected 200 from GetRestApis, got {} with {:?}",
        listed.status, listed.body
    );
    page_items(&listed.body, case)
        .iter()
        .any(|item| item["name"].as_str() == Some(name))
}

/// The `securityPolicy` `GetRestApi` reports for `api` now.
async fn stored_policy(gateway: &Gateway, api: &str, case: &str) -> String {
    let read = gateway.call("GET", &format!("/restapis/{api}"), None).await;
    assert_eq!(
        read.status, 200,
        "case {case}: expected 200 from GetRestApi, got {} with {:?}",
        read.status, read.body
    );
    string_member(&read.body, "securityPolicy", case)
}

#[tokio::test]
async fn a_create_takes_only_the_security_policies_the_rest_surface_offers() {
    let gateway = Gateway::new();

    // The request that sets no policy at all: the API is created and carries the service's
    // own default, which is the boundary the rule's accepting side starts at.
    let name = "policy-defaulted";
    let created = gateway
        .call("POST", "/restapis", Some(json!({ "name": name })))
        .await;
    assert_eq!(
        created.status, 201,
        "case a create that sets no securityPolicy: expected 201, got {} with {:?}",
        created.status, created.body
    );
    let id = string_member(&created.body, "id", "a create that sets no securityPolicy");
    assert_eq!(
        stored_policy(&gateway, &id, "a create that sets no securityPolicy").await,
        DEFAULT_SECURITY_POLICY,
        "case a create that sets no securityPolicy: expected the service's default policy"
    );

    for (index, policy) in SECURITY_POLICY_VALUES.iter().enumerate() {
        let name = format!("policy-{index}");
        let case = format!("CreateRestApi securityPolicy {policy}");
        let answer = gateway
            .call(
                "POST",
                "/restapis",
                Some(json!({ "name": name, "securityPolicy": policy })),
            )
            .await;

        if rest_api_supports_security_policy(policy) {
            assert_eq!(
                answer.status, 201,
                "case {case}: expected 201, got {} with {:?}",
                answer.status, answer.body
            );
            let id = string_member(&answer.body, "id", &case);
            let stored = stored_policy(&gateway, &id, &case).await;
            assert_eq!(
                stored, *policy,
                "case {case}: expected the API to carry the policy it was created with, got \
                 {stored:?}"
            );
            continue;
        }

        assert_failure(&answer, 400, BAD_REQUEST, &case);
        let expected = unsupported_security_policy(policy);
        assert_eq!(
            answer.body["message"].as_str(),
            Some(expected.as_str()),
            "case {case}: expected the message {expected:?}, got {:?}",
            answer.body["message"]
        );
        assert!(
            !an_api_is_named(&gateway, &name, &case).await,
            "case {case}: a refused create must leave no API named {name:?}"
        );
    }
}

#[tokio::test]
async fn a_patch_cannot_move_a_rest_api_onto_a_policy_the_surface_does_not_offer() {
    let gateway = Gateway::new();
    let created = gateway
        .call("POST", "/restapis", Some(json!({ "name": "patched-policy" })))
        .await;
    assert_eq!(
        created.status, 201,
        "case CreateRestApi: expected 201, got {} with {:?}",
        created.status, created.body
    );
    let id = string_member(&created.body, "id", "CreateRestApi");
    let uri = format!("/restapis/{id}");
    // What the record carries as each row starts: the policy the LAST accepted row set, so a
    // refused row is checked against a policy a patch really stored rather than the default.
    let mut carried = DEFAULT_SECURITY_POLICY.to_string();

    for policy in SECURITY_POLICY_VALUES {
        let case = format!("UpdateRestApi replace /securityPolicy {policy}");
        let answer = patch(&gateway, &uri, vec![replace("/securityPolicy", policy)]).await;

        if rest_api_supports_security_policy(policy) {
            assert_eq!(
                answer.status, 200,
                "case {case}: expected the modelled 200, got {} with {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.body["securityPolicy"].as_str(),
                Some(*policy),
                "case {case}: the update must report the policy it set, got {:?}",
                answer.body["securityPolicy"]
            );
            carried = (*policy).to_string();
        } else {
            assert_failure(&answer, 400, BAD_REQUEST, &case);
            let expected = unsupported_security_policy(policy);
            assert_eq!(
                answer.body["message"].as_str(),
                Some(expected.as_str()),
                "case {case}: expected the message {expected:?}, got {:?}",
                answer.body["message"]
            );
        }

        let stored = stored_policy(&gateway, &id, &case).await;
        assert_eq!(
            stored, carried,
            "case {case}: expected the stored policy {carried:?}, got {stored:?}"
        );
    }
}
