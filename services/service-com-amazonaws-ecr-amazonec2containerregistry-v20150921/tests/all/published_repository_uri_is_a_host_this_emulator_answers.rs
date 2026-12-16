// SPDX-License-Identifier: CC0-1.0

//! WHOSE host the authority of a published `Repository$repositoryUri` is — this emulator's own,
//! or a name this service minted that nothing on the machine resolves.
//!
//! The rule under test: **the authority every `Repository`-shaped response publishes ahead of the
//! repository's name is an address THIS EMULATOR is reached at — a `host:port` of the interface
//! the core binds its listeners on, or, for an emulator that was given no listener at all, the
//! endpoint the caller reached it on — and never a name this service composed for the registry,
//! because a client that does what the member documents opens a connection to the value it was
//! handed and only an address of this process answers.**
//!
//! ```text
//! smithy_query(query="doc",shape="Repository",member="repositoryUri",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```
//!
//! `Repository$repositoryUri` is "The URI for the repository. You can use this URI for container
//! image `push` and `pull` operations". On AWS the authority half is the registry's own DNS name
//! (`AuthorizationData$proxyEndpoint`: "The Amazon ECR registry URL format is
//! `https://aws_account_id.dkr.ecr.region.amazonaws.com`"), a host the client's resolver answers
//! with the hosts serving the registry API it then pushes to and pulls from. The requirement that
//! carries over is structural rather than lexical: the authority published has to be one the
//! client that received it can REACH. A name this emulator mints for the registry is not — no
//! resolver outside this process answers it — so every consumer of the value is pointed at a host
//! nothing answers on, and a container build, a task definition pinning the value and a pull all
//! stop there. This registry's own documented name is SERVED beside the address instead, for an
//! in-process client that resolves it, which the second test holds.
//!
//! What this suite adds to its siblings — which assert a client DIALS the value
//! (`crate::published_repository_address_is_dialable`), that it is the socket's own address
//! (`crate::published_repository_uri_is_a_bound_socket`) and that the registry an address serves
//! is the one holding the repository
//! (`crate::published_authority_resolves_to_the_registry_serving_it`) — is the NEGATIVE half: the
//! published authority is held to be a host of this emulator and asserted NOT to be a registry
//! name this service composed, across every address this emulator may be reached at, including an
//! emulator served at no address of its own.
//!
//! The rows differ along what the rule generalises over: the address this emulator is SERVED at
//! (two ports of the loopback interface, the loopback zone's own name, this service's own
//! endpoint host and a host an operator serves the process under), the Region — and so the
//! partition — whose registry holds the repository, the repository-name forms
//! `RepositoryName`'s pattern admits, and the operation reporting the repository.
//!
//! ```text
//! smithy_query(query="shape",shape="RepositoryName",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```

use serde_json::{json, Value};
use service_com_amazonaws_ecr_amazonec2containerregistry_v20150921 as ecr;

use crate::wire::{
    assert_published_registry_authority, at, call_addressed_to, dialled_repository_uri,
    emulator_served_at_with_engine, emulator_unserved, endpoint_host, ok_in_region,
    registry_connect_and_get, registry_socket_address, REGISTRY_ID,
};

/// The addresses the rows serve this emulator's own API at: two ports of the loopback interface,
/// the name RFC 6761 reserves for that interface, this service's own endpoint host under it, and
/// a host an operator serves the process under — the addresses a published value deriving a name
/// of its own from the serving endpoint would follow into.
const SERVED_BASES: [(&str, &str); 5] = [
    ("a loopback literal", "https://127.0.0.1:9297"),
    ("another port of the loopback interface", "https://127.0.0.1:34567"),
    ("the loopback zone's own name", "https://localhost:39355"),
    ("this service's own endpoint host", "https://ecr.localhost:8443"),
    (
        "a host an operator serves the process under",
        "https://registry.emulator.test:8443",
    ),
];

