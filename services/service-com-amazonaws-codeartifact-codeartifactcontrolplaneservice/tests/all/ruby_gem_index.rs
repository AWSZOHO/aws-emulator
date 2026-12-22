// SPDX-License-Identifier: CC0-1.0

//! The URL `GetRepositoryEndpoint` publishes, and the RubyGems index served at it.
//!
//! The RULE under test: a repository endpoint URL is
//! `https://<authority>/<format>/<repository>/` — the authority an address this emulator
//! answers that DOMAIN at (which is how the domain and the account that owns it qualify it,
//! as the first label of AWS's `<domain>-<domainOwner>.d.codeartifact.<region>.<suffix>`
//! does), and the path exactly the two segments AWS documents, with nothing ahead of them
//! and a trailing slash — so a client that appends that format's own data-plane suffixes to
//! the URL verbatim reaches the repository. For `ruby` those suffixes are the compact
//! index's (`<endpoint>versions`, `<endpoint>info/<gem>`, `<endpoint>gems/<file>.gem`,
//! AWS's "Using CodeArtifact with RubyGems and Bundler" guidance), and what they answer is
//! computed from the gems the repository holds.
//!
//! Each case is a TABLE rather than one example:
//!
//! 1. the URL shape, over every modelled `PackageFormat` — the endpoints of two formats of
//!    one repository differ in the format segment and in nothing else;
//! 2. the compact index, over a repository holding no gem, one gem of one version and a
//!    second gem of two — read back through the very URL the control plane published;
//! 3. the credential, over the presentations a `gem` client makes and the ones it cannot:
//!    no `Authorization` header at all, a token minted for another domain, and a token this
//!    service never minted.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The format catalogue comes from this service's Smithy model
// (`smithy_query(query="shape", shape="PackageFormat")`), re-exported as the generated
// `*_VALUES` constant, so a model change moves this table rather than leaving a hand-copied
// list behind.
use service_com_amazonaws_codeartifact_codeartifactcontrolplaneservice::ops::types::PACKAGE_FORMAT_VALUES;
use service_com_amazonaws_codeartifact_codeartifactcontrolplaneservice::state::{
    package_key, service_state, Asset, Package, PackageVersion, PACKAGE_FORMAT_RUBY,
    PACKAGE_VERSION_ORIGIN_INTERNAL, PACKAGE_VERSION_STATUS_PUBLISHED,
};

use crate::announced_repository_endpoint::{announced, answered_here, dialable, expected_path};
use crate::domain_repository_lifecycle::create_repository;
use crate::harness::{call, create_domain, emulator_with_engine, Answer};
use crate::npm_registry_endpoint::{registry, token_for, Raw};

/// The body a compact index file opens with, and the whole of an EMPTY one: the header line
/// that separates a file's header from its entries (the RubyGems compact index format).
const EMPTY_INDEX: &str = "---\n";

/// The `detail` a request that presented no `Authorization` header at all is refused with —
/// fixed text, with no variable parts.
const MISSING_HEADER_DETAIL: &str =
    "Unauthenticated: request did not include an Authorization header. Please provide your \
     credentials.";

/// `GetRepositoryEndpoint` for one format of `repository`.
async fn endpoint_answer(
    router: &MultiServiceRouter,
    domain: &str,
    repository: &str,
    format: &str,
) -> Answer {
    call(
        router,
        "GET",
        &format!(
            "/v1/repository/endpoint?domain={domain}&repository={repository}&format={format}"
        ),
        None,
    )
    .await
}

/// The published endpoint URL of one format of `repository`.
async fn endpoint_url(
    router: &MultiServiceRouter,
    domain: &str,
    repository: &str,
    format: &str,
) -> String {
    let answer = endpoint_answer(router, domain, repository, format).await;
    announced(&answer, &format!("{domain}/{repository}/{format}"))
}

