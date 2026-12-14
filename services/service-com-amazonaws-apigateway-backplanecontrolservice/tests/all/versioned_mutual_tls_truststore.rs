// SPDX-License-Identifier: CC0-1.0

//! WHICH truststore a mutual-TLS custom domain name enforces when its bucket holds SEVERAL
//! versions of the object.
//!
//! RULE: `MutualTlsAuthentication$truststoreUri` is "an Amazon S3 URL that specifies the
//! truststore for mutual TLS authentication" and `truststoreVersion` "the version of the S3
//! object that contains your truststore" — so the certificate authorities a client's
//! certificate is validated against are the ones in the object VERSION the record names, and
//! the object's CURRENT version for a record that names none. "To update the truststore,
//! upload a new version to S3, and then update your custom domain name to use the new
//! version", so a later version staged behind the record's back changes nothing about what
//! the record trusts.
//!
//! The rows span what the rule generalises over: which version a record names (the first, the
//! second, and none at all) and which CA signed the client certificate presented (one the
//! named version holds and one it does not) — the same address, one version of the truststore
//! per record.
//!
//! Nothing is staged in a store: both certificate authorities and every leaf are minted by
//! `rcgen`, each truststore version is staged through Amazon S3's OWN `PutObject` on a bucket
//! whose versioning was turned on through `PutBucketVersioning`, the serving certificate is
//! brought in through Certificate Manager's own `ImportCertificate`, and the api, stage,
//! domain name and mapping are created through this service's own API. The client is a real
//! `rustls` client that dials the address the record published.

use serde_json::json;

use crate::base_path_mapping::create_mapping;
use crate::domain_name_collection::created_domain;
use crate::regional_custom_domain_front_door::{
    assert_forbidden, assert_publishes_its_own_address, authority, client_identity, deployed_api,
    import_certificate, leaf, tls_exchange, Authority, Identity, STAGE_BODY, TRUSTSTORE_KEY,
};
use crate::rest_api_lifecycle::{gateway_with_acm_and_s3, string_member, Gateway};

/// The Region every call of this suite is signed for, and so the Region the truststore object
/// is read from.
const REGION: &str = "us-east-1";

/// The bucket the truststore versions of this suite are staged in — its own, so the versioning
/// this suite turns on is never a fact about another suite's bucket.
const TRUSTSTORE_BUCKET: &str = "versioned-mtls-truststores";

/// The path the mapped stage answers under, and the base path the mapping answers.
const REQUESTED_PATH: &str = "/pets";
const BASE_PATH: &str = "(none)";

/// The Amazon S3 client this suite stages truststore versions through, built by the one shared
/// constructor so the writes land in the store the front door reads.
fn s3(gateway: &Gateway) -> aws_sdk_s3::Client {
    let callback = smithy_server_runtime::EmbeddedEmulator::from_router(gateway.router.clone());
    service_common::s3_client::s3_client(&callback, REGION)
}

/// Stage `bundle` as the next version of the truststore object, answering the `VersionId` the
/// store minted for it — the value a record then names as its `truststoreVersion`.
async fn stage_version(gateway: &Gateway, case: &str, bundle: &str) -> String {
    let client = s3(gateway);
    let put = client
        .put_object()
        .bucket(TRUSTSTORE_BUCKET)
        .key(TRUSTSTORE_KEY)
        .body(aws_sdk_s3::primitives::ByteStream::from(
            bundle.as_bytes().to_vec(),
        ))
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case}: staging a truststore version: {error:?}"));
    put.version_id()
        .unwrap_or_else(|| {
            panic!("case {case}: a versioned bucket must mint a VersionId for every write")
        })
        .to_string()
}

/// Turn versioning ON for the bucket the truststore versions are staged in, which is what
/// `truststoreVersion` documents as its precondition ("to specify a version, you must have
/// versioning enabled for the S3 bucket").
async fn versioned_bucket(gateway: &Gateway) {
    let client = s3(gateway);
    client
        .create_bucket()
        .bucket(TRUSTSTORE_BUCKET)
        .send()
        .await
        .unwrap_or_else(|error| panic!("creating {TRUSTSTORE_BUCKET} must succeed: {error:?}"));
    client
        .put_bucket_versioning()
        .bucket(TRUSTSTORE_BUCKET)
        .versioning_configuration(
            aws_sdk_s3::types::VersioningConfiguration::builder()
                .status(aws_sdk_s3::types::BucketVersioningStatus::Enabled)
                .build(),
        )
        .send()
        .await
        .unwrap_or_else(|error| panic!("turning versioning on must succeed: {error:?}"));
}

