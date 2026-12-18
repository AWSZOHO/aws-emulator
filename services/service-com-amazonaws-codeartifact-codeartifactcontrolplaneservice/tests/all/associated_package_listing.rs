// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage for `ListAssociatedPackages`: which of a domain's packages one
//! package group is associated with.
//!
//! Every case drives real `restJson1` requests through the `MultiServiceRouter` the
//! production emulator serves with, so what is asserted here is the wire behaviour a
//! CodeArtifact client sees.
//!
//! The rules under test, each asserted over a TABLE rather than one example:
//!
//! 1. A group's associated packages are the DISTINCT packages the domain's repositories
//!    hold whose package path that group's pattern matches more closely than any other
//!    group's pattern — the same relation `GetAssociatedPackageGroup` reports from the
//!    package's side, so the two operations always agree. The package group is a
//!    domain-level resource, so a coordinate held by two repositories is ONE associated
//!    package.
//! 2. `associationType` is `STRONG` where the pattern covers whole components of the
//!    package's path and `WEAK` where its literal stops inside one.
//! 3. Because the relation is derived from the patterns held at the call, deleting a group
//!    hands its packages to the next group up, and creating one takes them back.
//! 4. `preview` answers for a pattern the domain holds no group under — "a list of packages
//!    that would be associated with a package group, even if it does not exist"
//!    (`ListAssociatedPackagesRequest$preview`) — and without it such a pattern is
//!    `ResourceNotFoundException` (404).
//! 5. The listing is paginated in a stable order: the pages of a `maxResults`-capped walk
//!    concatenate to the single-call answer, the last page carries no `nextToken`, and a
//!    token another listing minted is refused.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::domain_repository_lifecycle::create_repository;
use crate::harness::{call, create_domain, emulator, Answer};
use crate::package_group_hierarchy::{create_package_group, ROOT};

/// `ListAssociatedPackages`: every input is `httpQuery`-bound.
async fn list_associated_packages(
    router: &MultiServiceRouter,
    domain: &str,
    package_group: &str,
    max_results: Option<i32>,
    next_token: Option<&str>,
    preview: Option<bool>,
) -> Answer {
    let mut uri = format!("/v1/list-associated-packages?domain={domain}&package-group={package_group}");
    if let Some(max_results) = max_results {
        uri.push_str(&format!("&max-results={max_results}"));
    }
    if let Some(next_token) = next_token {
        uri.push_str(&format!("&next-token={next_token}"));
    }
    if let Some(preview) = preview {
        uri.push_str(&format!("&preview={preview}"));
    }
    call(router, "GET", &uri, None).await
}

/// `ListAssociatedPackages` with no paging and no preview — the plain listing of one group.
async fn associated_packages(
    router: &MultiServiceRouter,
    domain: &str,
    package_group: &str,
) -> Answer {
    list_associated_packages(router, domain, package_group, None, None, None).await
}

/// `GetAssociatedPackageGroup`, the same relation read from the package's side.
async fn associated_group(
    router: &MultiServiceRouter,
    domain: &str,
    format: &str,
    namespace: Option<&str>,
    package: &str,
) -> Answer {
    let namespace = namespace
        .map(|namespace| format!("&namespace={namespace}"))
        .unwrap_or_default();
    call(
        router,
        "GET",
        &format!(
            "/v1/get-associated-package-group?domain={domain}&format={format}{namespace}\
             &package={package}"
        ),
        None,
    )
    .await
}

/// `DeletePackageGroup`: both the domain and the pattern are `httpQuery`-bound.
async fn delete_package_group(
    router: &MultiServiceRouter,
    domain: &str,
    package_group: &str,
) -> Answer {
    call(
        router,
        "DELETE",
        &format!("/v1/package-group?domain={domain}&package-group={package_group}"),
        None,
    )
    .await
}

/// `PutPackageOriginConfiguration`, which creates a version-less package record — the
/// cheapest way to make a repository hold one package coordinate.
async fn given_package(
    router: &MultiServiceRouter,
    domain: &str,
    repository: &str,
    format: &str,
    namespace: Option<&str>,
    package: &str,
) {
    let namespace_query = namespace
        .map(|namespace| format!("&namespace={namespace}"))
        .unwrap_or_default();
    let created = call(
        router,
        "POST",
        &format!(
            "/v1/package?domain={domain}&repository={repository}&format={format}\
             {namespace_query}&package={package}"
        ),
        Some(json!({ "restrictions": { "publish": "ALLOW", "upstream": "BLOCK" } })),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "setup: {format}/{namespace:?}/{package} must be created in {repository}, got {created:?}"
    );
}

