// SPDX-License-Identifier: CC0-1.0

//! Whether a consumer can read WHICH registry holds a repository out of the value it was handed.
//!
//! The rule under test: **the authority a repository's URI carries ahead of its first `/` is an
//! address this emulator serves the HOLDING registry's registry API at — one socket per registry
//! — and the account and the Region that registry belongs to are reported beside the value, in
//! the members modelled for that identity (`Repository$registryId` and the Region
//! `Repository$repositoryArn` names).**
//!
//! ```text
//! smithy_query(query="doc",shape="Repository",member="repositoryUri",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```
//!
//! `Repository$repositoryUri` is "The URI for the repository. You can use this URI for container
//! image `push` and `pull` operations", and the registry URL format the model documents is
//! `https://aws_account_id.dkr.ecr.region.amazonaws.com` (`AuthorizationData$proxyEndpoint`).
//! What a client DOES with that half of the value is open a connection to it, so what is
//! published is an address this process answers on: the host AWS publishes resolves at genuine
//! Amazon ECR, and its labels written over the loopback zone resolve nowhere at all, since a
//! resolver answers the single label that zone reserves and not labels prepended to it
//! (`service_common::data_plane_addressing::announced_dns_host`). The registry's documented name
//! is SERVED beside that address for a client of this process, and the identity a consumer needs
//! is on the very response that carried the value.
//!
//! The rows differ along what the rule generalises over: the Region — and so the partition —
//! whose registry holds the repository, the repository-name forms `RepositoryName`'s pattern
//! admits, and the operation reporting the repository (the create, the read-back and the delete,
//! which echoes what it removed).

use std::sync::Arc;

use serde_json::{json, Value};

use crate::wire::{
    assert_published_registry_authority, at, dialled_repository_reference, emulator_with_engine,
    ok_in_region, registry_region_served_at, REGISTRY_ID,
};

/// The Regions the rows hold repositories in: Regions of four partitions.
const HOLDING_REGIONS: [&str; 4] = ["us-west-2", "ap-southeast-2", "cn-north-1", "us-gov-west-1"];

/// The repository names the rows span — the forms `RepositoryName`'s pattern admits.
const REPOSITORY_NAMES: [&str; 4] = ["ab", "labels", "team/labels", "a.b_c--d"];

/// The string at `pointer`, or a panic naming the case and the body that carried none.
fn text(case: &str, body: &Value, pointer: &str) -> String {
    at(body, pointer)
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {pointer}, got {body}"))
        .to_string()
}

/// Read the `Repository` at `pointer`, assert its `repositoryUri` is `<authority>/<name>` whose
/// authority addresses the registry of `region` and whose response reports that registry's own
/// identity beside it, and answer the URI.
fn assert_the_value_names_the_registry(
    case: &str,
    engine: &Arc<engine::InMemoryEngine>,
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

    // What a consumer does with the value: dial the authority. The registry answering there is
    // the registry holding the repository — one socket per registry.
    let served = registry_region_served_at(engine, &authority);
    assert_eq!(
        served.as_deref(),
        Some(region),
        "case {case:?}: expected {authority:?} to serve the registry holding the repository, got \
         {served:?}"
    );

    // And the identity of that registry is on the response that carried the value.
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
        "case {case:?}: expected the ARN beside {uri:?} to name the Region whose registry answers \
         at the published address, got {arn:?}"
    );
    uri
}

/// RULE: every `Repository`-shaped response publishes an address this emulator serves the holding
/// registry at and reports that registry's account and Region beside it — whatever Region holds
/// the repository, whatever it is named, and whichever operation reports it.
#[tokio::test]
async fn every_published_authority_names_its_registry_by_its_labels() {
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
            let uri = assert_the_value_names_the_registry(
                &case,
                &engine,
                &created,
                "/repository",
                name,
                region,
            );

            // The read-back and the delete report the same value, address and identity alike.
            let described = ok_in_region(
                &router,
                &case,
                region,
                "DescribeRepositories",
                &json!({"repositoryNames": [name]}),
            )
            .await;
            let read = assert_the_value_names_the_registry(
                &case,
                &engine,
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
            let echoed = assert_the_value_names_the_registry(
                &case,
                &engine,
                &removed,
                "/repository",
                name,
                region,
            );
            assert_eq!(
                echoed, uri,
                "case {case:?}: expected the delete to echo the URI the create published, got \
                 {echoed:?}"
            );
        }
    }
}
