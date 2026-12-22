// SPDX-License-Identifier: CC0-1.0

//! The RubyGems index a repository's `ruby` endpoint serves.
//!
//! `GetRepositoryEndpoint(format=ruby)` publishes `…/ruby/<repository>/`, and AWS's own
//! RubyGems and Bundler guidance has a client point `gem`/`bundler` at that URL with the
//! authorization token as the HTTP Basic password
//! (`gem sources --add https://aws:<token>@<endpoint host>/ruby/<repository>/`). Such a
//! client then appends the COMPACT INDEX's own suffixes to the URL verbatim:
//!
//! * `GET <endpoint>versions` — the index of every gem the repository serves, one line per
//!   gem, which a client reads to learn what versions exist;
//! * `GET <endpoint>info/<gem>` — one gem's versions, with the digest of each version's
//!   `.gem` file, which is what the `versions` line's checksum pins;
//! * `GET <endpoint>gems/<file>.gem` — one version's gem file itself.
//!
//! Every one of them is computed from the records the control plane holds — the `ruby`
//! packages of the addressed repository, their versions and the assets stored under them —
//! so what a client resolves here is exactly what `ListPackages`, `ListPackageVersions` and
//! `ListPackageVersionAssets` report for the same repository, and a repository holding no
//! gem serves an index with no entries rather than a fabricated one.
//!
//! The ADDRESSING of the endpoint, the CREDENTIAL that authenticates one, the repository
//! policy's say over what a request may do there and the RENDERING of an answer are the same
//! for every format ([`crate::service::repository_data_plane`]); only RubyGems' own protocol
//! is here.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::serde_json::json;
use ::std::sync::Arc;
use ::std::time::SystemTime;

use crate::service::repository_data_plane::{
    authenticated_principal, blocked_download, downloadable, method_of, not_found, parsed_uri,
    percent_decoded, policy_refusal, presented_basic_or_bearer, rendered, resolve, Addressed,
    Resolved, Served, GEM_CHALLENGE, READ_ACTION,
};
use crate::state::{
    service_state, ComAmazonawsCodeartifactCodeartifactcontrolplaneserviceState as CaState, Package,
};

/// The one `PackageFormat` this plane serves ([`crate::state::PACKAGE_FORMAT_RUBY`]). It is
/// also the first segment of the endpoint path CodeArtifact publishes for it.
pub const PACKAGE_FORMAT_RUBY: &str = crate::state::PACKAGE_FORMAT_RUBY;

/// The route the compact index's gem list is served at: `<endpoint>versions`.
const VERSIONS_ROUTE: &str = "versions";

/// The route one gem's versions are served under: `<endpoint>info/<gem>`.
const INFO_ROUTE: &str = "info";

/// The route a gem FILE is served under: `<endpoint>gems/<file>.gem`.
const GEMS_ROUTE: &str = "gems";

/// The first line of every compact index file, which is what separates the file's header
/// from its entries. A file with no entries is this line alone.
const COMPACT_INDEX_HEADER: &str = "---\n";

/// The media type a compact index file carries: it is a text document, not JSON.
const INDEX_MEDIA_TYPE: &str = "text/plain; charset=utf-8";

/// The separator between an entry's DEPENDENCIES and the requirements that follow them on
/// an `info` line (`<version> <deps>|<requirements>`).
const INFO_REQUIREMENTS_SEPARATOR: char = '|';

/// The requirement an `info` entry pins the version's gem file by: the digest of the file's
/// own bytes, which a client verifies what it downloaded against.
const CHECKSUM_REQUIREMENT: &str = "checksum";

/// Whether this plane serves the request these `parts` came from — read by
/// `Service::can_handle`, so a request addressed to a repository endpoint this service
/// holds reaches this service instead of the front door's `UnknownService`.
pub fn claims_parts<Eng: Send + Sync + 'static>(
    engine: &Eng,
    parts: &::http::request::Parts,
) -> bool {
    resolve(engine, &Addressed::of_parts(parts), PACKAGE_FORMAT_RUBY).is_some()
}

