// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `NextToken` a listing of this service DID NOT issue.
//!
//! RULE under test: **a pagination token is opaque, so the only thing a well-formed one can be
//! wrong about is not being a cursor THIS listing handed out** — such a token is refused with
//! HTTP 400 `InvalidRequestException` carrying this service's one fixed sentence for that error
//! class, `Next token is invalid.`, which names neither the listing nor the token; and the
//! refusal is inert, so a token the listing DID issue keeps resuming from exactly the same
//! place, before and after the refused call.
//!
//! The rows span what the rule generalises over: WHICH listing is asked (every paginated
//! listing this service serves, over resources of its own and over another resource's tags),
//! and WHAT the token is (a base64 string nothing minted, the shortest and the longest token
//! the modelled `PaginationToken` admits, and a cursor another listing of this same service
//! issued). The member's constraints come from the model —
//! `smithy_query(query="operation",operation="ListFirewallPoliciesV2")`: `NextToken` targets
//! `PaginationToken`, length 1..4096, pattern `^[0-9A-Za-z:\/+=]+$` — so every token below
//! satisfies them and reaches the handler instead of being refused at the boundary.
//!
//! Every call goes over the wire through the shared [`Harness`]: an awsJson1_0 `POST /` with
//! `X-Amz-Target: NetworkFirewall_20201112.<OperationName>`.

use serde_json::{json, Value};

use crate::harness::{error_code, error_message, string_at, Harness};

/// The code every one of these refusals carries.
const INVALID_REQUEST: &str = "InvalidRequestException";

/// The fixed text this service refuses an unissued pagination token with. Entirely fixed: it
/// echoes no token, names no listing and carries nothing else from the request.
const INVALID_NEXT_TOKEN: &str = "Next token is invalid.";

/// A base64 token no listing of this service ever minted, in the character class the model's
/// `PaginationToken` admits.
const UNISSUED: &str = "Zm9yZ2VkLXBhZ2UtdG9rZW4tMDAwMDAwMDAwMDAw";

/// One paginated listing, as a request this suite can send.
struct Listing {
    /// The `X-Amz-Target` operation name.
    target: &'static str,
    /// The members the listing requires beside `NextToken`, already filled in.
    required: Value,
}

/// Create the resources the listings below report, and answer every listing with the members it
/// requires filled in from them.
///
/// Two of each resource, so a listing asked with `MaxResults` of 1 has a second page to issue a
/// cursor for.
async fn listings(harness: &Harness) -> Vec<Listing> {
    for name in ["token-policy-a", "token-policy-b"] {
        harness.create_policy(name).await;
    }
    for name in ["token-ng-a", "token-ng-b"] {
        harness
            .ok(
                "CreateFirewallPolicyV2",
                &json!({ "FirewallPolicyV2Name": name, "FirewallPolicyV2": json!({}) }),
            )
            .await;
    }
    harness
        .shared_rule_group("token-group-a", "STATELESS", 10)
        .await;
    harness
        .shared_rule_group("token-group-b", "STATEFUL", 10)
        .await;

    let policy_arn = harness.shared_policy("token-firewall-policy").await;
    let mut firewall_arn = String::new();
    for name in ["token-fw-a", "token-fw-b"] {
        let created = harness
            .ok(
                "CreateFirewall",
                &json!({
                    "FirewallName": name,
                    "FirewallPolicyArn": policy_arn,
                    "VpcId": "vpc-0123abcd",
                    "SubnetMappings": [{ "SubnetId": format!("subnet-{name}") }],
                }),
            )
            .await;
        firewall_arn = string_at(&created, &["Firewall", "FirewallArn"]).to_string();
    }

    vec![
        Listing { target: "ListFirewalls", required: json!({}) },
        Listing { target: "ListFirewallPolicies", required: json!({}) },
        Listing { target: "ListFirewallPoliciesV2", required: json!({}) },
        Listing { target: "ListRuleGroups", required: json!({}) },
        Listing { target: "ListContextStores", required: json!({}) },
        Listing {
            target: "ListTagsForResource",
            required: json!({ "ResourceArn": policy_arn }),
        },
        Listing {
            target: "ListFlowOperations",
            required: json!({ "FirewallArn": firewall_arn }),
        },
    ]
}

/// The `NextToken` `target` issues for its first page of one, which must be one.
async fn issued_cursor(harness: &Harness, listing: &Listing) -> String {
    let mut request = listing.required.clone();
    request["MaxResults"] = json!(1);
    let page = harness.ok(listing.target, &request).await;
    page.get("NextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!(
                "case {target}: a listing with a second page must issue a cursor, got {page:?}",
                target = listing.target
            )
        })
        .to_string()
}

