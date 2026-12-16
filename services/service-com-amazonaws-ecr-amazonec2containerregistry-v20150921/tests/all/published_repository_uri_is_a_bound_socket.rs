// SPDX-License-Identifier: CC0-1.0

//! WHICH address `Repository$repositoryUri` announces, and whether a client handed it can open a
//! connection to it.
//!
//! The rule under test: **the authority a repository is announced at is the `host:port` of the
//! socket this emulator serves that repository's registry on, and never the registry host AWS
//! publishes, because the resolver on the machine a client runs on answers a name there at
//! genuine Amazon ECR rather than anywhere near this process.**
//!
//! ```text
//! smithy_query(query="doc",shape="Repository",member="repositoryUri",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```
//!
//! `Repository$repositoryUri` is "The URI for the repository. You can use this URI for container
//! image `push` and `pull` operations": a container client splits the value on the first `/`,
//! OPENS A CONNECTION to what is ahead of that `/` and asks it for the repository the path names.
//! On AWS that authority is the registry's own DNS name
//! (`AuthorizationData$proxyEndpoint`: "The Amazon ECR registry URL format is
//! `https://aws_account_id.dkr.ecr.region.amazonaws.com`"), a host that answers the registry API
//! the client then pushes to and pulls from. Here that same half of the value is the address this
//! emulator answers that registry's registry API on, because it is the one address a client of
//! this process can reach: no resolver outside this process answers a name this emulator minted,
//! and WHICH registry holds the repository is the registry that address serves.
//!
//! What this suite holds that its siblings do not: the host AWS publishes is composed HERE, in
//! the very spelling a client would be handed, and the announced authority is asserted to be the
//! socket's own address rather than that host — so an announced value that drifts into AWS's zone,
//! or into any name no listener of this process answers, fails these rows.
//!
//! The rows differ along what the rule generalises over: the address this emulator is SERVED at
//! (a loopback literal, another port of it, and a name an operator serves the process under —
//! the host a value deriving its own name from the serving endpoint would follow), the Region —
//! and so the partition — whose registry holds the repository, the repository-name forms
//! `RepositoryName`'s pattern admits, and the operation reporting the repository (the create, the
//! read-back, and the delete, which echoes the repository it removed).
//!
//! ```text
//! smithy_query(query="shape",shape="RepositoryName",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```

use serde_json::{json, Value};

use crate::wire::{
    assert_published_registry_authority, at, dialled_repository_reference,
    emulator_served_at_with_engine, ok_in_region, registry_host_in, registry_region_served_at,
    registry_socket_address,
};

/// The addresses the rows serve this emulator's own API at: two addresses of the loopback
/// interface and a name an operator serves the process under, which is the zone a published value
/// taking its own name from the serving endpoint would be written in.
const SERVED_BASES: [(&str, &str); 3] = [
    ("a loopback literal", "https://127.0.0.1:9297"),
    ("another port of the loopback interface", "https://127.0.0.1:34567"),
    (
        "a name an operator serves the process under",
        "https://registry.emulator.test:8443",
    ),
];

/// The Regions the rows hold repositories in, of three partitions, so a published value taking
/// its Region or its suffix from anywhere but the record shows up here.
const HOLDING_REGIONS: [&str; 3] = ["us-west-2", "ap-southeast-2", "cn-north-1"];

/// The repository names the rows span — the forms `RepositoryName`'s pattern admits: the shortest
/// it allows, a namespaced one, and one carrying the separators the pattern allows.
const REPOSITORY_NAMES: [&str; 3] = ["ab", "team/app", "a.b_c--d"];

/// The string at `pointer`, or a panic naming the case and the body that carried none.
fn text(case: &str, body: &Value, pointer: &str) -> String {
    at(body, pointer)
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {pointer}, got {body}"))
        .to_string()
}

/// Assert that the `repositoryUri` of the `Repository` at `pointer` announces an address this
/// emulator serves that registry at, followed by exactly `name`, and answer the
/// authority a client would dial.
fn assert_announces_a_served_registry_address(
    case: &str,
    body: &Value,
    pointer: &str,
    name: &str,
) -> String {
    let uri = text(case, body, &format!("{pointer}/repositoryUri"));
    let (authority, path) = dialled_repository_reference(case, &uri);
    assert_eq!(
        path, name,
        "case {case:?}: expected the repository's own name as the path of {uri:?}, got {path:?}"
    );
    assert_published_registry_authority(case, &authority);
    authority
}

/// RULE: every `Repository`-shaped response announces its `repositoryUri` on the address of the
/// socket serving that registry, never in the zone AWS serves its own registries in — whatever
/// Region holds the
/// repository, whatever the repository is named and whatever address this emulator is served at.
#[tokio::test]
async fn a_published_repository_uri_announces_the_address_of_the_socket_serving_its_registry() {
    for (served_case, served_base) in SERVED_BASES {
        let (router, engine) = emulator_served_at_with_engine(served_base);
        for region in HOLDING_REGIONS {
            for name in REPOSITORY_NAMES {
                let case = format!("{served_case}, {region}, repository {name}");

                let created = ok_in_region(
                    &router,
                    &case,
                    region,
                    "CreateRepository",
                    &json!({"repositoryName": name}),
                )
                .await;
                let announced = assert_announces_a_served_registry_address(
                    &case,
                    &created,
                    "/repository",
                    name,
                );

                // The host AWS publishes for the registry resolves nowhere near this process or,
                // worse, at genuine Amazon ECR, so it is never announced.
                let aws_host = registry_host_in(region);
                assert_ne!(
                    announced, aws_host,
                    "case {case:?}: expected an address this emulator answers that registry at \
                     rather than the host AWS publishes, got {announced:?}"
                );

                // The address announced is the socket this emulator serves that registry on, so a
                // client that opens a connection to the value reaches the registry holding the
                // repository.
                let socket = registry_socket_address(&engine, region);
                assert_eq!(
                    announced, socket,
                    "case {case:?}: expected the address of the socket serving this account's \
                     registry in {region:?}, got {announced:?} against {socket:?}"
                );

                // WHICH registry the announced address serves is the registry holding the
                // repository.
                let served = registry_region_served_at(&engine, &announced);
                assert_eq!(
                    served.as_deref(),
                    Some(region),
                    "case {case:?}: expected {announced:?} to serve this account's registry in \
                     {region:?}, got {served:?}"
                );

                // The read-back and the delete announce the very same address: a client that
                // stored what the create answered and one that discovered the repository later
                // hold one address.
                let described = ok_in_region(
                    &router,
                    &case,
                    region,
                    "DescribeRepositories",
                    &json!({"repositoryNames": [name]}),
                )
                .await;
                let read = assert_announces_a_served_registry_address(
                    &case,
                    &described,
                    "/repositories/0",
                    name,
                );
                assert_eq!(
                    read, announced,
                    "case {case:?}: expected the read to announce the address the create did, got \
                     {read:?} after {announced:?}"
                );

                let deleted = ok_in_region(
                    &router,
                    &case,
                    region,
                    "DeleteRepository",
                    &json!({"repositoryName": name}),
                )
                .await;
                let echoed = assert_announces_a_served_registry_address(
                    &case,
                    &deleted,
                    "/repository",
                    name,
                );
                assert_eq!(
                    echoed, announced,
                    "case {case:?}: expected the delete to echo the address the create announced, \
                     got {echoed:?}"
                );
            }
        }
    }
}
