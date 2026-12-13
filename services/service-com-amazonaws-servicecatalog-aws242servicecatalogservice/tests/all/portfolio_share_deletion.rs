// SPDX-License-Identifier: CC0-1.0

//! STOPPING a portfolio share, over the wire: what `DeletePortfolioShare` removes, and
//! what the reads of a portfolio's shares say afterwards.
//!
//! The rule under test: "stops sharing the specified portfolio with the specified account
//! or organization node" — the share record is removed whole, so from then on no read
//! reports it: it is not among the portfolio's share summaries under any
//! `DescribePortfolioShareType`, and a recipient that had imported the portfolio no longer
//! holds it. The recipient is named by exactly one of `AccountId` and `OrganizationNode`;
//! stopping a share that is not there is not an error, because its outcome already holds.
//!
//! Each suite drives a table whose rows differ along what the rule generalises over — the
//! recipient, the sharing flags the offer was made with, whether the recipient had accepted
//! it, which of the two recipient members the request names, and whether the portfolio and
//! the share exist at all.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, create_portfolio, emulator, error_code, message, ACCOUNT_ID};

/// The `DescribePortfolioShareType` values the model declares
/// (`smithy_query query="shape" shape="DescribePortfolioShareType"`): `ACCOUNT`,
/// `ORGANIZATION`, `ORGANIZATIONAL_UNIT` and `ORGANIZATION_MEMBER_ACCOUNT`.
const DESCRIBE_SHARE_TYPES: [&str; 4] = [
    "ACCOUNT",
    "ORGANIZATION",
    "ORGANIZATIONAL_UNIT",
    "ORGANIZATION_MEMBER_ACCOUNT",
];

/// The type an account-to-account share is summarized under: "ACCOUNT - Represents an
/// external account to account share"
/// (`smithy_query query="doc" shape="DescribePortfolioSharesInput" member="Type"`).
const ACCOUNT_SHARE_TYPE: &str = "ACCOUNT";

