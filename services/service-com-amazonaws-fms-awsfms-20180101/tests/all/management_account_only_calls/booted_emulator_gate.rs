// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what the management-account-only gate answers on a BOOTED
//! emulator: every control plane mounted, no request sent and no store seeded.
//!
//! RULE: the organization an account belongs to is part of the environment the control
//! planes present, not something that account's own write has to establish — an account
//! created inside an organization is a member of it without ever having called AWS
//! Organizations — so the single account this emulator serves is a member of an
//! organization ANOTHER account manages, and every Firewall Manager call the model
//! reserves to the organization's management account is refused for it with the modelled
//! `InvalidOperationException` naming the calling account and that management account.
//! The management account named is the one AWS Organizations itself reports as
//! `Organization$MasterAccountId` (`DescribeOrganization`, "This operation can be called
//! from any account in the organization"), read here over the wire, so the two control
//! planes can never contradict each other.
//!
//! What is NOT in that class is asserted beside it: a read a caller makes about its OWN
//! account is not an action only the management account can perform, so `GetAdminScope`
//! for the calling account is answered from this service's own lookup — its modelled
//! `ResourceNotFoundException` while the organization holds no administration — and
//! `GetAdminAccount` likewise.
//!
//! Asserted as a TABLE over what the rule generalises over: the OPERATION (the
//! enumeration, the write, and the read of another account's scope), the payload forms
//! each admits (no members, a page bound, a scope, and account ids spanning
//! `AWSAccountId`'s own `^[0-9]+$` from one digit upwards), the signing REGION (this
//! refusal names accounts, not a Region), each call made twice — a refusal is not a
//! one-shot a repeat turns into a success — and several independent boots.
//!
//! The parent suite [`super`] asserts the same gate over every membership topology a
//! store can be seeded into; this one asserts what the BOOTED emulator itself presents.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::{http, MultiServiceRouter};

use crate::policy_lifecycle::{call_in, error_code, ACCOUNT, REGION};

/// A second Region, so the refusal is shown not to depend on the Region a request is
/// signed for.
const OTHER_SIGNING_REGION: &str = "eu-central-1";

/// How many independent boots each rule is asserted over, so an answer that happened to be
/// right once cannot carry the assertion.
const BOOTS: usize = 2;

/// A booted emulator: one shared engine with BOTH control planes mounted on one router,
/// the way `core/router/src/lib.rs` assembles them, and nothing else — no request has been
/// served and no store has been seeded.
fn booted_emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router
        .register_service(
            service_com_amazonaws_fms_awsfms_20180101::EmulatedService::new(Arc::clone(&engine)),
        )
        .register_service(
            service_com_amazonaws_organizations_awsorganizationsv20161128::EmulatedService::new(
                engine,
            ),
        );
    router
}

/// `Organization$MasterAccountId` as AWS Organizations reports it to this caller, read
/// over the wire: the account the refusals below have to name.
async fn management_account_reported_by_organizations(router: &MultiServiceRouter) -> String {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            "AWSOrganizationsV20161128.DescribeOrganization",
        )
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20260101/us-east-1/organizations/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=deadbeef",
        )
        .body(bytes::Bytes::from("{}"))
        .expect("a valid request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    assert_eq!(
        status, 200,
        "case DescribeOrganization on a booted emulator: the account this emulator serves \
         belongs to an organization, got {status} with {body:?}"
    );
    let management = body["Organization"]["MasterAccountId"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    assert!(
        management.len() == 12 && management.chars().all(|digit| digit.is_ascii_digit()),
        "case DescribeOrganization on a booted emulator: expected a MasterAccountId \
         matching ^\\d{{12}}$, got {body:?}"
    );
    assert_ne!(
        management, ACCOUNT,
        "case DescribeOrganization on a booted emulator: the account this emulator serves \
         is a member of an organization it does not manage, got {body:?}"
    );
    management
}

/// The refusal the live service words for a caller performing an action only the
/// organization's management account can perform. The fixed text is the requirement; the
/// two accounts in it are state — the account the request is made by, and the
/// organization's management account. Spelled out here rather than imported, so a wrong
/// constant in the implementation cannot make this suite pass.
fn management_account_refusal(caller: &str, management_account: &str) -> String {
    format!(
        "{caller} is not the management account of the Organization but is attempting to \
         perform an action that only the Organization management account can perform. The \
         Organization management account is {management_account}"
    )
}

