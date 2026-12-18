// SPDX-License-Identifier: CC0-1.0

//! What `ListPackageVersionDependencies` answers for a coordinate the repository holds no
//! version of.
//!
//! This operation reports the dependencies a package version DECLARES in the metadata document
//! its package manager published with it, so the subject it resolves is the whole
//! `(format, namespace, package, version)` coordinate: where the repository holds no version
//! at that coordinate there is no dependency view to report, whether it holds no such package
//! or no such version of it. Both are therefore the same refusal — `ResourceNotFoundException`
//! (404) naming the addressed PACKAGE in the terms the request used, the format, the package,
//! its namespace and the repository NAME — and the resource it names is the package
//! (`resourceId` the package name, `resourceType` the `ResourceType` value `package`;
//! `smithy_query(query="shape",shape="ResourceNotFoundException")`).
//!
//! The rules under test, each over a TABLE rather than one example:
//!
//! 1. Every way the coordinate can hold no version is refused with ONE sentence, built from
//!    the request: no package record at all, a package record carrying no version, and a
//!    package whose versions do not include the one asked for.
//! 2. The refusal names the PACKAGE: `resourceId` is the package name the request carried and
//!    `resourceType` is `package`, whichever way the coordinate missed.
//! 3. A coordinate the repository DOES hold is answered rather than refused, so the rows above
//!    are about the absence and not about the operation.
//! 4. The ASSET-addressing reads, which address a version's stored assets as resources of
//!    their own, keep their version-absent sentence for the same coordinate, so one wording
//!    is never served for the other. (`DescribePackageVersion`, whose subject is the
//!    version's own description, already states the sentence rules 1 and 2 are about.)

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::domain_repository_lifecycle::create_repository;
use crate::harness::{call, create_domain, emulator, Answer};
use crate::package_version_publish::{binary_content, publish, Publish};

/// The domain every case below lives in.
const DOMAIN: &str = "dependency-views";

/// The repository every request addresses.
const REPOSITORY: &str = "dependency-repo";

/// One coordinate a request addresses, and how the repository fails to hold a version of it.
#[derive(Debug)]
struct Coordinate {
    case: &'static str,
    format: &'static str,
    namespace: Option<&'static str>,
    package: &'static str,
    version: &'static str,
    /// Whether the repository holds a PACKAGE record under this coordinate — created through
    /// `PutPackageOriginConfiguration`, which is documented to create one for a package the
    /// repository does not yet hold, so the version is then the only thing missing.
    held_package: bool,
}

impl Coordinate {
    /// The query members that identify the package itself.
    fn members(&self) -> String {
        let mut query = format!("domain={DOMAIN}&format={}", self.format);
        if let Some(namespace) = self.namespace {
            query.push_str(&format!("&namespace={namespace}"));
        }
        query.push_str(&format!("&package={}", self.package));
        query
    }

    /// RULE 1: the sentence this coordinate's absence is stated in — the format, the package
    /// (and its namespace where the request carries one) and the repository the version was
    /// looked for in.
    fn expected_message(&self) -> String {
        match self.namespace {
            Some(namespace) => format!(
                "The {} package '{}' with namespace '{namespace}' does not exist in \
                 repository '{REPOSITORY}'.",
                self.format, self.package
            ),
            None => format!(
                "The {} package '{}' does not exist in repository '{REPOSITORY}'.",
                self.format, self.package
            ),
        }
    }
}

