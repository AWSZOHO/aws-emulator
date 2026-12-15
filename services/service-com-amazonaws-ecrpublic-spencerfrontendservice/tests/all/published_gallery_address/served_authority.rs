// SPDX-License-Identifier: CC0-1.0

//! What the AUTHORITY of every published URI is SHAPED like, read off the authority itself and
//! driven end to end over the wire.
//!
//! The parent suite asserts the VALUE this registry publishes. This child asserts the SHAPE
//! that value has to have, from `Registry$registryUri`, "The URI of a public registry. The URI
//! contains a universal prefix and the registry alias": the authority ahead of the first `/` is
//! that universal prefix — the two fixed `public`.`ecr` labels over a non-empty domain, the one
//! THIS EMULATOR is served in — with no port, because a client writes the value into an image
//! reference, where a `:port` in the registry component reads as a tag delimiter. It is never a
//! host in a zone AWS serves its own endpoints in, which resolves nowhere near this emulator
//! or, worse, at the real public gallery. It carries nothing of the registry's IDENTITY either:
//! no `dkr` label, no account id and no Region label, those being the private registry's
//! `<account>.dkr.ecr.<region>` form, which is why an `ecr-public` ARN's region field is empty.
//! Behind the authority come the registry's own alias and, for a repository, that repository's
//! name.
//!
//! The rows span the class the rule generalises over: the socket this emulator is SERVED at
//! (each loopback spelling, a port a caller cannot predict, no port at all, and a process
//! served on no port) crossed with the endpoint a CALLER states (its own socket, a host nothing
//! here answers on, no endpoint at all), the repository-name forms the modelled
//! `RepositoryName` admits, and all four operations that publish such a URI. Each row names the
//! authority published to it, so a published value carrying anybody else's host — the gallery
//! AWS serves among them — or a port fails here whatever the implementation composes it from.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_ecrpublic_spencerfrontendservice::state::registry_address;
use service_com_amazonaws_ecrpublic_spencerfrontendservice::state::GALLERY_HOST;
use service_com_amazonaws_ecrpublic_spencerfrontendservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::repository_image_lifecycle::{call_addressed, registry_alias, REGISTRY_ID};

/// The Region every call in this suite is signed for, and a string no published URI may carry:
/// a public registry is one global registry, so no Region belongs in one.
const SIGNED_REGION: &str = "us-east-1";

/// The label the PRIVATE registry's authority carries and a public one never does
/// (`<account>.dkr.ecr.<region>`), asserted absent so a published authority cannot drift into
/// the private form.
const PRIVATE_REGISTRY_LABEL: &str = "dkr";

/// The authority an emulator served on any spelling of the LOOPBACK interface publishes: the
/// universal prefix over the zone RFC 6761 reserves for that interface, which is the zone an
/// address literal of it is served in. Spelled out rather than composed from the crate.
const LOOPBACK_PUBLISHED_AUTHORITY: &str = "public.ecr.localhost";

/// The authority an emulator served on no port at all publishes: the universal prefix over the
/// domain of the base such a process reports for itself
/// (`smithy_server_runtime::UNSERVED_URL_BASE`).
const UNSERVED_PUBLISHED_AUTHORITY: &str = "public.ecr.emulator.invalid";

/// One address this emulator is served at, one endpoint a caller states while reaching it, and
/// the authority published to that call — which is the universal prefix over the domain the
/// SERVED address is in, whatever the caller stated.
struct Case {
    case: &'static str,
    /// The base this emulator reports as its own endpoint, or `None` for a process served on no
    /// port at all (`smithy_server_runtime::UNSERVED_URL_BASE`).
    served: Option<&'static str>,
    /// The `Host` the call states, where it states one.
    host: Option<&'static str>,
    /// The authority every URI published to that call leads with.
    published: &'static str,
}