/// [`claims_parts`] for the runtime-API request the serving seam is handed, resolved by the
/// same rule.
pub fn claims_request<Eng: Send + Sync + 'static>(engine: &Eng, req: &RtRequest) -> bool {
    let uri = parsed_uri(req.uri());
    resolve(engine, &Addressed::of_request(req, &uri), PACKAGE_FORMAT_RUBY).is_some()
}

/// Answer a request this plane claimed, out of the records the control plane holds.
///
/// Reached from the ONE operation this service serves a `ruby` endpoint's traffic with
/// ([`RubyRegistryEndpoint`]), which the routing seam resolves before the request is
/// authenticated — which is what lets a client carrying an authorization token rather than a
/// SigV4 signature be answered at all.
///
/// A READ of the store throughout: a compact index reports what the repository holds, and
/// nothing here writes.
pub async fn serve<Eng: Send + Sync + 'static>(engine: &Eng, req: &RtRequest) -> RtResponse {
    let uri = parsed_uri(req.uri());
    let addressed = Addressed::of_request(req, &uri);
    let Some(resolved) = resolve(engine, &addressed, PACKAGE_FORMAT_RUBY) else {
        // The addressing resolved for the claim and no longer does (the repository was
        // deleted by another request in between), so there is no index at this address.
        return rendered(&not_found(
            "the repository endpoint was not found".to_string(),
        ));
    };
    let Some(state) = service_state(engine) else {
        return rendered(&Served::json(
            503,
            &json!({ "error": "the CodeArtifact store is unavailable" }),
        ));
    };
    let now = SystemTime::now();

    // The credential first, for every route: an index that resolved a gem for an
    // unauthenticated client would be an index no credential gates. A `gem` client carries
    // the token as the password of an HTTP Basic credential, so that is the scheme this
    // plane reads and the one it challenges with. The principal the token speaks for is
    // carried out of the record, because what that principal may do HERE is what this
    // repository's policy states.
    let presented = presented_basic_or_bearer(req.headers().get("authorization"));
    let principal =
        match authenticated_principal(&state.lock(), &resolved, &presented, GEM_CHALLENGE, now) {
            Ok(principal) => principal,
            Err(refusal) => return rendered(&refusal),
        };

    let Some(request) = GemRequest::of(&method_of(req), &resolved.path) else {
        return rendered(&not_found("the index route was not found".to_string()));
    };
    // Every route this plane serves READS from the repository, so one action is what its
    // policy is evaluated for.
    if let Some(refusal) = policy_refusal(&state.lock(), &resolved, &principal, READ_ACTION) {
        return rendered(&refusal);
    }

    let served = match request {
        GemRequest::Versions => versions_index(&state.lock(), &resolved),
        GemRequest::Info(gem) => info_index(&state.lock(), &resolved, &gem),
        GemRequest::GemFile(file_name) => gem_file(&state.lock(), &resolved, &file_name),
    };
    rendered(&served)
}

// ---------------------------------------------------------------------------
// The compact index protocol: what a path and a method ask for
// ---------------------------------------------------------------------------

/// What one request of the RubyGems compact index asks for.
#[derive(Debug, PartialEq, Eq)]
enum GemRequest {
    /// `GET /versions`: every gem the repository serves, with its versions.
    Versions,
    /// `GET /info/<gem>`: one gem's versions.
    Info(String),
    /// `GET /gems/<file>.gem`: one version's gem file.
    GemFile(String),
}