/// Create a REGIONAL custom domain name enforcing the truststore at `version` (or the object's
/// current version for `None`), map the stage of `api` under it, and answer the address the
/// record published.
async fn fronted_by(
    gateway: &Gateway,
    case: &str,
    domain_name: &str,
    api: &(String, String),
    version: Option<&str>,
) -> String {
    // The certificate the record PRESENTS, brought in through Certificate Manager's own API:
    // what this suite is about is the client certificate, so the serving one is a leaf for the
    // record's own name.
    let certificate_arn = import_certificate(gateway, case, &leaf(domain_name)).await;
    let mut authentication = json!({
        "truststoreUri": format!("s3://{TRUSTSTORE_BUCKET}/{TRUSTSTORE_KEY}"),
    });
    if let Some(version) = version {
        authentication["truststoreVersion"] = json!(version);
    }
    let created = created_domain(
        gateway,
        domain_name,
        json!({
            "endpointConfiguration": { "types": ["REGIONAL"] },
            "regionalCertificateArn": certificate_arn,
            "securityPolicy": "TLS_1_2",
            "mutualTlsAuthentication": authentication,
        }),
    )
    .await;
    let published = string_member(&created, "regionalDomainName", case);
    assert_publishes_its_own_address(case, gateway, domain_name, &published);
    let (api_id, stage) = api;
    let answer = create_mapping(
        gateway,
        domain_name,
        json!({ "basePath": BASE_PATH, "restApiId": api_id, "stage": stage }),
    )
    .await;
    assert_eq!(
        answer.status, 201,
        "case {case}: expected 201 from CreateBasePathMapping, got {} with {:?}",
        answer.status, answer.body
    );
    published
}

/// One row: which version of the truststore the record names, and the client certificates that
/// version does and does not trust.
struct Row {
    case: &'static str,
    domain_name: &'static str,
    /// Which staged version the record names: `Some(index)` into the staged versions, and
    /// `None` for a record that names no version at all.
    names: Option<usize>,
    /// The index of the certificate authority the named version holds — the one whose client
    /// certificate is served — and so the other one, whose client certificate is refused.
    trusts: usize,
}

/// RULE: a mutual-TLS record trusts the certificate authorities of the truststore VERSION it
/// names — the first version, a later one, or the object's current version for a record naming
/// none — and no others.
#[tokio::test]
async fn a_record_trusts_the_certificate_authorities_of_the_truststore_version_it_names() {
    let gateway = gateway_with_acm_and_s3();
    let api = deployed_api(&gateway, "versioned-truststore").await;

    // Two independent certificate authorities, one per staged version of the truststore, and
    // one client certificate signed by each: which version a record names is then visible in
    // which client it serves.
    let authorities: [Authority; 2] = [authority("first-ca.example.com"), authority("second-ca.example.com")];
    let clients: Vec<Identity> = authorities
        .iter()
        .enumerate()
        .map(|(index, ca)| client_identity(ca, &format!("client-{index}.example.com")))
        .collect();

    versioned_bucket(&gateway).await;
    let mut versions: Vec<String> = Vec::new();
    for (index, ca) in authorities.iter().enumerate() {
        let case = match index {
            0 => "the first version",
            _ => "a later version",
        };
        versions.push(stage_version(&gateway, case, &ca.certificate.pem()).await);
    }
    assert_ne!(
        versions[0], versions[1],
        "expected one VersionId per staged truststore version, got {versions:?}"
    );

    let rows: &[Row] = &[
        Row {
            case: "a record pinned to the first version",
            domain_name: "pinned-first.truststore.example.com",
            names: Some(0),
            trusts: 0,
        },
        Row {
            case: "a record pinned to the later version",
            domain_name: "pinned-later.truststore.example.com",
            names: Some(1),
            trusts: 1,
        },
        Row {
            case: "a record that names no version, which reads the current one",
            domain_name: "unpinned.truststore.example.com",
            names: None,
            trusts: 1,
        },
    ];

    for row in rows {
        let case = row.case;
        let version = row.names.map(|index| versions[index].clone());
        let published =
            fronted_by(&gateway, case, row.domain_name, &api, version.as_deref()).await;

        // The client the named version's CA signed is served the mapped stage's own answer.
        let trusted = &clients[row.trusts];
        let served = tls_exchange(
            case,
            &published,
            row.domain_name,
            Some(trusted),
            REQUESTED_PATH,
        )
        .await;
        let answered = served.answered(case);
        assert!(
            answered.starts_with("http/1.1 200"),
            "case {case}: expected the mapped stage to serve a client the named truststore \
             version trusts, got {answered:?}"
        );
        assert!(
            answered.contains(&STAGE_BODY.to_lowercase()),
            "case {case}: expected the stage's own body, got {answered:?}"
        );

        // And the client signed by the OTHER authority — the one that version does not hold —
        // completes the handshake and is refused `403` `Forbidden`.
        let untrusted = &clients[1 - row.trusts];
        let refused = tls_exchange(
            case,
            &published,
            row.domain_name,
            Some(untrusted),
            REQUESTED_PATH,
        )
        .await;
        assert_forbidden(&refused.answered(case), case);
    }
}