/// Offer `portfolio_id` to `account_id`, with the sharing flags a row names.
async fn share_portfolio(
    router: &MultiServiceRouter,
    portfolio_id: &str,
    account_id: &str,
    share_tag_options: bool,
    share_principals: bool,
) {
    let (status, body) = call(
        router,
        "CreatePortfolioShare",
        &json!({
            "PortfolioId": portfolio_id,
            "AccountId": account_id,
            "ShareTagOptions": share_tag_options,
            "SharePrincipals": share_principals,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreatePortfolioShare({portfolio_id}, {account_id}): expected 200, got {status} with \
         {body}"
    );
}

/// Stop sharing `portfolio_id` with `account_id`, answered 200.
async fn unshare_portfolio(router: &MultiServiceRouter, case: &str, portfolio_id: &str, account_id: &str) {
    let (status, body) = call(
        router,
        "DeletePortfolioShare",
        &json!({"PortfolioId": portfolio_id, "AccountId": account_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the share to be stopped, got {status} with {body}"
    );
    // "The portfolio share unique identifier. This will only be returned if delete is made
    // to an organization node": an account share mints none.
    assert!(
        body["PortfolioShareToken"].is_null(),
        "case {case:?}: an account-to-account delete mints no share token, got {body}"
    );
}

/// The recipients `DescribePortfolioShares` summarizes for `portfolio_id` under
/// `share_type`.
async fn summarized_recipients(
    router: &MultiServiceRouter,
    case: &str,
    portfolio_id: &str,
    share_type: &str,
) -> BTreeSet<String> {
    let (status, body) = call(
        router,
        "DescribePortfolioShares",
        &json!({"PortfolioId": portfolio_id, "Type": share_type}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the share summaries, got {status} with {body}"
    );
    body["PortfolioShareDetails"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no PortfolioShareDetails in {body}"))
        .iter()
        .map(|detail| {
            detail["PrincipalId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a summary has no PrincipalId: {detail}"))
                .to_string()
        })
        .collect()
}

/// The portfolios this account has accepted a share of.
async fn imported_portfolios(router: &MultiServiceRouter, case: &str) -> BTreeSet<String> {
    let (status, body) = call(router, "ListAcceptedPortfolioShares", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the accepted shares, got {status} with {body}"
    );
    body["PortfolioDetails"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no PortfolioDetails in {body}"))
        .iter()
        .filter_map(|detail| detail["Id"].as_str().map(str::to_string))
        .collect()
}

/// RULE: the share a delete stops is gone from every read of the portfolio's shares, and
/// the shares it did not name are untouched.
#[tokio::test]
async fn a_stopped_share_is_no_longer_summarized() {
    let router = emulator();
    let portfolio_id = create_portfolio(&router, "shared catalog", "acme", &[], "tok-unshare").await;

    // Rows differ along the recipient and the sharing flags the offer was made with, so the
    // delete is driven against shares in different states.
    let rows: [(&str, &str, bool, bool); 4] = [
        ("neither flag", "111111111111", false, false),
        ("TagOptions shared", "222222222222", true, false),
        ("principals shared", "333333333333", false, true),
        ("both flags", "444444444444", true, true),
    ];
    for (_case, recipient, share_tag_options, share_principals) in rows {
        share_portfolio(
            &router,
            &portfolio_id,
            recipient,
            share_tag_options,
            share_principals,
        )
        .await;
    }

    let mut remaining: BTreeSet<String> = rows
        .iter()
        .map(|(_, recipient, _, _)| (*recipient).to_string())
        .collect();
    assert_eq!(
        summarized_recipients(&router, "every offer made", &portfolio_id, ACCOUNT_SHARE_TYPE).await,
        remaining,
        "every stored share is summarized before any is stopped"
    );

    for (case, recipient, _, _) in rows {
        unshare_portfolio(&router, case, &portfolio_id, recipient).await;
        remaining.remove(recipient);
        assert_eq!(
            summarized_recipients(&router, case, &portfolio_id, ACCOUNT_SHARE_TYPE).await,
            remaining,
            "case {case:?}: expected {remaining:?} still summarized after stopping {recipient}"
        );
        // Under every other declared type the portfolio summarizes nothing either: the
        // stopped share is gone, not moved into another scope.
        for share_type in DESCRIBE_SHARE_TYPES
            .iter()
            .filter(|share_type| **share_type != ACCOUNT_SHARE_TYPE)
        {
            let typed = format!("{case} under {share_type}");
            assert!(
                summarized_recipients(&router, &typed, &portfolio_id, share_type)
                    .await
                    .is_empty(),
                "case {typed:?}: an account-to-account share is summarized under no \
                 organization-addressed type"
            );
        }
    }

    // Stopping a share that is not there is not an error: this portfolio is already not
    // shared with the account, and nothing else changed.
    for case in ["a recipient never shared with", "a recipient just stopped"] {
        unshare_portfolio(&router, case, &portfolio_id, "555555555555").await;
        assert!(
            summarized_recipients(&router, case, &portfolio_id, ACCOUNT_SHARE_TYPE)
                .await
                .is_empty(),
            "case {case:?}: the portfolio's shares are all stopped, so none is summarized"
        );
    }

    // The offer can be made again afterwards, with the flags the new offer carries: the
    // delete removed the share, it did not blocklist the recipient.
    share_portfolio(&router, &portfolio_id, "111111111111", true, true).await;
    let (status, body) = call(
        &router,
        "DescribePortfolioShares",
        &json!({"PortfolioId": portfolio_id, "Type": ACCOUNT_SHARE_TYPE}),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected the re-made share to be summarized, got {status} with {body}"
    );
    let detail = &body["PortfolioShareDetails"][0];
    assert_eq!(
        (
            detail["PrincipalId"].as_str(),
            detail["ShareTagOptions"].as_bool(),
            detail["SharePrincipals"].as_bool(),
            detail["Accepted"].as_bool(),
        ),
        (Some("111111111111"), Some(true), Some(true), Some(false)),
        "the re-made offer is summarized with its own flags and is outstanding, got {body}"
    );
}

/// RULE: the acceptance belongs to the offer, so stopping the share takes the recipient's
/// imported portfolio with it.
#[tokio::test]
async fn stopping_an_accepted_share_takes_the_imported_portfolio_away() {
    let router = emulator();
    let portfolio_id = create_portfolio(&router, "imported catalog", "acme", &[], "tok-import").await;
    // Only this emulator's own account can accept, since that is the account every request
    // it serves speaks for.
    share_portfolio(&router, &portfolio_id, ACCOUNT_ID, false, false).await;
    let (status, accepted) =
        call(&router, "AcceptPortfolioShare", &json!({"PortfolioId": portfolio_id})).await;
    assert_eq!(
        status, 200,
        "expected the share to be accepted, got {status} with {accepted}"
    );
    assert!(
        imported_portfolios(&router, "after the acceptance")
            .await
            .contains(&portfolio_id),
        "an accepted share makes the portfolio an imported one"
    );

    unshare_portfolio(&router, "the accepted share", &portfolio_id, ACCOUNT_ID).await;
    assert!(
        summarized_recipients(
            &router,
            "the accepted share",
            &portfolio_id,
            ACCOUNT_SHARE_TYPE
        )
        .await
        .is_empty(),
        "the stopped share is summarized no more"
    );
    assert!(
        !imported_portfolios(&router, "after the delete")
            .await
            .contains(&portfolio_id),
        "the portfolio is no longer imported once its share is stopped"
    );
}

/// RULE: the request names exactly one recipient — one of `AccountId` and
/// `OrganizationNode` — of a portfolio this account holds; anything else is the modelled
/// refusal, and nothing is removed.
#[tokio::test]
async fn a_delete_that_names_no_single_recipient_or_no_stored_portfolio_is_refused() {
    let router = emulator();
    let portfolio_id = create_portfolio(&router, "refusals", "acme", &[], "tok-refuse").await;
    share_portfolio(&router, &portfolio_id, "111111111111", false, false).await;

    // Rows differ along WHICH part of the request names no deletable share: the recipient
    // members (both, neither, an organization node this service holds no share for) and the
    // portfolio id itself.
    let rows: [(&str, Value, &str, &str); 6] = [
        (
            "both recipient members",
            json!({
                "PortfolioId": portfolio_id,
                "AccountId": "111111111111",
                "OrganizationNode": {"Type": "ACCOUNT", "Value": "111111111111"},
            }),
            "InvalidParametersException",
            "AccountId and OrganizationNode cannot both be provided.",
        ),
        (
            "neither recipient member",
            json!({"PortfolioId": portfolio_id}),
            "InvalidParametersException",
            "Either AccountId or OrganizationNode must be provided.",
        ),
        (
            "an organization account node",
            json!({
                "PortfolioId": portfolio_id,
                "OrganizationNode": {"Type": "ACCOUNT", "Value": "111111111111"},
            }),
            "OperationNotSupportedException",
            "AWSOrganizationsAccess must be enabled in order to delete a portfolio share to an \
             organization node.",
        ),
        (
            "an organizational unit node",
            json!({
                "PortfolioId": portfolio_id,
                "OrganizationNode": {"Type": "ORGANIZATIONAL_UNIT", "Value": "ou-1234-abcd1234"},
            }),
            "OperationNotSupportedException",
            "AWSOrganizationsAccess must be enabled in order to delete a portfolio share to an \
             organization node.",
        ),
        (
            "a portfolio id nothing stored carries",
            json!({"PortfolioId": "port-aaaaaaaaaaaaa", "AccountId": "111111111111"}),
            "ResourceNotFoundException",
            "Portfolio port-aaaaaaaaaaaaa not found.",
        ),
        (
            "a portfolio id of no catalog form",
            json!({"PortfolioId": "not-a-portfolio-id", "AccountId": "111111111111"}),
            "ResourceNotFoundException",
            "Portfolio not-a-portfolio-id not found.",
        ),
    ];
    for (case, request, expected_code, expected_message) in rows {
        let (status, body) = call(&router, "DeletePortfolioShare", &request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the modelled refusal, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            expected_code,
            "case {case:?}: unexpected error in {body}"
        );
        assert_eq!(
            message(&body),
            expected_message,
            "case {case:?}: unexpected message in {body}"
        );
    }

    // Every refusal left the stored share exactly where it was.
    assert_eq!(
        summarized_recipients(&router, "after the refusals", &portfolio_id, ACCOUNT_SHARE_TYPE)
            .await,
        BTreeSet::from(["111111111111".to_string()]),
        "a refused delete removes nothing"
    );
}
