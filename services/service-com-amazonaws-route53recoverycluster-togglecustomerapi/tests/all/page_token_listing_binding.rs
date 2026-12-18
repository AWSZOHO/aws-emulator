// SPDX-License-Identifier: CC0-1.0

//! WHICH call a `ListRoutingControls` page token may be presented to, end to end over both
//! planes.
//!
//! The rule under test: a `NextToken` names a position in ONE listing's walk, so it is
//! served only by a call that asks for that same listing — every determinant of the set the
//! pages walk has to match, the cluster endpoint the call reached as well as the
//! `ControlPanelArn` filter — and a token issued for any other listing is one this call did
//! not issue (`ValidationException`, 400). What decides the set here is both of those: this
//! is the CLUSTER data plane, so an unfiltered call "lists all the routing controls in the
//! cluster" whose endpoint it was sent to, narrowed by `ControlPanelArn` when one is given
//! (`smithy_query(query="doc",shape="ListRoutingControls",model_path="services/service-com-amazonaws-route53recoverycluster-togglecustomerapi/smithy-model/com-amazonaws-route53recoverycluster-togglecustomerapi.json")`).
//! Reading a position taken from one walk into another set would omit every entry of that
//! set sorting below it, which is the omission the paging guarantee rules out.
//!
//! The rows span what the rule generalises over: the listings differ in the address they
//! are reached at (two clusters' published endpoints and the address that names no cluster,
//! which is answered the account's whole set), in the path form an SDK sends one published
//! endpoint under, and in the filter they carry (none, and each cluster's own control
//! panel) — including two listings that report the SAME routing controls at different
//! addresses, so nothing can pass by comparing result sets instead of listings. Every
//! ordered pair of them is replayed against the other.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::common::{
    call_at, create_cluster, create_control_panel, create_routing_control, emulator_at,
    error_code, error_message, listed_arns, published_endpoint, REGION,
};

/// The base this emulator is reachable at, so the addresses the control plane publishes for
/// these clusters are addresses on it and the suite dials exactly what was published.
const BASE: &str = "https://127.0.0.1:39517";

/// The page size every call here uses: one entry a page, so every listing of more than one
/// routing control issues a `NextToken` and the walk is observable page by page.
const PAGE_SIZE: u32 = 1;

/// One listing this suite pages: the call that produces it, and the routing controls it
/// reports in order.
struct Listing {
    /// What names the case.
    case: String,
    /// The address the call is sent to.
    endpoint: String,
    /// What an SDK appends to that address: nothing, or this protocol's bare `/`.
    suffix: &'static str,
    /// The `ControlPanelArn` the call carries, if any.
    filter: Option<String>,
    /// WHICH set the call is answered — the cluster whose endpoint it reached (or the whole
    /// account) together with its filter. Two listings are the same listing exactly when
    /// this matches, whatever address text each was dialled at.
    scope: (&'static str, String),
    /// Every `RoutingControlArn` the listing reports, in the ascending ARN order it reports
    /// them in.
    expected: Vec<String>,
}

/// One `ListRoutingControls` page of `listing`, resuming from `next_token` when one is
/// given.
async fn page(
    router: &MultiServiceRouter,
    listing: &Listing,
    next_token: Option<&str>,
    case: &str,
) -> (u16, Value) {
    let mut request = serde_json::Map::new();
    request.insert("MaxResults".to_string(), json!(PAGE_SIZE));
    if let Some(filter) = &listing.filter {
        request.insert("ControlPanelArn".to_string(), json!(filter));
    }
    if let Some(token) = next_token {
        request.insert("NextToken".to_string(), json!(token));
    }
    call_at(
        router,
        &listing.endpoint,
        listing.suffix,
        "ListRoutingControls",
        &Value::Object(request),
        case,
    )
    .await
}

/// The `NextToken` the first page of `listing` issues, failing the case when it issues none.
async fn first_page_token(router: &MultiServiceRouter, listing: &Listing) -> String {
    let case = format!("the first page of {}", listing.case);
    let (status, body) = page(router, listing, None, &case).await;
    assert_eq!(
        status, 200,
        "case {case}: expected 200, got {status} with {body}"
    );
    body.get("NextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!("case {case}: a listing of more than one page issues a NextToken, got {body}")
        })
        .to_string()
}

