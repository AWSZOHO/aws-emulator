// SPDX-License-Identifier: CC0-1.0

//! The PRECISION every instant a CodeArtifact response reports is published at.
//!
//! Every case drives real `restJson1` requests through the `MultiServiceRouter` the
//! production emulator serves with, and reads the RAW response bytes rather than a parsed
//! value: what is under test is the number the serializer wrote, digit for digit, which is
//! exactly what a client's timestamp parser reads.
//!
//! The rule, asserted over a table rather than one example: every member of this model that
//! targets the `Timestamp` shape travels as the restJson1 default `epoch-seconds` JSON
//! number, and CodeArtifact publishes that number at MILLISECOND resolution — at most three
//! fractional digits — whatever finer reading the clock behind it gives.
//!
//! The table's rows differ along what the rule generalises over: the resource the instant
//! belongs to (a domain, a repository, a package group, a package version, an authorization
//! token), the kind of answer it is reported in (a create echo, a read, an update echo, a
//! listing entry, a delete's answer), the member it is reported under (`createdTime`,
//! `publishedTime`, `expiration`) and whether it is one instant or a page of them.
//!
//! A second rule follows from the first and is asserted beside it: because the resolution is
//! applied once, where a stored instant is projected, every operation that reports one
//! resource's instant reports the SAME number — a create echo, a later read, an update echo,
//! a listing entry and a delete's answer cannot disagree about it.
//!
//! A third follows for the same reason and is asserted beside them: the resolution belongs to
//! the PROJECTION of a stored instant, not to the call that stored it, so it holds however the
//! instant came to be stored — a control-plane publish, a publish an npm client made over the
//! repository's registry endpoint, an upload a Python client made over its pypi endpoint, or a
//! copy that wrote another repository's version, which reports the instant the source stored.
//!
//! The rows of the first three rules read whatever the host clock gave the record they were
//! stored against, so a fourth pins the rule on the stored reading itself: a record is written
//! with a sub-second reading the row chose, and the number every operation that projects that
//! record reports is asserted digit for digit. Rows differ along the reading — a whole second,
//! each side of a millisecond boundary, a microsecond reading and the last nanosecond of a
//! second — and along the operation that reports it.

use std::time::{Duration, UNIX_EPOCH};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The stored-reading rows below write a repository's instant onto the record the service
// itself holds, so they reach this service's own store — the one every handler reads.
use service_com_amazonaws_codeartifact_codeartifactcontrolplaneservice::state as codeartifact;

use crate::domain_repository_lifecycle::create_repository;
use crate::harness::{auth_for, create_domain, emulator, emulator_with_engine, REGION};
use crate::npm_registry_endpoint::{
    endpoint_host, endpoint_path as npm_endpoint_path, publish_document, registry, token_for,
};
use crate::package_group_hierarchy::create_package_group;
use crate::package_version_publish::{
    binary_content, emulator_with_repository, publish, Publish, DOMAIN, NAMESPACE, REPOSITORY,
};
use crate::pypi_data_plane::{
    basic_credential, data_plane, endpoint_path as pypi_endpoint_path, sha256_hex, upload_form,
    upload_media_type,
};

/// Every member of this model that targets the `Timestamp` shape — the members this rule is
/// about, and the only ones a response can carry an instant under.
///
/// Source: the shapes that declare them, each of whose timestamp members targets `Timestamp`
/// with no `@timestampFormat` of its own —
/// `smithy_query(query="shape",shape="DomainDescription,DomainSummary,RepositoryDescription,RepositorySummary,PackageGroupDescription,PackageGroupSummary,PackageVersionDescription,PackageVersionSummary,GetAuthorizationTokenResult",model_path="services/service-com-amazonaws-codeartifact-codeartifactcontrolplaneservice/smithy-model/com-amazonaws-codeartifact-codeartifactcontrolplaneservice.json")`.
const TIMESTAMP_MEMBERS: [&str; 3] = ["createdTime", "publishedTime", "expiration"];

/// The most fractional digits an epoch-seconds instant may carry: three, which is the
/// millisecond resolution CodeArtifact publishes.
const MAX_FRACTION_DIGITS: usize = 3;

/// The characters a JSON number is written out of, which is what an instant's TEXT is read as
/// out of the raw body.
const NUMBER_CHARACTERS: [char; 5] = ['-', '+', '.', 'e', 'E'];

