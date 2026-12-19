// SPDX-License-Identifier: CC0-1.0

//! What API Gateway reports about the MUTUAL-TLS TRUSTSTORE of a custom domain name, end to
//! end: the object a caller stages in Amazon S3, the `truststoreUri` a create or an update
//! points at it, and the `mutualTlsAuthentication` a later `GetDomainName` reports.
//!
//! The rule under test: **`mutualTlsAuthentication.truststoreWarnings` is "a list of warnings
//! that API Gateway returns while processing your truststore. Invalid certificates produce
//! warnings", so configuring a truststore PROCESSES the object `truststoreUri` addresses — at
//! the `truststoreVersion` the record names — and the record carries one warning per
//! certificate authority of that bundle that is not valid, naming it by its own subject
//! distinguished name and why it is not valid (`<subject>->Certificate has expired` for one
//! whose validity period has passed). A truststore whose every authority is valid produces no
//! warning at all, which is a record reporting NO `truststoreWarnings` member, and an update
//! that points the record at another truststore replaces what the previous one reported.**
//! The call succeeds either way: a truststore with invalid certificates still enables mutual
//! TLS.
//!
//! Nothing here is staged in a store: every certificate authority is minted by `rcgen`
//! (something other than the code under test), each bundle is staged through Amazon S3's OWN
//! `PutObject`, the serving certificate is brought in through Certificate Manager's OWN
//! `ImportCertificate`, and every record is created, patched and read through this service's
//! own API — so a warning not computed from the staged bundle's own certificates cannot pass.

use serde_json::{json, Value};

use crate::domain_name_collection::created_domain;
use crate::patch_updates::{patch_ok, replace};
use crate::regional_custom_domain_front_door::{import_certificate, leaf};
use crate::rest_api_lifecycle::{gateway_with_acm_and_s3, Gateway};

/// The Region every call of this suite is signed for, and so the Region a truststore object is
/// staged in and read from.
const REGION: &str = "us-east-1";

/// The bucket every truststore of this suite is staged in.
const BUCKET: &str = "mtls-truststore-warnings";

/// A day the clock is certainly past, so a validity period ending on it has passed.
const LONG_PAST: (i32, u8, u8) = (2001, 1, 1);

/// A day the clock is certainly before: the far end of a period that is still open, and the
/// near end of one that has not begun.
const FAR_FUTURE: (i32, u8, u8) = (2100, 1, 1);

/// The near end of a period that has long been open.
const BEFORE_THE_PAST: (i32, u8, u8) = (2000, 1, 1);

/// The far end of a period that has not begun.
const BEYOND_THE_FUTURE: (i32, u8, u8) = (2101, 1, 1);

/// The fixed text API Gateway reports for a certificate whose validity period has passed.
const HAS_EXPIRED: &str = "Certificate has expired";

/// The fixed text reported for a certificate whose validity period has not begun.
const IS_NOT_YET_VALID: &str = "Certificate is not yet valid";

/// One certificate authority of a staged bundle: the common name it carries and the validity
/// period it was issued for.
/// `pub(crate)` with [`expired`] and [`ca_pem`] below, so the sibling suite that stages a
/// truststore holding an authority whose window has closed
/// (`patched_mutual_tls_truststore_front_door`) mints it through these very spellings rather
/// than a second copy of them.
pub(crate) struct Ca {
    common_name: &'static str,
    not_before: (i32, u8, u8),
    not_after: (i32, u8, u8),
}

/// An authority whose validity period is open across both bounds above.
fn valid(common_name: &'static str) -> Ca {
    Ca {
        common_name,
        not_before: BEFORE_THE_PAST,
        not_after: FAR_FUTURE,
    }
}

/// An authority whose validity period has already passed.
pub(crate) fn expired(common_name: &'static str) -> Ca {
    Ca {
        common_name,
        not_before: BEFORE_THE_PAST,
        not_after: LONG_PAST,
    }
}

/// An authority whose validity period has not begun yet.
fn not_yet_valid(common_name: &'static str) -> Ca {
    Ca {
        common_name,
        not_before: FAR_FUTURE,
        not_after: BEYOND_THE_FUTURE,
    }
}

