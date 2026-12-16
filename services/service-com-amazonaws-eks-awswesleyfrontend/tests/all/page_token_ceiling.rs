// SPDX-License-Identifier: CC0-1.0

//! The ceiling this API applies to a page token a request carries, driven over the wire
//! through the same `MultiServiceRouter` the production binary mounts
//! (`tests/all/wire.rs`).
//!
//! The rule under test: **a `nextToken` longer than 512 characters is refused 400
//! `InvalidParameterException` with the sentence this API states for that parameter —
//! "The nextToken parameter should not be greater than 512 characters." — whichever
//! listing it was sent to and wherever the member travels, and before the service asks
//! whether the token is one it issued.** A token AT the ceiling is not refused for its
//! length: it is judged on whether the listing minted it, which is the other refusal and
//! the other sentence.
//!
//! The add-on listing is the one whose OWN token is past that ceiling, which is why a
//! bounded page of it cannot be resumed: the suite asserts that a one-add-on page leaves
//! a token, that sending that token back earns the ceiling sentence, and that the unpaged
//! listing still reports every add-on the cluster holds.
//!
//! The rows span what the rule generalises over: the LISTING the token is sent to (one
//! bound region-wide, three bound on a cluster, one addressed entirely by its query
//! string, and one that carries the member in its BODY rather than in the query string),
//! the LENGTH of the token (one character past the ceiling, far past it, and the add-on
//! listing's own token), and what else the request carries beside it.