/// A domain with one repository in it, and a token for that domain.
async fn given_repository(router: &MultiServiceRouter, domain: &str, repository: &str) -> String {
    assert_eq!(
        create_domain(router, domain, None).await.status,
        200,
        "CreateDomain {domain:?} must succeed"
    );
    assert_eq!(
        create_repository(router, domain, repository, None, &[])
            .await
            .status,
        200,
        "CreateRepository {repository:?} must succeed"
    );
    token_for(router, domain).await
}

/// One request a `gem` client makes at `endpoint`: the published URL with the compact
/// index's own suffix appended to it verbatim, dialled at the authority that URL names.
async fn gem_client(
    router: &MultiServiceRouter,
    endpoint: &str,
    suffix: &str,
    token: Option<&str>,
) -> Raw {
    let (authority, path) = dialable(endpoint);
    registry(
        router,
        "GET",
        &authority,
        &format!("{path}{suffix}"),
        token,
        None,
    )
    .await
}

/// The bytes a gem file of `name`-`version` holds in these cases — content, so the digests
/// the index pins it by are the digests of what a client downloads.
fn gem_bytes(name: &str, version: &str) -> Vec<u8> {
    format!("the gem {name} {version}\n").into_bytes()
}

/// Hold `versions` of the gem `name` in `repository`, as a `gem push` over the endpoint
/// would: a `ruby` package whose versions each carry their own `<name>-<version>.gem` asset.
///
/// Written into the same store the control plane reads, so what the index serves is what
/// `ListPackages` and `ListPackageVersions` report.
fn given_gem(
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    domain: &str,
    repository: &str,
    name: &str,
    versions: &[&str],
) {
    let state = service_state(&**engine).expect("the CodeArtifact store");
    let mut store = state.lock();
    let held = store
        .domains
        .get_mut(domain)
        .and_then(|domain| domain.repositories.get_mut(repository))
        .unwrap_or_else(|| panic!("the repository {repository:?} of {domain:?}"));
    let mut package = Package::published(PACKAGE_FORMAT_RUBY, None, name);
    for version in versions {
        let file_name = format!("{name}-{version}.gem");
        package.versions.insert(
            (*version).to_string(),
            PackageVersion {
                version: (*version).to_string(),
                status: PACKAGE_VERSION_STATUS_PUBLISHED.to_string(),
                published_time: std::time::SystemTime::UNIX_EPOCH,
                origin_type: PACKAGE_VERSION_ORIGIN_INTERNAL.to_string(),
                entry_point_repository: repository.to_string(),
                assets: BTreeMap::from([(
                    file_name.clone(),
                    Asset::new(&file_name, gem_bytes(name, version)),
                )]),
                manifest: None,
                readme: None,
                sequence_number: 1,
            },
        );
    }
    held.packages
        .insert(package_key(PACKAGE_FORMAT_RUBY, None, name), package);
}

/// CASE 1: every format's endpoint is the same authority with the documented path, so two
/// formats of one repository differ in the format segment and in nothing else.
#[tokio::test]
async fn every_formats_endpoint_differs_only_in_the_format_segment() {
    let (router, _engine) = emulator_with_engine();
    let domain = "rbep";
    let repository = "gems";
    given_repository(&router, domain, repository).await;

    let npm = endpoint_url(&router, domain, repository, "npm").await;
    let (npm_authority, _) = dialable(&npm);
    assert!(
        answered_here(&npm_authority),
        "expected an address this emulator answers on, got {npm:?}"
    );

    for format in PACKAGE_FORMAT_VALUES {
        let url = endpoint_url(&router, domain, repository, format).await;
        let (authority, path) = dialable(&url);
        assert!(
            url.starts_with("https://"),
            "case {format:?}: expected an https URL, got {url:?}"
        );
        assert_eq!(
            path,
            expected_path(format, repository),
            "case {format:?}: expected the documented endpoint path, got {url:?}"
        );
        assert_eq!(
            authority, npm_authority,
            "case {format:?}: expected the address the domain publishes, got {url:?}"
        );
        // The URL of one format is the URL of another with only the format segment
        // replaced, which is what lets tooling round-trip an endpoint between formats.
        assert_eq!(
            npm.replace(
                &expected_path("npm", repository),
                &expected_path(format, repository)
            ),
            url,
            "case {format:?}: expected the npm endpoint with its format segment replaced, \
             got {url:?}"
        );
    }
}