/// One associated package as a client reads it off the answer.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Clone)]
struct Reported {
    format: String,
    /// `""` where the answer carries no `namespace` member, which is how a format with no
    /// namespace component reports.
    namespace: String,
    package: String,
    association_type: String,
}

/// Every `packages` entry of a successful answer, in the order the answer lists them.
fn reported(answer: &Answer, case: &str) -> Vec<Reported> {
    let packages = answer.body["packages"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a packages array, got {answer:?}"));
    packages
        .iter()
        .map(|package| Reported {
            format: member(package, "format", case),
            namespace: package
                .get("namespace")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            package: member(package, "package", case),
            association_type: member(package, "associationType", case),
        })
        .collect()
}

/// One required member of a reported package.
fn member(package: &Value, name: &str, case: &str) -> String {
    package
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a {name} in {package:?}"))
        .to_string()
}

/// One package to seed, and the group it belongs to once every group below exists.
#[derive(Debug)]
struct PackageRow {
    format: &'static str,
    namespace: Option<&'static str>,
    package: &'static str,
    /// The repositories of the domain that hold this coordinate. A row naming two is what
    /// makes rule 1's de-duplication observable.
    repositories: &'static [&'static str],
    /// The pattern this package associates with, written out by hand from the pattern
    /// paths rather than computed, so the expectation does not restate the handler.
    expected_group: &'static str,
    /// `STRONG` where that pattern covers whole components of the package's path.
    expected_type: &'static str,
}

/// The repositories the rows are seeded into.
const PRIMARY: &str = "primary";
const MIRROR: &str = "mirror";

/// The package groups every case is resolved against, beside the root group the domain is
/// created with. The patterns differ along the format segment, the depth, and the
/// terminator that decides how each matches (`*` and `~` relative, `$` exact).
const GROUPS: &[&str] = &[
    "/npm/*",
    "/npm/@scope/*",
    "/npm/@scope/pinned$",
    "/npm/@scope-tools~",
    "/maven/com.example/*",
];

/// The package table. Rows differ along what rule 1 generalises over: the FORMAT (npm with
/// and without a namespace, maven, pypi), whether the path carries a namespace component,
/// which terminator matched it, whether the match covers whole components (rule 2), how
/// many repositories hold the coordinate, and whether any created group matches it at all.
const PACKAGES: &[PackageRow] = &[
    // An exact pattern names this one package and beats both relative patterns above it.
    PackageRow {
        format: "npm",
        namespace: Some("@scope"),
        package: "pinned",
        repositories: &[PRIMARY],
        expected_group: "/npm/@scope/pinned$",
        expected_type: "STRONG",
    },
    // Held by BOTH repositories, and reported once: the group is a domain-level resource.
    PackageRow {
        format: "npm",
        namespace: Some("@scope"),
        package: "widget",
        repositories: &[PRIMARY, MIRROR],
        expected_group: "/npm/@scope/*",
        expected_type: "STRONG",
    },
    // A namespace no group's literal is a prefix of falls back to the format group.
    PackageRow {
        format: "npm",
        namespace: Some("@other"),
        package: "gadget",
        repositories: &[MIRROR],
        expected_group: "/npm/*",
        expected_type: "STRONG",
    },
    // An npm package with no scope at all: its path is `/npm/<name>`.
    PackageRow {
        format: "npm",
        namespace: None,
        package: "left-pad",
        repositories: &[PRIMARY],
        expected_group: "/npm/*",
        expected_type: "STRONG",
    },
    // A `~` pattern matches every path carrying its literal as a prefix, so a
    // SUB-namespace matches — on part of that component only, hence WEAK (rule 2).
    PackageRow {
        format: "npm",
        namespace: Some("@scope-tools-ui"),
        package: "button",
        repositories: &[PRIMARY],
        expected_group: "/npm/@scope-tools~",
        expected_type: "WEAK",
    },
    // The same group matched on the namespace it actually names — a whole component.
    PackageRow {
        format: "npm",
        namespace: Some("@scope-tools"),
        package: "cli",
        repositories: &[MIRROR],
        expected_group: "/npm/@scope-tools~",
        expected_type: "STRONG",
    },
    // A maven package's namespace is its groupId.
    PackageRow {
        format: "maven",
        namespace: Some("com.example"),
        package: "library",
        repositories: &[PRIMARY],
        expected_group: "/maven/com.example/*",
        expected_type: "STRONG",
    },
    // A sibling groupId the `/maven/com.example/*` literal is NOT a prefix of: only the
    // root group matches it.
    PackageRow {
        format: "maven",
        namespace: Some("com.example.sub"),
        package: "module",
        repositories: &[PRIMARY],
        expected_group: ROOT,
        expected_type: "STRONG",
    },
    // A format no created group names at all.
    PackageRow {
        format: "pypi",
        namespace: None,
        package: "requests",
        repositories: &[PRIMARY],
        expected_group: ROOT,
        expected_type: "STRONG",
    },
];

