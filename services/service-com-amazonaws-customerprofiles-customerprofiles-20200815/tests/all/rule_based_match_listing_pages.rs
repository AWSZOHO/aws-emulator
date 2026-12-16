// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what `ListRuleBasedMatches` reports and how it pages it.
//!
//! The rules under test:
//!
//! * the listing reports exactly the `MatchId`s of the rule-based match groups the domain's
//!   own profiles form under its `MatchingRules` — one id per group, whatever the group
//!   holds, and none for a profile nothing else matches — so every id it reports addresses a
//!   group `GetSimilarProfiles` answers for, and reading it changes nothing a later caller
//!   sees;
//! * the listing is paged like every other listing of this service: a page holds at most
//!   `MaxResults` ids in ascending order, a page that hands back a `NextToken` is full, that
//!   token resumes exactly where the page stopped, the last page hands back none, and a token
//!   this read never issued is refused.
//!
//! The group membership itself is pinned by `tests/all/rule_based_match_groups.rs`, and the
//! listing's refusals by `tests/all/rule_based_match_listing_refusals.rs`; what is asserted
//! here is the set of ids the listing reports and the walk over it. Every case goes through
//! the real router, so what is asserted is the wire behaviour a client sees. The HTTP
//! plumbing and the create helpers are this crate's one test harness, in
//! `tests/all/domain_profile_lifecycle.rs`.

use serde_json::{json, Value};

use crate::domain_profile_lifecycle::{error_code, error_message, Emulator};

/// The match type whose groups the domain's own `MatchingRules` describe
/// (`smithy_query(query="shape", shape="MatchType")`).
const RULE_BASED: &str = "RULE_BASED_MATCHING";

