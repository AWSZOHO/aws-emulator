// SPDX-License-Identifier: CC0-1.0

//! How `CopyPackageVersions` states a request that does not name ONE set of package versions.
//!
//! A copy names the versions it moves either by the `versions` LIST or by the
//! `versionRevisions` MAP — "You must specify versions or versionRevisions. You cannot specify
//! both" (`smithy_query(query="doc",shape="CopyPackageVersionsRequest")`) — and both members
//! are optional in the model, so the requirement is about the request's SHAPE, over a
//! combination of members no member's own constraints can express.
//!
//! The rules under test, each over a TABLE rather than one example:
//!
//! 1. A request naming neither selector, and a request naming both, are refused
//!    `400 ValidationException` whose message is the requirement in the counted envelope this
//!    service states every validation refusal in — a requirement about the request itself, so
//!    the clause quotes no value and names no member.
//! 2. The sentence is FIXED text: it is the same whatever domain, repository, format,
//!    namespace, package or version the request addresses, because nothing about the
//!    coordinate is what failed.
//! 3. It is decided on the request, ahead of the store: a copy whose domain is not held is
//!    refused for its selectors, not for the domain.
//! 4. A request naming exactly ONE selector is not refused this way — it reaches the copy —
//!    so the refusal is about the selectors and nothing else.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::domain_repository_lifecycle::create_repository;
use crate::harness::{call, create_domain, emulator, Answer};
use crate::package_version_publish::{binary_content, publish, Publish};

/// The domain the held rows copy inside.
const DOMAIN: &str = "copy-selectors";

/// The repository a copy reads from, and the one it writes to.
const SOURCE: &str = "selector-source";
const DESTINATION: &str = "selector-destination";

/// The package every held row addresses, and the one version the source holds.
const NAMESPACE: &str = "team-core";
const PACKAGE: &str = "widget";
const VERSION: &str = "1.0.0";

/// RULE 1: the message a copy naming NO selector is refused with.
const NO_SELECTOR: &str =
    "1 validation error detected: Must provide either version list or version revision map.";

/// RULE 1: the message a copy naming BOTH selectors is refused with.
const BOTH_SELECTORS: &str =
    "1 validation error detected: Cannot provide both version list and version revision map.";

/// One coordinate a copy addresses, so RULE 2 can be asserted across requests that differ in
/// everything except their selectors.
#[derive(Debug)]
struct Coordinate {
    case: &'static str,
    domain: &'static str,
    source: &'static str,
    destination: &'static str,
    format: &'static str,
    namespace: Option<&'static str>,
    package: &'static str,
}

impl Coordinate {
    fn query(&self) -> String {
        let mut query = format!(
            "domain={}&source-repository={}&destination-repository={}&format={}",
            self.domain, self.source, self.destination, self.format
        );
        if let Some(namespace) = self.namespace {
            query.push_str(&format!("&namespace={namespace}"));
        }
        query.push_str(&format!("&package={}", self.package));
        query
    }
}

/// The coordinates RULE 2 is asserted over: the rows differ along the domain (one held, one
/// not), the repositories, the format, whether the coordinate carries a namespace, and the
/// package name. None of it may reach the message.
const COORDINATES: [Coordinate; 4] = [
    Coordinate {
        case: "the held generic package",
        domain: DOMAIN,
        source: SOURCE,
        destination: DESTINATION,
        format: "generic",
        namespace: Some(NAMESPACE),
        package: PACKAGE,
    },
    Coordinate {
        case: "an npm package with no namespace",
        domain: DOMAIN,
        source: SOURCE,
        destination: DESTINATION,
        format: "npm",
        namespace: None,
        package: "left-side",
    },
    Coordinate {
        case: "a maven package in repositories nothing holds",
        domain: DOMAIN,
        source: "absent-source",
        destination: "absent-destination",
        format: "maven",
        namespace: Some("com.acme"),
        package: "widget-core",
    },
    Coordinate {
        // RULE 3: nothing about this request can be resolved at all.
        case: "a domain nothing holds",
        domain: "absent-copy-domain",
        source: SOURCE,
        destination: DESTINATION,
        format: "pypi",
        namespace: None,
        package: "six",
    },
];