/// How one row reports once the listing finds it.
fn expected_report(row: &PackageRow) -> Reported {
    Reported {
        format: row.format.to_string(),
        namespace: row.namespace.unwrap_or_default().to_string(),
        package: row.package.to_string(),
        association_type: row.expected_type.to_string(),
    }
}

/// Every row that associates with `pattern`, as the listing must report them.
fn expected_for(pattern: &str) -> Vec<Reported> {
    let mut rows: Vec<Reported> = PACKAGES
        .iter()
        .filter(|row| row.expected_group == pattern)
        .map(expected_report)
        .collect();
    rows.sort();
    rows
}

/// `reported`, sorted — for comparing the CONTENT of an answer independently of the key
/// order the pagination rule pins separately.
fn reported_set(answer: &Answer, case: &str) -> Vec<Reported> {
    let mut rows = reported(answer, case);
    rows.sort();
    rows
}

/// The domain, its two repositories, the groups and every row of [`PACKAGES`].
async fn given_domain(router: &MultiServiceRouter, domain: &str) {
    assert_eq!(
        create_domain(router, domain, None).await.status,
        200,
        "setup: CreateDomain {domain} must succeed"
    );
    for repository in [PRIMARY, MIRROR] {
        let created = create_repository(router, domain, repository, None, &[]).await;
        assert_eq!(
            created.status, 200,
            "setup: CreateRepository {repository} must succeed, got {created:?}"
        );
    }
    for pattern in GROUPS {
        let created = create_package_group(router, domain, pattern, None, None).await;
        assert_eq!(
            created.status, 200,
            "setup: CreatePackageGroup {pattern} must succeed, got {created:?}"
        );
    }
    for row in PACKAGES {
        for repository in row.repositories {
            given_package(
                router,
                domain,
                repository,
                row.format,
                row.namespace,
                row.package,
            )
            .await;
        }
    }
}

/// RULES 1 and 2 over the whole table: each group reports exactly the packages whose path
/// it matches most closely, each with the strength of that match, and a coordinate two
/// repositories hold is reported once.
#[tokio::test]
async fn a_group_lists_the_domain_packages_it_is_most_closely_associated_with() {
    let router = emulator();
    let domain = "assoc-pkg-listing";
    given_domain(&router, domain).await;

    for pattern in GROUPS.iter().chain(std::iter::once(&ROOT)) {
        let answer = associated_packages(&router, domain, pattern).await;
        assert_eq!(
            answer.status, 200,
            "case {pattern:?}: expected 200, got {answer:?}"
        );
        assert_eq!(
            reported_set(&answer, pattern),
            expected_for(pattern),
            "case {pattern:?}: expected the packages this pattern matches most closely, got {answer:?}"
        );
        assert!(
            answer.body.get("nextToken").is_none(),
            "case {pattern:?}: one page holds every match, so no nextToken is owed, got {answer:?}"
        );
    }

    // RULE 1, the same relation read from the package's side: the group a package resolves
    // to is the group whose listing carries it.
    for row in PACKAGES {
        let case = format!("{}/{:?}/{}", row.format, row.namespace, row.package);
        let answer = associated_group(&router, domain, row.format, row.namespace, row.package).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected 200 from GetAssociatedPackageGroup, got {answer:?}"
        );
        assert_eq!(
            answer.group()["pattern"].as_str(),
            Some(row.expected_group),
            "case {case:?}: expected the group whose listing carries it, got {answer:?}"
        );
        assert_eq!(
            answer.body["associationType"].as_str(),
            Some(row.expected_type),
            "case {case:?}: the two operations must report one association strength, got {answer:?}"
        );
    }
}

