// SPDX-License-Identifier: CC0-1.0

//! What a client that DIALS a published URI reaches: this emulator, on a real socket.
//!
//! The sibling suites read the published authority off the response and judge it in process.
//! This one judges it the way a customer does — by resolving the name it was handed and
//! opening a connection to the loopback interface those addresses name.
//! `Registry$registryUri` is "The URI of a public registry. The URI contains a universal prefix
//! and the registry alias" and `Repository$repositoryUri` is "The URI for the repository. You
//! can use this URI for container image `push` and `pull` operations"
//! (`smithy_query(query="shape", shape="Registry,Repository")`): a client splits the authority
//! ahead of the first `/` out of either value and OPENS A CONNECTION to it. So the authority
//! has to be an address a client of this process can reach — a host that resolves to an
//! interface this emulator answers on, and the PORT the socket that answered the call is served
//! on — and never a registry name composed here, which no resolver on the machine a client runs
//! on answers, nor a host AWS serves, which resolves away from this process entirely.
//!
//! Each row serves ONE emulator of its own on a port the operating system hands out, and
//! differs in the spelling of the address that emulator reports for itself (the loopback
//! interface's own literal, and the zone RFC 6761 reserves for it) — so the published value
//! follows the socket rather than any constant, and a row's resolution leg is a real name
//! lookup rather than a literal. Every call after the first is made at the address the API
//! itself published — its own port, with its own authority stated — over a raw HTTP/1.1
//! exchange, which is what makes a published name that nothing answers fail here: the
//! resolution fails, or the addresses it answers with are not this machine's.
//!
//! The rows then cross the repository-name forms the modelled `RepositoryName` pattern admits
//! with every operation that publishes such a URI — `CreateRepository`, `DescribeRepositories`
//! by name, each page of a `maxResults` walk, and `DeleteRepository` — because the authority
//! is a property of the SERVICE and so cannot move with the operation, with the page size or
//! with a resumed page. `repositoryUri == registryUri + "/" + repositoryName` is read back on
//! every one of them, and the authority itself is judged by the sibling module's reading of
//! that shape (`super::served_authority::assert_served_authority_shape`) rather than by a
//! second copy of it.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_ecrpublic_spencerfrontendservice::state::API_REGION;
use service_com_amazonaws_ecrpublic_spencerfrontendservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use super::served_authority::{assert_served_authority_shape, string_at};
use crate::logo_asset_wire_probe::head_and_body;
use crate::repository_image_lifecycle::registry_alias;

/// The `X-Amz-Target` prefix from the crate's `OPERATIONS.md` wire-protocol section.
const TARGET_PREFIX: &str = "SpencerFrontendService";

/// The repository names the rows create, spanning the forms the modelled `RepositoryName`
/// `^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$` (length 2..205)
/// admits: the shortest the bound allows, a flat name, a name carrying each separator and a
/// namespaced one. Source: the model, via `smithy_query(query="shape", shape="Repository")`.
const REPOSITORY_NAMES: [&str; 4] = ["ab", "nginx", "team.app_v1-2", "project-a/nginx-web-app"];

/// The page sizes the `maxResults` walk is driven at: the smallest the modelled
/// `DescribeRepositories$maxResults` `@range 1..1000` admits, and one that holds more than the
/// registry has, so the walk is both several pages and one.
const PAGE_SIZES: [i64; 2] = [1, 1000];

/// One emulator served on a socket of its own, and the address it reports for itself.
struct Served {
    case: &'static str,
    /// The `host[:port]` every URI that emulator publishes has to lead with: the address it is
    /// served at, its port kept, because the port is half of what a client connects to.
    authority: String,
    /// The port the socket really answers on, which the published authority must name.
    port: u16,
}

/// Stand up one emulator carrying only this service, serve it on a port the operating system
/// hands out, and report the address it is served at under the spelling `host`.
///
/// The emulator is told where it is served exactly as the boot path tells it
/// (`EmulatorService::serving_at`, "called once the data port is bound and before it serves,
/// with the URL clients reach it at"), so what it publishes is read from the same place a
/// booted emulator reads it. That URL is stated `https`, which is the only scheme an endpoint
/// parses as, while the socket under test speaks plain HTTP/1.1: what these rows assert is the
/// AUTHORITY a client dials, so no TLS behaviour is covered here.
async fn served_at(case: &'static str, host: &str) -> Served {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The signature itself is not what these cases are about; the credential scope below still
    // routes the request to `ecr-public`.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));

    let (endpoint, served) = emulator_server::serve_on_ephemeral_port(router).await;
    let port: u16 = endpoint
        .rsplit(':')
        .next()
        .and_then(|port| port.parse().ok())
        .unwrap_or_else(|| panic!("case {case:?}: expected a served port, got {endpoint:?}"));
    let authority = format!("{host}:{port}");
    emulator_server::EmulatorService::serving_at(&served, &format!("https://{authority}"));
    Served {
        case,
        authority,
        port,
    }
}

