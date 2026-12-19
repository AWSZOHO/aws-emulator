// SPDX-License-Identifier: CC0-1.0

//! What a mutual-TLS REGIONAL custom domain name admits once its record has been CHANGED: the
//! truststore `mutualTlsAuthentication.truststoreUri` names NOW, and the base path mapping the
//! record holds NOW.
//!
//! RULE under test: **every connection to the address a custom domain name published is judged
//! against the record AS IT STANDS AT THAT MOMENT** — the truststore is "an Amazon S3 URL that
//! specifies the truststore for mutual TLS authentication"
//! (`MutualTlsAuthentication$truststoreUri`) and "clients must present a trusted certificate to
//! access your API" (`DomainName$mutualTlsAuthentication`), so a client is admitted exactly
//! when its certificate chains to a certificate authority of the truststore the record names
//! when the connection is made, and is served exactly when a base path mapping of the record
//! answers the path it asked for. An update that moves the record onto another truststore, and
//! a mapping created after the record was published, both take effect on the next connection,
//! at the SAME published address: the record keeps its socket, because no endpoint of it moved.
//!
//! This is the sequence a client follows to stage a truststore it is not yet sure of and then
//! replace it: create the domain name on one bundle, read the `truststoreWarnings` processing
//! it produced, patch `/mutualTlsAuthentication/truststoreUri` onto the bundle it means to
//! keep, and only then map the stage. The front-door suites beside this one
//! (`regional_custom_domain_front_door`, `mutual_tls_client_certificate_context`,
//! `versioned_mutual_tls_truststore`) dial a record whose truststore and mapping were in place
//! before the address was ever dialled; what is pinned here is that a CHANGED record decides
//! the verdict.
//!
//! The beats span what the rule generalises over: which bundle is in force (the one the create
//! named, then the one the patch named), which authority signed the presented certificate (one
//! the bundle in force holds and one only the replaced bundle held), whether a certificate is
//! presented at all, and whether a mapping answers the path yet.
//!
//! Nothing is staged in a store: both certificate authorities and every leaf are minted by
//! `rcgen` (something other than the code under test), each truststore bundle is staged through
//! Amazon S3's own `PutObject`, the serving certificate is brought in through Certificate
//! Manager's own `ImportCertificate`, and the api, stage, domain name, patch and mapping all go
//! through this service's own API. The client is a real `rustls` client dialling the address the
//! record published.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::base_path_mapping::create_mapping;
use crate::domain_name_collection::created_domain;
use crate::execute_api_data_plane::{deploy, json_template, mock_resource};
use crate::mutual_tls_truststore_warnings::{ca_pem, expired};
use crate::patch_updates::{patch_ok, replace};
use crate::regional_custom_domain_front_door::{
    assert_forbidden, assert_publishes_its_own_address, import_certificate, leaf, named_authority,
    signed_client_identity, tls_exchange, Authority, Identity,
};
use crate::rest_api_lifecycle::{gateway_with_acm_and_s3, string_member, Gateway};

/// The Region every call of this suite is signed for, and so the Region the truststore objects
/// are read in — `MutualTlsAuthentication` carries none of its own.
const REGION: &str = "us-east-1";

/// The custom domain name under test, and the api it fronts.
const DOMAIN: &str = "patched-mtls.example.com";

/// The bucket both bundles are staged in, and the two keys: the bundle the create names and
/// the one the patch moves the record onto.
const BUCKET: &str = "patched-mtls-truststores";
const FIRST_KEY: &str = "mixed.pem";
const SECOND_KEY: &str = "good.pem";

/// The resource the method answers, the path a client asks for, and the stage it is deployed
/// to.
const RESOURCE: &str = "who";
const PATH: &str = "/who";
const STAGE: &str = "live";

/// The `domainNameStatus` a custom domain name is usable in.
const AVAILABLE: &str = "AVAILABLE";

/// How long a wait for that status may take, and how often it looks again. The budget is far
/// above the span this service owes the transition, so an expired one is a real defect rather
/// than a loaded host; the interval is far below it.
const SETTLE_BUDGET: Duration = Duration::from_secs(60);
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// The response template the stage's `MOCK` method renders: the three
/// `$context.identity.clientCert` members a mutual-TLS call reports about the certificate its
/// handshake presented.
const CONTEXT_TEMPLATE: &str = concat!(
    r#"{"subjectDN": "$context.identity.clientCert.subjectDN", "#,
    r#""issuerDN": "$context.identity.clientCert.issuerDN", "#,
    r#""serialNumber": "$context.identity.clientCert.serialNumber"}"#,
);