/// The coordinates RULE 1 and RULE 2 are asserted over. The rows differ along what the rule
/// generalises over: the format, whether the coordinate carries a namespace, the package and
/// version names, and WHICH part of the coordinate the repository is missing — a package it
/// has no record of at all, and a package record holding no version.
const COORDINATES: [Coordinate; 6] = [
    Coordinate {
        case: "generic, no package record",
        format: "generic",
        namespace: Some("examples"),
        package: "widget",
        version: "9.9.9",
        held_package: false,
    },
    Coordinate {
        case: "generic, a package record with no version",
        format: "generic",
        namespace: Some("examples"),
        package: "bundle.tar",
        version: "2.1.0",
        held_package: true,
    },
    Coordinate {
        case: "npm, scoped, a package record with no version",
        format: "npm",
        namespace: Some("acme"),
        package: "widgets",
        version: "0.0.1-rc.1",
        held_package: true,
    },
    Coordinate {
        case: "npm, no namespace, no package record",
        format: "npm",
        namespace: None,
        package: "left-side",
        version: "1.2.3",
        held_package: false,
    },
    Coordinate {
        case: "maven, namespaced, a package record with no version",
        format: "maven",
        namespace: Some("com.acme"),
        package: "widget-core",
        version: "1.4.2-SNAPSHOT",
        held_package: true,
    },
    Coordinate {
        case: "pypi, no namespace, a package record with no version",
        format: "pypi",
        namespace: None,
        package: "six",
        version: "1.16.0",
        held_package: true,
    },
];

/// The namespace, package and version the published row uses: a version the repository really
/// holds, so RULE 1's third way of missing is a NEIGHBOUR of a stored version rather than an
/// empty package.
const PUBLISHED_NAMESPACE: &str = "team-core";
const PUBLISHED_PACKAGE: &str = "release.bundle";
const PUBLISHED_VERSION: &str = "1.0.0";

/// Ask `ListPackageVersionDependencies` about one coordinate.
async fn dependencies(router: &MultiServiceRouter, members: &str, version: &str) -> Answer {
    call(
        router,
        "POST",
        &format!("/v1/package/version/dependencies?{members}&repository={REPOSITORY}&version={version}"),
        Some(json!({})),
    )
    .await
}

/// Hold the domain, the repository and the package records the rows ask for.
async fn given_repository() -> MultiServiceRouter {
    let router = emulator();
    assert_eq!(
        create_domain(&router, DOMAIN, None).await.status,
        200,
        "setup: the domain must be created"
    );
    let created = create_repository(&router, DOMAIN, REPOSITORY, None, &[]).await;
    assert_eq!(
        created.status, 200,
        "setup: the repository must be created, got {created:?}"
    );
    for coordinate in &COORDINATES {
        if !coordinate.held_package {
            continue;
        }
        let held = call(
            &router,
            "POST",
            &format!("/v1/package?{}&repository={REPOSITORY}", coordinate.members()),
            Some(json!({ "restrictions": { "publish": "ALLOW", "upstream": "ALLOW" } })),
        )
        .await;
        assert_eq!(
            held.status, 200,
            "setup {:?}: PutPackageOriginConfiguration must succeed, got {held:?}",
            coordinate.case
        );
    }
    router
}

/// Publish one generic version into [`REPOSITORY`], so a neighbouring version of a package the
/// repository really holds can be asked for.
async fn given_published_version(router: &MultiServiceRouter) {
    let mut request = Publish::new(
        PUBLISHED_PACKAGE,
        PUBLISHED_VERSION,
        "payload.bin",
        binary_content(48, 5),
    );
    request.domain = DOMAIN.to_string();
    request.repository = REPOSITORY.to_string();
    request = request.namespace(PUBLISHED_NAMESPACE);
    let published = publish(router, &request).await;
    assert_eq!(
        published.status, 200,
        "setup: the version must be published, got {published:?}"
    );
}

/// The `resourceId`/`resourceType` an answer reports.
fn named_resource(answer: &Answer) -> (Option<&str>, Option<&str>) {
    (
        answer.body.get("resourceId").and_then(Value::as_str),
        answer.body.get("resourceType").and_then(Value::as_str),
    )
}