/// The rows the table drives: the sockets the core can bind, in each spelling and with ports a
/// caller cannot predict, crossed with what a caller claims about where it dialled — a claim
/// that reaches neither the fixed labels nor the domain behind them.
fn cases() -> Vec<Case> {
    vec![
        Case {
            case: "served on the loopback IPv4 socket, dialled at that socket",
            served: Some("https://127.0.0.1:9297"),
            host: Some("127.0.0.1:9297"),
            published: LOOPBACK_PUBLISHED_AUTHORITY,
        },
        Case {
            case: "served on a port a caller cannot predict, stating no endpoint",
            served: Some("https://127.0.0.1:41125"),
            host: None,
            published: LOOPBACK_PUBLISHED_AUTHORITY,
        },
        Case {
            case: "served under the zone RFC 6761 reserves for that interface",
            served: Some("https://localhost:39355"),
            host: Some("localhost:39355"),
            published: LOOPBACK_PUBLISHED_AUTHORITY,
        },
        Case {
            case: "served on the loopback IPv6 socket, dialled by a name nothing here answers on",
            served: Some("https://[::1]:38001"),
            host: Some("gallery.example.test:41815"),
            published: LOOPBACK_PUBLISHED_AUTHORITY,
        },
        Case {
            case: "served with no port stated",
            served: Some("https://127.0.0.1"),
            host: None,
            published: LOOPBACK_PUBLISHED_AUTHORITY,
        },
        Case {
            case: "served on no port at all",
            served: None,
            host: None,
            published: UNSERVED_PUBLISHED_AUTHORITY,
        },
    ]
}

/// The repository names each row creates, spanning the forms the modelled `RepositoryName`
/// `^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$` (length 2..205)
/// admits: the shortest the bound allows, a flat name, a name carrying each separator, and
/// namespaced names of two and three segments. Source: the model, via
/// `smithy_query(query="shape", shape="Repository")`.
const REPOSITORY_NAMES: [&str; 5] = [
    "ab",
    "nginx",
    "team.app_v1-2",
    "project-a/nginx-web-app",
    "org/team/app",
];

/// One emulator carrying only this service, served at `served`.
fn emulator_served_at(served: Option<&str>) -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The signature itself is not what these cases are about; the credential scope still routes
    // the request to `ecr-public`.
    router.set_request_authentication(false);
    if let Some(base) = served {
        router.set_url_base(
            smithy_server_runtime::EndpointUrl::parse(base).expect("the base URL must parse"),
        );
    }
    router.register_service(EmulatedService::new(engine));
    router
}

/// The string at `path` of `body` — an object member by name, a list element by index.
fn string_at(case: &str, body: &Value, path: &[&str]) -> String {
    let mut value = body;
    for step in path {
        value = match step.parse::<usize>() {
            Ok(index) => &value[index],
            Err(_) => &value[*step],
        };
    }
    value
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {path:?}, got {body}"))
        .to_string()
}