impl GemRequest {
    /// What `method` on the endpoint path `path` asks for, or `None` for a route this plane
    /// does not serve.
    fn of(method: &str, path: &str) -> Option<Self> {
        let segments: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
        match (method, segments.as_slice()) {
            ("GET", [versions]) if *versions == VERSIONS_ROUTE => Some(Self::Versions),
            ("GET", [info, gem]) if *info == INFO_ROUTE => {
                Some(Self::Info(percent_decoded(gem)?))
            }
            ("GET", [gems, file]) if *gems == GEMS_ROUTE => {
                Some(Self::GemFile(percent_decoded(file)?))
            }
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// The answers
// ---------------------------------------------------------------------------

/// The compact index's gem list: one line per gem the addressed repository serves, naming
/// its versions and the digest of its own `info` file — which is what a client re-reads that
/// file against.
///
/// A repository holding no gem serves the header alone, which is the empty index.
fn versions_index(store: &CaState, resolved: &Resolved) -> Served {
    let mut body = COMPACT_INDEX_HEADER.to_string();
    for package in held_gems(store, resolved) {
        let versions = listed_versions(package);
        if versions.is_empty() {
            continue;
        }
        body.push_str(&format!(
            "{} {} {}\n",
            package.name,
            versions.join(","),
            info_digest(&info_body(package))
        ));
    }
    Served::text(200, INDEX_MEDIA_TYPE, body)
}

/// One gem's compact index entry: a line per version it serves, each pinning the version's
/// gem file by its digest.
fn info_index(store: &CaState, resolved: &Resolved, gem: &str) -> Served {
    let Some(package) = held_gem(store, resolved, gem) else {
        return not_found(crate::state::package_not_found_message(
            PACKAGE_FORMAT_RUBY,
            gem,
        ));
    };
    if listed_versions(package).is_empty() {
        return not_found(crate::state::package_not_found_message(
            PACKAGE_FORMAT_RUBY,
            gem,
        ));
    }
    Served::text(200, INDEX_MEDIA_TYPE, info_body(package))
}

/// The `info` file of `package`, as both the route that serves it and the digest the
/// `versions` line carries read it — so the two can never disagree.
///
/// Each entry is `<version> <dependencies>|<requirements>`: the dependencies a version
/// declares, then the requirements that qualify it, of which the digest of its gem file is
/// the one this service holds. A version whose dependencies are not recorded contributes
/// none, which is an entry with an empty dependency list rather than an invented one.
fn info_body(package: &Package) -> String {
    let mut body = COMPACT_INDEX_HEADER.to_string();
    for version in package.versions.values() {
        if version.status != crate::state::PACKAGE_VERSION_STATUS_PUBLISHED {
            continue;
        }
        let checksum = gem_asset(package, &version.version)
            .map(|asset| format!("{CHECKSUM_REQUIREMENT}:{}", asset.sha256_hex()))
            .unwrap_or_default();
        body.push_str(&format!(
            "{} {INFO_REQUIREMENTS_SEPARATOR}{checksum}\n",
            version.version
        ));
    }
    body
}

/// The digest a `versions` entry pins a gem's `info` file by, which a client compares with
/// the digest of the file it already holds to decide whether to fetch it again: the MD5 of
/// the file's bytes, which is the digest the compact index is specified in.
fn info_digest(info: &str) -> String {
    use ::md5::Digest as _;

    ::hex::encode(::md5::Md5::digest(info.as_bytes()))
}

/// The bytes of the gem file `file_name` names.
///
/// The file is resolved against the ASSETS the repository holds, exactly as a distribution
/// file is on a `pypi` endpoint: a gem is stored under the file name it was published as,
/// which is the `<name>-<version>.gem` a client builds this path from. A version's status
/// decides whether its content is served, independently of whether the index lists it
/// ([`downloadable`]).
fn gem_file(store: &CaState, resolved: &Resolved, file_name: &str) -> Served {
    let holding = held_gems(store, resolved).into_iter().find_map(|package| {
        package
            .versions
            .values()
            .find(|version| version.assets.contains_key(file_name))
            .map(|version| (package, version))
    });
    let Some((package, version)) = holding else {
        return not_found(format!(
            "Package version not found in repository. Asset = {{format={PACKAGE_FORMAT_RUBY}, \
             asset={file_name}}}"
        ));
    };
    if !downloadable(&version.status) {
        return blocked_download(format!(
            "the package version {} of {} is {} and its assets cannot be downloaded",
            version.version, package.name, version.status
        ));
    }
    match version.assets.get(file_name) {
        Some(asset) => Served::bytes(asset.content().to_vec()),
        None => not_found(format!(
            "Package version not found in repository. Asset = {{format={PACKAGE_FORMAT_RUBY}, \
             asset={file_name}}}"
        )),
    }
}

/// Every `ruby` package the addressed repository holds, in the one stored key order.
fn held_gems<'a>(store: &'a CaState, resolved: &Resolved) -> Vec<&'a Package> {
    store
        .domain(&resolved.domain, Some(&resolved.domain_owner))
        .and_then(|domain| domain.repositories.get(&resolved.repository))
        .map(|repository| {
            repository
                .packages
                .values()
                .filter(|package| package.format == PACKAGE_FORMAT_RUBY)
                .collect()
        })
        .unwrap_or_default()
}

/// The `ruby` package the addressed repository holds under the name `gem`, if any. A gem
/// carries no namespace component, so its name alone is its coordinate.
fn held_gem<'a>(store: &'a CaState, resolved: &Resolved, gem: &str) -> Option<&'a Package> {
    store
        .domain(&resolved.domain, Some(&resolved.domain_owner))
        .and_then(|domain| domain.repositories.get(&resolved.repository))
        .and_then(|repository| repository.package(PACKAGE_FORMAT_RUBY, None, gem))
}