/// One step of the hierarchy walk: a group to delete (or create), and the listing each
/// pattern must answer with afterwards.
struct HandoverStep {
    label: &'static str,
    /// The pattern to delete, or `None` for the initial state.
    delete: Option<&'static str>,
    /// `(pattern, the packages that pattern must list)` — written out by hand.
    expected: &'static [(&'static str, &'static [&'static str])],
}

/// RULE 3: the association is derived from the patterns held at the call, so deleting a
/// group hands the packages it held to the next group up, and re-creating it takes them
/// back — nothing is stored against the package.
#[tokio::test]
async fn deleting_a_group_hands_its_packages_to_the_next_group_up() {
    let router = emulator();
    let domain = "assoc-pkg-handover";
    assert_eq!(
        create_domain(&router, domain, None).await.status,
        200,
        "setup: CreateDomain must succeed"
    );
    let created = create_repository(&router, domain, PRIMARY, None, &[]).await;
    assert_eq!(
        created.status, 200,
        "setup: CreateRepository must succeed, got {created:?}"
    );

    // Three npm packages under one scope, and a chain of groups above them: an exact
    // group naming one package, the scope group, and the format group.
    for package in ["widget", "gadget", "left-pad"] {
        let namespace = (package != "left-pad").then_some("@acme");
        given_package(&router, domain, PRIMARY, "npm", namespace, package).await;
    }
    for pattern in ["/npm/*", "/npm/@acme/*", "/npm/@acme/widget$"] {
        let created = create_package_group(&router, domain, pattern, None, None).await;
        assert_eq!(
            created.status, 200,
            "setup: CreatePackageGroup {pattern} must succeed, got {created:?}"
        );
    }

    // Each step removes one level of the chain, deepest first, so every row of the table
    // below is a different DEPTH of the group that was handed the packages.
    let steps = [
        HandoverStep {
            label: "the whole chain in place",
            delete: None,
            expected: &[
                ("/npm/@acme/widget$", &["widget"]),
                ("/npm/@acme/*", &["gadget"]),
                ("/npm/*", &["left-pad"]),
                (ROOT, &[]),
            ],
        },
        HandoverStep {
            label: "the exact group deleted",
            delete: Some("/npm/@acme/widget$"),
            expected: &[
                ("/npm/@acme/*", &["gadget", "widget"]),
                ("/npm/*", &["left-pad"]),
                (ROOT, &[]),
            ],
        },
        HandoverStep {
            label: "the middle group deleted: its packages go to the grandparent",
            delete: Some("/npm/@acme/*"),
            expected: &[
                ("/npm/*", &["gadget", "left-pad", "widget"]),
                (ROOT, &[]),
            ],
        },
        HandoverStep {
            label: "the format group deleted: the root group takes everything",
            delete: Some("/npm/*"),
            expected: &[(ROOT, &["gadget", "left-pad", "widget"])],
        },
    ];

    for step in steps {
        let label = step.label;
        if let Some(pattern) = step.delete {
            let deleted = delete_package_group(&router, domain, pattern).await;
            assert_eq!(
                deleted.status, 200,
                "case {label:?}: deleting {pattern} must succeed, got {deleted:?}"
            );
        }
        for (pattern, packages) in step.expected {
            let answer = associated_packages(&router, domain, pattern).await;
            assert_eq!(
                answer.status, 200,
                "case {label:?}/{pattern}: expected 200, got {answer:?}"
            );
            let listed: Vec<String> = reported(&answer, label)
                .into_iter()
                .map(|package| package.package)
                .collect();
            let mut sorted = listed.clone();
            sorted.sort();
            assert_eq!(
                sorted,
                packages.iter().map(|name| (*name).to_string()).collect::<Vec<String>>(),
                "case {label:?}/{pattern}: expected {packages:?}, got {listed:?}"
            );
        }
    }

    // Re-creating the group takes its package back off the group that was handed it.
    let recreated = create_package_group(&router, domain, "/npm/@acme/*", None, None).await;
    assert_eq!(
        recreated.status, 200,
        "case re-create: expected 200, got {recreated:?}"
    );
    let regained = associated_packages(&router, domain, "/npm/@acme/*").await;
    let mut names: Vec<String> = reported(&regained, "re-create")
        .into_iter()
        .map(|package| package.package)
        .collect();
    names.sort();
    assert_eq!(
        names,
        vec!["gadget".to_string(), "widget".to_string()],
        "case re-create: the re-created group takes its packages back, got {regained:?}"
    );
    let left = associated_packages(&router, domain, ROOT).await;
    assert_eq!(
        reported(&left, "re-create")
            .into_iter()
            .map(|package| package.package)
            .collect::<Vec<String>>(),
        vec!["left-pad".to_string()],
        "case re-create: the root group keeps only what no narrower pattern matches, got {left:?}"
    );
}

