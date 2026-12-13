// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage for the ACCOUNT-WIDE repository listing (`ListRepositories`).
//!
//! The rules under test, each asserted over a TABLE of inputs rather than over one
//! recorded example:
//!
//! 1. The listing reports every repository the account holds, across EVERY domain, exactly
//!    once, as the same `RepositorySummary` the domain-scoped reader and `DescribeRepository`
//!    report for that record — so two domains holding a repository of the same name each
//!    appear, told apart by `domainName`.
//! 2. `repositoryPrefix` returns exactly the repositories whose NAME starts with it,
//!    whichever domain holds them.
//! 3. Over every page size the pages cover every match exactly once in the listing's key
//!    order, a non-final page is full, and the last page omits `nextToken`.
//! 4. The listing tracks the store: a repository created appears on the next call and one
//!    deleted is gone from it, with no call of its own needed in between.
//! 5. A `nextToken` this service did not mint FOR THIS LISTING — including one it minted for
//!    a single domain's repository listing — is `ValidationException` (400), not a silently
//!    resolved key.
//!
//! The `Answer`/`emulator`/`call` plumbing lives in the shared `harness` module, and the
//! `create_repository` helper in the lifecycle suite, so this suite keeps only the requests
//! and the rules it is about.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::domain_repository_lifecycle::create_repository;
use crate::harness::{call, create_domain, emulator, Answer, ACCOUNT};

/// `ListRepositories` — the account-wide listing, whose every input member is bound to the
/// query string (`smithy_query(query="operation",operation="ListRepositories")`).
async fn list_account(router: &MultiServiceRouter, query: &str) -> Answer {
    let uri = if query.is_empty() {
        "/v1/repositories".to_string()
    } else {
        format!("/v1/repositories?{query}")
    };
    call(router, "POST", &uri, Some(json!({}))).await
}

/// `ListRepositoriesInDomain` — the domain-scoped listing the account-wide one must agree
/// with on the records they both report.
async fn list_in_domain(router: &MultiServiceRouter, query: &str) -> Answer {
    call(
        router,
        "POST",
        &format!("/v1/domain/repositories?{query}"),
        Some(json!({})),
    )
    .await
}

async fn describe_repository(
    router: &MultiServiceRouter,
    domain: &str,
    repository: &str,
) -> Answer {
    call(
        router,
        "GET",
        &format!("/v1/repository?domain={domain}&repository={repository}"),
        None,
    )
    .await
}

async fn delete_repository(
    router: &MultiServiceRouter,
    domain: &str,
    repository: &str,
) -> Answer {
    call(
        router,
        "DELETE",
        &format!("/v1/repository?domain={domain}&repository={repository}"),
        None,
    )
    .await
}

async fn delete_domain(router: &MultiServiceRouter, domain: &str) -> Answer {
    call(router, "DELETE", &format!("/v1/domain?domain={domain}"), None).await
}