/// The `Message` an error envelope carries.
fn message(body: &Value) -> String {
    body.get("Message")
        .and_then(Value::as_str)
        .unwrap_or("<no Message>")
        .to_string()
}

/// Every call this service reserves to the organization's management account, with payload
/// forms that differ in shape: no members at all, a page bound, a scope, and the account
/// ids `AWSAccountId` (`^[0-9]+$`, length 1..1024) admits, from one digit up.
fn management_account_only_calls() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "the enumeration with no members",
            "ListAdminAccountsForOrganization",
            json!({}),
        ),
        (
            "the enumeration with a page bound",
            "ListAdminAccountsForOrganization",
            json!({ "MaxResults": 1 }),
        ),
        (
            "the write naming a 12-digit account",
            "PutAdminAccount",
            json!({ "AdminAccount": "123456789012" }),
        ),
        (
            "the write naming a one-digit account, with a scope",
            "PutAdminAccount",
            json!({
                "AdminAccount": "9",
                "AdminScope": {
                    "OrganizationalUnitScope": { "AllOrganizationalUnitsEnabled": true }
                },
            }),
        ),
        (
            "the scope read of a 12-digit account that administers nothing",
            "GetAdminScope",
            json!({ "AdminAccount": "999999999999" }),
        ),
        (
            "the scope read of a one-digit account",
            "GetAdminScope",
            json!({ "AdminAccount": "1" }),
        ),
    ]
}

/// On a booted emulator the account this emulator serves is a member of an organization it
/// does not manage, so every call reserved to that organization's management account is
/// refused with the modelled `InvalidOperationException` naming the caller and the
/// management account AWS Organizations reports — in either Region, twice over.
#[tokio::test]
async fn a_booted_emulator_refuses_every_management_account_only_call() {
    for boot in 1..=BOOTS {
        let router = booted_emulator();
        let management = management_account_reported_by_organizations(&router).await;
        let expected = management_account_refusal(ACCOUNT, &management);

        for region in [REGION, OTHER_SIGNING_REGION] {
            for (name, operation, payload) in management_account_only_calls() {
                for round in 1..=2 {
                    let case = format!("{name} in {region} on boot {boot}, call {round}");
                    let (status, body) = call_in(&router, operation, &payload, region).await;
                    assert_eq!(
                        status, 400,
                        "case {case}: expected 400, got {status} with {body:?}"
                    );
                    assert_eq!(
                        error_code(&body),
                        "InvalidOperationException",
                        "case {case}: expected InvalidOperationException, got {body:?}"
                    );
                    assert_eq!(
                        message(&body),
                        expected,
                        "case {case}: expected the refusal naming the caller and the \
                         organization's management account, got {body:?}"
                    );
                }
            }
        }

        // The management account AWS Organizations reports has not moved under the refused
        // calls, so the two control planes still agree.
        let after = management_account_reported_by_organizations(&router).await;
        assert_eq!(
            after, management,
            "case boot {boot}: a refused call changes no membership, got {after} after \
             {management}"
        );
    }
}

/// The contrast, in the same boot: a read a caller makes about its OWN account is not an
/// action only the management account can perform, so it is answered from this service's
/// own lookup — the modelled `ResourceNotFoundException` while the organization holds no
/// Firewall Manager administration — and so is the read of the administrator account
/// itself.
#[tokio::test]
async fn a_booted_emulator_answers_a_callers_own_reads_from_its_own_lookup() {
    for boot in 1..=BOOTS {
        let router = booted_emulator();
        let management = management_account_reported_by_organizations(&router).await;
        let refusal = management_account_refusal(ACCOUNT, &management);

        let own_reads: Vec<(&str, Value)> = vec![
            ("GetAdminScope", json!({ "AdminAccount": ACCOUNT })),
            ("GetAdminAccount", json!({})),
        ];
        for (operation, payload) in own_reads {
            for round in 1..=2 {
                let case = format!("{operation} on boot {boot}, call {round}");
                let (status, body) = call_in(&router, operation, &payload, REGION).await;
                assert_eq!(
                    status, 400,
                    "case {case}: expected 400, got {status} with {body:?}"
                );
                assert_eq!(
                    error_code(&body),
                    "ResourceNotFoundException",
                    "case {case}: a read about the caller's own account is answered from \
                     this service's own lookup, got {body:?}"
                );
                assert_ne!(
                    message(&body),
                    refusal,
                    "case {case}: this read is not refused as a management-account-only \
                     call, got {body:?}"
                );
            }
        }
    }
}