/// Send `listing` with `token` and require the unissued-token refusal.
async fn assert_refused(harness: &Harness, listing: &Listing, case: &str, token: &str) {
    let mut request = listing.required.clone();
    request["NextToken"] = json!(token);
    let (status, body) = harness.call(listing.target, &request).await;
    let target = listing.target;
    assert_eq!(
        status, 400,
        "case {target} with {case}: expected HTTP 400, got {status} with body {body:?}"
    );
    assert_eq!(
        error_code(&body),
        INVALID_REQUEST,
        "case {target} with {case}: expected {INVALID_REQUEST}, got {body:?}"
    );
    assert_eq!(
        error_message(&body),
        INVALID_NEXT_TOKEN,
        "case {target} with {case}: expected the fixed unissued-token text, got {body:?}"
    );
}

/// RULE: every paginated listing of this service refuses a `NextToken` it did not issue with
/// `InvalidRequestException` and the one fixed sentence for that class.
#[tokio::test]
async fn every_listing_refuses_a_next_token_it_did_not_issue() {
    let harness = Harness::new();
    let listings = listings(&harness).await;

    // Cursors two DIFFERENT listings minted, so every listing can be offered one that is a
    // real cursor of this service and still not its own.
    let policy_cursor = issued_cursor(
        &harness,
        &Listing { target: "ListFirewallPolicies", required: json!({}) },
    )
    .await;
    let rule_group_cursor = issued_cursor(
        &harness,
        &Listing { target: "ListRuleGroups", required: json!({}) },
    )
    .await;

    // The shortest and the longest token `PaginationToken` admits (length 1..4096), both in
    // its character class, so the refusal is the token's provenance and not its size.
    let shortest = "a".to_string();
    let longest = "A".repeat(4096);

    for listing in &listings {
        let foreign = if listing.target == "ListFirewallPolicies" {
            &rule_group_cursor
        } else {
            &policy_cursor
        };
        for (case, token) in [
            ("a base64 token nothing issued", UNISSUED),
            ("the shortest token the model admits", shortest.as_str()),
            ("the longest token the model admits", longest.as_str()),
            ("a cursor another listing of this service issued", foreign.as_str()),
        ] {
            assert_refused(&harness, listing, case, token).await;
        }
    }
}

/// RULE: the refusal is inert — a cursor the listing DID issue resumes from the same place
/// whether or not an unissued token was refused in between, so the walk reaches the same
/// entries in the same order.
#[tokio::test]
async fn a_refused_token_leaves_an_issued_cursor_resuming_from_the_same_place() {
    let harness = Harness::new();
    let names = ["ng-walk-a", "ng-walk-b", "ng-walk-c"];
    for name in names {
        harness
            .ok(
                "CreateFirewallPolicyV2",
                &json!({ "FirewallPolicyV2Name": name, "FirewallPolicyV2": json!({}) }),
            )
            .await;
    }

    /// Walk the next-generation policy listing one entry at a time, refusing `refusals`
    /// unissued tokens before every resumed page, and answer the names it reported in order.
    async fn walk(harness: &Harness, case: &str, refusals: usize) -> Vec<String> {
        let mut seen: Vec<String> = Vec::new();
        let mut next: Option<String> = None;
        loop {
            let request = match &next {
                Some(token) => json!({ "MaxResults": 1, "NextToken": token }),
                None => json!({ "MaxResults": 1 }),
            };
            let page = harness.ok("ListFirewallPoliciesV2", &request).await;
            for entry in page["FirewallPoliciesV2"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: expected a page in {page:?}"))
            {
                seen.push(entry["Name"].as_str().unwrap_or_default().to_string());
            }
            next = page["NextToken"].as_str().map(str::to_string);
            if next.is_none() {
                return seen;
            }
            for _ in 0..refusals {
                let listing = Listing {
                    target: "ListFirewallPoliciesV2",
                    required: json!({ "MaxResults": 1 }),
                };
                assert_refused(harness, &listing, case, UNISSUED).await;
            }
        }
    }

    let clean = walk(&harness, "no refusal in between", 0).await;
    assert_eq!(
        clean,
        names.iter().map(|name| (*name).to_string()).collect::<Vec<String>>(),
        "case no refusal in between: expected every policy once, in name order, got {clean:?}"
    );
    for refusals in [1usize, 3] {
        let case = format!("{refusals} refusals before each resumed page");
        let walked = walk(&harness, &case, refusals).await;
        assert_eq!(
            walked, clean,
            "case {case:?}: a refused token must leave the issued cursor resuming from the same \
             place, got {walked:?}"
        );
    }
}
