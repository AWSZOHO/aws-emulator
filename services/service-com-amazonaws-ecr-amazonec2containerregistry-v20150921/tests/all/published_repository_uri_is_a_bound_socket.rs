// SPDX-License-Identifier: CC0-1.0

//! Whether what `Repository$repositoryUri` announces is this registry's own name over an address
//! this emulator answers on.
//!
//! The rule under test: **the authority a repository is announced at is the registry's own
//! documented NAME — the owning account's registry id, the fixed `dkr` and `ecr` labels and the
//! registry's Region — written over the zone and the PORT of the SOCKET this emulator serves
//! that registry's registry API on, and never the registry host AWS serves, whose zone resolves
//! at genuine Amazon ECR.**
//!
//! ```text
//! smithy_query(query="doc",shape="Repository",member="repositoryUri",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```
//!
//! `Repository$repositoryUri` is "The URI for the repository. You can use this URI for container
//! image `push` and `pull` operations": a container client splits the value on the first `/`,
//! OPENS A CONNECTION to what is ahead of that `/` and asks it for the repository the path names,
//! while everything that derives a task-definition image, a policy condition or a cross-account
//! check from the value reads the account and the Region back out of those same labels.
//! On AWS that authority is the registry's own DNS name (`AuthorizationData$proxyEndpoint`: "The
//! Amazon ECR registry URL format is `https://aws_account_id.dkr.ecr.region.amazonaws.com`"),
//! which AWS's own resolvers answer. Here the LABELS are AWS's and the zone and port they stand
//! over are the socket's: the zone RFC 6761 reserves for the interface the core binds its
//! listeners on, under which "any names falling within '.localhost.'" are answered with that
//! interface, so the one value both names the registry and reaches it. The socket's own bare
//! `host:port` is served beside it, and which registry holds the repository is reported beside
//! the value by `Repository$registryId` and `Repository$repositoryArn` as well.
//!
//! The rows differ along what the rule generalises over: the address this emulator is SERVED at,
//! the Region — and so the partition — whose registry holds the repository, the repository-name
//! forms `RepositoryName`'s pattern admits, and the operation reporting the repository.
//!
//! ```text
//! smithy_query(query="shape",shape="RepositoryName",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```

use serde_json::{json, Value};

use crate::wire::{
    assert_published_registry_authority, at, dialled_repository_reference,
    emulator_served_at_with_engine, ok_in_region, registry_host_in, registry_region_served_at,
    registry_socket_address, REGISTRY_ID,
};

/// The addresses the rows serve this emulator's own API at: two addresses of the loopback
/// interface and a name an operator serves the process under.
const SERVED_BASES: [(&str, &str); 3] = [
    ("a loopback literal", "https://127.0.0.1:9297"),
    ("another port of the loopback interface", "https://127.0.0.1:34567"),
    (
        "a name an operator serves the process under",
        "https://registry.emulator.test:8443",
    ),
];

/// The Regions the rows hold repositories in, of three partitions.
const HOLDING_REGIONS: [&str; 3] = ["us-west-2", "ap-southeast-2", "cn-north-1"];

/// The repository names the rows span — the forms `RepositoryName`'s pattern admits.
const REPOSITORY_NAMES: [&str; 3] = ["ab", "team/app", "a.b_c--d"];

/// The string at `pointer`, or a panic naming the case and the body that carried none.
fn text(case: &str, body: &Value, pointer: &str) -> String {
    at(body, pointer)
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {pointer}, got {body}"))
        .to_string()
}

/// Assert that the `repositoryUri` of the `Repository` at `pointer` announces this registry's
/// own name over an address this emulator answers on, followed by exactly `name`, and answer the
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

/// RULE: every `Repository`-shaped response announces its `repositoryUri` on this registry's own
/// name over the socket serving that registry — whatever Region holds the repository, whatever
/// the repository is named and whatever address this emulator is served at.
#[tokio::test]
async fn a_published_repository_uri_announces_this_registrys_name_over_a_served_port() {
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

                // The labels are AWS's; the ZONE and the PORT they stand over are this
                // emulator's. Composed here rather than imported, so labels spelled any other
                // way, or written over any other address, fail this row.
                let aws_host = registry_host_in(region);
                assert_ne!(
                    announced, aws_host,
                    "case {case:?}: expected this registry's name over the socket serving it \
                     rather than the host AWS publishes, got {announced:?}"
                );
                let socket = registry_socket_address(&engine, region);
                let port = service_common::data_plane_addressing::addressed_port(Some(&socket))
                    .unwrap_or_else(|| panic!("case {case:?}: expected a port in {socket:?}"));
                let expected = format!("{REGISTRY_ID}.dkr.ecr.{region}.localhost:{port}");
                assert_eq!(
                    announced, expected,
                    "case {case:?}: expected this registry's labels over the zone and the port \
                     the core bound for it, got {announced:?} against {expected:?}"
                );

                // WHICH registry that address serves is the registry holding the repository.
                let served = registry_region_served_at(&engine, &announced);
                assert_eq!(
                    served.as_deref(),
                    Some(region),
                    "case {case:?}: expected {announced:?} to serve this account's registry in \
                     {region:?}, got {served:?}"
                );

                // The read-back and the delete announce the very same address.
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
                    "case {case:?}: expected the read to announce the address the create did, \
                     got {read:?} after {announced:?}"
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
                    "case {case:?}: expected the delete to echo the address the create \
                     announced, got {echoed:?}"
                );
            }
        }
    }
}