/// A real CA certificate for `ca`, PEM-encoded as a truststore bundle holds it.
pub(crate) fn ca_pem(ca: &Ca) -> String {
    let key = rcgen::KeyPair::generate().expect("a key pair");
    let mut params =
        rcgen::CertificateParams::new(Vec::<String>::new()).expect("certificate parameters");
    let mut subject = rcgen::DistinguishedName::new();
    subject.push(rcgen::DnType::CommonName, ca.common_name);
    params.distinguished_name = subject;
    params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    params.key_usages = vec![
        rcgen::KeyUsagePurpose::KeyCertSign,
        rcgen::KeyUsagePurpose::CrlSign,
    ];
    params.not_before = rcgen::date_time_ymd(ca.not_before.0, ca.not_before.1, ca.not_before.2);
    params.not_after = rcgen::date_time_ymd(ca.not_after.0, ca.not_after.1, ca.not_after.2);
    params
        .self_signed(&key)
        .expect("a self-signed authority")
        .pem()
}

/// The PEM bundle `authorities` make, concatenated the way a caller stages one truststore
/// object holding several certificate authorities.
fn bundle(authorities: &[Ca]) -> String {
    authorities.iter().map(ca_pem).collect()
}

/// The Amazon S3 client this suite stages a truststore through, built by the one shared
/// constructor so the write lands in the store the control plane reads.
fn s3(gateway: &Gateway) -> aws_sdk_s3::Client {
    let callback = smithy_server_runtime::EmbeddedEmulator::from_router(gateway.router.clone());
    service_common::s3_client::s3_client(&callback, REGION)
}

/// Create [`BUCKET`] through Amazon S3's own API, so every object of this suite is staged in a
/// bucket the account really holds.
async fn create_bucket(gateway: &Gateway) {
    s3(gateway)
        .create_bucket()
        .bucket(BUCKET)
        .send()
        .await
        .unwrap_or_else(|error| panic!("creating {BUCKET} must succeed: {error:?}"));
}

/// Stage `body` at `key` through Amazon S3's own `PutObject`, answering the `s3://` URL that
/// addresses it — the `truststoreUri` a record then names.
async fn stage(gateway: &Gateway, key: &str, body: &str) -> String {
    s3(gateway)
        .put_object()
        .bucket(BUCKET)
        .key(key)
        .body(aws_sdk_s3::primitives::ByteStream::from(
            body.as_bytes().to_vec(),
        ))
        .send()
        .await
        .unwrap_or_else(|error| panic!("staging {key} must succeed: {error:?}"));
    format!("s3://{BUCKET}/{key}")
}

/// `GetDomainName` for `domain_name`, asserting the modelled 200.
async fn get_domain_name(gateway: &Gateway, case: &str, domain_name: &str) -> Value {
    let answer = gateway
        .call("GET", &format!("/domainnames/{domain_name}"), None)
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected 200 from GetDomainName, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body
}

/// The `mutualTlsAuthentication` a record reports once it is `AVAILABLE`.
///
/// The status is a transition the CLOCK owes, so the read looks again until the record has
/// settled rather than waiting a fixed time; a regional record is ready the moment it is
/// created, so the first look normally answers.
async fn settled_authentication(gateway: &Gateway, case: &str, domain_name: &str) -> Value {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        let read = get_domain_name(gateway, case, domain_name).await;
        if read["domainNameStatus"].as_str() == Some("AVAILABLE") {
            return read["mutualTlsAuthentication"].clone();
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case}: expected the record to reach AVAILABLE, got {:?}",
            read["domainNameStatus"]
        );
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

/// A created REGIONAL custom domain name fronted by a real imported certificate, whose mutual
/// TLS names the truststore at `truststore`.
async fn mtls_domain(gateway: &Gateway, case: &str, domain_name: &str, truststore: Value) -> Value {
    let certificate_arn = import_certificate(gateway, case, &leaf(domain_name)).await;
    created_domain(
        gateway,
        domain_name,
        json!({
            "endpointConfiguration": { "types": ["REGIONAL"] },
            "regionalCertificateArn": certificate_arn,
            "securityPolicy": "TLS_1_2",
            "mutualTlsAuthentication": truststore,
        }),
    )
    .await
}

