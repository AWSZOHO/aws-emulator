// SPDX-License-Identifier: CC0-1.0

//! What the metric data query definition LISTING answers a `NextToken` it did not issue.
//!
//! THE RULE: a `NextToken` is a cursor the SERVICE owns — "The token returned by a previous call
//! to indicate where to continue retrieving results."
//! (`ListMetricDataQueryDefinitionsInput$NextToken`) — so a value no call of THIS enumeration
//! issued names no page of it, and this listing REFUSES such a request instead of serving a page:
//! HTTP 400, the request-validation class in full (`com.amazon.coral.validate#ValidationException`
//! in the body, `ValidationError;Sender` in the legacy report a query-compatible client reads),
//! and one fixed sentence naming the member and carrying nothing of the request. A cursor the
//! listing DID mint still names the position it points at, and a request carrying no member at all
//! asks for the first page.
//!
//! What a client gets from it: a caller whose token was truncated, rewritten or kept from another
//! walk is told so, instead of being handed a page it cannot place its walk against.
//!
//! The rows span what the rule generalises over: the FORM the value takes (a word, a hexadecimal
//! value whose bytes are no text, an unpadded URL-safe blob, a value as long as the member admits,
//! a cursor this listing really minted with its last character cut off, one with text appended, and
//! a hand-written value in this service's own cursor encoding naming a key past every definition)
//! and the page size the request asks for (the member left out, one, and a size that cuts the
//! selection). Every form is one the member itself ADMITS —
//! `ListMetricDataQueryDefinitionsInput$NextToken` targets `MetricDataQueryDefinitionNextToken`,
//! `@length 1..256`, `@pattern ^[A-Za-z0-9_-]+$`
//! (`smithy_query(query="operation",operation="ListMetricDataQueryDefinitions")`) — so each row is
//! refused for the cursor it carries and not for its characters.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{build_router, call, call_in_query_mode, error_message, error_type, ok};

/// The prefix every definition this suite writes is pathed under, so the listing holds exactly
/// what the suite created and the hand-written cursor below sorts relative to those paths.
const PREFIX: &str = "token-refusal/def-";

/// How many definitions the listing holds: more than the smallest page size, so a walk of it takes
/// several pages and a cursor it mints names a definition in the middle.
const HELD: usize = 3;

/// The qualified shape id the body names the request-validation class under, and the legacy report
/// a query-compatible client branches on for it.
const VALIDATION_SHAPE_ID: &str = "com.amazon.coral.validate#ValidationException";
const VALIDATION_REPORT: &str = "ValidationError;Sender";

/// The header a query-compatible client reads that legacy report from.
const QUERY_ERROR_HEADER: &str = "x-amzn-query-error";

/// The sentence this listing refuses such a token with: fixed text naming the member, carrying
/// nothing of the request.
const NOT_A_PAGINATION_TOKEN: &str = "nextToken is not a valid pagination token.";

/// Write [`HELD`] definitions, named so they sort in creation order.
async fn given(router: &MultiServiceRouter) {
    for index in 0..HELD {
        // "To create a definition, omit Id." (`PutMetricDataQueryDefinition`).
        ok(
            router,
            "PutMetricDataQueryDefinition",
            &json!({"Path": format!("{PREFIX}{index:03}"), "Expression": "m1", "Type": "SQL"}),
        )
        .await;
    }
}

/// One page of the listing, as a request asks for it.
fn request(page_size: Option<i64>, token: Option<&str>) -> Value {
    let mut request = json!({});
    if let Some(page_size) = page_size {
        request["MaxResults"] = json!(page_size);
    }
    if let Some(token) = token {
        request["NextToken"] = json!(token);
    }
    request
}