/// The authorities of this suite, and the clients they sign.
const TRUSTED_CA: &str = "trusted-ca.patched-mtls.example.com";
const STALE_CA: &str = "stale-ca.patched-mtls.example.com";
const OUTSIDE_CA: &str = "outside-ca.patched-mtls.example.net";
const CLIENT_NAME: &str = "ok.patched-mtls.example.com";
const CLIENT_ORGANIZATION: &str = "Example Corp";

/// The serial numbers the two client certificates carry, and the decimal each renders as.
const TRUSTED_SERIAL: &[u8] = &[0x2a];
const TRUSTED_SERIAL_DECIMAL: &str = "42";
const OUTSIDE_SERIAL: &[u8] = &[0x07];

// ---------------------------------------------------------------------------
// The truststore bundles, staged through Amazon S3's own API
// ---------------------------------------------------------------------------

/// The Amazon S3 client this suite stages a bundle through, built by the one shared
/// constructor so the writes land in the store the front door reads.
fn s3(gateway: &Gateway) -> aws_sdk_s3::Client {
    let callback = smithy_server_runtime::EmbeddedEmulator::from_router(gateway.router.clone());
    service_common::s3_client::s3_client(&callback, REGION)
}

/// Create the bucket both bundles live in.
async fn given_bucket(gateway: &Gateway) {
    s3(gateway)
        .create_bucket()
        .bucket(BUCKET)
        .send()
        .await
        .unwrap_or_else(|error| panic!("creating {BUCKET} must succeed: {error:?}"));
}

/// Stage `bundle` at `key` through Amazon S3's own `PutObject`.
async fn stage_bundle(gateway: &Gateway, key: &str, bundle: &str) {
    s3(gateway)
        .put_object()
        .bucket(BUCKET)
        .key(key)
        .body(aws_sdk_s3::primitives::ByteStream::from(
            bundle.as_bytes().to_vec(),
        ))
        .send()
        .await
        .unwrap_or_else(|error| panic!("staging {key} must succeed: {error:?}"));
}

/// The `s3://bucket/key` URL a record names a bundle by.
fn truststore_uri(key: &str) -> String {
    format!("s3://{BUCKET}/{key}")
}

/// A client certificate signed by `signer`, carrying `CLIENT_NAME` as its common name,
/// `CLIENT_ORGANIZATION` behind it and `serial` as its serial number.
fn presented(signer: &Authority, serial: &[u8]) -> Identity {
    let mut params =
        rcgen::CertificateParams::new(Vec::<String>::new()).expect("certificate parameters");
    let mut subject = rcgen::DistinguishedName::new();
    subject.push(rcgen::DnType::CommonName, CLIENT_NAME);
    subject.push(rcgen::DnType::OrganizationName, CLIENT_ORGANIZATION);
    params.distinguished_name = subject;
    params.is_ca = rcgen::IsCa::ExplicitNoCa;
    params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ClientAuth];
    params.serial_number = Some(rcgen::SerialNumber::from(serial.to_vec()));
    signed_client_identity(signer, params)
}

// ---------------------------------------------------------------------------
// The api, the record and its reads
// ---------------------------------------------------------------------------

/// The api with one deployed stage whose `/who` resource renders the three members under
/// test, answering its api id.
///
/// Its default `execute-api` endpoint is DISABLED — "to require that clients use a custom
/// domain name to invoke your API, disable the default endpoint" — so the only way into the
/// stage is the custom domain name's own front door.
async fn deployed_api(gateway: &Gateway) -> String {
    let answer = gateway
        .call(
            "POST",
            "/restapis",
            Some(json!({
                "name": "patched-mtls-truststore",
                "endpointConfiguration": { "types": ["REGIONAL"] },
                "disableExecuteApiEndpoint": true,
            })),
        )
        .await;
    assert_eq!(
        answer.status, 201,
        "case CreateRestApi: expected 201, got {} with {:?}",
        answer.status, answer.body
    );
    let api = string_member(&answer.body, "id", "CreateRestApi");
    let root = string_member(&answer.body, "rootResourceId", "CreateRestApi");
    mock_resource(
        gateway,
        &api,
        &root,
        RESOURCE,
        "GET",
        "200",
        json_template(CONTEXT_TEMPLATE),
    )
    .await;
    deploy(gateway, &api, STAGE).await;
    api
}