/// The earliest instant any of these responses can report, as epoch seconds: 2020-01-01. A
/// member reported in some other unit (epoch milliseconds, say) lands far outside it, so this
/// pins the UNIT the digit count is counted in.
const EARLIEST_PLAUSIBLE_EPOCH_SECONDS: f64 = 1_577_836_800.0;

/// The latest one, as epoch seconds: 2100-01-01. Generous on purpose — the rule is about the
/// number's resolution, not about which instant it names.
const LATEST_PLAUSIBLE_EPOCH_SECONDS: f64 = 4_102_444_800.0;

/// One row of the table below: the case it names, the request to make (method, URI, body)
/// and the members the answer must report an instant under.
type Row = (
    &'static str,
    &'static str,
    String,
    Option<Value>,
    &'static [&'static str],
);

/// One HTTP answer, kept as the RAW body text the emulator wrote.
#[derive(Debug)]
struct Wire {
    status: u16,
    body: String,
}

/// Send one request signed for the harness's region and keep the response body verbatim.
///
/// The shared harness reduces a body to a `serde_json::Value`, which parses each instant into
/// a float and loses the digits the serializer chose; every assertion here is about those
/// digits, so this suite keeps the bytes.
async fn wire(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Wire {
    let payload = match &body {
        Some(value) => bytes::Bytes::from(serde_json::to_vec(value).expect("serialize body")),
        None => bytes::Bytes::new(),
    };
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("codeartifact.{REGION}.amazonaws.com"))
        .header("authorization", auth_for(REGION))
        .header("content-type", "application/json")
        .body(payload)
        .expect("build request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(&response.into_body()).to_string();
    Wire { status, body }
}

/// Every instant `body` reports, as the text the serializer wrote, paired with the member it
/// was reported under — one entry per occurrence, so a page of entries yields one per entry.
fn reported_instants(body: &str) -> Vec<(&'static str, String)> {
    let mut found = Vec::new();
    for member in TIMESTAMP_MEMBERS {
        let needle = format!("\"{member}\":");
        let mut rest = body;
        while let Some(at) = rest.find(&needle) {
            let after = rest[at + needle.len()..].trim_start();
            let text: String = after
                .chars()
                .take_while(|character| {
                    character.is_ascii_digit() || NUMBER_CHARACTERS.contains(character)
                })
                .collect();
            found.push((member, text));
            rest = &rest[at + needle.len()..];
        }
    }
    found
}

/// The fractional digits of an epoch-seconds instant's text, or `None` when the text is not
/// the plain decimal number the protocol writes one as.
fn fraction_digits(text: &str) -> Option<usize> {
    if text.contains(['e', 'E']) {
        return None;
    }
    match text.split_once('.') {
        Some((_, fraction)) => Some(fraction.len()),
        None => Some(0),
    }
}

/// Assert that `answer` succeeded, that it reports an instant under each of `members`, and
/// that every instant it reports is an epoch-seconds number of at most millisecond
/// resolution. Hands back the instants it found, so a caller can compare them with another
/// operation's.
fn assert_millisecond_instants(
    case: &str,
    answer: &Wire,
    members: &[&str],
) -> Vec<(&'static str, String)> {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: the call must succeed, got {answer:?}"
    );
    let reported = reported_instants(&answer.body);
    for member in members {
        assert!(
            reported.iter().any(|(found, _)| found == member),
            "case {case:?}: expected an instant under {member:?}, got {answer:?}"
        );
    }
    for (member, text) in &reported {
        let digits = fraction_digits(text).unwrap_or_else(|| {
            panic!("case {case:?}: expected {member} as a plain epoch-seconds number, got {text:?}")
        });
        assert!(
            digits <= MAX_FRACTION_DIGITS,
            "case {case:?}: {member} is published at millisecond resolution, so it carries at \
             most {MAX_FRACTION_DIGITS} fractional digits, got {digits} in {text:?}"
        );
        let seconds: f64 = text.parse().unwrap_or_else(|error| {
            panic!("case {case:?}: {member} {text:?} is not a number: {error}")
        });
        assert!(
            (EARLIEST_PLAUSIBLE_EPOCH_SECONDS..=LATEST_PLAUSIBLE_EPOCH_SECONDS).contains(&seconds),
            "case {case:?}: expected {member} in epoch SECONDS, got {text:?}"
        );
    }
    reported
}

