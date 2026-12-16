// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the STATUS FILTER of `ListEksAnywhereSubscriptions`, driven
//! over the wire through the same `MultiServiceRouter` the production binary mounts.
//!
//! RULE: `includeStatus` is "an array of subscription statuses to filter on", and a
//! filter is applied by MATCHING the status each stored subscription carries — so a
//! token this API does not define matches no subscription and the call is answered
//! with the page that selection gives (an empty `subscriptions` list when nothing
//! matches), never refused as a malformed request. "No subscriptions" and "bad
//! request" are different outcomes, and only the second is an error.
//!
//! Each suite asserts that rule over a TABLE whose rows differ along what it
//! generalises over: whether the account holds subscriptions at all, how a token
//! misses the modelled value set (an unknown word, a declared one in the wrong case,
//! one with padding), how many tokens travel together, and whether an undefined token
//! travels BESIDE a declared one that does match. Every declared token comes from the
//! model's own value set (`EKS_ANYWHERE_SUBSCRIPTION_STATUS_VALUES`), so the rows
//! follow the model rather than a list pasted here.
//!
//! The wire harness is the crate's one copy in `tests/all/wire.rs`.

use service_com_amazonaws_eks_awswesleyfrontend::ops::types::EKS_ANYWHERE_SUBSCRIPTION_STATUS_VALUES;
use service_com_amazonaws_eks_awswesleyfrontend::state::{
    MIN_SUBSCRIPTION_LICENSE_QUANTITY, SUBSCRIPTION_STATUS_ACTIVE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, encode_label, read_until, Answer};

const REGION: &str = "us-west-2";

/// Tokens no `EksAnywhereSubscriptionStatus` the model declares spells, differing in
/// HOW each misses that set: a word the API does not define, a declared one in the
/// wrong case, a declared one with padding, and a declared one with a suffix.
const UNDEFINED_STATUS_TOKENS: &[&str] = &["CANCELLED", "active", " ACTIVE", "ACTIVE_RENEWING"];

/// `ListEksAnywhereSubscriptions` with `query` as its query string.
async fn list(router: &MultiServiceRouter, query: &str) -> Answer {
    let uri = if query.is_empty() {
        "/eks-anywhere-subscriptions".to_string()
    } else {
        format!("/eks-anywhere-subscriptions?{query}")
    };
    call(router, REGION, "GET", &uri, "").await
}

/// The query string that names `tokens` as the `includeStatus` filter — one
/// `includeStatus` parameter per token, the way an SDK renders an `@httpQuery` list.
fn include_status(tokens: &[&str]) -> String {
    tokens
        .iter()
        .map(|token| format!("includeStatus={}", encode_label(token)))
        .collect::<Vec<String>>()
        .join("&")
}

