// SPDX-License-Identifier: CC0-1.0

//! What a CONSUMER recovers from a published `Repository$repositoryUri` by reading the value
//! itself — which registry holds the repository, and which repository of it.
//!
//! The rule under test: **the authority a repository is published at leads with the owning
//! account's registry id, then the literal labels `dkr` and `ecr`, then the registry's Region, in
//! that order, over a non-empty zone this emulator answers that registry in; and everything after
//! the first `/` is exactly the repository's own name.** So a consumer that splits the value on
//! the first `/` and walks the authority's labels reads the account back — the same account
//! `Repository$registryId` reports on the very same response — and the Region of the call, which
//! is what a cross-account or cross-Region check, a task-definition image, a `docker login`
//! target or a resource-policy condition built from the member is made of.
//!
//! ```text
//! smithy_query(query="doc",shape="Repository",member="repositoryUri",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```
//!
//! `Repository$repositoryUri` is "The URI for the repository. You can use this URI for container
//! image `push` and `pull` operations", and the registry URL format the model writes down
//! (`AuthorizationData$proxyEndpoint`: "The Amazon ECR registry URL format is
//! `https://aws_account_id.dkr.ecr.region.amazonaws.com`") is where that label ORDER comes from.
//! The labels are the FIXED part of the template; the account, the Region, the repository name
//! and the zone and port this emulator answers that registry at are the variable parts. AWS's own
//! zone is the one zone never announced — a name there resolves at genuine Amazon ECR, and a push
//! aimed at it would leave the emulated environment carrying the credential its `docker login`
//! was issued with — so the labels stand over the zone RFC 6761 reserves for the interface the
//! core binds its listeners on, which is also why the value a consumer reads is one this process
//! ANSWERS: the last row of each case opens a connection to the authority it recovered and is
//! served the registry API there.
//!
//! The labels are walked HERE rather than through this service's own reading of a registry host
//! (`state::registry_host_parts`), so a published value whose labels are spelled, ordered or
//! scoped any other way fails these rows even if the service's own reader were taught to accept
//! it.
//!
//! What this suite adds to its siblings — which hold the value against the engine's own record
//! (`crate::repository_uri_is_reported_from_the_registrys_published_record`), the Region as the
//! dimension (`crate::published_registry_dns_authority`) and the connection opened to it
//! (`crate::published_repository_address_is_dialable`) — is the CONSUMER's own reading: the
//! account and the Region recovered from the value by splitting it, crossed with the Regions a
//! registry lives in, the repository-name forms `RepositoryName` admits, the addresses this
//! emulator is served at and every operation that reports a `Repository`.
//!
//! ```text
//! smithy_query(query="shape",shape="RepositoryName",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```

use serde_json::{json, Value};

use crate::wire::{
    assert_published_registry_authority, at, dialled_repository_uri, emulator_served_at_with_engine,
    ok_in_region, REGISTRY_ID,
};

/// The two fixed labels every Amazon ECR registry host carries between the owning account's id
/// and the registry's Region, as the registry URL format `AuthorizationData$proxyEndpoint`
/// documents spells them (`https://aws_account_id.dkr.ecr.region.amazonaws.com`). Written out
/// here rather than imported, so a published value spelling them any other way fails.
const FIXED_LABELS: [&str; 2] = ["dkr", "ecr"];

/// The addresses the rows serve this emulator's own API at: two ports of the loopback interface
/// and the name RFC 6761 reserves for it — the published value is the registry's, so none of them
/// may change the labels it carries.
const SERVED_BASES: [&str; 3] = [
    "https://127.0.0.1:9297",
    "https://127.0.0.1:34567",
    "https://localhost:39355",
];

/// The Regions the rows hold repositories in: two commercial Regions, one Region whose partition
/// publishes a DNS suffix of its own, and a GovCloud Region — the `region` label of the registry
/// URL format above, which a consumer reads back out of the authority.
const HOLDING_REGIONS: [&str; 4] = ["us-west-2", "eu-west-1", "cn-north-1", "us-gov-west-1"];

/// The repository names the rows span — forms `RepositoryName`'s pattern admits: the shortest the
/// length bound allows, a plain name, a namespaced one whose own `/` follows the authority's, and
/// the `<cachePrefix>/<upstream path>` shape a pull through cache repository carries.
const REPOSITORY_NAMES: [&str; 4] = ["ab", "worker", "team/worker", "mirror/docker/library/busybox"];

/// The string at `pointer`, or a panic naming the case and the body that carried none.
fn text(case: &str, body: &Value, pointer: &str) -> String {
    at(body, pointer)
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {pointer}, got {body}"))
        .to_string()
}