/// The one instant an answer reports under `member`, as its text — for a row about a single
/// resource rather than a page.
fn only_instant(case: &str, reported: &[(&'static str, String)], member: &str) -> String {
    let texts: Vec<&String> = reported
        .iter()
        .filter(|(found, _)| *found == member)
        .map(|(_, text)| text)
        .collect();
    assert_eq!(
        texts.len(),
        1,
        "case {case:?}: expected exactly one {member}, got {texts:?}"
    );
    texts[0].clone()
}

// ---------------------------------------------------------------------------
// The resources every row reads an instant off
// ---------------------------------------------------------------------------

/// The package group the group rows read their instant off, in the domain the publish
/// suite's router already holds.
const GROUP_PATTERN: &str = "/generic/team-core/*";

/// The sub-group of [`GROUP_PATTERN`], so `ListSubPackageGroups` has an entry to report.
const SUB_GROUP_PATTERN: &str = "/generic/team-core/reported/*";

/// A second repository, so the repository listings report more than one entry.
const SECOND_REPOSITORY: &str = "reported-repo";

/// A second domain, so `ListDomains` reports more than one entry and the domain rows can
/// delete one without taking the publish repository with it.
const SECOND_DOMAIN: &str = "reported-domain";

// ---------------------------------------------------------------------------
// Rule 1: every reported instant is published at millisecond resolution.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn every_reported_instant_is_an_epoch_seconds_number_of_millisecond_resolution() {
    let router = emulator_with_repository().await;

    // The resources the rows below read instants off. Each is created through the operation
    // that mints its instant, so the create echo is itself a row.
    let created_repository =
        create_repository(&router, DOMAIN, SECOND_REPOSITORY, Some("second"), &[]).await;
    assert_eq!(
        created_repository.status, 200,
        "the second repository must be created, got {created_repository:?}"
    );
    let created_group = create_package_group(&router, DOMAIN, GROUP_PATTERN, None, None).await;
    assert_eq!(
        created_group.status, 200,
        "the package group must be created, got {created_group:?}"
    );
    let created_sub_group =
        create_package_group(&router, DOMAIN, SUB_GROUP_PATTERN, None, None).await;
    assert_eq!(
        created_sub_group.status, 200,
        "the sub package group must be created, got {created_sub_group:?}"
    );
    let published = Publish::new("reported", "1.0.0", "payload.bin", binary_content(32, 7));
    let answer = publish(&router, &published).await;
    assert_eq!(
        answer.status, 200,
        "the package version must be published, got {answer:?}"
    );

    // (case, method, uri, body, the members the answer must report an instant under)
    //
    // In one table so the rule is asserted identically everywhere it holds: the resource,
    // the answer kind (create echo, read, update echo, listing page, delete answer), the
    // member and the number of instants per answer all vary down the rows. The deletes come
    // last, because they take their resource with them.
    let rows: Vec<Row> = vec![
        (
            "CreateDomain: the create echo of a domain",
            "POST",
            format!("/v1/domain?domain={SECOND_DOMAIN}"),
            Some(json!({})),
            &["createdTime"],
        ),
        (
            "DescribeDomain: a later read of the same domain",
            "GET",
            format!("/v1/domain?domain={SECOND_DOMAIN}"),
            None,
            &["createdTime"],
        ),
        (
            "ListDomains: a page of domain summaries",
            "POST",
            "/v1/domains".to_string(),
            Some(json!({})),
            &["createdTime"],
        ),
        (
            "CreateRepository: the create echo of a repository",
            "POST",
            format!("/v1/repository?domain={DOMAIN}&repository=echoed-repo"),
            Some(json!({})),
            &["createdTime"],
        ),
        (
            "DescribeRepository: a later read of a repository",
            "GET",
            format!("/v1/repository?domain={DOMAIN}&repository={SECOND_REPOSITORY}"),
            None,
            &["createdTime"],
        ),
        (
            "UpdateRepository: the echo an update answers with",
            "PUT",
            format!("/v1/repository?domain={DOMAIN}&repository={SECOND_REPOSITORY}"),
            Some(json!({ "description": "updated" })),
            &["createdTime"],
        ),
        (
            "ListRepositoriesInDomain: a page of repository summaries",
            "POST",
            format!("/v1/domain/repositories?domain={DOMAIN}"),
            Some(json!({})),
            &["createdTime"],
        ),
        (
            "ListRepositories: the account-wide page of repository summaries",
            "POST",
            "/v1/repositories".to_string(),
            Some(json!({})),
            &["createdTime"],
        ),
        (
            "DescribePackageGroup: a read of a package group",
            "GET",
            format!("/v1/package-group?domain={DOMAIN}&package-group={GROUP_PATTERN}"),
            None,
            &["createdTime"],
        ),
        (
            "UpdatePackageGroup: the echo an update answers with",
            "PUT",
            format!("/v1/package-group?domain={DOMAIN}"),
            Some(json!({ "packageGroup": GROUP_PATTERN, "contactInfo": "team@example.com" })),
            &["createdTime"],
        ),
        (
            "UpdatePackageGroupOriginConfiguration: the echo an origin update answers with",
            "PUT",
            format!(
                "/v1/package-group-origin-configuration?domain={DOMAIN}\
                 &package-group={GROUP_PATTERN}"
            ),
            Some(json!({ "restrictions": { "PUBLISH": "ALLOW" } })),
            &["createdTime"],
        ),
        (
            "ListPackageGroups: a page of package-group summaries",
            "POST",
            format!("/v1/package-groups?domain={DOMAIN}"),
            Some(json!({})),
            &["createdTime"],
        ),
        (
            "ListSubPackageGroups: a page of a group's children",
            "POST",
            format!("/v1/package-groups/sub-groups?domain={DOMAIN}&package-group={GROUP_PATTERN}"),
            Some(json!({})),
            &["createdTime"],
        ),
        (
            "GetAssociatedPackageGroup: the group a package resolves to",
            "GET",
            format!(
                "/v1/get-associated-package-group?domain={DOMAIN}&format=generic\
                 &namespace={NAMESPACE}&package=reported"
            ),
            None,
            &["createdTime"],
        ),
        (
            "DescribePackageVersion: the publish instant of a version",
            "GET",
            format!(
                "/v1/package/version?domain={DOMAIN}&repository={REPOSITORY}&format=generic\
                 &namespace={NAMESPACE}&package=reported&version=1.0.0"
            ),
            None,
            &["publishedTime"],
        ),
        (
            "ListPackageVersions: a page of version summaries",
            "POST",
            format!(
                "/v1/package/versions?domain={DOMAIN}&repository={REPOSITORY}&format=generic\
                 &namespace={NAMESPACE}&package=reported"
            ),
            Some(json!({})),
            &["publishedTime"],
        ),
        (
            "GetAuthorizationToken: the expiry of a token issued for the default period",
            "POST",
            format!("/v1/authorization-token?domain={DOMAIN}"),
            Some(json!({})),
            &["expiration"],
        ),
        (
            "GetAuthorizationToken: the expiry of a token issued for the shortest period",
            "POST",
            format!("/v1/authorization-token?domain={DOMAIN}&duration=900"),
            Some(json!({})),
            &["expiration"],
        ),
        (
            "GetAuthorizationToken: the expiry of a token issued for the longest period",
            "POST",
            format!("/v1/authorization-token?domain={DOMAIN}&duration=43200"),
            Some(json!({})),
            &["expiration"],
        ),
        (
            "DeletePackageGroup: the answer a delete reports the group in",
            "DELETE",
            format!("/v1/package-group?domain={DOMAIN}&package-group={SUB_GROUP_PATTERN}"),
            None,
            &["createdTime"],
        ),
        (
            "DeleteRepository: the answer a delete reports the repository in",
            "DELETE",
            format!("/v1/repository?domain={DOMAIN}&repository={SECOND_REPOSITORY}"),
            None,
            &["createdTime"],
        ),
        (
            "DeleteDomain: the answer a delete reports the domain in",
            "DELETE",
            format!("/v1/domain?domain={SECOND_DOMAIN}"),
            None,
            &["createdTime"],
        ),
    ];

    for (case, method, uri, body, members) in rows {
        let answer = wire(&router, method, &uri, body).await;
        assert_millisecond_instants(case, &answer, members);
    }
}

// ---------------------------------------------------------------------------
// Rule 2: every operation reporting one resource's instant reports the same number.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn every_operation_reports_one_resource_s_instant_as_the_same_number() {
    let router = emulator();
    let domain = "agreeing-domain";
    let repository = "agreeing-repo";
    let pattern = "/generic/agreeing/*";

    let created = create_domain(&router, domain, None).await;
    assert_eq!(created.status, 200, "CreateDomain failed: {created:?}");

    // A repository: its create echo, a read, an update echo, two listings and its delete.
    let created = wire(
        &router,
        "POST",
        &format!("/v1/repository?domain={domain}&repository={repository}"),
        Some(json!({})),
    )
    .await;
    let minted = only_instant(
        "CreateRepository",
        &assert_millisecond_instants("CreateRepository", &created, &["createdTime"]),
        "createdTime",
    );
    let addressed = format!("/v1/repository?domain={domain}&repository={repository}");
    let repository_reads: [(&str, &str, String, Option<Value>); 5] = [
        ("DescribeRepository", "GET", addressed.clone(), None),
        (
            "UpdateRepository",
            "PUT",
            addressed.clone(),
            Some(json!({ "description": "moved" })),
        ),
        (
            "ListRepositoriesInDomain",
            "POST",
            format!("/v1/domain/repositories?domain={domain}"),
            Some(json!({})),
        ),
        (
            "ListRepositories",
            "POST",
            "/v1/repositories".to_string(),
            Some(json!({})),
        ),
        ("DeleteRepository", "DELETE", addressed.clone(), None),
    ];
    for (case, method, uri, body) in repository_reads {
        let answer = wire(&router, method, &uri, body).await;
        let reported = assert_millisecond_instants(case, &answer, &["createdTime"]);
        let found = only_instant(case, &reported, "createdTime");
        assert_eq!(
            found, minted,
            "case {case:?}: expected the instant the create reported, {minted}, got {found}"
        );
    }

    // A package group: its create echo, a read, two update echoes, a listing of its parent's
    // children, the association read and its delete.
    let created = wire(
        &router,
        "POST",
        &format!("/v1/package-group?domain={domain}"),
        Some(json!({ "packageGroup": pattern })),
    )
    .await;
    let minted = only_instant(
        "CreatePackageGroup",
        &assert_millisecond_instants("CreatePackageGroup", &created, &["createdTime"]),
        "createdTime",
    );
    let group_reads: [(&str, &str, String, Option<Value>); 6] = [
        (
            "DescribePackageGroup",
            "GET",
            format!("/v1/package-group?domain={domain}&package-group={pattern}"),
            None,
        ),
        (
            "UpdatePackageGroup",
            "PUT",
            format!("/v1/package-group?domain={domain}"),
            Some(json!({ "packageGroup": pattern, "description": "moved" })),
        ),
        (
            "UpdatePackageGroupOriginConfiguration",
            "PUT",
            format!(
                "/v1/package-group-origin-configuration?domain={domain}&package-group={pattern}"
            ),
            Some(json!({ "restrictions": { "PUBLISH": "BLOCK" } })),
        ),
        (
            "ListSubPackageGroups",
            "POST",
            format!("/v1/package-groups/sub-groups?domain={domain}&package-group=/*"),
            Some(json!({})),
        ),
        (
            "GetAssociatedPackageGroup",
            "GET",
            format!(
                "/v1/get-associated-package-group?domain={domain}&format=generic\
                 &namespace=agreeing&package=anything"
            ),
            None,
        ),
        (
            "DeletePackageGroup",
            "DELETE",
            format!("/v1/package-group?domain={domain}&package-group={pattern}"),
            None,
        ),
    ];
    for (case, method, uri, body) in group_reads {
        let answer = wire(&router, method, &uri, body).await;
        let reported = assert_millisecond_instants(case, &answer, &["createdTime"]);
        let found = only_instant(case, &reported, "createdTime");
        assert_eq!(
            found, minted,
            "case {case:?}: expected the instant the create reported, {minted}, got {found}"
        );
    }

    // A domain: the create echo, a read and the delete's answer.
    let created = wire(
        &router,
        "POST",
        &format!("/v1/domain?domain={domain}-second"),
        Some(json!({})),
    )
    .await;
    let minted = only_instant(
        "CreateDomain",
        &assert_millisecond_instants("CreateDomain", &created, &["createdTime"]),
        "createdTime",
    );
    let domain_reads: [(&str, &str, String, Option<Value>); 2] = [
        (
            "DescribeDomain",
            "GET",
            format!("/v1/domain?domain={domain}-second"),
            None,
        ),
        (
            "DeleteDomain",
            "DELETE",
            format!("/v1/domain?domain={domain}-second"),
            None,
        ),
    ];
    for (case, method, uri, body) in domain_reads {
        let answer = wire(&router, method, &uri, body).await;
        let reported = assert_millisecond_instants(case, &answer, &["createdTime"]);
        let found = only_instant(case, &reported, "createdTime");
        assert_eq!(
            found, minted,
            "case {case:?}: expected the instant the create reported, {minted}, got {found}"
        );
    }
}