/// Walk `listing` from `token` to its end and answer every `RoutingControlArn` the
/// remaining pages report, in order.
///
/// The loop is bounded by one page more than the listing can need, so a token that never
/// terminates fails the case instead of hanging.
async fn walk_from(
    router: &MultiServiceRouter,
    listing: &Listing,
    token: &str,
    case: &str,
) -> Vec<String> {
    let mut collected: Vec<String> = Vec::new();
    let mut next_token = token.to_string();
    for _ in 0..(listing.expected.len() + 2) {
        let (status, body) = page(router, listing, Some(&next_token), case).await;
        assert_eq!(
            status, 200,
            "case {case}: a token this listing issued must be served, got {status} with {body}"
        );
        let entries = body
            .get("RoutingControls")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case}: RoutingControls is required, got {body}"))
            .clone();
        collected.extend(listed_arns(&entries));
        match body.get("NextToken").and_then(Value::as_str) {
            Some(token) => next_token = token.to_string(),
            None => return collected,
        }
    }
    panic!("case {case}: ListRoutingControls kept issuing a NextToken past the end of the set");
}

/// Page `listing` from its start and answer every `RoutingControlArn` it reports: what the
/// listing still is after a token of another listing was presented to it.
async fn walk_all(router: &MultiServiceRouter, listing: &Listing, case: &str) -> Vec<String> {
    let (status, body) = page(router, listing, None, case).await;
    assert_eq!(
        status, 200,
        "case {case}: expected 200, got {status} with {body}"
    );
    let entries = body
        .get("RoutingControls")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case}: RoutingControls is required, got {body}"))
        .clone();
    let mut collected = listed_arns(&entries);
    if let Some(token) = body.get("NextToken").and_then(Value::as_str) {
        collected.extend(walk_from(router, listing, token, case).await);
    }
    collected
}

/// The fixture: two clusters created through the CONTROL plane — the only way a routing
/// control exists — and every listing of them this suite pages.
///
/// One cluster hosts three routing controls in one panel, the other two in one panel, so
/// every listing here spans more than one page at `PAGE_SIZE`.
async fn fixture(router: &MultiServiceRouter) -> Vec<Listing> {
    // (the cluster's name, its panel's name, the routing controls in that panel)
    let layout: &[(&str, &str, &[&str])] = &[
        ("alpha", "alpha-panel", &["control-a", "control-b", "control-c"]),
        ("beta", "beta-panel", &["control-a", "control-b"]),
    ];

    let mut listings = Vec::new();
    let mut account_wide: Vec<String> = Vec::new();
    for (cluster_name, panel_name, control_names) in layout {
        let cluster_arn = create_cluster(router, &format!("token-bound-{cluster_name}")).await;
        let mut panel = create_control_panel(router, &cluster_arn, panel_name).await;
        for control_name in *control_names {
            let control = create_routing_control(router, &panel, control_name).await;
            panel.controls.push(control);
        }
        let mut arns: Vec<String> = panel
            .controls
            .iter()
            .map(|control| control.arn.clone())
            .collect();
        arns.sort();
        account_wide.extend(arns.iter().cloned());
        let endpoint = published_endpoint(router, &cluster_arn, REGION, cluster_name).await;

        // The cluster's own endpoint, unfiltered: the cluster's whole set.
        listings.push(Listing {
            case: format!("cluster {cluster_name}'s endpoint, unfiltered"),
            endpoint: endpoint.clone(),
            suffix: "",
            filter: None,
            scope: (cluster_name, String::new()),
            expected: arns.clone(),
        });
        // The same listing dialled under the other path form an SDK sends: the same set,
        // reached at the same cluster, so a token of either is a token of this listing.
        listings.push(Listing {
            case: format!("cluster {cluster_name}'s endpoint with a trailing slash, unfiltered"),
            endpoint: endpoint.clone(),
            suffix: "/",
            filter: None,
            scope: (cluster_name, String::new()),
            expected: arns.clone(),
        });
        // The cluster's endpoint filtered by its own panel: the same routing controls as
        // the unfiltered call, under a different filter.
        listings.push(Listing {
            case: format!("cluster {cluster_name}'s endpoint filtered by its own panel"),
            endpoint: endpoint.clone(),
            suffix: "",
            filter: Some(panel.arn.clone()),
            scope: (cluster_name, panel.arn.clone()),
            expected: arns.clone(),
        });
        // The address that names no cluster, filtered by that panel: the same routing
        // controls again, and the same filter, at another address.
        listings.push(Listing {
            case: format!("the address naming no cluster filtered by {cluster_name}'s panel"),
            endpoint: BASE.to_string(),
            suffix: "/",
            filter: Some(panel.arn.clone()),
            scope: ("account", panel.arn.clone()),
            expected: arns,
        });
    }

    account_wide.sort();
    listings.push(Listing {
        case: "the address naming no cluster, unfiltered".to_string(),
        endpoint: BASE.to_string(),
        suffix: "/",
        filter: None,
        scope: ("account", String::new()),
        expected: account_wide,
    });
    listings
}

