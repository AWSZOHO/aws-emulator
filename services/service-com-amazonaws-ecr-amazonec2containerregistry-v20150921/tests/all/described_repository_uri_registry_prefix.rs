// SPDX-License-Identifier: CC0-1.0

//! What a CONSUMER of `DescribeRepositories` reads off the value by STRING, with no parser of
//! this service's own: the two halves of `Repository$repositoryUri`.
//!
//! The rule under test: **every `Repository` a read reports carries a `repositoryUri` whose path,
//! after the first `/`, is exactly the repository's own name, and whose authority is an address
//! this emulator ANSWERS that registry at — the `host:port` of the socket serving it — while the
//! identity of the registry holding it is reported BESIDE the value, in `Repository$registryId`
//! and in the Region its `Repository$repositoryArn` names.**
//!
//! ```text
//! smithy_query(query="doc",shape="Repository",member="repositoryUri",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```
//!
//! `Repository$repositoryUri` is "The URI for the repository. You can use this URI for container
//! image `push` and `pull` operations", and the registry URL format the model documents is
//! `https://aws_account_id.dkr.ecr.region.amazonaws.com` (`AuthorizationData$proxyEndpoint`).
//! What a consumer DOES with the value is open a connection to what precedes the first `/`, so
//! that half has to be an address this process answers on: the name AWS publishes resolves at
//! genuine Amazon ECR, and that name's labels written over the loopback zone resolve nowhere at
//! all, because a resolver answers the single label that zone reserves and not labels prepended
//! to it (`service_common::data_plane_addressing::announced_dns_host`).
//!
//! What this suite adds to its siblings: the consumer's own reading — a plain string split of the
//! value against the `registryId` and `repositoryArn` members of the very body that carried it,
//! over both forms of the read (a call naming the repositories it wants, and a registry-scoped
//! page), which is what a client holding nothing but the response does.

use serde_json::{json, Value};

use crate::wire::{
    assert_published_registry_authority, at, dialled_repository_uri, emulator_with_engine,
    ok_in_region, registry_region_served_at, REGION, REGISTRY_ID,
};

/// The Regions the rows make their reads in: Regions of four partitions.
const READ_REGIONS: [&str; 4] = [REGION, "us-east-2", "cn-northwest-1", "us-gov-east-1"];

/// The repository names the rows span — forms `RepositoryName`'s pattern admits.
const REPOSITORY_NAMES: [&str; 4] = ["ab", "prefixed", "team/prefixed", "a.b_c--d"];

/// The string at `pointer`, or a panic naming the case and the body that carried none.
fn text(case: &str, body: &Value, pointer: &str) -> String {
    at(body, pointer)
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {pointer}, got {body}"))
        .to_string()
}

/// Read the `Repository` at `pointer` the way a consumer holding nothing but the response does:
/// split its `repositoryUri` on the first `/`, assert the path is `name`, that the identity the
/// consumer recovers is the one the same body reports beside the value, and that the authority is
/// an address this emulator answers at — then answer that authority.
fn consumed_registry_authority(
    case: &str,
    body: &Value,
    pointer: &str,
    name: &str,
    region: &str,
) -> String {
    let uri = text(case, body, &format!("{pointer}/repositoryUri"));
    let (authority, path) = dialled_repository_uri(case, &uri);
    assert_eq!(
        path, name,
        "case {case:?}: expected the repository's own name as the path of {uri:?}, got {path:?}"
    );

    // WHICH registry holds the repository is reported beside the value, by the members modelled
    // for that identity: the owning account, and the Region the ARN names.
    let registry_id = text(case, body, &format!("{pointer}/registryId"));
    assert_eq!(
        registry_id, REGISTRY_ID,
        "case {case:?}: expected the owning account beside {uri:?}, got {registry_id:?}"
    );
    let arn = text(case, body, &format!("{pointer}/repositoryArn"));
    let arn_tail = format!(":ecr:{region}:{registry_id}:repository/{name}");
    assert!(
        arn.ends_with(&arn_tail),
        "case {case:?}: expected the ARN beside {uri:?} to name the registry's Region, account \
         and repository ({arn_tail:?}), got {arn:?}"
    );

    // The value itself is an ADDRESS a consumer dials: that half is this crate's one reading of a
    // published authority.
    assert_published_registry_authority(case, &authority);
    authority
}

/// RULE: every repository a read reports is published at an address this emulator answers its own
/// registry at, with the repository's own name as the path and the registry's identity beside the
/// value — whichever Region the read is made for, whatever the repository is named, and whether
/// the read names the repositories it wants or pages the registry's own.
#[tokio::test]
async fn a_described_repository_uri_addresses_the_registry_that_holds_it() {
    let (router, engine) = emulator_with_engine();
    for region in READ_REGIONS {
        for name in REPOSITORY_NAMES {
            let case = format!("{region}, repository {name}");

            ok_in_region(
                &router,
                &case,
                region,
                "CreateRepository",
                &json!({"repositoryName": name}),
            )
            .await;

            // The read that NAMES the repository it wants.
            let described = ok_in_region(
                &router,
                &case,
                region,
                "DescribeRepositories",
                &json!({"repositoryNames": [name]}),
            )
            .await;
            let named =
                consumed_registry_authority(&case, &described, "/repositories/0", name, region);

            // The authority a consumer dialled is one this emulator answers THAT registry at.
            let served = registry_region_served_at(&engine, &named);
            assert_eq!(
                served.as_deref(),
                Some(region),
                "case {case:?}: expected {named:?} to serve the registry holding the repository, \
                 got {served:?}"
            );

            // And the registry-scoped page reports the same repository under the same authority.
            let page = ok_in_region(&router, &case, region, "DescribeRepositories", &json!({}))
                .await;
            let index = repository_index(&case, &page, name);
            let paged = consumed_registry_authority(
                &case,
                &page,
                &format!("/repositories/{index}"),
                name,
                region,
            );
            assert_eq!(
                paged, named,
                "case {case:?}: expected the page to publish the repository at the authority the \
                 named read did, got {paged:?}"
            );
        }
    }
}

/// Where in a registry-scoped page the repository `name` is reported, or a panic naming the case
/// and the page that reported no such repository.
fn repository_index(case: &str, page: &Value, name: &str) -> usize {
    let repositories = at(page, "/repositories");
    let repositories = repositories
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a list of repositories, got {page}"));
    repositories
        .iter()
        .position(|repository| at(repository, "/repositoryName") == json!(name))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the page to report {name:?}, got {page}")
        })
}