// ---------------------------------------------------------------------------
// Rule 3: a version's publish instant is published at millisecond resolution however it
// came to be stored.
// ---------------------------------------------------------------------------

/// The repository a copy writes into: a second repository of the same domain, so the instant
/// a copied version reports can be read beside the instant its source reports.
const COPY_DESTINATION: &str = "reported-copy-repo";

/// The generic package the control plane publishes, and its version.
const GENERIC_PACKAGE: &str = "stored-generic";
const GENERIC_VERSION: &str = "1.0.0";

/// The npm package an npm client publishes over the registry endpoint, and its version.
const NPM_PACKAGE: &str = "stored-npm";
const NPM_VERSION: &str = "2.3.4";

/// The project a Python client uploads over the pypi endpoint, and its version. The name is
/// already PEP 503 normalised, so the control plane addresses it as written.
const PYPI_PROJECT: &str = "stored-pypi";
const PYPI_VERSION: &str = "0.9.1";

/// `DescribePackageVersion` for one coordinate of `repository`.
fn described_version_uri(
    repository: &str,
    format: &str,
    namespace: Option<&str>,
    package: &str,
    version: &str,
) -> String {
    let mut uri = format!(
        "/v1/package/version?domain={DOMAIN}&repository={repository}&format={format}\
         &package={package}&version={version}"
    );
    if let Some(namespace) = namespace {
        uri.push_str(&format!("&namespace={namespace}"));
    }
    uri
}

