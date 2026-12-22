// SPDX-License-Identifier: CC0-1.0

//! One organization, two services: the management account Firewall Manager
//! names when it refuses a management-account-only call is the account AWS
//! Organizations reports for the organization.
//!
//! Firewall Manager refuses a call that only the organization's management
//! account can perform — the operations that change or enumerate the
//! organization's Firewall Manager administration:
//! `ListAdminAccountsForOrganization` ("This operation can be called only from
//! the organization's management account") and `PutAdminAccount` ("Only the
//! organization's management account can create an Firewall Manager
//! administrator account") — with a message that NAMES that management
//! account, so a client learns which account to re-issue the call from. The
//! account it names must be the one the organization itself reports, which is to
//! say `Organization$MasterAccountId` from `organizations:DescribeOrganization`:
//! only a cross-service suite can pin that, because each crate's own tests can
//! assert no more than its own half.
//!
//! The rows vary what the rule generalises over: the refusing operation (both of
//! them), the form of its payload, and the Region the request is signed for —
//! none of which changes the account the refusal names.
//!
//! `GetAdminScope`, the read side of what `PutAdminAccount` writes, is in that
//! class only for a read of ANOTHER account's scope made by a caller that is not
//! the management account (the sibling suite
//! `fms_admin_scope_is_the_management_accounts_read`). Here the caller IS the
//! organization's management account, and it is asserted as the contrast: the
//! read is answered from its own lookup of the account it names, so it reports
//! the modelled `ResourceNotFoundException` while the organization holds no
//! administration rather than naming the management account.
//!
//! The two control planes are mounted, called and read through the harness that
//! sibling suite publishes, the way the other suites of this family already do,
//! rather than through a second copy of it here: this target links every service
//! crate of the workspace, so a helper copied per suite is compiled once per copy.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::fms_admin_scope_is_the_management_accounts_read::{
    build_router_with_engine, error_code, error_message, fms, organizations,
    reported_management_account, REGIONS,
};

/// The account AWS Organizations reports as the management account of the
/// organization this account belongs to, with the CALLER as that account.
///
/// The organization is created first, through Organizations' own
/// `CreateOrganization`: the organization an account manages is recorded by that
/// REQUEST — "the account whose user is calling the CreateOrganization operation
/// automatically becomes the management account of the new organization" — so past
/// it the caller is the management account every refusal below names.
async fn management_account(router: &MultiServiceRouter, case: &str) -> String {
    let (status, created) = organizations(router, "CreateOrganization", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateOrganization must establish the organization, got {status} with \
         {created}"
    );
    reported_management_account(router, case).await
}

/// Every Firewall Manager call that only the organization's management account
/// can perform, with a payload whose form differs row by row.
fn management_account_only_calls() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "the enumeration with no members at all",
            "ListAdminAccountsForOrganization",
            json!({}),
        ),
        (
            "the enumeration with a page bound",
            "ListAdminAccountsForOrganization",
            json!({ "MaxResults": 5 }),
        ),
        (
            "an administrator write",
            "PutAdminAccount",
            json!({
                "AdminAccount": "222222222222",
                "AdminScope": { "AccountScope": { "AllAccountsEnabled": true } },
            }),
        ),
    ]
}

/// Account ids `GetAdminScope` is read for below, spanning the forms the model's
/// `AWSAccountId` admits (`^[0-9]+$`, length 1..1024): a 12-digit one and the
/// shortest well-formed one.
const UNADMINISTERED_ACCOUNTS: &[&str] = &["123456789012", "7"];

/// With the organization not onboarded to Firewall Manager, each
/// management-account-only call is refused with the modelled
/// `InvalidOperationException`, and the account the refusal names as the
/// organization's management account is exactly the one Organizations reports —
/// whichever operation refuses, whatever its payload, and whichever Region the
/// request is signed for.
#[tokio::test]
async fn the_firewall_manager_refusal_names_the_management_account_organizations_reports() {
    let (router, _engine) = build_router_with_engine();
    let management = management_account(&router, "an organization of the caller's own").await;
    assert!(
        !management.is_empty(),
        "Organizations must report a management account for the organization"
    );

    for region in REGIONS {
        for (case, operation, request) in management_account_only_calls() {
            let (status, body) = fms(&router, operation, region, &request).await;
            let code = error_code(&body);
            assert_eq!(
                (status, code.as_str()),
                (400, "InvalidOperationException"),
                "case {case:?} in {region}: expected the modelled InvalidOperationException, got \
                 {status} / {code:?} with {body}"
            );
            let message = error_message(&body);
            assert!(
                message.ends_with(&format!(
                    "The Organization management account is {management}"
                )),
                "case {case:?} in {region}: the refusal must name the management account \
                 Organizations reports ({management}), got {message:?}"
            );
        }
    }
}

/// The contrast, on the same organization: the scope read is answered from its
/// own lookup of the account it names, so an organization that holds no Firewall
/// Manager administration answers the modelled `ResourceNotFoundException` for
/// it — never the management-account refusal, which would name an account
/// instead of reporting what the identifier resolves to.
#[tokio::test]
async fn the_scope_read_answers_its_own_not_found_for_an_unadministered_organization() {
    let (router, _engine) = build_router_with_engine();
    let management = management_account(&router, "an organization of the caller's own").await;

    for region in REGIONS {
        let mut accounts: Vec<&str> = UNADMINISTERED_ACCOUNTS.to_vec();
        // The organization's own management account too: it administers the
        // organization, but it is no Firewall Manager administrator until one is
        // associated, which is what this read reports on.
        accounts.push(management.as_str());
        for account in accounts {
            let (status, body) = fms(
                &router,
                "GetAdminScope",
                region,
                &json!({ "AdminAccount": account }),
            )
            .await;
            let code = error_code(&body);
            assert_eq!(
                (status, code.as_str()),
                (400, "ResourceNotFoundException"),
                "case {account} in {region}: an account that is no administrator is this read's \
                 own not-found, got {status} / {code:?} with {body}"
            );
            let message = error_message(&body);
            assert!(
                !message.contains(&management),
                "case {account} in {region}: the not-found text is the service-wide constant, so \
                 it names no account, got {message:?}"
            );
        }
    }
}

/// Once the organization IS onboarded to Firewall Manager, the same calls are
/// answered from Firewall Manager's own state instead — so the refusal above is
/// about the organization's administration, not about the caller's credentials.
#[tokio::test]
async fn an_onboarded_organization_answers_the_same_calls_from_firewall_manager_state() {
    let (router, _engine) = build_router_with_engine();
    let management = management_account(&router, "an organization of the caller's own").await;

    let (status, body) = fms(
        &router,
        "AssociateAdminAccount",
        REGIONS[0],
        &json!({ "AdminAccount": management }),
    )
    .await;
    assert_eq!(
        status, 200,
        "AssociateAdminAccount must onboard the organization, got {status} with {body}"
    );

    let (status, body) = fms(
        &router,
        "ListAdminAccountsForOrganization",
        REGIONS[0],
        &json!({}),
    )
    .await;
    assert_eq!(
        status, 200,
        "the enumeration must be served once the organization is onboarded, got {status} with \
         {body}"
    );
    assert_eq!(
        body["AdminAccounts"][0]["AdminAccount"].as_str(),
        Some(management.as_str()),
        "the administrator reported must be the account that was associated, got {body}"
    );
}