/// RULE 4: `preview` answers for a pattern the domain holds no group under, with the
/// packages that pattern WOULD take; without it the same pattern is not found.
#[tokio::test]
async fn preview_answers_for_a_pattern_no_group_is_held_under() {
    let router = emulator();
    let domain = "assoc-pkg-preview";
    given_domain(&router, domain).await;

    // Candidate patterns the domain holds NO group under. Rows differ along the
    // terminator, the depth, and how many packages the pattern would take — including one
    // that would take none, one that takes a package off an exact group's neighbour, and
    // one whose literal stops inside a component.
    let candidates: &[(&str, &[(&str, &str)])] = &[
        (
            // An exact pattern naming one package the scope group holds today.
            "/npm/@scope/widget$",
            &[("widget", "STRONG")],
        ),
        (
            // A pattern naming the whole sub-namespace a `~` group matches only part of:
            // it both takes the package and makes the match exact.
            "/npm/@scope-tools-ui/*",
            &[("button", "STRONG")],
        ),
        (
            // A scope group for a scope only the format group matches today.
            "/npm/@other/*",
            &[("gadget", "STRONG")],
        ),
        (
            // A format group for a format only the root group matches today.
            "/pypi/*",
            &[("requests", "STRONG")],
        ),
        (
            // A pattern whose literal stops inside a groupId component.
            "/maven/com.example.s~",
            &[("module", "WEAK")],
        ),
        (
            // A format no package of this domain carries.
            "/cargo/*",
            &[],
        ),
    ];

    for (pattern, expected) in candidates {
        // Without `preview` the group has to exist.
        let missing = associated_packages(&router, domain, pattern).await;
        assert_eq!(
            (missing.status, missing.code()),
            (404, "ResourceNotFoundException".to_string()),
            "case {pattern:?}: a pattern the domain holds no group under is not found, got {missing:?}"
        );
        assert!(
            missing.message().contains(pattern),
            "case {pattern:?}: the refusal must name the pattern, got {:?}",
            missing.message()
        );

        let previewed = list_associated_packages(&router, domain, pattern, None, None, Some(true))
            .await;
        assert_eq!(
            previewed.status, 200,
            "case {pattern:?}: expected 200 with preview, got {previewed:?}"
        );
        let mut listed: Vec<(String, String)> = reported(&previewed, pattern)
            .into_iter()
            .map(|package| (package.package, package.association_type))
            .collect();
        listed.sort();
        let mut wanted: Vec<(String, String)> = expected
            .iter()
            .map(|(package, strength)| ((*package).to_string(), (*strength).to_string()))
            .collect();
        wanted.sort();
        assert_eq!(
            listed, wanted,
            "case {pattern:?}: expected the packages this pattern would take, got {previewed:?}"
        );

        // A preview stores nothing: the pattern is still not a group of the domain.
        let after = associated_packages(&router, domain, pattern).await;
        assert_eq!(
            after.status, 404,
            "case {pattern:?}: a preview must not create the group, got {after:?}"
        );
    }

    // On a group the domain DOES hold, `preview` changes nothing.
    for pattern in GROUPS.iter().chain(std::iter::once(&ROOT)) {
        let previewed =
            list_associated_packages(&router, domain, pattern, None, None, Some(true)).await;
        assert_eq!(
            previewed.status, 200,
            "case {pattern:?}: expected 200 with preview, got {previewed:?}"
        );
        assert_eq!(
            reported_set(&previewed, pattern),
            expected_for(pattern),
            "case {pattern:?}: preview of a held group answers as the plain listing does, got {previewed:?}"
        );
    }
}