use service_com_amazonaws_eks_awswesleyfrontend::state::{
    encode_addon_page_token, next_token_too_long_message, MAX_NEXT_TOKEN_LEN,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::addon_lifecycle::create_addon;
use crate::cluster_lifecycle::{create, describe_when_active, minimal_request, REGION};
use crate::wire::{call, emulator, encode_label, error_code, Answer};

/// The class and status such a refusal carries: a value the caller handed in that cannot
/// be carried at all is a malformed PARAMETER.
const MALFORMED_PARAMETER: &str = "InvalidParameterException";
const MALFORMED_PARAMETER_STATUS: u16 = 400;

/// A principal ARN, for the listing bound on one.
fn principal_arn() -> String {
    "arn:aws:iam::000000000000:role/eksAccessRole".to_string()
}

/// A cluster whose clock has carried it to `ACTIVE`.
async fn active_cluster(router: &MultiServiceRouter, name: &str) {
    let created = create(router, &minimal_request(name)).await;
    assert_eq!(
        created.status, 200,
        "setup: creating the cluster {name:?} must succeed, got {created:?}"
    );
    describe_when_active(router, name).await;
}

/// `GET <path>?<query>`.
async fn listed(router: &MultiServiceRouter, path: &str, query: &str) -> Answer {
    let uri = if query.is_empty() {
        path.to_string()
    } else {
        format!("{path}?{query}")
    };
    call(router, REGION, "GET", &uri, "").await
}

/// Every way the ceiling's refusal is this API's own: the class, the status, the
/// sentence, and that nothing of the request reaches it.
fn assert_ceiling_refusal(case: &str, token: &str, answer: &Answer) {
    assert_eq!(
        (answer.status, error_code(answer).as_str()),
        (MALFORMED_PARAMETER_STATUS, MALFORMED_PARAMETER),
        "case {case:?}: a token past the ceiling is a malformed parameter, got {answer:?}"
    );
    let reported = answer.message();
    assert_eq!(
        reported,
        next_token_too_long_message(),
        "case {case:?}: expected this API's page-token ceiling sentence, got {reported:?}"
    );
    assert!(
        !reported.contains(token),
        "case {case:?}: the sentence must not echo the rejected token, got {reported:?}"
    );
}

#[tokio::test]
async fn a_page_token_past_the_ceiling_is_refused_whichever_listing_takes_it() {
    const CLUSTER: &str = "page-token-ceiling";
    let router = emulator();
    active_cluster(&router, CLUSTER).await;

    let cluster_path = |suffix: &str| format!("/clusters/{}{suffix}", encode_label(CLUSTER));
    // The listings this rule is asserted over: one bound region-wide, three bound on a
    // cluster — one of them on a principal inside it — and one addressed entirely by its
    // query string.
    let listings: Vec<(&str, String)> = vec![
        ("ListClusters", "/clusters".to_owned()),
        ("ListAddons", cluster_path("/addons")),
        ("ListNodegroups", cluster_path("/node-groups")),
        (
            "ListPodIdentityAssociations",
            cluster_path("/pod-identity-associations"),
        ),
        (
            "ListAssociatedAccessPolicies",
            format!(
                "/clusters/{}/access-entries/{}/access-policies",
                encode_label(CLUSTER),
                encode_label(&principal_arn())
            ),
        ),
        ("DescribeClusterVersions", "/cluster-versions".to_owned()),
    ];

    // The tokens: one character past the ceiling, far past it, and a token the add-on
    // listing really mints — which is past the ceiling by construction.
    let tokens: Vec<(&str, String)> = vec![
        (
            "one character past the ceiling",
            "9".repeat(MAX_NEXT_TOKEN_LEN + 1),
        ),
        ("far past the ceiling", "a".repeat(4 * MAX_NEXT_TOKEN_LEN)),
        (
            "a token the add-on listing minted",
            encode_addon_page_token("coredns"),
        ),
    ];

    // What else the request carries beside the token: nothing, and a page size at each
    // end of the modelled range.
    let rest = ["", "maxResults=1", "maxResults=100"];

    for (operation, path) in &listings {
        for (form, token) in &tokens {
            for carried in rest {
                let case = format!("{operation} / {form} / alongside {carried:?}");
                let query = if carried.is_empty() {
                    format!("nextToken={token}")
                } else {
                    format!("{carried}&nextToken={token}")
                };
                let answer = listed(&router, path, &query).await;
                assert_ceiling_refusal(&case, token, &answer);
            }
        }
    }

    // A token AT the ceiling is judged on whether the listing minted it instead: still a
    // malformed parameter, but NOT in the ceiling's sentence — which is the boundary of
    // this rule.
    let at_the_ceiling = "9".repeat(MAX_NEXT_TOKEN_LEN);
    for (operation, path) in &listings {
        let answer = listed(&router, path, &format!("nextToken={at_the_ceiling}")).await;
        assert_ne!(
            answer.message(),
            next_token_too_long_message(),
            "case {operation:?}: a token at the ceiling is not refused for its length, got \
             {answer:?}"
        );
    }
}

#[tokio::test]
async fn the_body_bound_page_token_is_held_to_the_same_ceiling() {
    const CLUSTER: &str = "page-token-ceiling-body";
    let router = emulator();
    active_cluster(&router, CLUSTER).await;

    // `ListInsights` carries `nextToken` in its BODY rather than in the query string
    // (`smithy_query(query="operation",operation="ListInsights")`), so it is the row that
    // shows the ceiling holding wherever the member travels.
    let path = format!("/clusters/{}/insights", encode_label(CLUSTER));
    for (case, token) in [
        (
            "one character past the ceiling",
            "9".repeat(MAX_NEXT_TOKEN_LEN + 1),
        ),
        (
            "a token the add-on listing minted",
            encode_addon_page_token("coredns"),
        ),
    ] {
        let answer = call(
            &router,
            REGION,
            "POST",
            &path,
            &serde_json::json!({ "nextToken": token }).to_string(),
        )
        .await;
        assert_ceiling_refusal(case, &token, &answer);
    }

    // The boundary: a token at the ceiling is judged on whether this listing minted it.
    let answer = call(
        &router,
        REGION,
        "POST",
        &path,
        &serde_json::json!({ "nextToken": "9".repeat(MAX_NEXT_TOKEN_LEN) }).to_string(),
    )
    .await;
    assert_ne!(
        answer.message(),
        next_token_too_long_message(),
        "case a token at the ceiling: it is not refused for its length, got {answer:?}"
    );
}

#[tokio::test]
async fn the_addon_listings_own_token_is_past_the_ceiling_so_the_listing_is_read_unpaged() {
    const CLUSTER: &str = "page-token-ceiling-addons";
    let router = emulator();
    active_cluster(&router, CLUSTER).await;

    // Three add-ons, so a page of one leaves a token to send back.
    let mut installed = ["vpc-cni", "coredns", "aws-ebs-csi-driver"].map(str::to_owned);
    for addon in &installed {
        let created = create_addon(
            &router,
            CLUSTER,
            &serde_json::json!({ "addonName": addon }),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "setup: installing {addon:?} must succeed, got {created:?}"
        );
    }
    installed.sort();

    let path = format!("/clusters/{}/addons", encode_label(CLUSTER));
    for page_size in [1, 2] {
        let page = listed(&router, &path, &format!("maxResults={page_size}")).await;
        assert_eq!(
            page.status, 200,
            "case a page of {page_size}: expected it served, got {page:?}"
        );
        let token = page.body["nextToken"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case a page of {page_size}: a bounded page must leave a token, got {page:?}")
            })
            .to_owned();
        assert!(
            token.len() > MAX_NEXT_TOKEN_LEN,
            "case a page of {page_size}: this listing's token is wider than the ceiling, got \
             {} characters",
            token.len()
        );
        let resent = listed(
            &router,
            &path,
            &format!("maxResults={page_size}&nextToken={token}"),
        )
        .await;
        assert_ceiling_refusal(&format!("a page of {page_size}, resumed"), &token, &resent);
    }

    // And the listing read UNPAGED reports every add-on the cluster holds, with no token
    // of its own — which is how a caller walks it.
    for query in ["", "maxResults=100", "maxResults=3"] {
        let whole = listed(&router, &path, query).await;
        let names: Vec<String> = whole.body["addons"]
            .as_array()
            .unwrap_or_else(|| panic!("case {query:?}: expected an addons list, got {whole:?}"))
            .iter()
            .filter_map(|name| name.as_str().map(str::to_owned))
            .collect();
        assert_eq!(
            names,
            installed.to_vec(),
            "case {query:?}: expected every add-on the cluster holds, got {names:?}"
        );
        assert!(
            whole.body["nextToken"].is_null(),
            "case {query:?}: a listing with nothing left carries no token, got {whole:?}"
        );
    }
}