/// RULE: a created custom domain name reports one `truststoreWarnings` entry per certificate
/// authority of its truststore that is not valid — `<that authority's subject>-><why>` — and
/// no such member at all when every authority in the bundle is valid.
#[tokio::test]
async fn a_configured_truststore_is_processed_and_its_invalid_authorities_are_named() {
    let gateway = gateway_with_acm_and_s3();
    create_bucket(&gateway).await;

    // The rows span what the rule generalises over: how many authorities the bundle holds,
    // which of them is invalid, which way its validity period excludes the clock, and where in
    // the bundle it sits.
    let cases: Vec<(&str, &str, String, Option<Vec<String>>)> = vec![
        (
            "a bundle of valid authorities",
            "clean.pem",
            bundle(&[valid("fresh-ca"), valid("other-fresh-ca")]),
            None,
        ),
        (
            "a bundle holding one expired authority",
            "expired.pem",
            bundle(&[expired("stale-ca")]),
            Some(vec![format!("CN=stale-ca->{HAS_EXPIRED}")]),
        ),
        (
            "a bundle mixing a valid and an expired authority",
            "mixed.pem",
            bundle(&[valid("fresh-ca"), expired("stale-ca")]),
            Some(vec![format!("CN=stale-ca->{HAS_EXPIRED}")]),
        ),
        (
            "a bundle whose first authority is the expired one",
            "expired-first.pem",
            bundle(&[expired("stale-ca"), valid("fresh-ca")]),
            Some(vec![format!("CN=stale-ca->{HAS_EXPIRED}")]),
        ),
        (
            "a bundle holding two invalid authorities",
            "two-invalid.pem",
            bundle(&[
                valid("fresh-ca"),
                expired("stale-ca"),
                not_yet_valid("early-ca"),
            ]),
            Some(vec![
                format!("CN=stale-ca->{HAS_EXPIRED}"),
                format!("CN=early-ca->{IS_NOT_YET_VALID}"),
            ]),
        ),
        (
            "a truststore the object store holds nothing at",
            "never-staged.pem",
            String::new(),
            None,
        ),
    ];

    for (index, (case, key, body, expected)) in cases.iter().enumerate() {
        // The object that is never staged is the one row whose body is empty: its URI
        // addresses a key this suite puts nothing under, so nothing is known about the
        // certificates in it and nothing is reported.
        let uri = if body.is_empty() {
            format!("s3://{BUCKET}/{key}")
        } else {
            stage(&gateway, key, body).await
        };
        let domain_name = format!("mtls-{index}.warnings.example.com");
        let created = mtls_domain(
            &gateway,
            case,
            &domain_name,
            json!({ "truststoreUri": uri.clone() }),
        )
        .await;

        let mut wanted = json!({ "truststoreUri": uri });
        if let Some(warnings) = expected {
            wanted["truststoreWarnings"] = json!(warnings);
        }
        assert_eq!(
            created["mutualTlsAuthentication"], wanted,
            "case {case}: expected CreateDomainName to report {wanted:?}, got {:?}",
            created["mutualTlsAuthentication"]
        );
        let read_back = settled_authentication(&gateway, case, &domain_name).await;
        assert_eq!(
            read_back, wanted,
            "case {case}: expected GetDomainName to report {wanted:?}, got {read_back:?}"
        );
    }
}