/// What a consumer recovers from the `Repository` at `pointer`: the account and the Region its
/// `repositoryUri` names, read by splitting the value and walking the authority's labels, with
/// the repository's own name as the whole of the path. Answers the authority it recovered.
fn recovered_registry(case: &str, body: &Value, pointer: &str, name: &str) -> String {
    let uri = text(case, body, &format!("{pointer}/repositoryUri"));
    let (authority, path) = dialled_repository_uri(case, &uri);
    assert_eq!(
        path, name,
        "case {case:?}: expected the repository's own name as the whole path of {uri:?}, got \
         {path:?}"
    );

    // The HOST a container client dials, without the port it dials it on: the labels are the
    // name, the port is the address.
    let host = ::service_common::data_plane_addressing::host_only(&authority).to_string();
    let labels: Vec<&str> = host.split('.').collect();
    assert!(
        labels.len() > 4,
        "case {case:?}: expected <registryId>.dkr.ecr.<region>.<zone> in {uri:?}, got {host:?}"
    );
    assert_eq!(
        [labels[1], labels[2]],
        FIXED_LABELS,
        "case {case:?}: expected the fixed `dkr` and `ecr` labels between the account and the \
         Region of {uri:?}, got {host:?}"
    );
    assert!(
        labels[4..].iter().all(|label| !label.is_empty()),
        "case {case:?}: expected a zone this emulator answers that registry in after the Region \
         label of {uri:?}, got {host:?}"
    );

    // WHICH registry: the account the authority leads with is the account reported beside it on
    // the very same response, and the Region label is the Region of the call.
    let reported = text(case, body, &format!("{pointer}/registryId"));
    assert_eq!(
        labels[0], reported,
        "case {case:?}: expected the first label of {uri:?} to be the registryId reported beside \
         it, got {host:?} against {reported:?}"
    );
    authority
}

/// RULE: every operation that reports a `Repository` publishes a `repositoryUri` a consumer reads
/// the owning account, the two fixed labels and the holding Region back out of, with the
/// repository's own name as its path — whatever Region holds the repository, whatever the
/// repository is named and wherever this emulator's own API is served.
#[tokio::test]
async fn a_consumer_reads_the_account_and_the_region_out_of_every_published_uri() {
    for served_base in SERVED_BASES {
        let (router, _engine) = emulator_served_at_with_engine(served_base);
        for region in HOLDING_REGIONS {
            for name in REPOSITORY_NAMES {
                let case = format!("served at {served_base}, {region}, repository {name}");

                let created = ok_in_region(
                    &router,
                    &case,
                    region,
                    "CreateRepository",
                    &json!({"repositoryName": name}),
                )
                .await;
                let published = recovered_registry(&case, &created, "/repository", name);
                assert_published_registry_authority(&case, &published);
                let host = ::service_common::data_plane_addressing::host_only(&published);
                let leads_with = format!("{REGISTRY_ID}.dkr.ecr.{region}.");
                assert!(
                    host.starts_with(&leads_with),
                    "case {case:?}: expected the authority to lead with {leads_with:?}, got \
                     {host:?}"
                );

                // The read a client discovers the push target through, by name and by
                // enumerating the registry, and the echo the delete answers with: one value.
                let described = ok_in_region(
                    &router,
                    &case,
                    region,
                    "DescribeRepositories",
                    &json!({"repositoryNames": [name]}),
                )
                .await;
                let read = recovered_registry(&case, &described, "/repositories/0", name);

                let listed =
                    ok_in_region(&router, &case, region, "DescribeRepositories", &json!({})).await;
                let entries = at(&listed, "/repositories")
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                let index = entries
                    .iter()
                    .position(|entry| entry["repositoryName"].as_str() == Some(name))
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: expected {name:?} in the listing, got {listed}")
                    });
                let enumerated = recovered_registry(
                    &case,
                    &listed,
                    &format!("/repositories/{index}"),
                    name,
                );

                let deleted = ok_in_region(
                    &router,
                    &case,
                    region,
                    "DeleteRepository",
                    &json!({"repositoryName": name}),
                )
                .await;
                let echoed = recovered_registry(&case, &deleted, "/repository", name);

                for (reported, source) in [
                    (&read, "the read by name"),
                    (&enumerated, "the registry's own listing"),
                    (&echoed, "the delete"),
                ] {
                    assert_eq!(
                        reported, &published,
                        "case {case:?}: expected {source} to publish the authority the create \
                         did, got {reported:?} after {published:?}"
                    );
                }
            }
        }
    }
}

/// RULE: the value a consumer reads those labels out of is one this emulator ANSWERS the registry
/// API at — a client holding nothing but the published authority opens a connection to it and is
/// served the version check every registry client makes first.
#[tokio::test]
async fn the_authority_those_labels_name_answers_the_registry_api() {
    let name = "answers/where-it-names";
    for region in HOLDING_REGIONS {
        let (router, engine) = emulator_served_at_with_engine("https://127.0.0.1:9297");
        let case = format!("{region}, dialled at the authority it published");

        let created = ok_in_region(
            &router,
            &case,
            region,
            "CreateRepository",
            &json!({"repositoryName": name}),
        )
        .await;
        let published = recovered_registry(&case, &created, "/repository", name);

        let token = text(
            &case,
            &ok_in_region(&router, &case, region, "GetAuthorizationToken", &json!({})).await,
            "/authorizationData/0/authorizationToken",
        );
        let (status, body) = crate::wire::registry_connect_and_get(
            &engine,
            &case,
            &published,
            "/v2/",
            &token,
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the registry API to answer a connection opened to the \
             published {published:?}, got HTTP {status} with {body:?}"
        );
    }
}