/// The Regions the rows hold repositories in: two commercial Regions, one whose partition
/// publishes a DNS suffix of its own, and a GovCloud Region.
///
/// Source: the `region` label of the registry URL format `AuthorizationData$proxyEndpoint`
/// documents; the partitions are those the AWS SDK partition metadata (`endpoints.json`)
/// publishes.
const HOLDING_REGIONS: [&str; 4] = ["us-west-2", "eu-west-1", "cn-north-1", "us-gov-west-1"];

/// The repository names the rows span — forms `RepositoryName`'s pattern admits: the shortest the
/// length bound allows, a plain name, and a namespaced one whose own `/` follows the authority's.
const REPOSITORY_NAMES: [&str; 3] = ["ab", "answered", "team/answered"];

/// The string at `pointer`, or a panic naming the case and the body that carried none.
fn text(case: &str, body: &Value, pointer: &str) -> String {
    at(body, pointer)
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {pointer}, got {body}"))
        .to_string()
}

/// Read the `Repository` at `pointer`, assert its `repositoryUri` is `<authority>/<name>` whose
/// authority is a host this emulator is reached at rather than a name this service minted, and
/// answer the authority.
fn consumed_authority(case: &str, body: &Value, pointer: &str, name: &str) -> String {
    let uri = text(case, body, &format!("{pointer}/repositoryUri"));
    let (authority, path) = dialled_repository_uri(case, &uri);
    assert_eq!(
        path, name,
        "case {case:?}: expected the repository's own name as the path of {uri:?}, got {path:?}"
    );

    // The negative half of the rule: a name this service composed for the registry — the owning
    // account's registry id, the fixed `dkr` and `ecr` labels and the Region, over whatever zone
    // — is read back by this service's own one reading of such a host, and is never what a client
    // is handed, because no resolver on the machine a client runs on answers it.
    let minted = ecr::state::registry_host_parts(&authority);
    assert!(
        minted.is_none(),
        "case {case:?}: expected an address this emulator answers rather than a registry name it \
         minted, got {authority:?} ({minted:?})"
    );
    assert_published_registry_authority(case, &authority);
    authority
}

/// RULE: every `Repository`-shaped response publishes its `repositoryUri` on a `host:port` of the
/// interface the core binds its listeners on — whichever address this emulator is served at,
/// whatever Region holds the repository, whatever the repository is named, and whichever
/// operation reports it.
#[tokio::test]
async fn every_published_repository_uri_carries_a_host_this_emulator_is_reached_at() {
    for (served_case, served_base) in SERVED_BASES {
        let (router, engine) = emulator_served_at_with_engine(served_base);
        for region in HOLDING_REGIONS {
            for name in REPOSITORY_NAMES {
                let case = format!("{served_case} ({served_base}), {region}, repository {name}");

                let created = ok_in_region(
                    &router,
                    &case,
                    region,
                    "CreateRepository",
                    &json!({"repositoryName": name}),
                )
                .await;
                let published = consumed_authority(&case, &created, "/repository", name);

                // The address published is the socket this emulator serves that registry on, so
                // the value is dialable wherever the control plane itself is served.
                let socket = registry_socket_address(&engine, region);
                assert_eq!(
                    published, socket,
                    "case {case:?}: expected the address of the socket serving this registry, got \
                     {published:?} against {socket:?}"
                );

                // The read-back and the delete publish the same address a client already holds.
                let described = ok_in_region(
                    &router,
                    &case,
                    region,
                    "DescribeRepositories",
                    &json!({"repositoryNames": [name]}),
                )
                .await;
                let read = consumed_authority(&case, &described, "/repositories/0", name);
                assert_eq!(
                    read, published,
                    "case {case:?}: expected the read to publish the address the create did, got \
                     {read:?}"
                );

                let removed = ok_in_region(
                    &router,
                    &case,
                    region,
                    "DeleteRepository",
                    &json!({"repositoryName": name, "force": true}),
                )
                .await;
                let echoed = consumed_authority(&case, &removed, "/repository", name);
                assert_eq!(
                    echoed, published,
                    "case {case:?}: expected the delete to echo the address the create published, \
                     got {echoed:?}"
                );
            }
        }
    }
}