/// CASE 2: the compact index at the published `ruby` endpoint reports the gems the
/// repository holds — an empty index for a repository holding none, a line per gem naming
/// its versions and the digest of its own `info` file once it holds some, and the stored
/// bytes at the gem file's own route.
#[tokio::test]
async fn the_ruby_endpoint_serves_the_compact_index_of_what_the_repository_holds() {
    let (router, engine) = emulator_with_engine();
    let domain = "rbep-index";
    let repository = "gems";
    let token = given_repository(&router, domain, repository).await;
    let endpoint = endpoint_url(&router, domain, repository, "ruby").await;

    // A repository holding no gem serves the header alone.
    let empty = gem_client(&router, &endpoint, "versions", Some(&token)).await;
    assert_eq!(
        (empty.status, String::from_utf8_lossy(&empty.body).to_string()),
        (200, EMPTY_INDEX.to_string()),
        "case \"a repository holding no gem\": expected 200 with the empty index, got {empty:?}"
    );
    assert_eq!(
        empty.content_type.as_deref(),
        Some("text/plain; charset=utf-8"),
        "case \"a repository holding no gem\": expected a text document, got {empty:?}"
    );

    // The rows span what an entry generalises over: one version, several versions, and a
    // gem name carrying the punctuation a gem name is written with.
    let rows: &[(&str, &str, &[&str])] = &[
        ("one version", "rails", &["7.0.0"]),
        ("two versions", "rack", &["2.2.4", "3.0.0"]),
        ("a hyphenated gem name", "net-http", &["0.3.2"]),
    ];
    for (_case, name, versions) in rows {
        given_gem(&engine, domain, repository, name, versions);
    }

    let listed = gem_client(&router, &endpoint, "versions", Some(&token)).await;
    assert_eq!(
        listed.status, 200,
        "case \"the gem list\": expected 200, got {listed:?}"
    );
    let body = String::from_utf8_lossy(&listed.body).to_string();
    assert!(
        body.starts_with(EMPTY_INDEX),
        "case \"the gem list\": expected the index header first, got {body:?}"
    );

    for (case, name, versions) in rows {
        // The gem's own `info` file, read through the endpoint: one entry per version,
        // pinned by the digest of the bytes a client will download.
        let info = gem_client(&router, &endpoint, &format!("info/{name}"), Some(&token)).await;
        assert_eq!(
            info.status, 200,
            "case {case:?}: expected the info route to answer 200, got {info:?}"
        );
        let info_body = String::from_utf8_lossy(&info.body).to_string();
        for version in *versions {
            let digest = {
                use sha2::Digest as _;
                hex::encode(sha2::Sha256::digest(gem_bytes(name, version)))
            };
            assert!(
                info_body.contains(&format!("{version} |checksum:{digest}")),
                "case {case:?} version {version:?}: expected the stored gem's digest in \
                 {info_body:?}"
            );
        }

        // And the `versions` line names those versions and the digest of that very file,
        // which is what a client re-reads the file against.
        let expected_line = format!(
            "{name} {} {}\n",
            versions.join(","),
            {
                use md5::Digest as _;
                hex::encode(md5::Md5::digest(info_body.as_bytes()))
            }
        );
        assert!(
            body.contains(&expected_line),
            "case {case:?}: expected the line {expected_line:?} in {body:?}"
        );

        // The gem file itself is served at the route a client builds from the name and the
        // version, with the bytes the repository holds.
        for version in *versions {
            let fetched = gem_client(
                &router,
                &endpoint,
                &format!("gems/{name}-{version}.gem"),
                Some(&token),
            )
            .await;
            assert_eq!(
                (fetched.status, fetched.body.clone()),
                (200, gem_bytes(name, version)),
                "case {case:?} version {version:?}: expected the stored gem bytes, got \
                 {fetched:?}"
            );
        }
    }

    // A gem the repository does not hold is a 404 at its own route, not an empty entry.
    let absent = gem_client(&router, &endpoint, "info/sinatra", Some(&token)).await;
    assert_eq!(
        absent.status, 404,
        "case \"a gem the repository does not hold\": expected 404, got {absent:?}"
    );

    // And the SOCKET the endpoint is published on answers the same requests: the handler the
    // core hands an accepted request to is driven here directly, with the domain pinned by
    // the socket rather than read from the request, so what a `gem` client dialling the
    // announced address receives is what the front door answered above.
    for (case, suffix, expected) in [
        ("the gem list", "versions".to_string(), 200),
        ("one gem's versions", "info/rails".to_string(), 200),
        (
            "a gem file",
            "gems/rails-7.0.0.gem".to_string(),
            200,
        ),
        ("a route the index does not serve", "specs.4.8.gz".to_string(), 404),
    ] {
        let request = http::Request::builder()
            .method("GET")
            .uri(format!("/ruby/{repository}/{suffix}"))
            .header("authorization", format!("Bearer {token}"))
            .body(Vec::new())
            .expect("build request");
        let answered = service_com_amazonaws_codeartifact_codeartifactcontrolplaneservice::service::repository_data_plane::serve_published(
            &*engine, domain, &request,
        )
        .await;
        assert_eq!(
            answered.status().as_u16(),
            expected,
            "case {case:?} at the published socket: expected HTTP {expected}, got {:?}",
            answered.body()
        );
    }
}