/// RULE 5, plus the refusals the listing owes: it pages in a stable order, and a domain it
/// does not hold, a pattern no group can have and a foreign cursor are each refused.
#[tokio::test]
async fn associated_packages_page_in_a_stable_order_and_refuse_bad_requests() {
    let router = emulator();
    let domain = "assoc-pkg-paging";
    assert_eq!(
        create_domain(&router, domain, None).await.status,
        200,
        "setup: CreateDomain must succeed"
    );
    let created = create_repository(&router, domain, PRIMARY, None, &[]).await;
    assert_eq!(
        created.status, 200,
        "setup: CreateRepository must succeed, got {created:?}"
    );
    // No group but the root one, so every package below associates with the root group and
    // paging it walks the whole domain. The names are deliberately not in seed order, so a
    // page built in insertion order rather than key order fails the concatenation check.
    for package in ["requests", "boto3", "urllib3", "pytest", "numpy"] {
        given_package(&router, domain, PRIMARY, "pypi", None, package).await;
    }

    // Rows differ along the page size: one record at a time, a size that divides the
    // matches unevenly, and one larger than the whole listing.
    let whole = associated_packages(&router, domain, ROOT).await;
    assert_eq!(
        whole.status, 200,
        "setup: the unpaged listing must succeed, got {whole:?}"
    );
    let unpaged = reported(&whole, "unpaged");
    assert_eq!(
        unpaged.len(),
        5,
        "setup: every seeded package associates with the root group, got {whole:?}"
    );

    for page_size in [1, 2, 1000] {
        let case = format!("maxResults={page_size}");
        let mut walked: Vec<Reported> = Vec::new();
        let mut token: Option<String> = None;
        // Bounded by the records the domain holds, so a cursor that stopped advancing
        // fails this test instead of looping.
        for _ in 0..=unpaged.len() {
            let page = list_associated_packages(
                &router,
                domain,
                ROOT,
                Some(page_size),
                token.as_deref(),
                None,
            )
            .await;
            assert_eq!(
                page.status, 200,
                "case {case:?}: expected 200, got {page:?}"
            );
            let rows = reported(&page, &case);
            assert!(
                rows.len() <= usize::try_from(page_size).unwrap_or(usize::MAX),
                "case {case:?}: a page may not exceed maxResults, got {rows:?}"
            );
            walked.extend(rows);
            token = page
                .body
                .get("nextToken")
                .and_then(Value::as_str)
                .map(str::to_string);
            if token.is_none() {
                break;
            }
        }
        assert!(
            token.is_none(),
            "case {case:?}: the walk must end with a page that carries no nextToken"
        );
        assert_eq!(
            walked, unpaged,
            "case {case:?}: the pages must concatenate to the single-call answer"
        );
    }

    // A cursor another listing minted names no place in this one's key order.
    let foreign = call(
        &router,
        "POST",
        &format!("/v1/packages?domain={domain}&repository={PRIMARY}&max-results=1"),
        Some(json!({})),
    )
    .await;
    let foreign_token = foreign.body["nextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: ListPackages must mint a cursor, got {foreign:?}"))
        .to_string();
    let refused = list_associated_packages(
        &router,
        domain,
        ROOT,
        Some(1),
        Some(&foreign_token),
        None,
    )
    .await;
    assert_eq!(
        (refused.status, refused.code()),
        (400, "ValidationException".to_string()),
        "case foreign cursor: expected 400 ValidationException, got {refused:?}"
    );

    // A domain this account does not hold.
    let absent = associated_packages(&router, "assoc-pkg-absent", ROOT).await;
    assert_eq!(
        (absent.status, absent.code()),
        (404, "ResourceNotFoundException".to_string()),
        "case absent domain: expected 404 ResourceNotFoundException, got {absent:?}"
    );

    // A `packageGroup` that is not a path from the domain root is a bad request, with and
    // without `preview`: no group can ever have that identifier.
    for preview in [None, Some(true)] {
        for pattern in ["npm/*", "npm/pkg$"] {
            let refused =
                list_associated_packages(&router, domain, pattern, None, None, preview).await;
            assert_eq!(
                (refused.status, refused.code()),
                (400, "ValidationException".to_string()),
                "case {pattern:?} preview={preview:?}: expected 400 ValidationException, got {refused:?}"
            );
        }
    }
}