/// The subscription ids one answer reports, in the order it reports them.
fn listed_ids(answer: &Answer) -> Vec<String> {
    answer.body["subscriptions"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item["id"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// Create one EKS Anywhere subscription and answer the id it was minted under.
async fn create_subscription(router: &MultiServiceRouter, name: &str) -> String {
    let body = serde_json::json!({
        "name": name,
        "term": { "duration": 12, "unit": "MONTHS" },
        "licenseQuantity": MIN_SUBSCRIPTION_LICENSE_QUANTITY,
    });
    let answer = call(
        router,
        REGION,
        "POST",
        "/eks-anywhere-subscriptions",
        &body.to_string(),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "setup CreateEksAnywhereSubscription {name:?}: got {answer:?}"
    );
    answer.body["subscription"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("setup {name:?}: expected a minted id, got {answer:?}"))
        .to_owned()
}

// ---------------------------------------------------------------------------
// RULE, on an account that holds no subscription: whatever the filter names —
// declared tokens, tokens this API does not define, or both together — the call
// is answered 200 with an empty `subscriptions` list.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_status_filter_on_an_empty_account_answers_an_empty_list() {
    let router = emulator();

    // The rows: no filter, each declared token on its own, each undefined token on
    // its own, each undefined token beside a declared one, every declared token at
    // once, and every token of both kinds at once.
    let mut cases: Vec<(String, Vec<&str>)> = vec![("no filter at all".to_string(), Vec::new())];
    for token in EKS_ANYWHERE_SUBSCRIPTION_STATUS_VALUES {
        cases.push((format!("the declared token {token}"), vec![token]));
    }
    for token in UNDEFINED_STATUS_TOKENS {
        cases.push((format!("the undefined token {token:?}"), vec![token]));
        cases.push((
            format!("{token:?} beside a declared token"),
            vec![SUBSCRIPTION_STATUS_ACTIVE, token],
        ));
    }
    cases.push((
        "every declared token at once".to_string(),
        EKS_ANYWHERE_SUBSCRIPTION_STATUS_VALUES.to_vec(),
    ));
    cases.push((
        "every declared token and every undefined one".to_string(),
        EKS_ANYWHERE_SUBSCRIPTION_STATUS_VALUES
            .iter()
            .chain(UNDEFINED_STATUS_TOKENS.iter())
            .copied()
            .collect(),
    ));
    cases.push((
        "undefined tokens only".to_string(),
        UNDEFINED_STATUS_TOKENS.to_vec(),
    ));

    for (case, tokens) in &cases {
        let answer = list(&router, &include_status(tokens)).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected HTTP 200, got {answer:?}"
        );
        assert_eq!(
            answer.error_type, None,
            "case {case:?}: a filter that matches nothing is not an error, got {answer:?}"
        );
        assert!(
            answer.body["subscriptions"].is_array(),
            "case {case:?}: expected a subscriptions list, got {answer:?}"
        );
        assert_eq!(
            listed_ids(&answer),
            Vec::<String>::new(),
            "case {case:?}: expected no subscriptions, got {answer:?}"
        );
        assert!(
            answer.body["nextToken"].is_null(),
            "case {case:?}: a page with nothing after it carries no token, got {answer:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// RULE, on an account that holds subscriptions: the filter selects the ones whose
// stored status it names, and a token this API does not define selects none of
// them — so it narrows the page rather than refusing the call, and one travelling
// beside a token that DOES match leaves that match in the page.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_status_filter_selects_the_subscriptions_whose_status_it_names() {
    let router = emulator();
    let mut ids = vec![
        create_subscription(&router, "first-subscription").await,
        create_subscription(&router, "second-subscription").await,
    ];
    ids.sort();

    // The subscriptions settle `ACTIVE` once the clock owes it; the suite waits for
    // that state by LOOKING AGAIN rather than by waiting out a span.
    let active_filter = include_status(&[SUBSCRIPTION_STATUS_ACTIVE]);
    let settled = read_until(
        "the created subscriptions",
        "both subscriptions report ACTIVE",
        || list(&router, &active_filter),
        |answer| listed_ids(answer).len() == 2,
    )
    .await;
    assert_eq!(
        listed_ids(&settled),
        ids,
        "setup: the ACTIVE filter must report both subscriptions, got {settled:?}"
    );

    // Every row names the filter and the ids it must select: a declared token selects
    // the subscriptions in that status, an undefined one selects none, and a mix
    // selects whatever its declared tokens match.
    let active = ids.clone();
    let none: Vec<String> = Vec::new();
    let mut cases: Vec<(String, Vec<&str>, Vec<String>)> = vec![
        ("no filter at all".to_string(), Vec::new(), active.clone()),
        (
            "the status they settled in".to_string(),
            vec![SUBSCRIPTION_STATUS_ACTIVE],
            active.clone(),
        ),
    ];
    for token in EKS_ANYWHERE_SUBSCRIPTION_STATUS_VALUES {
        let expected = if *token == SUBSCRIPTION_STATUS_ACTIVE {
            active.clone()
        } else {
            none.clone()
        };
        cases.push((format!("the declared token {token}"), vec![token], expected));
    }
    for token in UNDEFINED_STATUS_TOKENS {
        cases.push((
            format!("the undefined token {token:?} alone"),
            vec![token],
            none.clone(),
        ));
        cases.push((
            format!("the undefined token {token:?} beside the settled status"),
            vec![SUBSCRIPTION_STATUS_ACTIVE, token],
            active.clone(),
        ));
        cases.push((
            format!("the undefined token {token:?} beside a status none is in"),
            vec![token, "CREATING"],
            none.clone(),
        ));
    }
    cases.push((
        "undefined tokens only".to_string(),
        UNDEFINED_STATUS_TOKENS.to_vec(),
        none.clone(),
    ));
    cases.push((
        "every declared token at once".to_string(),
        EKS_ANYWHERE_SUBSCRIPTION_STATUS_VALUES.to_vec(),
        active.clone(),
    ));

    for (case, tokens, expected) in &cases {
        let answer = list(&router, &include_status(tokens)).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected HTTP 200, got {answer:?}"
        );
        assert_eq!(
            listed_ids(&answer),
            *expected,
            "case {case:?}: expected the subscriptions {expected:?}, got {answer:?}"
        );
    }
}