/// `GetDomainName` for the record under test once it reports `AVAILABLE`, which is the status
/// a client waits for before it dials.
async fn settled(gateway: &Gateway, case: &str) -> Value {
    let started = Instant::now();
    loop {
        let answer = gateway
            .call("GET", &format!("/domainnames/{DOMAIN}"), None)
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case}: expected 200 from GetDomainName, got {} with {:?}",
            answer.status, answer.body
        );
        if answer.body["domainNameStatus"].as_str() == Some(AVAILABLE) {
            return answer.body;
        }
        assert!(
            started.elapsed() < SETTLE_BUDGET,
            "case {case}: expected the record to reach {AVAILABLE}, got {:?} after {:?}",
            answer.body["domainNameStatus"],
            started.elapsed()
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The `truststoreWarnings` a record reports, or `None` where the structure carries no such
/// member — which is how a truststore the service took whole answers the question.
fn warnings_of(record: &Value) -> Option<Vec<String>> {
    record
        .pointer("/mutualTlsAuthentication/truststoreWarnings")?
        .as_array()
        .map(|warnings| {
            warnings
                .iter()
                .filter_map(|warning| warning.as_str().map(str::to_string))
                .collect()
        })
}

/// The BODY of an answer read off the published address — everything behind the header block.
fn body_of(answered: &str, case: &str) -> String {
    answered
        .split_once("\r\n\r\n")
        .unwrap_or_else(|| panic!("case {case}: expected a header block, got {answered:?}"))
        .1
        .trim()
        .to_string()
}

/// The body the stage's template renders for a call that presented a certificate carrying
/// these members, as the wire carries it (lowercased, as an answer is read).
fn rendered(serial_number: &str, issuer: &str) -> String {
    format!(
        "{{\"subjectDN\": \"O={CLIENT_ORGANIZATION},CN={CLIENT_NAME}\", \
         \"issuerDN\": \"CN={issuer}\", \"serialNumber\": \"{serial_number}\"}}"
    )
    .to_lowercase()
}

// ---------------------------------------------------------------------------
// The case
// ---------------------------------------------------------------------------

/// RULE: a connection is judged against the truststore the record names NOW and the base path
/// mappings it holds NOW — so the patch that replaced the truststore, and the mapping created
/// after the address was published, both decide the verdicts at that same address.
#[tokio::test]
async fn the_record_as_it_stands_now_decides_what_the_published_address_admits() {
    let gateway = gateway_with_acm_and_s3();
    let case = "a record moved onto another truststore";

    // The authorities, and the two bundles they make: the bundle the create names holds an
    // authority outside the one under test and one whose window has closed, and the bundle the
    // patch names holds the trusted authority alone.
    let trusted_ca = named_authority(TRUSTED_CA);
    let outside_ca = named_authority(OUTSIDE_CA);
    given_bucket(&gateway).await;
    stage_bundle(
        &gateway,
        FIRST_KEY,
        &format!(
            "{}{}",
            outside_ca.certificate.pem(),
            // The authority whose window has CLOSED, minted through the sibling suite's own
            // spelling of one (`crate::mutual_tls_truststore_warnings`): nothing is signed by
            // it, it is there for the report processing this bundle owes.
            ca_pem(&expired(STALE_CA))
        ),
    )
    .await;
    stage_bundle(&gateway, SECOND_KEY, &trusted_ca.certificate.pem()).await;

    let trusted_client = presented(&trusted_ca, TRUSTED_SERIAL);
    let outside_client = presented(&outside_ca, OUTSIDE_SERIAL);
    let api = deployed_api(&gateway).await;

    // 1. The record, on the bundle the create names: AVAILABLE, publishing its own address,
    //    and reporting the one warning processing that bundle produced.
    let created = created_domain(
        &gateway,
        DOMAIN,
        json!({
            "endpointConfiguration": { "types": ["REGIONAL"] },
            "regionalCertificateArn": import_certificate(&gateway, case, &leaf(DOMAIN)).await,
            "securityPolicy": "TLS_1_2",
            "mutualTlsAuthentication": { "truststoreUri": truststore_uri(FIRST_KEY) },
        }),
    )
    .await;
    let published = string_member(&created, "regionalDomainName", case);
    assert_publishes_its_own_address(case, &gateway, DOMAIN, &published);
    let record = settled(&gateway, case).await;
    assert_eq!(
        warnings_of(&record),
        Some(vec![format!("CN={STALE_CA}->Certificate has expired")]),
        "case {case}: expected the create's own truststore report, got {record}"
    );

    // 2. No base path mapping answers the path yet, so even the client the bundle in force
    //    trusts reaches no api of the account.
    let unmapped = tls_exchange(case, &published, DOMAIN, Some(&outside_client), PATH).await;
    assert_forbidden(&unmapped.answered(case), "a trusted client with no mapping");

    // 3. The patch onto the other bundle: the warnings processing it found replace the ones
    //    before it, and the record keeps the address it published — no endpoint moved.
    let patched = patch_ok(
        &gateway,
        case,
        &format!("/domainnames/{DOMAIN}"),
        vec![replace(
            "/mutualTlsAuthentication/truststoreUri",
            &truststore_uri(SECOND_KEY),
        )],
    )
    .await;
    assert_eq!(
        patched
            .pointer("/mutualTlsAuthentication/truststoreUri")
            .and_then(Value::as_str),
        Some(truststore_uri(SECOND_KEY).as_str()),
        "case {case}: expected the patched truststore to be reported, got {patched}"
    );
    let record = settled(&gateway, case).await;
    assert_eq!(
        warnings_of(&record),
        None,
        "case {case}: expected no truststoreWarnings for a truststore taken whole, got {record}"
    );
    assert_eq!(
        record["regionalDomainName"].as_str(),
        Some(published.as_str()),
        "case {case}: expected the record to keep the address it published, got {record}"
    );

    // 4. The mapping, created after the address was published.
    let answer = create_mapping(
        &gateway,
        DOMAIN,
        json!({ "restApiId": api, "stage": STAGE }),
    )
    .await;
    assert_eq!(
        answer.status, 201,
        "case {case}: expected 201 from CreateBasePathMapping, got {} with {:?}",
        answer.status, answer.body
    );

    // 5. The client the truststore IN FORCE trusts is served the mapped stage, and the call
    //    reports the certificate its handshake presented.
    let served = "a client the patched truststore's authority signed";
    let answered = tls_exchange(served, &published, DOMAIN, Some(&trusted_client), PATH)
        .await
        .answered(served);
    assert!(
        answered.starts_with("http/1.1 200"),
        "case {served}: expected the mapped stage to serve a trusted client certificate, got \
         {answered:?}"
    );
    assert_eq!(
        body_of(&answered, served),
        rendered(TRUSTED_SERIAL_DECIMAL, TRUSTED_CA),
        "case {served}: expected the call to report the presented certificate, got {answered:?}"
    );

    // 6. The client only the REPLACED bundle trusted completes its handshake and is refused the
    //    HTTP way: the truststore that admitted it is no longer the record's.
    let refused = "a client only the replaced truststore trusted";
    let answered = tls_exchange(refused, &published, DOMAIN, Some(&outside_client), PATH)
        .await
        .answered(refused);
    assert_forbidden(&answered, refused);

    // 7. A client presenting NO certificate is refused at the TLS layer, with no HTTP answer at
    //    all.
    let anonymous = "a client presenting no certificate";
    let exchanged = tls_exchange(anonymous, &published, DOMAIN, None, PATH).await;
    assert!(
        exchanged.answer.is_none(),
        "case {anonymous}: expected no HTTP answer at all, got {:?}",
        exchanged.answer
    );

    // 8. And the trusted client is served again afterwards: a refusal of another client changes
    //    nothing about this one.
    let answered = tls_exchange(served, &published, DOMAIN, Some(&trusted_client), PATH)
        .await
        .answered(served);
    assert_eq!(
        body_of(&answered, served),
        rendered(TRUSTED_SERIAL_DECIMAL, TRUSTED_CA),
        "case {served}: expected the trusted client to be served again, got {answered:?}"
    );
}