/// RULE: a `NextToken` is served only by a call asking for the listing it was issued for —
/// the same cluster endpoint AND the same `ControlPanelArn` — where it continues that walk
/// exactly; presented to any other listing it is a token that call did not issue, refused
/// with HTTP 400 `ValidationException`, and the listing it was presented to keeps reporting
/// its own whole set.
#[tokio::test]
async fn a_page_token_is_served_only_by_the_listing_that_issued_it() {
    let router = emulator_at(BASE);
    let listings = fixture(&router).await;

    for issuer in &listings {
        let token = first_page_token(&router, issuer).await;
        for reader in &listings {
            let case = format!(
                "a token issued by {} presented to {}",
                issuer.case, reader.case
            );
            if issuer.scope == reader.scope {
                // The same listing, however it was addressed: the token continues the walk
                // from where the first page stopped, so the whole set is reported once.
                let followed = walk_from(&router, reader, &token, &case).await;
                let expected = &reader.expected[1..];
                assert_eq!(
                    followed, expected,
                    "case {case}: the token must continue this listing's walk, expected \
                     {expected:?}, got {followed:?}"
                );
                continue;
            }

            let (status, body) = page(&router, reader, Some(&token), &case).await;
            assert_eq!(
                status, 400,
                "case {case}: a token of another listing is not a token this call issued, \
                 got {status} with {body}"
            );
            assert_eq!(
                error_code(&body),
                "ValidationException",
                "case {case}: expected ValidationException, got {body}"
            );
            assert_eq!(
                error_message(&body),
                "NextToken is not a token this call issued for the requested cluster \
                 endpoint and ControlPanelArn",
                "case {case}: expected this API's sentence for a token it did not issue, \
                 got {body}"
            );
            assert_eq!(
                body.get("reason").and_then(Value::as_str),
                Some("cannotParse"),
                "case {case}: a token that could not be decoded is reported as such, got \
                 {body}"
            );
            assert_eq!(
                body["fields"][0]["name"].as_str(),
                Some("NextToken"),
                "case {case}: the refusal names the member that carried the token, got \
                 {body}"
            );

            // And nothing of the reader's own set went missing: the refusal is what keeps
            // the walk honest, so paging the reader from its start still reports all of it.
            let listed = walk_all(&router, reader, &case).await;
            assert_eq!(
                listed, reader.expected,
                "case {case}: the listing presented a foreign token must still report its \
                 own whole set, got {listed:?}"
            );
        }
    }
}