/// An address this registry PUBLISHED, resolved: the authority as the response carries it, and
/// the loopback port a client reaches it at.
#[derive(Debug)]
struct Published {
    /// The `host[:port]` the published URI leads with, stated on every request made to it.
    authority: String,
    /// The port that authority resolved to, which is what a client connects to.
    port: u16,
}

/// One `awsJson1_1` call made at the address this registry published — the loopback interface
/// its authority resolved to, on the port that authority names, with that authority stated as
/// the request's own host — and the status and body the socket answered with.
///
/// `connection: close` so the read below terminates on EOF rather than on a parse of the
/// framing, which is not what this suite is about.
fn call_dialled(at: &Published, case: &str, operation: &str, body: &Value) -> (u16, Value) {
    let payload = serde_json::to_vec(body).expect("the request body serializes");
    let authority = &at.authority;
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, at.port)).unwrap_or_else(|error| {
        panic!("case {case:?}: expected to reach the published address {authority:?}: {error}")
    });
    let head = format!(
        "POST / HTTP/1.1\r\nhost: {authority}\r\ncontent-type: application/x-amz-json-1.1\r\n\
         x-amz-target: {TARGET_PREFIX}.{operation}\r\nauthorization: AWS4-HMAC-SHA256 \
         Credential=AKIDECRPUBLIC/20260101/{API_REGION}/ecr-public/aws4_request, \
         SignedHeaders=host;x-amz-target, Signature=00\r\ncontent-length: {}\r\n\
         connection: close\r\n\r\n",
        payload.len()
    );
    stream
        .write_all(head.as_bytes())
        .and_then(|()| stream.write_all(&payload))
        .unwrap_or_else(|error| panic!("case {case:?}: expected to send {operation}: {error}"));
    let mut answer = Vec::new();
    stream
        .read_to_end(&mut answer)
        .unwrap_or_else(|error| panic!("case {case:?}: expected an answer: {error}"));

    // The head and the body as the socket delivered them, by the one reading of that framing
    // this test target has (`crate::logo_asset_wire_probe::head_and_body`).
    let (head, body) = head_and_body(&answer, case);
    let status: u16 = head
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap_or_else(|| panic!("case {case:?}: expected a status line, got {head:?}"));
    let body = String::from_utf8_lossy(&body).to_string();
    let parsed = serde_json::from_str(&body).unwrap_or_else(|error| {
        panic!("case {case:?}: expected a JSON body ({error}), got {body:?}")
    });
    (status, parsed)
}

/// One call at the published address that must answer `200`, with its body.
fn ok_dialled(at: &Published, case: &str, operation: &str, body: Value) -> Value {
    let (status, answered) = call_dialled(at, case, operation, &body);
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} at {:?} to answer 200, got {status} with {answered}",
        at.authority
    );
    answered
}

/// Where the authority a published URI leads with really leads, read the way a client reads it:
/// every address a resolver answers the name with has to be an interface this machine answers
/// on, and has to carry `served_port`, the port the socket that answered the call is open on.
///
/// A name nothing resolves fails here — which is what a registry name composed in this process
/// is — and so does a host AWS serves, which resolves away from this machine. Nothing is
/// connected to from here: the addresses are judged first, and the call that follows is made on
/// the loopback interface.
fn resolved(case: &str, uri: &str, served_port: u16) -> Published {
    let authority = uri.split('/').next().unwrap_or_default().to_string();
    let resolved: Vec<SocketAddr> = authority
        .to_socket_addrs()
        .unwrap_or_else(|error| {
            panic!("case {case:?}: expected {authority:?} to resolve, it does not: {error}")
        })
        .collect();
    assert!(
        !resolved.is_empty(),
        "case {case:?}: expected {authority:?} to resolve to an address, it resolved to none"
    );
    for address in &resolved {
        assert!(
            address.ip().is_loopback(),
            "case {case:?}: expected {authority:?} to name an interface this emulator answers \
             on, it resolved to {address:?}"
        );
        assert_eq!(
            address.port(),
            served_port,
            "case {case:?}: expected the serving port {served_port} in {authority:?}, got \
             {address:?}"
        );
    }
    Published {
        authority,
        port: served_port,
    }
}

/// Every `(repositoryName, repositoryUri)` pair a `DescribeRepositories` walk reports at
/// `page_size`, read through the published address one page at a time.
fn walked(at: &Published, case: &str, page_size: i64) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    let mut token: Option<String> = None;
    // A registry holding four repositories needs at most five requests at the smallest page
    // size; the bound keeps a token that never clears from walking forever.
    for _ in 0..=REPOSITORY_NAMES.len() {
        let mut request = json!({ "maxResults": page_size });
        if let Some(token) = &token {
            request["nextToken"] = json!(token);
        }
        let answered = ok_dialled(at, case, "DescribeRepositories", request);
        for repository in answered["repositories"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a page, got {answered}"))
        {
            pairs.push((
                string_at(case, repository, &["repositoryName"]),
                string_at(case, repository, &["repositoryUri"]),
            ));
        }
        token = answered["nextToken"].as_str().map(str::to_string);
        if token.is_none() {
            break;
        }
    }
    assert!(
        token.is_none(),
        "case {case:?}: expected the walk at maxResults {page_size} to end, it kept paging"
    );
    pairs
}

