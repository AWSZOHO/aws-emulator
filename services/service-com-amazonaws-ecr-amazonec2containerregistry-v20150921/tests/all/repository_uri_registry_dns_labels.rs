// SPDX-License-Identifier: CC0-1.0

//! The LABELS a published `Repository$repositoryUri` carries ahead of the repository's own name,
//! read the way a consumer holding nothing but the response reads them: by splitting the string.
//!
//! The rule under test: **the authority of `Repository$repositoryUri` is the registry host layout
//! AWS publishes for the registry HOLDING the repository — the owning account's 12-digit registry
//! id, then the fixed `dkr` label, then the fixed `ecr` label, then that registry's Region, then
//! at least one further label naming a zone this emulator answers in — and the path after the
//! first `/` is exactly `Repository$repositoryName`. So a consumer recovers the registry id and
//! the Region from the value itself, and they agree with the members reported beside it.**
//!
//! ```text
//! smithy_query(query="doc",shape="Repository",member="repositoryUri",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```
//!
//! `Repository$repositoryUri` is "The URI for the repository. You can use this URI for container
//! image `push` and `pull` operations", and the registry URL format the model documents is
//! `https://aws_account_id.dkr.ecr.region.amazonaws.com` (`AuthorizationData$proxyEndpoint`).
//! What is FIXED about that template is the label order and the two literal labels; the account
//! id, the Region, the zone and the repository name are the variable parts, filled from state and
//! from the request. Everything that derives a task-definition image, a Lambda `ImageUri`, a
//! buildspec push target or a resource-policy condition from the value, and everything that
//! parses the authority to recover the registry id and the Region (cross-account and
//! cross-region checks, IaC assertions that an image belongs to this account), reads those
//! labels — and a value that is a bare socket address carries none of them. The ZONE is this
//! emulator's own rather than AWS's, because the value is DIALLED as well as read: a name in the
//! zone AWS serves its own registries in resolves at genuine Amazon ECR, which would send the
//! next push out of the emulated environment carrying the credential its `docker login` was
//! issued with.
//!
//! The rows differ along what the rule generalises over: the Region — and so the partition —
//! whose registry holds the repository, the repository-name forms `RepositoryName`'s pattern
//! admits, the operation reporting the repository (the create, a read by name, the registry's own
//! listing and the delete, which echoes what it removed), and the address this emulator is served
//! at.
//!
//! ```text
//! smithy_query(query="shape",shape="RepositoryName",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```

use serde_json::{json, Value};

use crate::wire::{
    at, emulator_served_at_with_engine, emulator_with_engine, ok_in_region, registry_connect_and_get,
    registry_region_served_at, REGISTRY_ID,
};

/// The Regions the rows hold repositories in: one of several partitions the AWS SDK partition
/// metadata (`endpoints.json`) declares, including Regions no issue cited.
const HOLDING_REGIONS: [&str; 6] = [
    "us-east-1",
    "ap-southeast-2",
    "eu-central-1",
    "cn-north-1",
    "us-gov-west-1",
    "us-iso-east-1",
];

/// The repository names the rows span — the forms `RepositoryName`'s pattern
/// `^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$` admits: the
/// shortest its `@length(min: 2)` allows, a plain name, a namespaced one whose own `/` follows the
/// authority's, and one carrying each separator the pattern allows.
const REPOSITORY_NAMES: [&str; 4] = ["ab", "labelled", "team/labelled", "a.b_c--d"];

/// The two fixed labels the registry URL format writes between the account id and the Region.
///
/// Source: `AuthorizationData$proxyEndpoint`, "The Amazon ECR registry URL format is
/// `https://aws_account_id.dkr.ecr.region.amazonaws.com`" — spelled out here rather than imported,
/// so a label the implementation spells differently fails these rows.
const FIXED_LABELS: [&str; 2] = ["dkr", "ecr"];

/// The DNS suffixes AWS publishes its own endpoints under, spelled out here rather than imported
/// so an announced authority slipping into one of them fails these rows.
///
/// Source: `service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES`, the tree's one list
/// of them.
const AWS_ENDPOINT_DNS_SUFFIXES: [&str; 4] =
    [".amazonaws.com", ".amazonaws.com.cn", ".api.aws", ".on.aws"];

/// The string at `pointer`, or a panic naming the case and the body that carried none.
fn text(case: &str, body: &Value, pointer: &str) -> String {
    at(body, pointer)
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {pointer}, got {body}"))
        .to_string()
}

/// What a consumer reads off one `Repository`: the authority it would dial, and the path it would
/// then ask that authority for.
fn split_on_the_first_slash(case: &str, uri: &str) -> (String, String) {
    let (authority, path) = uri
        .split_once('/')
        .unwrap_or_else(|| panic!("case {case:?}: expected <authority>/<repository>, got {uri:?}"));
    (authority.to_string(), path.to_string())
}