/// The versions of `package` the index LISTS: the ones a client may resolve, which are the
/// versions whose assets are complete and listed (`Published`) — the same reading the
/// `pypi` index lists a project's files by. A version in any other status is not offered,
/// while its content is still governed by [`downloadable`].
fn listed_versions(package: &Package) -> Vec<String> {
    package
        .versions
        .values()
        .filter(|version| version.status == crate::state::PACKAGE_VERSION_STATUS_PUBLISHED)
        .map(|version| version.version.clone())
        .collect()
}

/// The asset holding the gem file of `version` of `package`: the one stored under the
/// `<name>-<version>.gem` file name a gem carries, and `None` for a version the repository
/// holds no such file for.
fn gem_asset<'a>(
    package: &'a Package,
    version: &str,
) -> Option<&'a crate::state::Asset> {
    package
        .versions
        .get(version)?
        .assets
        .get(&gem_file_name(&package.name, version))
}

/// The file name a gem is published and fetched under: `<name>-<version>.gem`, which is the
/// name `gem build` writes and the path a client appends to the endpoint.
fn gem_file_name(name: &str, version: &str) -> String {
    format!("{name}-{version}.gem")
}

// ---------------------------------------------------------------------------
// The operation a repository endpoint's traffic is served as
// ---------------------------------------------------------------------------

/// The ONE operation this service serves a `ruby` endpoint's own traffic with.
///
/// A repository endpoint's traffic names no modelled operation, so the service RESOLVES it
/// to this one ([`crate::service::EmulatedService::override_operation`]) rather than letting
/// it fall through to a routing refusal. Being an operation is what gives this plane
/// `auth_schemes` of its own, which is what says the request is NOT SigV4-signed: the
/// credential a `gem` client presents is the authorization token
/// `GetAuthorizationToken` minted, resolved by [`serve`] against the tokens this service
/// remembers minting.
pub struct RubyRegistryEndpoint<Eng> {
    /// The SAME shared engine every operation of this service holds: the gems this index
    /// resolves are the package versions the control plane describes.
    engine: Arc<Eng>,
}