/// RULE: an emulator served at NO address of its own — the router a host process embeds and
/// drives in process, which reports the unserved base for itself — still publishes a `host:port`
/// of the interface the core binds its listeners on, and never the unserved name or a name this
/// service minted: the socket opened for the registry is the address a client of that process
/// reaches it at.
#[tokio::test]
async fn an_emulator_served_at_no_address_publishes_the_socket_it_opened() {
    let router = emulator_unserved();
    for region in HOLDING_REGIONS {
        // The host the caller addressed, which is this service's own endpoint host for the Region
        // — a host of AWS's own, so a value derived from the address this caller reached would
        // resolve at AWS rather than anywhere near this process.
        let reached = endpoint_host(region);
        let case = format!("{region}, reached at {reached}");
        let created = call_addressed_to(
            &router,
            &reached,
            region,
            "CreateRepository",
            &json!({"repositoryName": "unlistened"}),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected the create to be served, got HTTP {} with {:?}",
            created.status, created.body
        );
        let uri = text(&case, &created.body, "/repository/repositoryUri");
        let (authority, path) = dialled_repository_uri(&case, &uri);
        assert_eq!(
            path, "unlistened",
            "case {case:?}: expected the repository's own name as the path of {uri:?}, got \
             {path:?}"
        );
        let minted = ecr::state::registry_host_parts(&authority);
        assert!(
            minted.is_none(),
            "case {case:?}: expected an address this emulator answers rather than a registry name \
             this service minted, got {authority:?} ({minted:?})"
        );
        assert_ne!(
            authority, reached,
            "case {case:?}: expected an address of this process rather than the host of AWS's own \
             this caller addressed, got {authority:?}"
        );
        assert_published_registry_authority(&case, &authority);
    }
}

/// RULE: this registry's own documented NAME is SERVED beside the address it publishes — a client
/// INSIDE this process that resolves the name reaches the same registry API — while the value a
/// client is HANDED stays the address.
#[tokio::test]
async fn the_registrys_own_name_is_served_beside_the_address_it_publishes() {
    let (router, engine) = emulator_served_at_with_engine("https://127.0.0.1:9297");
    for region in HOLDING_REGIONS {
        let case = format!("{region}, the registry's own name");
        let created = ok_in_region(
            &router,
            &case,
            region,
            "CreateRepository",
            &json!({"repositoryName": "served-by-name"}),
        )
        .await;
        let uri = text(&case, &created, "/repository/repositoryUri");
        let (published, _path) = dialled_repository_uri(&case, &uri);

        // The name this emulator serves that registry under: the registry URL format
        // `AuthorizationData$proxyEndpoint` documents — the owning account's registry id, the
        // fixed `dkr` and `ecr` labels and the Region — over the zone RFC 6761 reserves for the
        // loopback interface the core binds its listeners on, keeping the port of the socket
        // serving that registry. Composed here rather than imported, so a name the service serves
        // under another spelling fails this row.
        let port = service_common::data_plane_addressing::addressed_port(Some(&published))
            .unwrap_or_else(|| panic!("case {case:?}: expected a port in {published:?}"));
        let name = format!("{REGISTRY_ID}.dkr.ecr.{region}.localhost:{port}");
        assert_ne!(
            published, name,
            "case {case:?}: expected the address to be published rather than the name served \
             beside it, got {published:?}"
        );

        // A client of this process that resolves that name is served this registry's own registry
        // API at it: the version check every registry client makes first.
        let token = text(
            &case,
            &ok_in_region(&router, &case, region, "GetAuthorizationToken", &json!({})).await,
            "/authorizationData/0/authorizationToken",
        );
        let (status, body) =
            registry_connect_and_get(&engine, &case, &name, "/v2/", &token, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the registry API to answer at the name {name:?} served beside \
             {published:?}, got HTTP {status} with {body:?}"
        );
    }
}