/// Assert the SHAPE of the authority `uri` leads with — the ECR Public universal prefix over a
/// non-empty domain, carrying no port, nothing of the registry's identity and nothing of AWS's
/// own hosts — that it is `published`, the prefix over the domain this emulator is served in,
/// and that the path behind it is `expected_path`.
fn assert_served_authority_shape(case: &str, uri: &str, published: &str, expected_path: &str) {
    let (authority, path) = uri
        .split_once('/')
        .unwrap_or_else(|| panic!("case {case:?}: {uri:?} names no path"));
    assert_eq!(
        path, expected_path,
        "case {case:?}: expected the path {expected_path:?}, got {path:?} in {uri:?}"
    );
    assert_eq!(
        authority, published,
        "case {case:?}: expected the universal prefix over the domain this emulator is served \
         in, got {authority:?} in {uri:?}"
    );
    // An authority and nothing else, and no port: a client writes the value into an image
    // reference, so a scheme, a userinfo or a `:port` in the registry component is not a
    // registry name at all.
    assert!(
        service_common::data_plane_addressing::is_host_shaped(authority)
            && !authority.contains('@')
            && !authority.contains(':'),
        "case {case:?}: expected a bare portless authority, got {authority:?} in {uri:?}"
    );
    // The reading side of the publishing: what was published leads with the fixed labels over a
    // non-empty domain, which is what keeps a reference composed on it resolving to this
    // gallery, and that domain is one this emulator answers on.
    assert!(
        registry_address::names_the_public_gallery(authority),
        "case {case:?}: expected a public-registry authority, got {authority:?}"
    );
    assert!(
        registry_address::names_this_emulator(authority),
        "case {case:?}: expected the prefix over a domain this emulator answers on, got \
         {authority:?}"
    );
    // Never a host AWS serves — neither its own endpoints nor its public gallery — because a
    // client that dialled one would leave the emulated environment.
    assert!(
        !service_common::data_plane_addressing::addresses_an_aws_endpoint(authority),
        "case {case:?}: expected no host AWS serves its own endpoints at, got {authority:?}"
    );
    assert_ne!(
        authority, GALLERY_HOST,
        "case {case:?}: expected no authority of AWS's own gallery, got {authority:?}"
    );
    // Nothing of the registry's identity: that is reported in `registryId` and in the ARN.
    let labels: Vec<&str> = authority.split('.').collect();
    for forbidden in [PRIVATE_REGISTRY_LABEL, REGISTRY_ID, SIGNED_REGION] {
        assert!(
            !labels.contains(&forbidden),
            "case {case:?}: expected no {forbidden:?} label in a public registry's authority, \
             got {authority:?}"
        );
    }
}

#[tokio::test]
async fn every_published_authority_is_the_universal_prefix_of_this_gallery() {
    // RULE: the authority of every published URI is the ECR Public universal prefix — the fixed
    // `public`.`ecr` labels over the domain this emulator is served in, with no port — and the
    // path behind it is the registry's alias and the repository's own name.
    for case in cases() {
        let router = emulator_served_at(case.served);
        let alias = registry_alias();

        let registries = call_addressed(
            &router,
            case.case,
            case.host,
            None,
            "DescribeRegistries",
            json!({}),
        )
        .await;
        let registry_uri = string_at(case.case, &registries, &["registries", "0", "registryUri"]);
        assert_served_authority_shape(case.case, &registry_uri, case.published, &alias);

        for name in REPOSITORY_NAMES {
            let row = format!("{}, repository {name}", case.case);
            let created = call_addressed(
                &router,
                &row,
                case.host,
                None,
                "CreateRepository",
                json!({"repositoryName": name}),
            )
            .await;
            let named = call_addressed(
                &router,
                &row,
                case.host,
                None,
                "DescribeRepositories",
                json!({"repositoryNames": [name]}),
            )
            .await;
            let page = call_addressed(
                &router,
                &row,
                case.host,
                None,
                "DescribeRepositories",
                json!({}),
            )
            .await;
            let listed = page["repositories"]
                .as_array()
                .and_then(|page| {
                    page.iter()
                        .find(|repository| repository["repositoryName"] == json!(name))
                        .cloned()
                })
                .unwrap_or_else(|| panic!("case {row:?}: expected it listed, got {page}"));
            let deleted = call_addressed(
                &router,
                &row,
                case.host,
                None,
                "DeleteRepository",
                json!({"repositoryName": name}),
            )
            .await;

            for (operation, repository) in [
                ("CreateRepository", created["repository"].clone()),
                (
                    "DescribeRepositories by name",
                    named["repositories"][0].clone(),
                ),
                ("DescribeRepositories", listed),
                ("DeleteRepository", deleted["repository"].clone()),
            ] {
                let row = format!("{row}, {operation}");
                let uri = string_at(&row, &repository, &["repositoryUri"]);
                assert_served_authority_shape(
                    &row,
                    &uri,
                    case.published,
                    &format!("{alias}/{name}"),
                );
                // The repository's URI is the registry's URI extended by that repository's own
                // name, which is the composition a client splits and extends.
                assert_eq!(
                    uri,
                    format!("{registry_uri}/{name}"),
                    "case {row:?}: expected the registry URI followed by the repository name, \
                     got {uri:?}"
                );
            }
        }
    }
}