/// RULE: the authority of every URI this registry publishes is an address a client reaches
/// THIS EMULATOR at — a host that resolves to an interface this process answers on, and the
/// port the socket that answered the call is served on — so a client that composes a container
/// reference on the value the API handed it stays inside the emulator, and the registry's URI
/// extended by a repository's own name is that repository's URI on every operation that
/// reports one.
#[tokio::test(flavor = "multi_thread")]
async fn every_published_authority_is_dialled_back_to_this_emulator() {
    let rows: [(&'static str, &str); 2] = [
        ("served on the loopback interface's own literal", "127.0.0.1"),
        (
            "served under the zone RFC 6761 reserves for that interface",
            "localhost",
        ),
    ];
    let alias = registry_alias();

    for (case, host) in rows {
        let served = served_at(case, host).await;
        let case = served.case;

        // What the registry publishes for ITSELF, read at the socket it is served on: the only
        // thing a client has to go on is this value.
        let at = Published {
            authority: served.authority.clone(),
            port: served.port,
        };
        let registries = {
            let case = format!("{case}, DescribeRegistries");
            tokio::task::spawn_blocking(move || {
                ok_dialled(&at, &case, "DescribeRegistries", json!({}))
            })
            .await
            .expect("the socket exchange runs to completion")
        };
        let registry_uri = string_at(case, &registries, &["registries", "0", "registryUri"]);
        assert_served_authority_shape(case, &registry_uri, &served.authority, &alias);

        // The reachability leg: the name the value leads with answers with addresses of this
        // machine, on the port the socket that served the call is open on.
        let at = resolved(case, &registry_uri, served.port);

        // Every operation that publishes such a URI, driven AT the published address.
        let alias = alias.clone();
        let registry = registry_uri.clone();
        let row = case;
        tokio::task::spawn_blocking(move || {
            let published = at.authority.clone();
            for name in REPOSITORY_NAMES {
                let case = format!("{row}, repository {name}");
                let created = ok_dialled(
                    &at,
                    &case,
                    "CreateRepository",
                    json!({ "repositoryName": name }),
                );
                let named = ok_dialled(
                    &at,
                    &case,
                    "DescribeRepositories",
                    json!({ "repositoryNames": [name] }),
                );
                for (operation, repository) in [
                    ("CreateRepository", created["repository"].clone()),
                    (
                        "DescribeRepositories by name",
                        named["repositories"][0].clone(),
                    ),
                ] {
                    let case = format!("{case}, {operation}");
                    let uri = string_at(&case, &repository, &["repositoryUri"]);
                    assert_served_authority_shape(
                        &case,
                        &uri,
                        &published,
                        &format!("{alias}/{name}"),
                    );
                    assert_eq!(
                        uri,
                        format!("{registry}/{name}"),
                        "case {case:?}: expected the registry URI followed by the repository \
                         name, got {uri:?}"
                    );
                }
            }

            // The page a client enumerating push targets reads, at each page size: every
            // element carries the same authority and its OWN name, whether the walk is one
            // page or several.
            for page_size in PAGE_SIZES {
                let case = format!("{row}, maxResults {page_size}");
                let pairs = walked(&at, &case, page_size);
                assert_eq!(
                    pairs.len(),
                    REPOSITORY_NAMES.len(),
                    "case {case:?}: expected every repository listed, got {pairs:?}"
                );
                for (name, uri) in pairs {
                    let case = format!("{case}, {name}");
                    assert_served_authority_shape(
                        &case,
                        &uri,
                        &published,
                        &format!("{alias}/{name}"),
                    );
                    assert_eq!(
                        uri,
                        format!("{registry}/{name}"),
                        "case {case:?}: expected the registry URI followed by the repository \
                         name, got {uri:?}"
                    );
                }
            }

            // The last reader of the record reports the same address the create did.
            for name in REPOSITORY_NAMES {
                let case = format!("{row}, repository {name}, DeleteRepository");
                let deleted = ok_dialled(
                    &at,
                    &case,
                    "DeleteRepository",
                    json!({ "repositoryName": name }),
                );
                let uri = string_at(&case, &deleted["repository"], &["repositoryUri"]);
                assert_served_authority_shape(&case, &uri, &published, &format!("{alias}/{name}"));
                assert_eq!(
                    uri,
                    format!("{registry}/{name}"),
                    "case {case:?}: expected the registry URI followed by the repository name, \
                     got {uri:?}"
                );
            }
        })
        .await
        .expect("the socket exchanges run to completion");
    }
}
