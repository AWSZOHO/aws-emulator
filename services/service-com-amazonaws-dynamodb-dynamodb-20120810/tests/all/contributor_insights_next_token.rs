// SPDX-License-Identifier: CC0-1.0

//! The `NextToken` of `ListContributorInsights`: a token the service MINTED resumes the walk,
//! and a value it never minted stands for no page.
//!
//! RULE pinned here: **this listing's `NextToken` is opaque and of the service's own minting —
//! the page a token stands for is the one the service issued it for, and a value the service
//! did not issue is refused with HTTP 400 `ValidationException` and AWS's fixed sentence "The
//! provided next token is invalid" rather than taken for a position in the walk.** A client
//! that persists or reconstructs a token is told to restart the walk instead of silently
//! skipping or repeating pages.
//!
//! The rows span the ways a value can fail to be a token of this listing (text that is no
//! token at all, an empty value, a truncated one, one carrying characters outside the form,
//! one that takes the form and stands for no cursor) beside the control the refusals rest on:
//! the token the listing itself handed out, which keeps paging.

use serde_json::{json, Value};

use crate::emulator::{call, describe_when_active, emulator, error_code, insights_when, message, ok};

/// The table the walk pages over, and the global secondary index beside it, so the listing
/// holds more than one summary.
const TABLE: &str = "CiPaged";
const INDEX: &str = "by-region";

/// AWS's sentence for a `NextToken` of this listing that stands for no page.
const INVALID_NEXT_TOKEN: &str = "The provided next token is invalid";

/// Enable contributor insights on the table and on its index, so the listing holds two
/// summaries, and answer the page keys in the order the listing reports them.
async fn two_summaries(router: &smithy_server_runtime::MultiServiceRouter) -> Vec<String> {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": TABLE,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [
                {"AttributeName": "pk", "AttributeType": "S"},
                {"AttributeName": "region", "AttributeType": "S"},
            ],
            "GlobalSecondaryIndexes": [{
                "IndexName": INDEX,
                "KeySchema": [{"AttributeName": "region", "KeyType": "HASH"}],
                "Projection": {"ProjectionType": "ALL"},
            }],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(router, "the paged table", TABLE).await;
    for index in [None, Some(INDEX)] {
        let mut request = json!({"TableName": TABLE, "ContributorInsightsAction": "ENABLE"});
        if let Some(index) = index {
            request["IndexName"] = json!(index);
        }
        ok(router, "UpdateContributorInsights", request).await;
        insights_when(router, "the paged table", TABLE, index, "ENABLED").await;
    }
    summary_keys(&ok(router, "ListContributorInsights", json!({"TableName": TABLE})).await)
}

/// The `<table>` / `<table>/<index>` key of every summary a page reports, in page order.
fn summary_keys(page: &Value) -> Vec<String> {
    page["ContributorInsightsSummaries"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|summary| {
            format!(
                "{}{}",
                summary["TableName"].as_str().unwrap_or_default(),
                summary["IndexName"]
                    .as_str()
                    .map(|index| format!("/{index}"))
                    .unwrap_or_default()
            )
        })
        .collect()
}

#[tokio::test]
async fn a_token_the_listing_minted_pages_and_any_other_value_is_refused() {
    let router = emulator();
    let whole = two_summaries(&router).await;
    assert_eq!(
        whole.len(),
        2,
        "the walk must hold the table's summary and its index's, got {whole:?}"
    );

    // The control: the token the listing hands out resumes strictly after the summary its
    // page stopped on, and the last page carries none.
    let first = ok(
        &router,
        "ListContributorInsights",
        json!({"TableName": TABLE, "MaxResults": 1}),
    )
    .await;
    let token = first["NextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("a truncated page must carry a token, got {first}"))
        .to_string();
    assert_eq!(
        summary_keys(&first),
        whole[..1].to_vec(),
        "the first page is the first summary of the walk, got {first}"
    );
    let second = ok(
        &router,
        "ListContributorInsights",
        json!({"TableName": TABLE, "MaxResults": 1, "NextToken": token.clone()}),
    )
    .await;
    assert_eq!(
        (summary_keys(&second), second["NextToken"].clone()),
        (whole[1..].to_vec(), Value::Null),
        "the minted token resumes after the summary the first page stopped on and the last page \
         carries no token, got {second}"
    );

    // The token is opaque: it is not the key it stands for, so a client cannot build one by
    // guessing a position in the walk.
    assert_ne!(
        token.as_str(),
        whole[0].as_str(),
        "the token a page reports must be opaque rather than the summary key it stands for, got \
         {token:?}"
    );

    // Every way a value can fail to be a token of this listing. The last two rows take the
    // minted token's own FORM and still stand for no page, so what the refusal rests on is
    // the token rather than its shape alone.
    let minted_length = token.len();
    let rows: [(&str, String); 6] = [
        ("a value that is no token at all", "never-issued".to_string()),
        ("an empty value", String::new()),
        (
            "the minted token truncated",
            token[..minted_length - 2].to_string(),
        ),
        (
            "a token outside the lower-case form",
            "ABCDEF0123456789".to_string(),
        ),
        (
            "a value carrying characters outside the form",
            format!("{}zz", &token[..minted_length - 2]),
        ),
        (
            "a token of the right form standing for no cursor",
            "0".repeat(minted_length),
        ),
    ];
    for (case, bogus) in rows {
        let (status, refused) = call(
            &router,
            "ListContributorInsights",
            json!({"TableName": TABLE, "MaxResults": 1, "NextToken": bogus.clone()}),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused).as_str(), message(&refused)),
            (400, "ValidationException", INVALID_NEXT_TOKEN.to_string()),
            "case {case:?} ({bogus:?}): expected the invalid-token refusal, got {status} with \
             {refused}"
        );
    }
}