/// RULES 1 and 2: one sentence, and the package as the resource it names.
#[tokio::test]
async fn a_coordinate_holding_no_version_is_refused_as_an_absent_package() {
    let router = given_repository().await;
    given_published_version(&router).await;

    // The rows of the table, plus a version of a package the repository really holds: the
    // same absence, reached a third way.
    let neighbour = Coordinate {
        case: "generic, a published package asked for another version",
        format: "generic",
        namespace: Some(PUBLISHED_NAMESPACE),
        package: PUBLISHED_PACKAGE,
        version: "7.7.7",
        held_package: true,
    };

    for coordinate in COORDINATES.iter().chain(std::iter::once(&neighbour)) {
        let case = coordinate.case;
        let answer = dependencies(&router, &coordinate.members(), coordinate.version).await;
        assert_eq!(
            (answer.status, answer.code(), answer.message()),
            (
                404,
                "ResourceNotFoundException".to_string(),
                coordinate.expected_message()
            ),
            "case {case:?}: expected the coordinate stated in the request's own terms, got \
             {answer:?}"
        );
        assert_eq!(
            named_resource(&answer),
            (Some(coordinate.package), Some("package")),
            "case {case:?}: expected the addressed package named as the missing resource, got \
             {answer:?}"
        );
    }
}

/// RULE 3: the coordinate the repository DOES hold is answered.
#[tokio::test]
async fn a_held_version_reports_its_dependency_view() {
    let router = given_repository().await;
    given_published_version(&router).await;

    let answer = dependencies(
        &router,
        &format!(
            "domain={DOMAIN}&format=generic&namespace={PUBLISHED_NAMESPACE}\
             &package={PUBLISHED_PACKAGE}"
        ),
        PUBLISHED_VERSION,
    )
    .await;
    assert_eq!(
        (answer.status, answer.code()),
        (200, String::new()),
        "a held version must report its dependencies, got {answer:?}"
    );
    assert_eq!(
        answer.body["package"].as_str(),
        Some(PUBLISHED_PACKAGE),
        "the answer must describe the version asked for, got {answer:?}"
    );
    assert_eq!(
        answer.body["version"].as_str(),
        Some(PUBLISHED_VERSION),
        "the answer must describe the version asked for, got {answer:?}"
    );
    // A generic publish carries no metadata document, so the version declares nothing — an
    // empty list rather than a refusal.
    assert_eq!(
        answer.body.get("dependencies"),
        Some(&json!([])),
        "a version carrying no metadata declares no dependencies, got {answer:?}"
    );
}

/// RULE 4: the asset-addressing reads keep their own version-absent sentence for the same
/// coordinate, while the version's own description states the sentence rules 1 and 2 pin.
#[tokio::test]
async fn the_sibling_asset_reads_state_their_own_version_absent_sentence() {
    let router = given_repository().await;
    given_published_version(&router).await;

    let members = format!(
        "domain={DOMAIN}&format=generic&namespace={PUBLISHED_NAMESPACE}&package={PUBLISHED_PACKAGE}"
    );
    let absent = "7.7.7";
    for (case, method, path, extra, body) in [
        (
            "GetPackageVersionAsset",
            "GET",
            "/v1/package/version/asset",
            "&asset=payload.bin".to_string(),
            None,
        ),
        (
            "ListPackageVersionAssets",
            "POST",
            "/v1/package/version/assets",
            String::new(),
            Some(json!({})),
        ),
    ] {
        let answer = call(
            &router,
            method,
            &format!("{path}?{members}&repository={REPOSITORY}&version={absent}{extra}"),
            body,
        )
        .await;
        assert_eq!(
            (answer.status, answer.code()),
            (404, "ResourceNotFoundException".to_string()),
            "case {case:?}: expected the modelled 404, got {answer:?}"
        );
        assert!(
            answer.message().starts_with("Package version not found in repo."),
            "case {case:?}: an asset-addressing read keeps its own sentence, got {:?}",
            answer.message()
        );
    }

    // The version's own DESCRIPTION states the coordinate in the request's terms, the same
    // sentence this operation does: both report a view of the version rather than a resource
    // stored under it.
    let described = call(
        &router,
        "GET",
        &format!("/v1/package/version?{members}&repository={REPOSITORY}&version={absent}"),
        None,
    )
    .await;
    assert_eq!(
        (described.status, described.code(), described.message()),
        (
            404,
            "ResourceNotFoundException".to_string(),
            format!(
                "The generic package '{PUBLISHED_PACKAGE}' with namespace \
                 '{PUBLISHED_NAMESPACE}' does not exist in repository '{REPOSITORY}'."
            )
        ),
        "DescribePackageVersion states the coordinate in the request's terms, got {described:?}"
    );
}
