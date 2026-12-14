// SPDX-License-Identifier: CC0-1.0

//! Whether what `Repository$repositoryUri` announces is an address a CUSTOMER of this emulator
//! is reached at, or a name only this process answers.
//!
//! The rule under test: **an address this emulator ANNOUNCES for a client to dial is a `host:port`
//! of a socket this emulator has BOUND — the tree's one reading of that question
//! (`service_common::data_plane_addressing::authority_names_a_bound_socket`) — and never a NAME it
//! serves for itself: neither the host AWS publishes for the resource nor the same labels written
//! over the zone RFC 6761 reserves for the loopback interface, because the resolver on the machine
//! a client outside this process runs on answers neither.**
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
//! `https://aws_account_id.dkr.ecr.region.amazonaws.com`"), which a client resolves and reaches
//! that registry at. Nothing on the machine this emulator runs on resolves that name — or any name
//! this emulator could announce in a zone of its own — so the one value a client handed it can
//! use is the address of the socket this emulator serves that registry on, and both names stay
//! SERVED beside it for a client of this process that does resolve them.
//!
//! What this suite holds that its siblings do not: the two names are composed HERE, in the very
//! spellings a client would be handed, and the published value is asserted to be neither of them
//! while being a bound socket of this emulator — so a published value that drifts back onto a name
//! fails these rows whichever zone the name sits in. The registry holding the repository is read
//! back off the address, since that is where the identity lives once the labels are not in the
//! authority, and the registry's own documented name is asserted to answer for that same registry
//! beside the address.
//!
//! The rows differ along what the rule generalises over: the address this emulator is SERVED at
//! (a loopback literal, another port of it, and a name an operator serves the process under —
//! the zone a value deriving its own name from the serving endpoint would follow), the Region —
//! and so the partition — whose registry holds the repository, the repository-name forms
//! `RepositoryName`'s pattern admits, and the operation reporting the repository (the create, the
//! read-back, and the delete, which echoes the repository it removed).
//!
//! ```text
//! smithy_query(query="shape",shape="RepositoryName",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```

use serde_json::{json, Value};
use service_com_amazonaws_ecr_amazonec2containerregistry_v20150921 as ecr;

use crate::wire::{
    assert_published_registry_authority, at, dialled_repository_reference,
    emulator_served_at_with_engine, ok_in_region, registry_host_in, registry_region_served_at,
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

/// Assert that the `repositoryUri` of the `Repository` at `pointer` announces a bound socket of
/// this emulator followed by exactly `name`, and answer the authority a client would dial.
fn assert_announces_a_bound_socket(case: &str, body: &Value, pointer: &str, name: &str) -> String {
    let uri = text(case, body, &format!("{pointer}/repositoryUri"));
    let (authority, path) = dialled_repository_reference(case, &uri);
    assert_eq!(
        path, name,
        "case {case:?}: expected the repository's own name as the path of {uri:?}, got {path:?}"
    );
    assert_published_registry_authority(case, &authority);
    authority
}

/// RULE: every `Repository`-shaped response announces its `repositoryUri` on a socket this
/// emulator bound, never on a name it serves for itself — whatever Region holds the repository,
/// whatever the repository is named and whatever address this emulator is served at.
#[tokio::test]
async fn a_published_repository_uri_announces_a_socket_and_not_a_name() {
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
                let announced =
                    assert_announces_a_bound_socket(&case, &created, "/repository", name);

                // NEITHER name is announced. The host AWS publishes for the registry resolves
                // nowhere near this process or, worse, at genuine Amazon ECR...
                let aws_host = registry_host_in(region);
                assert_ne!(
                    announced, aws_host,
                    "case {case:?}: expected an address this emulator answers on rather than the \
                     host AWS publishes, got {announced:?}"
                );
                // ...and the same labels over the zone this emulator may announce a name of its
                // own in are answered by no resolver a client OUTSIDE this process asks, so they
                // are not announced either — though this registry does answer there
                // (asserted below).
                let announced_name = ecr::state::published_registry_name(&announced, region);
                assert_ne!(
                    announced, announced_name,
                    "case {case:?}: expected an address rather than this registry's own name over \
                     one, got {announced:?}"
                );

                // WHICH registry the announced address serves is the registry holding the
                // repository, which is where the identity of the registry is read back from.
                let served = registry_region_served_at(&engine, &announced);
                assert_eq!(
                    served.as_deref(),
                    Some(region),
                    "case {case:?}: expected {announced:?} to serve this account's registry in \
                     {region:?}, got {served:?}"
                );
                // That registry's own documented name is SERVED beside the address, for a client
                // of this process that resolves it: the same registry answers there.
                let by_name = registry_region_served_at(&engine, &announced_name);
                assert_eq!(
                    by_name.as_deref(),
                    Some(region),
                    "case {case:?}: expected {announced_name:?} to answer for this account's \
                     registry in {region:?} beside its address, got {by_name:?}"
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
                let read = assert_announces_a_bound_socket(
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
                let echoed =
                    assert_announces_a_bound_socket(&case, &deleted, "/repository", name);
                assert_eq!(
                    echoed, announced,
                    "case {case:?}: expected the delete to echo the address the create announced, \
                     got {echoed:?}"
                );
            }
        }
    }
}