/// The paths an answer delivered, in the order it delivered them.
fn delivered(answered: &Value) -> Vec<String> {
    answered
        .get("Items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|item| item.get("Path").and_then(Value::as_str))
        .map(ToString::to_string)
        .collect()
}

/// The token an answer owes the page after it, if any.
fn next_token(answered: &Value) -> Option<String> {
    answered
        .get("NextToken")
        .and_then(Value::as_str)
        .map(ToString::to_string)
}

/// Each FORM a value carrying no cursor of this listing takes, `minted` being a cursor the listing
/// really issued so the damaged rows are that cursor broken rather than values written out by hand.
///
/// Every cursor this listing mints is hexadecimal text (`crate::state::encode_page_token`), so none
/// of these carries one: a word is no hexadecimal value at all, `fffe` is hexadecimal whose bytes
/// are no text, and the blobs are the forms a token travels in between systems.
fn carrying_no_cursor(minted: &str) -> Vec<(String, String)> {
    let mut forms = vec![
        ("a word".to_string(), "not-a-cursor".to_string()),
        (
            "a hexadecimal value whose bytes are no text".to_string(),
            "fffe".to_string(),
        ),
        (
            "an unpadded URL-safe blob".to_string(),
            "YWxhcm0tcGFnZS10b2tlbg".to_string(),
        ),
        // The longest value the member admits (`@length 1..256`), so the refusal is about the
        // cursor and not about the size.
        ("a value as long as the member admits".to_string(), "z".repeat(256)),
        // `~` is the last printable ASCII character, so no path this suite writes sorts at or after
        // it: a hand-written value in the encoding this service carries its cursors in, naming that
        // key, is still a cursor this listing never issued.
        (
            "a hand-written value in this service's cursor encoding".to_string(),
            ::hex::encode(format!("{PREFIX}~")),
        ),
    ];
    if !minted.is_empty() {
        forms.push((
            "a minted cursor with its last character cut off".to_string(),
            minted
                .get(..minted.len().saturating_sub(1))
                .unwrap_or_default()
                .to_string(),
        ));
        forms.push((
            "a minted cursor with text appended".to_string(),
            format!("{minted}zz"),
        ));
    }
    forms
}

#[tokio::test]
async fn a_token_this_listing_did_not_issue_is_refused() {
    // The page sizes: the member left out, one, and a size that cuts the selection in two.
    let page_sizes: [Option<i64>; 3] = [None, Some(1), Some(2)];

    let router = build_router();
    given(&router).await;

    // The whole selection, read with no token at all: what a walk of it delivers, so a refusal
    // below is about the token rather than about an empty store.
    let whole = delivered(&ok(&router, "ListMetricDataQueryDefinitions", &request(None, None)).await);
    assert_eq!(
        whole.len(),
        HELD,
        "the definitions must be stored before they are paged, got {whole:?}"
    );

    // A cursor this listing really minted, taken from a page of one.
    let minted = next_token(
        &ok(
            &router,
            "ListMetricDataQueryDefinitions",
            &request(Some(1), None),
        )
        .await,
    )
    .unwrap_or_else(|| panic!("a page of one of {HELD} definitions owes a token"));

    for page_size in page_sizes {
        for (form, token) in carrying_no_cursor(&minted) {
            let case = format!("in pages of {page_size:?} resumed with {form} ({token:?})");
            let (status, headers, body) = call_in_query_mode(
                &router,
                "ListMetricDataQueryDefinitions",
                &request(page_size, Some(&token)),
            )
            .await;
            assert_eq!(
                (status, error_type(&body).as_str()),
                (400, VALIDATION_SHAPE_ID),
                "case {case:?}: expected HTTP 400 {VALIDATION_SHAPE_ID}, got {status} with {body}"
            );
            let stated = error_message(&body);
            assert_eq!(
                stated, NOT_A_PAGINATION_TOKEN,
                "case {case:?}: expected {NOT_A_PAGINATION_TOKEN:?}, got {stated:?}"
            );
            let reported = headers
                .get(QUERY_ERROR_HEADER)
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default();
            assert_eq!(
                reported, VALIDATION_REPORT,
                "case {case:?}: expected the legacy validation report, got {reported:?}"
            );
        }

        // The other half of the rule at this page size: a request carrying NO member asks for the
        // first page, which is what the refusals above are measured against.
        let first = ok(
            &router,
            "ListMetricDataQueryDefinitions",
            &request(page_size, None),
        )
        .await;
        let asked_for = page_size.map_or(HELD, |size| usize::try_from(size).unwrap_or(HELD).min(HELD));
        assert_eq!(
            delivered(&first),
            whole.get(..asked_for).unwrap_or_default(),
            "case \"in pages of {page_size:?} with no token\": expected the first page, got {first}"
        );
    }

    // A cursor this listing MINTED names a position inside the enumeration, so it is served the
    // remainder from there — the refusals above are about a token it never issued, not about every
    // token.
    let resumed = ok(
        &router,
        "ListMetricDataQueryDefinitions",
        &request(None, Some(&minted)),
    )
    .await;
    assert_eq!(
        delivered(&resumed),
        whole.get(1..).unwrap_or_default(),
        "a minted cursor must deliver the definitions after the page that minted it, got {resumed}"
    );

    // None of those readings removed a definition: the listing still reports every one of them.
    let after = delivered(&ok(&router, "ListMetricDataQueryDefinitions", &request(None, None)).await);
    assert_eq!(
        after, whole,
        "expected every definition to survive the readings, got {after:?}"
    );
}

#[tokio::test]
async fn a_walk_driven_by_the_cursors_this_listing_mints_terminates() {
    // The other side of the refusal: the tokens the listing issues drive a walk of the whole
    // selection, one definition at a time, and the last page of it owes none — so the refusal
    // above cannot be reached by a client that only ever carries the token it was handed.
    let router = build_router();
    given(&router).await;

    let mut walked: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0_usize;
    loop {
        let answered = ok(
            &router,
            "ListMetricDataQueryDefinitions",
            &request(Some(1), token.as_deref()),
        )
        .await;
        pages += 1;
        assert!(
            pages <= HELD + 1,
            "the walk must end rather than loop, it was served {pages} pages holding {walked:?}"
        );
        walked.extend(delivered(&answered));
        token = next_token(&answered);
        if token.is_none() {
            break;
        }
    }
    let mut expected: Vec<String> = (0..HELD).map(|index| format!("{PREFIX}{index:03}")).collect();
    expected.sort();
    assert_eq!(
        walked, expected,
        "expected the walk to deliver every definition once in path order, got {walked:?}"
    );

    // And a refused page leaves the store exactly as it was: the walk above reads the same
    // selection afterwards.
    let (status, body) = call(
        &router,
        "ListMetricDataQueryDefinitions",
        &request(None, Some("not-a-cursor")),
    )
    .await;
    assert_eq!(
        status, 400,
        "a token this listing did not issue is refused, got {status} with {body}"
    );
    let after = delivered(&ok(&router, "ListMetricDataQueryDefinitions", &request(None, None)).await);
    assert_eq!(
        after, expected,
        "expected the refusal to leave every definition listed, got {after:?}"
    );
}