/// CASE 3: the credential a `gem` client presents is what the endpoint authenticates, and a
/// request that presents none is refused in the envelope that client reads.
#[tokio::test]
async fn the_ruby_endpoint_authenticates_the_credential_a_gem_client_presents() {
    let (router, _engine) = emulator_with_engine();
    let domain = "rbep-auth";
    let repository = "gems";
    let token = given_repository(&router, domain, repository).await;
    let other = given_repository(&router, "rbep-other", "other-gems").await;
    let endpoint = endpoint_url(&router, domain, repository, "ruby").await;

    // (case, the token presented, the expected status)
    let rows: Vec<(&str, Option<String>, u16)> = vec![
        ("a token minted for this domain", Some(token.clone()), 200),
        ("a token minted for another domain", Some(other), 401),
        (
            "a token this service never minted",
            Some("not-a-minted-token".to_string()),
            401,
        ),
        ("no Authorization header at all", None, 401),
    ];

    for (case, presented, expected) in rows {
        let answer = gem_client(&router, &endpoint, "versions", presented.as_deref()).await;
        assert_eq!(
            answer.status, expected,
            "case {case:?}: expected HTTP {expected}, got {answer:?}"
        );
        if expected == 401 {
            assert_eq!(
                answer.www_authenticate.as_deref(),
                Some("Basic"),
                "case {case:?}: expected the Basic challenge a gem client re-presents under, \
                 got {answer:?}"
            );
            let detail = answer
                .json()
                .pointer("/errors/0/detail")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            assert!(
                !detail.is_empty(),
                "case {case:?}: expected the RubyGems error envelope, got {answer:?}"
            );
        }
    }

    // The refusal a request carrying NO credential earns is worded in fixed text, so a
    // client that reads it reads the same sentence every time.
    let missing = gem_client(&router, &endpoint, "versions", None).await;
    assert_eq!(
        missing.json(),
        json!({ "errors": [{ "detail": MISSING_HEADER_DETAIL }] }),
        "case \"no Authorization header at all\": expected the documented refusal body, got \
         {missing:?}"
    );
}