impl<Eng> RubyRegistryEndpoint<Eng> {
    /// Build the endpoint's operation from the shared engine.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: Send + Sync + 'static> ::smithy_server_runtime::ErasedOperation
    for RubyRegistryEndpoint<Eng>
{
    fn run<'r>(
        &'r self,
        _svc: &'r dyn ::smithy_server_runtime::Service,
        req: &'r RtRequest,
        _ctx: &'r ::smithy_server_runtime::OperationContext<'r>,
    ) -> ::smithy_server_runtime::BoxFuture<'r, RtResponse> {
        Box::pin(async move { serve(&*self.engine, req).await })
    }

    /// Served UNSIGNED: a `gem` client presents the repository's authorization token, not a
    /// SigV4 signature, so there is no signature for the framework to verify. The credential
    /// is not skipped — [`serve`] resolves the presented token against the tokens this
    /// service minted and answers `401` for anything else.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        Some(&[])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a compact index path and a method name one RubyGems route, and nothing else is
    /// served.
    #[test]
    fn a_path_and_a_method_name_one_compact_index_route() {
        // (case, method, path, what it asks for rendered as a short description)
        let rows: &[(&str, &str, &str, Option<String>)] = &[
            (
                "the gem list",
                "GET",
                "/versions",
                Some("versions".to_string()),
            ),
            (
                "one gem's versions",
                "GET",
                "/info/rails",
                Some("info rails".to_string()),
            ),
            (
                "a gem name carrying punctuation, percent-encoded",
                "GET",
                "/info/net%2Dhttp",
                Some("info net-http".to_string()),
            ),
            (
                "a gem file",
                "GET",
                "/gems/rails-7.0.0.gem",
                Some("gem rails-7.0.0.gem".to_string()),
            ),
            ("the endpoint root", "GET", "/", None),
            ("a route this index does not serve", "GET", "/specs.4.8.gz", None),
            ("a write to the gem list", "PUT", "/versions", None),
            ("a gem file under no route", "GET", "/rails-7.0.0.gem", None),
        ];
        for (case, method, path, expected) in rows {
            let described = GemRequest::of(method, path).map(|request| match request {
                GemRequest::Versions => "versions".to_string(),
                GemRequest::Info(gem) => format!("info {gem}"),
                GemRequest::GemFile(file) => format!("gem {file}"),
            });
            assert_eq!(
                described, *expected,
                "case {case:?}: expected {expected:?}, got {described:?}"
            );
        }
    }

    /// RULE: the compact index is computed from the versions the repository holds — the
    /// `versions` line names every listed version of a gem and the digest of that gem's own
    /// `info` file, and the `info` file pins each version by the digest of its gem file.
    #[test]
    fn the_index_is_computed_from_the_versions_the_repository_holds() {
        use crate::state::{Asset, Package, PackageVersion};

        let mut package = Package::new(PACKAGE_FORMAT_RUBY, None, "rails");
        // The rows span what an entry generalises over: a version carrying its gem file, a
        // second version of the same gem, and a version whose status withholds it from the
        // index.
        let rows: &[(&str, &str, &str)] = &[
            ("a published version with its gem", "7.0.0", crate::state::PACKAGE_VERSION_STATUS_PUBLISHED),
            ("a second published version", "7.0.1", crate::state::PACKAGE_VERSION_STATUS_PUBLISHED),
            ("an unlisted version", "6.1.0", crate::state::PACKAGE_VERSION_STATUS_UNLISTED),
        ];
        for (_case, version, status) in rows {
            let file_name = gem_file_name("rails", version);
            let content = format!("the gem {file_name}").into_bytes();
            package.versions.insert(
                (*version).to_string(),
                PackageVersion {
                    version: (*version).to_string(),
                    status: (*status).to_string(),
                    published_time: SystemTime::UNIX_EPOCH,
                    origin_type: crate::state::PACKAGE_VERSION_ORIGIN_INTERNAL.to_string(),
                    entry_point_repository: "gems".to_string(),
                    assets: ::std::collections::BTreeMap::from([(
                        file_name.clone(),
                        Asset::new(&file_name, content),
                    )]),
                    manifest: None,
                    readme: None,
                    sequence_number: 1,
                },
            );
        }

        let info = info_body(&package);
        // Only the listed versions are in the file, each pinned by the digest of its own
        // stored bytes.
        let expected_lines: Vec<String> = ["7.0.0", "7.0.1"]
            .iter()
            .map(|version| {
                let digest = gem_asset(&package, version)
                    .map(|asset| asset.sha256_hex().to_string())
                    .unwrap_or_default();
                format!("{version} |{CHECKSUM_REQUIREMENT}:{digest}")
            })
            .collect();
        let expected = format!("{COMPACT_INDEX_HEADER}{}\n", expected_lines.join("\n"));
        assert_eq!(
            info, expected,
            "case \"the info file\": expected {expected:?}, got {info:?}"
        );
        assert!(
            !info.contains("6.1.0"),
            "case \"an unlisted version\": expected it to be left out of {info:?}"
        );

        // And the `versions` line names those versions and the digest of that very file.
        let listed = listed_versions(&package);
        assert_eq!(
            listed,
            vec!["7.0.0".to_string(), "7.0.1".to_string()],
            "case \"the listed versions\": got {listed:?}"
        );
        let digest = info_digest(&info);
        assert_eq!(
            digest.len(),
            32,
            "case \"the info digest\": expected an MD5 in hex, got {digest:?}"
        );
    }
}
