// SPDX-License-Identifier: CC0-1.0

//! Whether a consumer can tell WHICH registry holds a repository from the value it was handed.
//!
//! The rule under test: **the authority a repository's URI carries ahead of its first `/` is an
//! address this emulator answers ONE registry's registry API at — the registry holding that
//! repository — so a consumer that splits the value and asks which registry answers there
//! recovers exactly the account and the Region the response reports beside it in the members
//! modelled for that identity.**
//!
//! ```text
//! smithy_query(query="doc",shape="Repository",member="repositoryUri",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```
//!
//! `Repository$repositoryUri` is "The URI for the repository. You can use this URI for container
//! image `push` and `pull` operations", and the registry URL format the model documents is
//! `https://aws_account_id.dkr.ecr.region.amazonaws.com`
//! (`AuthorizationData$proxyEndpoint`) — a host that ANSWERS the registry API. A client does one
//! thing with the value: it opens a connection to the authority and asks it for the path. So the
//! authority has to be an address this emulator answers, and the registry it addresses has to be
//! the one holding the repository, or a task definition's image, a repository-policy condition
//! and a cross-account pull check all resolve against a registry that is not the one the response
//! described.
//!
//! What this suite adds to its siblings — which assert the authority is SERVED
//! (`crate::published_repository_address_is_dialable`) and that a reference composed on the value
//! resolves (`crate::registry_parsed_out_of_a_published_repository_uri`) — is the crossing of the
//! address with the identity MEMBERS of the very body that carried it: `Repository$registryId`
//! and the Region of `Repository$repositoryArn`.
//!
//! The rows differ along what the rule generalises over: the Region — and so the partition —
//! whose registry holds the repository, the repository-name forms `RepositoryName`'s pattern
//! admits (including the namespaced form, whose own `/` is not the first one), and the operation
//! reporting the repository (the create, the read-back and the delete, which echoes what it
//! removed).
//!
//! ```text
//! smithy_query(query="shape",shape="RepositoryName",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```

use serde_json::{json, Value};

use crate::wire::{
    assert_published_registry_authority, at, dialled_repository_reference, emulator_with_engine,
    ok_in_region, registry_region_served_at, REGISTRY_ID,
};

/// The Regions the rows hold repositories in: three commercial Regions of three partitions, whose
/// registry hosts AWS publishes under three different DNS suffixes, plus one that is not the
/// Region this crate's harness signs for by default.
///
/// Source: the `region` label of the registry URL format `AuthorizationData$proxyEndpoint`
/// documents; the partitions are those the AWS SDK partition metadata (`endpoints.json`)
/// publishes.
const HOLDING_REGIONS: [&str; 4] = ["us-west-2", "ap-southeast-2", "cn-north-1", "us-gov-west-1"];

/// The repository names the rows span — the forms `RepositoryName`'s pattern admits: the shortest
/// it allows, a plain name, a namespaced one whose own `/` follows the authority's, and one
/// carrying the separators the pattern allows.
const REPOSITORY_NAMES: [&str; 4] = ["ab", "labels", "team/labels", "a.b_c--d"];

/// The string at `pointer`, or a panic naming the case and the body that carried none.
fn text(case: &str, body: &Value, pointer: &str) -> String {
    at(body, pointer)
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {pointer}, got {body}"))
        .to_string()
}

/// Read the `Repository` at `pointer`, assert its `repositoryUri` is `<authority>/<name>` whose
/// authority is an address this emulator answers the registry reported beside it at, and answer
/// the URI.
fn assert_the_address_names_the_registry(
    case: &str,
    body: &Value,
    pointer: &str,
    name: &str,
    region: &str,
) -> String {
    let uri = text(case, body, &format!("{pointer}/repositoryUri"));
    let (authority, path) = dialled_repository_reference(case, &uri);
    assert_eq!(
        path, name,
        "case {case:?}: expected the repository's own name as the path of {uri:?}, got {path:?}"
    );
    assert_published_registry_authority(case, &authority);

    // The identity the response reports beside the value, in the members the model puts it in, is
    // the account this emulator serves and the Region the repository is held in — which is the
    // registry the test itself, holding the engine, asserts answers at that address.
    let registry_id = text(case, body, &format!("{pointer}/registryId"));
    assert_eq!(
        registry_id, REGISTRY_ID,
        "case {case:?}: expected the account this emulator serves to own the registry of {uri:?}, \
         got {registry_id:?}"
    );
    let arn = text(case, body, &format!("{pointer}/repositoryArn"));
    assert_eq!(
        arn.split(':').nth(3),
        Some(region),
        "case {case:?}: expected the ARN beside {uri:?} to name the Region holding it, got {arn:?}"
    );
    uri
}

/// RULE: every `Repository`-shaped response carries an authority this emulator answers the account
/// and the Region holding the repository at — whatever Region that is, whatever the repository is
/// named, and whichever operation reports it.
#[tokio::test]
async fn every_published_authority_names_its_registry_by_the_registry_it_addresses() {
    let (router, engine) = emulator_with_engine();
    for region in HOLDING_REGIONS {
        for name in REPOSITORY_NAMES {
            let case = format!("{region}, repository {name}");

            let created = ok_in_region(
                &router,
                &case,
                region,
                "CreateRepository",
                &json!({"repositoryName": name}),
            )
            .await;
            let uri =
                assert_the_address_names_the_registry(&case, &created, "/repository", name, region);

            // The registry the response named is the registry the authority ADDRESSES: one socket
            // per registry, which this service's own reading recovers.
            let (authority, _path) = dialled_repository_reference(&case, &uri);
            let served = registry_region_served_at(&engine, &authority);
            assert_eq!(
                served.as_deref(),
                Some(region),
                "case {case:?}: expected {authority:?} to serve the registry reported beside it, \
                 got {served:?}"
            );

            // The read-back and the delete report the same value.
            let described = ok_in_region(
                &router,
                &case,
                region,
                "DescribeRepositories",
                &json!({"repositoryNames": [name]}),
            )
            .await;
            let read = assert_the_address_names_the_registry(
                &case,
                &described,
                "/repositories/0",
                name,
                region,
            );
            assert_eq!(
                read, uri,
                "case {case:?}: expected the read to report the URI the create published, got \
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
            let echoed =
                assert_the_address_names_the_registry(&case, &removed, "/repository", name, region);
            assert_eq!(
                echoed, uri,
                "case {case:?}: expected the delete to echo the URI the create published, got \
                 {echoed:?}"
            );
        }
    }
}