/// The bodies RULE 1 is asserted over: how a request fails to name one set of versions, and
/// the message each owes. The rows differ along whether a selector is absent, present and
/// empty, or present beside the other.
fn selector_bodies() -> Vec<(&'static str, Value, &'static str)> {
    vec![
        ("no selector at all", json!({}), NO_SELECTOR),
        (
            "another member, but no selector",
            json!({ "allowOverwrite": true }),
            NO_SELECTOR,
        ),
        (
            "both, each naming a version",
            json!({ "versions": [VERSION], "versionRevisions": { VERSION: "r" } }),
            BOTH_SELECTORS,
        ),
        (
            "both, with an empty list",
            json!({ "versions": [], "versionRevisions": { VERSION: "r" } }),
            BOTH_SELECTORS,
        ),
        (
            "both, with an empty map",
            json!({ "versions": [VERSION], "versionRevisions": {} }),
            BOTH_SELECTORS,
        ),
    ]
}

/// Send one copy for `coordinate` with `body`.
async fn copy(
    router: &MultiServiceRouter,
    coordinate: &Coordinate,
    body: &Value,
) -> Answer {
    call(
        router,
        "POST",
        &format!("/v1/package/versions/copy?{}", coordinate.query()),
        Some(body.clone()),
    )
    .await
}

/// The emulator holding the source and destination repositories, with one version published
/// into the source — so RULE 4's single-selector row has something to copy.
async fn given_copyable_version() -> MultiServiceRouter {
    let router = emulator();
    assert_eq!(
        create_domain(&router, DOMAIN, None).await.status,
        200,
        "setup: the domain must be created"
    );
    for repository in [SOURCE, DESTINATION] {
        let created = create_repository(&router, DOMAIN, repository, None, &[]).await;
        assert_eq!(
            created.status, 200,
            "setup: CreateRepository {repository:?} must succeed, got {created:?}"
        );
    }
    let mut request = Publish::new(PACKAGE, VERSION, "payload.bin", binary_content(64, 3));
    request.domain = DOMAIN.to_string();
    request.repository = SOURCE.to_string();
    request = request.namespace(NAMESPACE);
    let published = publish(&router, &request).await;
    assert_eq!(
        published.status, 200,
        "setup: the source version must be published, got {published:?}"
    );
    router
}

/// RULES 1, 2 and 3: one sentence per way of failing the requirement, whatever the request
/// addresses and whether or not the store holds it.
#[tokio::test]
async fn a_copy_that_names_no_one_set_of_versions_is_refused_in_the_counted_envelope() {
    let router = given_copyable_version().await;

    for coordinate in &COORDINATES {
        for (label, body, expected) in selector_bodies() {
            let case = format!("{}/{label}", coordinate.case);
            let answer = copy(&router, coordinate, &body).await;
            assert_eq!(
                (answer.status, answer.code(), answer.message()),
                (
                    400,
                    "ValidationException".to_string(),
                    expected.to_string()
                ),
                "case {case:?}: expected the request-shape refusal, got {answer:?}"
            );
        }
    }
}

/// RULE 4: a request naming exactly one selector reaches the copy instead.
#[tokio::test]
async fn a_copy_naming_one_selector_is_served() {
    for case in ["the version list", "the version revision map"] {
        // A router per row: a copy MOVES the version into the destination, so a second copy
        // of the same version would be answered per version rather than carried out.
        let router = given_copyable_version().await;
        let coordinate = &COORDINATES[0];

        // The revision the held version is at, which the `versionRevisions` row has to pin.
        let described = call(
            &router,
            "GET",
            &format!(
                "/v1/package/version?domain={DOMAIN}&repository={SOURCE}&format=generic\
                 &namespace={NAMESPACE}&package={PACKAGE}&version={VERSION}"
            ),
            None,
        )
        .await;
        assert_eq!(
            described.status, 200,
            "setup: the published version must be readable, got {described:?}"
        );
        let revision = described.body["packageVersion"]["revision"]
            .as_str()
            .unwrap_or_else(|| panic!("no packageVersion.revision in {described:?}"))
            .to_string();

        let body = if case == "the version list" {
            json!({ "versions": [VERSION] })
        } else {
            json!({ "versionRevisions": { VERSION: revision } })
        };
        let answer = copy(&router, coordinate, &body).await;
        assert_eq!(
            (answer.status, answer.code()),
            (200, String::new()),
            "case {case:?}: one selector names the versions to copy, got {answer:?}"
        );
        assert_eq!(
            answer.body["successfulVersions"][VERSION]["status"].as_str(),
            Some("Published"),
            "case {case:?}: the named version must have been copied, got {answer:?}"
        );
    }
}