/// `CreateDomain` with rule-based matching enabled on one attribute, asserting it succeeded.
///
/// The matching is configured by the call that CREATES the domain, so its rule is in place
/// for the reads that follow and nothing has to be waited for.
async fn create_matching_domain(emulator: &Emulator, domain: &str) {
    let (status, body) = emulator
        .post(
            &format!("/domains/{domain}"),
            json!({
                "DefaultExpirationDays": 90,
                "RuleBasedMatching": {
                    "Enabled": true,
                    "MatchingRules": [{ "Rule": ["EmailAddress"] }],
                },
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {domain:?}: expected CreateDomain 200, got {status} {body:?}"
    );
}

/// `ListRuleBasedMatches`: `GET /domains/{DomainName}/profiles/ruleBasedMatches`.
async fn rule_based_matches(emulator: &Emulator, domain: &str, query: &str) -> (u16, Value) {
    emulator
        .send(
            "GET",
            &format!("/domains/{domain}/profiles/ruleBasedMatches{query}"),
            None,
        )
        .await
}

/// The `MatchIds` one page of the listing reports, in the order the page carries them.
fn page_match_ids(body: &Value) -> Vec<String> {
    body.get("MatchIds")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|id| id.as_str().unwrap_or_default().to_string())
        .collect()
}

/// The `NextToken` a page hands back, or `None` for the last page.
fn next_token(body: &Value) -> Option<String> {
    body.get("NextToken")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// `GetSimilarProfiles` for one search key: `POST /domains/{DomainName}/matches`.
async fn similar(emulator: &Emulator, domain: &str, search_key: &str, search_value: &str) -> Value {
    let (status, body) = emulator
        .post(
            &format!("/domains/{domain}/matches"),
            json!({
                "MatchType": RULE_BASED,
                "SearchKey": search_key,
                "SearchValue": search_value,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {search_key}={search_value}: expected GetSimilarProfiles 200, got {status} {body:?}"
    );
    body
}

/// The `ProfileIds` a group answer carries, ascending.
fn members(body: &Value) -> Vec<String> {
    let mut ids: Vec<String> = body
        .get("ProfileIds")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|id| id.as_str().unwrap_or_default().to_string())
        .collect();
    ids.sort();
    ids
}

/// The `MatchId` a group answer names, or the empty string when it names none.
fn match_id(body: &Value) -> String {
    body.get("MatchId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Seed `domain` with one group of profiles per entry of `group_sizes`, each group agreeing
/// on an email address of its own, plus ONE profile no other profile matches. Returns the
/// members of each group, ascending.
async fn seed_groups(emulator: &Emulator, domain: &str, group_sizes: &[usize]) -> Vec<Vec<String>> {
    let mut groups = Vec::new();
    for (index, size) in group_sizes.iter().enumerate() {
        let mut group = Vec::new();
        for _ in 0..*size {
            group.push(
                emulator
                    .create_profile(
                        domain,
                        json!({ "EmailAddress": format!("group{index}@example.com") }),
                    )
                    .await,
            );
        }
        group.sort();
        groups.push(group);
    }
    // The profile nothing else matches: one profile is not a group of similar profiles, so no
    // id of the listing may stand for it.
    emulator
        .create_profile(domain, json!({ "EmailAddress": "alone@example.com" }))
        .await;
    groups
}

/// RULE: the listing reports one `MatchId` per rule-based group of the domain's own profiles
/// and none for a profile nothing else matches, every id it reports addresses the group
/// `GetSimilarProfiles` answers for, and two reads of unchanged state report the same ids.
///
/// The rows differ in what the rule generalises over: how many groups the domain's profiles
/// form and how many profiles each group holds — from a domain whose only profile matches
/// nothing up to several groups of differing sizes.
#[tokio::test]
async fn the_listing_reports_one_match_id_per_derived_group() {
    let emulator = Emulator::new();

    // (case, the size of each group the domain's profiles form)
    let rows: Vec<(&str, Vec<usize>)> = vec![
        ("a domain whose only profile matches nothing", vec![]),
        ("one pair", vec![2]),
        ("two pairs", vec![2, 2]),
        ("a pair beside a trio", vec![2, 3]),
        ("five pairs", vec![2; 5]),
    ];

    for (row, (case, group_sizes)) in rows.iter().enumerate() {
        let domain = format!("listdom{row}");
        create_matching_domain(&emulator, &domain).await;
        let groups = seed_groups(&emulator, &domain, group_sizes).await;

        let (status, body) = rule_based_matches(&emulator, &domain, "").await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the listing to be served, got {status} {body:?}"
        );
        let listed = page_match_ids(&body);
        assert_eq!(
            listed.len(),
            groups.len(),
            "case {case:?}: expected one id per group ({}), got {listed:?}",
            groups.len()
        );
        assert_eq!(
            next_token(&body),
            None,
            "case {case:?}: a complete listing hands back no NextToken, got {:?}",
            next_token(&body)
        );

        // Every group the domain's profiles form is reported, and the id reported for it
        // addresses that same group through the read beside this listing.
        for group in &groups {
            let by_profile = similar(&emulator, &domain, "ProfileId", &group[0]).await;
            let id = match_id(&by_profile);
            assert!(
                listed.contains(&id),
                "case {case:?}: expected the listing to report the group of {:?} as {id:?}, got \
                 {listed:?}",
                group[0]
            );
            let by_match = similar(&emulator, &domain, "MatchId", &id).await;
            assert_eq!(
                &members(&by_match),
                group,
                "case {case:?}: expected the id {id:?} to address {group:?}, got {:?}",
                members(&by_match)
            );
        }

        // The listing is a report: reading it leaves what a later caller sees unchanged.
        let (status, again) = rule_based_matches(&emulator, &domain, "").await;
        assert_eq!(
            (status, page_match_ids(&again)),
            (200, listed.clone()),
            "case {case:?}: expected the second read to report the same ids {listed:?}, got \
             {status} {again:?}"
        );
    }
}

/// RULE: a page of the listing holds at most `MaxResults` ids in ascending order, a page that
/// hands back a `NextToken` is full, that token resumes where the page stopped, and the walk
/// over the pages reports every id exactly once.
///
/// The rows differ along the page size the walk is driven at, from one id per page up to a
/// size the whole listing fits in, including the modelled ceiling of `MaxResults`
/// (`maxSize100`, `@range` min 1 max 100, per `smithy_query(query="operation",
/// operation="ListRuleBasedMatches")`).
#[tokio::test]
async fn pages_of_the_listing_walk_every_match_id_exactly_once() {
    let emulator = Emulator::new();
    create_matching_domain(&emulator, "walkdom").await;
    let groups = seed_groups(&emulator, "walkdom", &[2; 7]).await;

    let (status, body) = rule_based_matches(&emulator, "walkdom", "").await;
    assert_eq!(status, 200, "setup: got {status} {body:?}");
    let whole = page_match_ids(&body);
    assert_eq!(
        whole.len(),
        groups.len(),
        "setup: expected one id per group ({}), got {whole:?}",
        groups.len()
    );

    for page_size in [1usize, 2, 3, 7, 100] {
        let mut walked: Vec<String> = Vec::new();
        let mut query = format!("?max-results={page_size}");
        loop {
            let (status, page) = rule_based_matches(&emulator, "walkdom", &query).await;
            assert_eq!(
                status, 200,
                "case {page_size}: expected a page to be served, got {status} {page:?}"
            );
            let ids = page_match_ids(&page);
            assert!(
                ids.len() <= page_size,
                "case {page_size}: a page holds at most {page_size} ids, got {ids:?}"
            );
            walked.extend(ids.iter().cloned());
            match next_token(&page) {
                Some(token) => {
                    assert_eq!(
                        ids.len(),
                        page_size,
                        "case {page_size}: a page handing back a token is full, got {ids:?}"
                    );
                    query = format!("?max-results={page_size}&next-token={token}");
                }
                None => break,
            }
        }
        assert_eq!(
            walked, whole,
            "case {page_size}: expected the walk to report every id exactly once in the \
             listing's order {whole:?}, got {walked:?}"
        );
        let mut ascending = walked.clone();
        ascending.sort();
        assert_eq!(
            walked, ascending,
            "case {page_size}: expected the walk to be ascending, got {walked:?}"
        );
    }

    // A token this read never issued names no page of it, so it is refused rather than read
    // as a position of the caller's choosing.
    for (case, token) in [
        ("a token of the right shape this read never issued", "00ff00ff"),
        ("a token that is not even hexadecimal", "not-a-token"),
    ] {
        let (status, body) =
            rule_based_matches(&emulator, "walkdom", &format!("?next-token={token}")).await;
        assert_eq!(
            (status, error_code(&body)),
            (400, "BadRequestException"),
            "case {case:?}: expected 400 BadRequestException, got {status} {body:?}"
        );
        assert_eq!(
            error_message(&body),
            "ListRuleBasedMatches failed due to the nextToken or the maxResults is invalid",
            "case {case:?}: expected the service's wording, got {:?}",
            error_message(&body)
        );
    }
}
