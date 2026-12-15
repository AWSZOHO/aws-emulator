// SPDX-License-Identifier: CC0-1.0

//! What a CONSUMER of `DescribeRepositories` reads off the value by STRING, with no parser of
//! this service's own: the registry prefix of `Repository$repositoryUri`.
//!
//! The rule under test: **every `Repository` a read reports carries a `repositoryUri` whose
//! authority begins with the holding registry's own labels — the owning account's registry id as
//! the FIRST label, then the fixed `dkr` and `ecr` labels, then the registry's Region, then at
//! least one zone label — and whose path, after the first `/`, is exactly the repository's own
//! name; the registry id in those labels is the one the SAME response reports in
//! `Repository$registryId` and the Region is the one the call was made for, and the authority is
//! an address this emulator answers that registry at.**
//!
//! ```text
//! smithy_query(query="doc",shape="Repository",member="repositoryUri",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```
//!
//! `Repository$repositoryUri` is "The URI for the repository. You can use this URI for container
//! image `push` and `pull` operations", and the registry URL format the model documents is
//! `https://aws_account_id.dkr.ecr.region.amazonaws.com`
//! (`AuthorizationData$proxyEndpoint`). Everything that derives a task-definition image, a
//! resource-policy condition or a cross-account check from the value recovers the account and
//! the Region by reading the authority's leading labels back as TEXT, so a value whose first
//! label is anything but the registry id — the address of a socket, say — tells such a consumer
//! nothing at all.
//!
//! What this suite adds to its siblings — which read the authority back through this service's
//! own reading of a registry host
//! (`crate::published_authority_labels_name_the_owning_registry`), assert it is SERVED
//! (`crate::published_repository_address_is_dialable`) and recover the registry from the ADDRESS
//! (`crate::registry_parsed_out_of_a_published_repository_uri`) — is the consumer's own reading:
//! a plain `<registryId>.dkr.ecr.<region>.` prefix test against the `registryId` member of the
//! very body that carried the URI, over both forms of the read (a call naming the repositories it
//! wants, and a registry-scoped page), which is what a client holding nothing but the response
//! does.
//!
//! The rows differ along what the rule generalises over: the Region — and so the partition —
//! the call is made for, the repository-name forms `RepositoryName`'s pattern admits (including
//! the namespaced form, whose own `/` is not the first one), and which form of
//! `DescribeRepositories` reports the repository.
//!
//! ```text
//! smithy_query(query="shape",shape="RepositoryName",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```

use serde_json::{json, Value};

use crate::wire::{
    assert_published_registry_authority, at, dialled_repository_uri, emulator_with_engine,
    ok_in_region, registry_region_served_at, REGION,
};

/// The Regions the rows make their reads in: three commercial Regions of three partitions, whose
/// registry hosts AWS publishes under three different DNS suffixes, plus the Region this crate's
/// harness signs for by default.
///
/// Source: the `region` label of the registry URL format `AuthorizationData$proxyEndpoint`
/// documents; the partitions are those the AWS SDK partition metadata (`endpoints.json`)
/// publishes.
const READ_REGIONS: [&str; 4] = [REGION, "us-east-2", "cn-northwest-1", "us-gov-east-1"];

/// The repository names the rows span — forms `RepositoryName`'s pattern admits: the shortest it
/// allows, a plain name, a namespaced one whose own `/` follows the authority's, and one carrying
/// the separators the pattern allows.
const REPOSITORY_NAMES: [&str; 4] = ["ab", "prefixed", "team/prefixed", "a.b_c--d"];

/// How many labels of the authority the registry's own identity occupies: the registry id, `dkr`,
/// `ecr` and the Region (`AuthorizationData$proxyEndpoint`,
/// `https://aws_account_id.dkr.ecr.region.amazonaws.com`), ahead of the zone the registry is
/// served in.
const REGISTRY_LABELS: usize = 4;

/// The string at `pointer`, or a panic naming the case and the body that carried none.
fn text(case: &str, body: &Value, pointer: &str) -> String {
    at(body, pointer)
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {pointer}, got {body}"))
        .to_string()
}

/// Read the `Repository` at `pointer` the way a consumer holding nothing but the response does:
/// split its `repositoryUri` on the first `/`, assert the path is `name` and the authority begins
/// with the labels of the registry the same body reports, and answer the authority.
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

    // The identity the consumer recovers is the one the SAME response reports beside the value,
    // read as the leading labels of the authority and nothing else.
    let registry_id = text(case, body, &format!("{pointer}/registryId"));
    let prefix = format!("{registry_id}.dkr.ecr.{region}.");
    assert!(
        authority.starts_with(&prefix),
        "case {case:?}: expected the authority of {uri:?} to begin with {prefix:?} — the \
         registryId this body reports, the fixed `dkr` and `ecr` labels and the Region read — got \
         {authority:?}"
    );

    // And a zone follows those labels, so the first label is the registry id rather than the first
    // octet of an address.
    let host = service_common::data_plane_addressing::host_only(&authority);
    let labels: Vec<&str> = host.split('.').collect();
    assert!(
        labels.len() > REGISTRY_LABELS,
        "case {case:?}: expected the registry's {REGISTRY_LABELS} labels and then the zone it is \
         served in in {authority:?}, got {labels:?}"
    );
    assert_eq!(
        labels[0], registry_id,
        "case {case:?}: expected the registry id as the authority's first label of {uri:?}, got \
         {:?}",
        labels[0]
    );

    // The value is an address of this emulator as well as an identity: that half is this crate's
    // one reading of a published authority.
    assert_published_registry_authority(case, &authority);
    authority
}

/// RULE: every repository a read reports is published under its own registry's labels — whichever
/// Region the read is made for, whatever the repository is named, and whether the read names the
/// repositories it wants or pages the registry's own.
#[tokio::test]
async fn a_described_repository_uri_begins_with_its_registrys_labels() {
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

            // The authority a consumer dialled is one this emulator answers THAT registry at: one
            // socket per registry, which this service's own reading recovers.
            let served = registry_region_served_at(&engine, &named);
            assert_eq!(
                served.as_deref(),
                Some(region),
                "case {case:?}: expected {named:?} to serve the registry its labels name, got \
                 {served:?}"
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