/// RULE: an update that points the record at another truststore processes THAT truststore —
/// so a record warned about an expired authority reports no warning once its truststore holds
/// only valid ones, and a record with a clean truststore starts reporting them once it is
/// pointed at a bundle that has an invalid one.
#[tokio::test]
async fn replacing_the_truststore_replaces_what_the_record_reports_about_it() {
    let gateway = gateway_with_acm_and_s3();
    create_bucket(&gateway).await;
    let invalid = stage(
        &gateway,
        "rotation-invalid.pem",
        &bundle(&[valid("fresh-ca"), expired("stale-ca")]),
    )
    .await;
    let clean = stage(
        &gateway,
        "rotation-clean.pem",
        &bundle(&[valid("fresh-ca"), valid("other-fresh-ca")]),
    )
    .await;

    let domain_name = "rotated.warnings.example.com";
    let case = "a record created with an expired authority in its truststore";
    let created = mtls_domain(
        &gateway,
        case,
        domain_name,
        json!({ "truststoreUri": invalid.clone() }),
    )
    .await;
    assert_eq!(
        created["mutualTlsAuthentication"],
        json!({
            "truststoreUri": invalid.clone(),
            "truststoreWarnings": [format!("CN=stale-ca->{HAS_EXPIRED}")],
        }),
        "case {case}: expected the expired authority to be named, got {:?}",
        created["mutualTlsAuthentication"]
    );

    let case = "the truststore replaced by one holding only valid authorities";
    let updated = patch_ok(
        &gateway,
        case,
        &format!("/domainnames/{domain_name}"),
        vec![replace("/mutualTlsAuthentication/truststoreUri", &clean)],
    )
    .await;
    assert_eq!(
        updated["mutualTlsAuthentication"],
        json!({ "truststoreUri": clean.clone() }),
        "case {case}: expected no warning for a clean truststore, got {:?}",
        updated["mutualTlsAuthentication"]
    );
    let read_back = settled_authentication(&gateway, case, domain_name).await;
    assert_eq!(
        read_back,
        json!({ "truststoreUri": clean.clone() }),
        "case {case}: expected GetDomainName to report the clean truststore, got {read_back:?}"
    );

    let case = "the truststore pointed back at the bundle with an expired authority";
    let rotated_back = patch_ok(
        &gateway,
        case,
        &format!("/domainnames/{domain_name}"),
        vec![replace("/mutualTlsAuthentication/truststoreUri", &invalid)],
    )
    .await;
    assert_eq!(
        rotated_back["mutualTlsAuthentication"],
        json!({
            "truststoreUri": invalid.clone(),
            "truststoreWarnings": [format!("CN=stale-ca->{HAS_EXPIRED}")],
        }),
        "case {case}: expected the expired authority to be named again, got {:?}",
        rotated_back["mutualTlsAuthentication"]
    );
    let read_back = settled_authentication(&gateway, case, domain_name).await;
    assert_eq!(
        read_back["truststoreWarnings"],
        json!([format!("CN=stale-ca->{HAS_EXPIRED}")]),
        "case {case}: expected GetDomainName to report the warning, got {read_back:?}"
    );
}

/// RULE: the truststore is processed when the record is CONFIGURED, so what a record reports
/// about its truststore is what processing found then: re-staging the object behind the same
/// `truststoreUri` changes no record until an update points one at it, and no read of the
/// record changes what a later read reports.
#[tokio::test]
async fn a_truststore_is_processed_when_it_is_configured_and_not_when_it_is_read() {
    let gateway = gateway_with_acm_and_s3();
    create_bucket(&gateway).await;
    let key = "restaged.pem";
    let uri = stage(&gateway, key, &bundle(&[expired("stale-ca")])).await;

    let domain_name = "restaged.warnings.example.com";
    let case = "a record configured with a truststore holding an expired authority";
    let created = mtls_domain(
        &gateway,
        case,
        domain_name,
        json!({ "truststoreUri": uri.clone() }),
    )
    .await;
    let warned = json!({
        "truststoreUri": uri.clone(),
        "truststoreWarnings": [format!("CN=stale-ca->{HAS_EXPIRED}")],
    });
    assert_eq!(
        created["mutualTlsAuthentication"], warned,
        "case {case}: expected the expired authority to be named, got {:?}",
        created["mutualTlsAuthentication"]
    );

    // The object behind the very same URI is replaced by a clean bundle, with no call against
    // the record: nothing configured the record's truststore, so nothing processed the new
    // bundle.
    stage(&gateway, key, &bundle(&[valid("fresh-ca")])).await;
    let case = "the object re-staged behind the same truststoreUri";
    for look in ["the first read", "a later read"] {
        let read_back = settled_authentication(&gateway, case, domain_name).await;
        assert_eq!(
            read_back, warned,
            "case {case} ({look}): expected the record to report what processing found when it \
             was configured, got {read_back:?}"
        );
    }

    // An update that configures the truststore — even back to the URI it already names —
    // processes the object as it stands now, which is the clean bundle.
    let case = "an update pointing the record at the re-staged object";
    let updated = patch_ok(
        &gateway,
        case,
        &format!("/domainnames/{domain_name}"),
        vec![replace("/mutualTlsAuthentication/truststoreUri", &uri)],
    )
    .await;
    assert_eq!(
        updated["mutualTlsAuthentication"],
        json!({ "truststoreUri": uri.clone() }),
        "case {case}: expected the re-staged clean bundle to produce no warning, got {:?}",
        updated["mutualTlsAuthentication"]
    );
}