/// `ListPackageVersions` for one package of `repository`.
fn listed_versions_uri(
    repository: &str,
    format: &str,
    namespace: Option<&str>,
    package: &str,
) -> String {
    let mut uri = format!(
        "/v1/package/versions?domain={DOMAIN}&repository={repository}&format={format}\
         &package={package}"
    );
    if let Some(namespace) = namespace {
        uri.push_str(&format!("&namespace={namespace}"));
    }
    uri
}

/// The one instant an answer to `method uri` reports under `publishedTime`, asserted to be an
/// epoch-seconds number of at most millisecond resolution.
async fn published_instant(
    router: &MultiServiceRouter,
    case: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> String {
    let answer = wire(router, method, uri, body).await;
    let reported = assert_millisecond_instants(case, &answer, &["publishedTime"]);
    only_instant(case, &reported, "publishedTime")
}

#[tokio::test]
async fn a_version_publish_instant_is_millisecond_resolution_however_it_was_stored() {
    let router = emulator_with_repository().await;
    let token = token_for(&router, DOMAIN).await;
    let host = endpoint_host(DOMAIN);

    // Each of the three ways a version of this repository comes to hold a publish instant.
    // The instant is read from the host clock in all three, so each is a row of the table
    // below and none of them may report a reading finer than a millisecond.
    let control_plane = Publish::new(
        GENERIC_PACKAGE,
        GENERIC_VERSION,
        "payload.bin",
        binary_content(48, 11),
    );
    let answer = publish(&router, &control_plane).await;
    assert_eq!(
        answer.status, 200,
        "the control-plane publish must succeed, got {answer:?}"
    );

    let answer = registry(
        &router,
        "PUT",
        &host,
        &format!("{}/{NPM_PACKAGE}", npm_endpoint_path(REPOSITORY)),
        Some(&token),
        Some(publish_document(NPM_PACKAGE, NPM_PACKAGE, &[NPM_VERSION])),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "the npm publish must succeed, got {answer:?}"
    );

    let distribution = binary_content(64, 23);
    let answer = data_plane(
        &router,
        "POST",
        &host,
        &format!("{}/", pypi_endpoint_path(REPOSITORY)),
        &[
            ("authorization", basic_credential(&token)),
            ("content-type", upload_media_type()),
        ],
        upload_form(
            PYPI_PROJECT,
            PYPI_VERSION,
            &format!("{PYPI_PROJECT}-{PYPI_VERSION}-py3-none-any.whl"),
            &distribution,
            None,
            Some(&sha256_hex(&distribution)),
        ),
    )
    .await;
    assert_eq!(
        answer.status, 201,
        "the pypi upload must succeed, got {answer:?}"
    );

    // (case, the format addressing the version, its namespace, the package, the version)
    let rows: [(&str, &str, Option<&str>, &str, &str); 3] = [
        (
            "a version the control plane's own publish stored",
            "generic",
            Some(NAMESPACE),
            GENERIC_PACKAGE,
            GENERIC_VERSION,
        ),
        (
            "a version an npm client published over the registry endpoint",
            "npm",
            None,
            NPM_PACKAGE,
            NPM_VERSION,
        ),
        (
            "a version a Python client uploaded over the pypi endpoint",
            "pypi",
            None,
            PYPI_PROJECT,
            PYPI_VERSION,
        ),
    ];

    for (case, format, namespace, package, version) in rows {
        let on_read = published_instant(
            &router,
            case,
            "GET",
            &described_version_uri(REPOSITORY, format, namespace, package, version),
            None,
        )
        .await;
        let on_listing = published_instant(
            &router,
            case,
            "POST",
            &listed_versions_uri(REPOSITORY, format, namespace, package),
            Some(json!({})),
        )
        .await;
        assert_eq!(
            on_listing, on_read,
            "case {case:?}: the listing and the description report one stored instant, got \
             {on_listing} and {on_read}"
        );
    }

    // A copy stores the version the SOURCE holds, so the destination reports the instant the
    // source stored rather than a fresh reading of the clock.
    let created = create_repository(&router, DOMAIN, COPY_DESTINATION, None, &[]).await;
    assert_eq!(
        created.status, 200,
        "the copy destination must be created, got {created:?}"
    );
    let copied = wire(
        &router,
        "POST",
        &format!(
            "/v1/package/versions/copy?domain={DOMAIN}&source-repository={REPOSITORY}\
             &destination-repository={COPY_DESTINATION}&format=generic&namespace={NAMESPACE}\
             &package={GENERIC_PACKAGE}"
        ),
        Some(json!({ "versions": [GENERIC_VERSION] })),
    )
    .await;
    assert_eq!(copied.status, 200, "the copy must succeed, got {copied:?}");

    let at_source = published_instant(
        &router,
        "the source of a copied version",
        "POST",
        &listed_versions_uri(REPOSITORY, "generic", Some(NAMESPACE), GENERIC_PACKAGE),
        Some(json!({})),
    )
    .await;
    let case = "a version a copy wrote into another repository";
    let at_destination = published_instant(
        &router,
        case,
        "POST",
        &listed_versions_uri(COPY_DESTINATION, "generic", Some(NAMESPACE), GENERIC_PACKAGE),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        at_destination, at_source,
        "case {case:?}: expected the instant the source reported, {at_source}, got \
         {at_destination}"
    );
}

// ---------------------------------------------------------------------------
// Rule 4: the resolution is applied to the reading the record was STORED with.
// ---------------------------------------------------------------------------

/// The whole second every row of the stored-reading table hangs its sub-second reading off:
/// one instant for all of them, so the rows differ only along the fraction under test.
const STORED_SECOND: u64 = 1_796_853_727;

/// The domain the stored-reading rows hold their repositories in.
const STORED_READING_DOMAIN: &str = "stored-reading-domain";

/// The repository the row at `index` reads its instant off — one per row, so a row that
/// reported another row's number cannot pass.
fn stored_reading_repository(index: usize) -> String {
    format!("stored-reading-{index}")
}

/// The `createdTime` the listing entry naming `repository` carries, as the text the serializer
/// wrote.
///
/// A `RepositorySummary` carries no nested structure, map or list
/// (`smithy_query(query="shape",shape="RepositorySummary",model_path="services/service-com-amazonaws-codeartifact-codeartifactcontrolplaneservice/smithy-model/com-amazonaws-codeartifact-codeartifactcontrolplaneservice.json")`),
/// so one entry of the page is the flat span of body text that starts at its own `{` and runs
/// to the next one — which is why the entry can be picked out of the RAW body rather than out
/// of a parse that would round its digits away.
fn listed_created_time(body: &str, repository: &str, case: &str) -> String {
    let needle = format!("\"name\":\"{repository}\"");
    let entry = body
        .split('{')
        .find(|chunk| chunk.contains(&needle))
        .unwrap_or_else(|| panic!("case {case:?}: no entry naming {repository} in {body:?}"));
    only_instant(case, &reported_instants(entry), "createdTime")
}

#[tokio::test]
async fn a_stored_instant_is_reported_truncated_to_the_millisecond_it_falls_in() {
    let (router, engine) = emulator_with_engine();
    let created = create_domain(&router, STORED_READING_DOMAIN, None).await;
    assert_eq!(
        created.status, 200,
        "the domain must be created, got {created:?}"
    );

    // (case, the nanoseconds past STORED_SECOND the record is stored with, the epoch-seconds
    // number every operation that projects that record must report it as). The rows cover the
    // whole range a stored sub-second reading takes: a whole second, each side of a
    // millisecond boundary, the microsecond reading a host clock gives, and the last
    // nanosecond of a second.
    let rows: [(&str, u32, &str); 7] = [
        ("a whole second", 0, "1796853727"),
        ("one nanosecond past the second", 1, "1796853727"),
        ("just under one millisecond", 999_999, "1796853727"),
        ("exactly one millisecond", 1_000_000, "1796853727.001"),
        (
            "a microsecond reading of the clock",
            194_975_600,
            "1796853727.194",
        ),
        (
            "one nanosecond under the next millisecond",
            633_999_999,
            "1796853727.633",
        ),
        (
            "the last nanosecond of the second",
            999_999_999,
            "1796853727.999",
        ),
    ];

    let whole_second = UNIX_EPOCH + Duration::from_secs(STORED_SECOND);
    for (index, (case, nanos, _)) in rows.iter().enumerate() {
        let repository = stored_reading_repository(index);
        let created =
            create_repository(&router, STORED_READING_DOMAIN, &repository, None, &[]).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: {repository} must be created, got {created:?}"
        );

        // The create read the host clock; the row's own reading is written onto the stored
        // record, because what is under test is the projection of a STORED reading rather
        // than whatever precision the clock of the host this runs on happens to give.
        {
            let store = codeartifact::service_state(&*engine).expect("the CodeArtifact store");
            let mut held = store.lock();
            let record = held
                .domains
                .get_mut(STORED_READING_DOMAIN)
                .and_then(|domain| domain.repositories.get_mut(&repository))
                .unwrap_or_else(|| panic!("case {case:?}: the store must hold {repository}"));
            record.created_time = whole_second + Duration::from_nanos(u64::from(*nanos));
        }
    }

    // The two listings project every row's record in one answer, so each is read once and
    // every row's entry is picked out of it below.
    let account_wide = wire(&router, "POST", "/v1/repositories", Some(json!({}))).await;
    assert_millisecond_instants("ListRepositories", &account_wide, &["createdTime"]);
    let in_domain = wire(
        &router,
        "POST",
        &format!("/v1/domain/repositories?domain={STORED_READING_DOMAIN}"),
        Some(json!({})),
    )
    .await;
    assert_millisecond_instants("ListRepositoriesInDomain", &in_domain, &["createdTime"]);

    for (index, (case, _, expected)) in rows.iter().enumerate() {
        let repository = stored_reading_repository(index);

        let listed = listed_created_time(&account_wide.body, &repository, case);
        assert_eq!(
            &listed, expected,
            "case {case:?}: ListRepositories must report the stored instant as {expected}, got \
             {listed}"
        );
        let listed_in_domain = listed_created_time(&in_domain.body, &repository, case);
        assert_eq!(
            &listed_in_domain, expected,
            "case {case:?}: ListRepositoriesInDomain must report the stored instant as \
             {expected}, got {listed_in_domain}"
        );

        // The same stored record, projected by the per-repository read and by the answer its
        // delete reports it in: one resolution, applied where a stored instant is projected.
        let described = wire(
            &router,
            "GET",
            &format!("/v1/repository?domain={STORED_READING_DOMAIN}&repository={repository}"),
            None,
        )
        .await;
        let read = only_instant(
            case,
            &assert_millisecond_instants(case, &described, &["createdTime"]),
            "createdTime",
        );
        assert_eq!(
            &read, expected,
            "case {case:?}: DescribeRepository must report the stored instant as {expected}, \
             got {read}"
        );

        let deleted = wire(
            &router,
            "DELETE",
            &format!("/v1/repository?domain={STORED_READING_DOMAIN}&repository={repository}"),
            None,
        )
        .await;
        let on_delete = only_instant(
            case,
            &assert_millisecond_instants(case, &deleted, &["createdTime"]),
            "createdTime",
        );
        assert_eq!(
            &on_delete, expected,
            "case {case:?}: DeleteRepository must report the stored instant as {expected}, got \
             {on_delete}"
        );
    }
}