/// Each listed summary reduced to the pair that IDENTIFIES it account-wide: the repository
/// name and the domain holding it. A name alone cannot identify one, which is the point of
/// listing across domains.
fn identities(answer: &Answer) -> Vec<(String, String)> {
    answer
        .body
        .get("repositories")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .map(|entry| {
                    (
                        entry["name"].as_str().unwrap_or_default().to_string(),
                        entry["domainName"].as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The `nextToken` of a listing, or `None` on the last page.
fn next_token(answer: &Answer) -> Option<String> {
    answer
        .body
        .get("nextToken")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The repositories every case here is asserted over: `(domain, repository)` pairs created
/// out of both name order and domain order, so a listing that echoed insertion order, or
/// that walked domain-by-domain, differs from the order rule 1 requires. Two domains hold
/// `shared`, the one name no account-wide listing can identify by name alone.
const SEEDED: &[(&str, &str)] = &[
    ("beta-domain", "mid-1"),
    ("alpha-domain", "zeta-1"),
    ("beta-domain", "shared"),
    ("alpha-domain", "web.api"),
    ("beta-domain", "Alpha_repo"),
    ("alpha-domain", "shared"),
];

/// [`SEEDED`] in the account-wide key order the listing pages over: by repository NAME
/// (byte order, so an upper-case initial sorts first), then by the domain holding it.
fn seeded_in_order() -> Vec<(String, String)> {
    let mut expected: Vec<(String, String)> = SEEDED
        .iter()
        .map(|(domain, repository)| ((*repository).to_string(), (*domain).to_string()))
        .collect();
    expected.sort();
    expected
}

/// Create [`SEEDED`] on a fresh emulator.
async fn given_seeded_account() -> MultiServiceRouter {
    let router = emulator();
    for domain in ["alpha-domain", "beta-domain"] {
        assert_eq!(
            create_domain(&router, domain, None).await.status,
            200,
            "setup: domain {domain:?} must be created"
        );
    }
    for (domain, repository) in SEEDED {
        assert_eq!(
            create_repository(&router, domain, repository, Some("seeded"), &[])
                .await
                .status,
            200,
            "setup: repository {repository:?} in {domain:?} must be created"
        );
    }
    router
}

/// RULE 1: every repository of every domain, exactly once, in the account-wide key order —
/// and each summary is the record `DescribeRepository` reads back for it.
#[tokio::test]
async fn account_listing_reports_every_repository_of_every_domain() {
    let router = given_seeded_account().await;

    let answer = list_account(&router, "").await;
    assert_eq!(
        answer.status, 200,
        "the account-wide listing must answer 200, got {answer:?}"
    );
    assert_eq!(
        identities(&answer),
        seeded_in_order(),
        "expected every repository of every domain exactly once in key order, got {:?}",
        answer.body
    );
    assert!(
        next_token(&answer).is_none(),
        "a single complete page must omit nextToken, got {:?}",
        answer.body
    );

    // Each summary is the projection of the STORED record: the members `RepositorySummary`
    // carries must equal the ones `DescribeRepository` reports for that same repository.
    let listed = answer.body["repositories"]
        .as_array()
        .expect("the listing carries an array")
        .clone();
    for summary in &listed {
        let domain = summary["domainName"].as_str().expect("a domainName");
        let name = summary["name"].as_str().expect("a name");
        let case = format!("{domain}/{name}");
        let described = describe_repository(&router, domain, name).await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: a listed repository must be readable, got {described:?}"
        );
        for member in [
            "name",
            "administratorAccount",
            "domainName",
            "domainOwner",
            "arn",
            "description",
            "createdTime",
        ] {
            assert_eq!(
                summary.get(member),
                described.body["repository"].get(member),
                "case {case:?}: the listed {member} must be the stored one, got {summary:?} \
                 against {:?}",
                described.body
            );
        }
        assert_eq!(
            summary["domainOwner"].as_str(),
            Some(ACCOUNT),
            "case {case:?}: every listed repository is the account's own, got {summary:?}"
        );
    }

    // The account-wide listing and the domain-scoped one report the same records: each
    // domain's slice of the account listing is exactly what that domain's listing returns.
    for domain in ["alpha-domain", "beta-domain"] {
        let in_domain = list_in_domain(&router, &format!("domain={domain}")).await;
        let slice: Vec<(String, String)> = identities(&answer)
            .into_iter()
            .filter(|(_, held_by)| held_by == domain)
            .collect();
        assert_eq!(
            identities(&in_domain),
            slice,
            "case {domain:?}: the two listings must report the same records, got {:?}",
            in_domain.body
        );
    }
}

/// RULE 2: `repositoryPrefix` selects by repository NAME across domains, and nothing else.
#[tokio::test]
async fn account_listing_filters_by_repository_prefix() {
    let router = given_seeded_account().await;

    // `repositoryPrefix` is modelled `@length(min: 2)`, so two characters is the shortest
    // legal prefix; the rows span a prefix shared by two domains, a whole name, a name
    // carrying each punctuation character `RepositoryName` allows, a prefix differing from a
    // held name only in case, and one nothing matches.
    let rows: Vec<(&str, Vec<(&str, &str)>)> = vec![
        (
            "sh",
            vec![("shared", "alpha-domain"), ("shared", "beta-domain")],
        ),
        ("shared", vec![
            ("shared", "alpha-domain"),
            ("shared", "beta-domain"),
        ]),
        ("Al", vec![("Alpha_repo", "beta-domain")]),
        ("Alpha_repo", vec![("Alpha_repo", "beta-domain")]),
        ("al", vec![]),
        ("we", vec![("web.api", "alpha-domain")]),
        ("web.api", vec![("web.api", "alpha-domain")]),
        ("mid-1", vec![("mid-1", "beta-domain")]),
        ("ze", vec![("zeta-1", "alpha-domain")]),
        ("zz", vec![]),
    ];
    for (prefix, expected) in rows {
        let answer = list_account(&router, &format!("repository-prefix={prefix}")).await;
        assert_eq!(
            answer.status, 200,
            "case prefix={prefix:?}: expected 200, got {answer:?}"
        );
        let expected: Vec<(String, String)> = expected
            .iter()
            .map(|(name, domain)| ((*name).to_string(), (*domain).to_string()))
            .collect();
        assert_eq!(
            identities(&answer),
            expected,
            "case prefix={prefix:?}: expected {expected:?}, got {:?}",
            answer.body
        );
    }
}

/// RULE 3: over every page size the pages cover every match exactly once in key order, a
/// non-final page is full, and only the last page omits `nextToken`.
#[tokio::test]
async fn account_listing_pages_cover_every_match_exactly_once() {
    let router = given_seeded_account().await;
    let all = seeded_in_order();

    // `maxResults` is modelled range 1..1000, so the table walks both published bounds, the
    // sizes around the record count, and the absent value (the service's own page size).
    let page_sizes: Vec<Option<i32>> = vec![
        None,
        Some(1),
        Some(2),
        Some(3),
        Some(5),
        Some(6),
        Some(7),
        Some(1000),
    ];
    for size in page_sizes {
        let limit = i64::from(size.unwrap_or(1000));
        let mut collected: Vec<(String, String)> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0;
        loop {
            let mut query = String::new();
            if let Some(size) = size {
                query.push_str(&format!("max-results={size}"));
            }
            if let Some(token) = &token {
                if !query.is_empty() {
                    query.push('&');
                }
                query.push_str(&format!("next-token={token}"));
            }
            let answer = list_account(&router, &query).await;
            assert_eq!(
                answer.status, 200,
                "case maxResults={size:?} page {pages}: expected 200, got {answer:?}"
            );
            let page = identities(&answer);
            token = next_token(&answer);
            let held = i64::try_from(page.len()).expect("a page fits in i64");
            if token.is_some() {
                assert_eq!(
                    held, limit,
                    "case maxResults={size:?} page {pages}: a non-final page must be full, \
                     got {page:?}"
                );
            } else {
                assert!(
                    held <= limit,
                    "case maxResults={size:?} page {pages}: page over the limit, got {page:?}"
                );
            }
            collected.extend(page);
            pages += 1;
            assert!(
                pages <= all.len() + 1,
                "case maxResults={size:?}: paging did not terminate after {pages} pages"
            );
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            collected, all,
            "case maxResults={size:?}: expected every repository exactly once in key order, \
             got {collected:?}"
        );
    }

    // A filtered page is `maxResults` MATCHING repositories, and its cursor tells two
    // same-named repositories of different domains apart.
    let first = list_account(&router, "repository-prefix=sh&max-results=1").await;
    assert_eq!(
        identities(&first),
        vec![("shared".to_string(), "alpha-domain".to_string())],
        "a filtered first page must be full of matches, got {:?}",
        first.body
    );
    let token = next_token(&first).expect("a filtered first page with a match left carries a token");
    let second = list_account(
        &router,
        &format!("repository-prefix=sh&max-results=1&next-token={token}"),
    )
    .await;
    assert_eq!(
        identities(&second),
        vec![("shared".to_string(), "beta-domain".to_string())],
        "the filtered final page must hold the remaining match, got {:?}",
        second.body
    );
    assert!(
        next_token(&second).is_none(),
        "the filtered final page must omit nextToken, got {:?}",
        second.body
    );

    // One past each published `maxResults` bound is refused by the modelled range.
    for out_of_range in ["0", "1001"] {
        let answer = list_account(&router, &format!("max-results={out_of_range}")).await;
        assert_eq!(
            answer.status, 400,
            "case maxResults={out_of_range:?}: outside the modelled 1..1000 range must be \
             refused, got {answer:?}"
        );
    }
}

/// RULE 4: the listing is the store, so a create and a delete show up in it with no further
/// call — including a repository name held by one domain after the other's copy is gone.
#[tokio::test]
async fn account_listing_tracks_create_and_delete() {
    let router = given_seeded_account().await;
    let mut expected = seeded_in_order();

    // (case, the change, the identity it adds or removes)
    let added = ("beta-domain".to_string(), "new-repo".to_string());
    assert_eq!(
        create_repository(&router, &added.0, &added.1, None, &[])
            .await
            .status,
        200,
        "setup: the added repository must be created"
    );
    expected.push((added.1.clone(), added.0.clone()));
    expected.sort();
    assert_eq!(
        identities(&list_account(&router, "").await),
        expected,
        "a created repository must be listed on the next call"
    );

    // One of the two `shared` repositories removed leaves the other, under its own domain.
    assert_eq!(
        delete_repository(&router, "alpha-domain", "shared").await.status,
        200,
        "setup: the repository must be deleted"
    );
    expected.retain(|identity| identity != &("shared".to_string(), "alpha-domain".to_string()));
    let after_delete = list_account(&router, "").await;
    assert_eq!(
        identities(&after_delete),
        expected,
        "a deleted repository must be gone from the listing, got {:?}",
        after_delete.body
    );
    assert_eq!(
        identities(&list_account(&router, "repository-prefix=sh").await),
        vec![("shared".to_string(), "beta-domain".to_string())],
        "the surviving copy keeps its own domain, got {:?}",
        after_delete.body
    );

    // A domain emptied and then deleted takes its repositories out of the account's listing.
    for repository in ["web.api", "zeta-1"] {
        assert_eq!(
            delete_repository(&router, "alpha-domain", repository)
                .await
                .status,
            200,
            "setup: repository {repository:?} must be deleted"
        );
    }
    assert_eq!(
        delete_domain(&router, "alpha-domain").await.status,
        200,
        "setup: the emptied domain must be deleted"
    );
    expected.retain(|(_, domain)| domain != "alpha-domain");
    let after_domain = list_account(&router, "").await;
    assert_eq!(
        identities(&after_domain),
        expected,
        "a deleted domain's repositories must be gone from the listing, got {:?}",
        after_domain.body
    );

    // An account holding no repository at all answers with an empty listing, not a refusal.
    for (domain, repository) in [
        ("beta-domain", "mid-1"),
        ("beta-domain", "shared"),
        ("beta-domain", "Alpha_repo"),
        ("beta-domain", "new-repo"),
    ] {
        assert_eq!(
            delete_repository(&router, domain, repository).await.status,
            200,
            "setup: repository {repository:?} must be deleted"
        );
    }
    let empty = list_account(&router, "").await;
    assert_eq!(
        (empty.status, identities(&empty), next_token(&empty)),
        (200, Vec::new(), None),
        "an account holding no repository must answer an empty listing, got {empty:?}"
    );
}

/// RULE 5: only a cursor this service minted FOR THIS listing resolves; anything else is a
/// 400 `ValidationException` rather than a silently resolved key or an empty page.
#[tokio::test]
async fn account_listing_refuses_a_foreign_next_token() {
    let router = given_seeded_account().await;

    // A cursor the account-wide listing minted, and one the domain-scoped listing minted:
    // each resolves only in the listing that issued it.
    let account_token = next_token(&list_account(&router, "max-results=1").await)
        .expect("a first page of six carries a nextToken");
    let domain_token = next_token(&list_in_domain(&router, "domain=beta-domain&max-results=1").await)
        .expect("a first page of three carries a nextToken");

    // (case, the token, the listing it is presented to, whether it resolves)
    let rows: Vec<(&str, &str, bool)> = vec![
        ("a token this service never issued", "not-a-token", false),
        // Well-formed hex that decodes to a real key name ("shared") but carries no cursor
        // marker: only tokens this service minted resolve.
        ("unmarked hex of a real key", "736861726564", false),
        ("a cursor of one domain's listing", domain_token.as_str(), false),
        ("this listing's own cursor", account_token.as_str(), true),
    ];
    for (case, token, resolves) in rows {
        let answer = list_account(&router, &format!("next-token={token}")).await;
        if resolves {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: this listing's own cursor must resolve, got {answer:?}"
            );
            assert_eq!(
                identities(&answer),
                seeded_in_order()[1..].to_vec(),
                "case {case:?}: the cursor must resume after the first record, got {:?}",
                answer.body
            );
        } else {
            assert_eq!(
                (answer.status, answer.code()),
                (400, "ValidationException".to_string()),
                "case {case:?}: a foreign nextToken must be refused, got {answer:?}"
            );
        }
    }

    // The mirror: the account-wide cursor is foreign to a single domain's listing.
    let wrong_listing = list_in_domain(
        &router,
        &format!("domain=beta-domain&next-token={account_token}"),
    )
    .await;
    assert_eq!(
        (wrong_listing.status, wrong_listing.code()),
        (400, "ValidationException".to_string()),
        "an account-wide cursor must not resolve in a domain's listing, got {wrong_listing:?}"
    );
}