/// Assert the whole rule on the `Repository` at `pointer` of `body`, and answer the authority it
/// publishes.
fn assert_published_labels(
    case: &str,
    body: &Value,
    pointer: &str,
    name: &str,
    region: &str,
) -> String {
    let uri = text(case, body, &format!("{pointer}/repositoryUri"));
    let (authority, path) = split_on_the_first_slash(case, &uri);
    assert_eq!(
        path, name,
        "case {case:?}: expected the repository's own name as the path of {uri:?}, got {path:?}"
    );

    // The host is the authority without the port of the address it is served at, which is what a
    // consumer reading the labels looks at.
    let host = authority
        .rsplit_once(':')
        .map_or(authority.as_str(), |(host, _port)| host);
    let prefix = format!("{REGISTRY_ID}.{}.{}.{region}.", FIXED_LABELS[0], FIXED_LABELS[1]);
    assert!(
        host.starts_with(&prefix),
        "case {case:?}: expected the authority of {uri:?} to begin with {prefix:?}, got {host:?}"
    );
    let labels: Vec<&str> = host.split('.').collect();
    assert!(
        labels.len() >= 5 && labels[4..].iter().all(|label| !label.is_empty()),
        "case {case:?}: expected at least one zone label after the Region of {host:?}"
    );
    for suffix in AWS_ENDPOINT_DNS_SUFFIXES {
        assert!(
            !host.ends_with(suffix),
            "case {case:?}: expected a zone this emulator answers in rather than one AWS serves, \
             got {host:?}"
        );
    }

    // The identity a consumer RECOVERS from the labels, against the members the same body reports
    // beside the value: the owning account, and the Region the ARN names.
    let registry_id = text(case, body, &format!("{pointer}/registryId"));
    assert_eq!(
        (labels[0], labels[3]),
        (registry_id.as_str(), region),
        "case {case:?}: expected the labels of {host:?} to name the registry reported beside the \
         value, {registry_id:?} in {region:?}"
    );
    let arn = text(case, body, &format!("{pointer}/repositoryArn"));
    assert_eq!(
        arn.split(':').nth(3),
        Some(region),
        "case {case:?}: expected the ARN beside {uri:?} to name the Region of its labels, got \
         {arn:?}"
    );
    authority
}

/// RULE: every operation that reports a `Repository` publishes it at its registry's own labels
/// over a zone this emulator answers in, with the repository's own name as the path — in every
/// Region, for every repository-name form.
#[tokio::test]
async fn every_reported_repository_carries_its_registrys_labels() {
    for region in HOLDING_REGIONS {
        let (router, engine) = emulator_with_engine();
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
            let published = assert_published_labels(&case, &created, "/repository", name, region);

            // The read a client discovers the push target through, by name and by enumerating the
            // registry, and the echo a delete answers with: one value, published once.
            let described = ok_in_region(
                &router,
                &case,
                region,
                "DescribeRepositories",
                &json!({"repositoryNames": [name]}),
            )
            .await;
            let read = assert_published_labels(&case, &described, "/repositories/0", name, region);
            assert_eq!(
                read, published,
                "case {case:?}: expected the read to publish the create's own value, got {read:?}"
            );

            let listed = ok_in_region(&router, &case, region, "DescribeRepositories", &json!({}))
                .await;
            let entries = at(&listed, "/repositories")
                .as_array()
                .cloned()
                .unwrap_or_default();
            let index = entries
                .iter()
                .position(|entry| entry["repositoryName"].as_str() == Some(name))
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected {name:?} in the registry's listing, got {listed}")
                });
            let enumerated = assert_published_labels(
                &case,
                &listed,
                &format!("/repositories/{index}"),
                name,
                region,
            );
            assert_eq!(
                enumerated, published,
                "case {case:?}: expected the listing to publish the create's own value, got \
                 {enumerated:?}"
            );

            // WHICH registry the published authority addresses is the one holding the repository.
            let served = registry_region_served_at(&engine, &published);
            assert_eq!(
                served.as_deref(),
                Some(region),
                "case {case:?}: expected {published:?} to address the registry holding {name:?}, \
                 got {served:?}"
            );

            let deleted = ok_in_region(
                &router,
                &case,
                region,
                "DeleteRepository",
                &json!({"repositoryName": name}),
            )
            .await;
            let echoed = assert_published_labels(&case, &deleted, "/repository", name, region);
            assert_eq!(
                echoed, published,
                "case {case:?}: expected the delete to echo the create's own value, got {echoed:?}"
            );
        }
    }
}

/// RULE: the labels are the HOLDING registry's, so they do not move with the address this
/// emulator's own API is served at — and the authority they are written over is one this emulator
/// ANSWERS the registry API at, asserted by opening a connection to the published value itself.
#[tokio::test]
async fn the_published_labels_answer_wherever_the_emulator_is_served() {
    // The bases span what the rule generalises over: a loopback socket, another port of it, an
    // IPv6 socket, and a name an operator serves the process under.
    let bases = [
        "https://127.0.0.1:9297",
        "https://127.0.0.1:34567",
        "https://[::1]:9443",
        "https://registry.emulator.test:8443",
    ];
    let name = "served/anywhere";
    for base in bases {
        for region in HOLDING_REGIONS {
            let case = format!("{region}, served at {base}");
            let (router, engine) = emulator_served_at_with_engine(base);
            let created = ok_in_region(
                &router,
                &case,
                region,
                "CreateRepository",
                &json!({"repositoryName": name}),
            )
            .await;
            let published = assert_published_labels(&case, &created, "/repository", name, region);

            // A client inside this process that holds nothing but the published value opens a
            // connection to it and is served this registry's own registry API.
            let token = text(
                &case,
                &ok_in_region(&router, &case, region, "GetAuthorizationToken", &json!({})).await,
                "/authorizationData/0/authorizationToken",
            );
            let (status, body) =
                registry_connect_and_get(&engine, &case, &published, "/v2/", &token, None).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the registry API to answer a connection opened to \
                 {published:?}, got HTTP {status} with {body:?}"
            );
        }
    }
}
