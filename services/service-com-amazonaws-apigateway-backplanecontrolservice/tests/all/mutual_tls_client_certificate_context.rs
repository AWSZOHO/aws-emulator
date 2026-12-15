// SPDX-License-Identifier: CC0-1.0

//! What a call served through a MUTUAL-TLS custom domain name reports about the CLIENT
//! CERTIFICATE it arrived under: `$context.identity.clientCert`.
//!
//! The rule under test: **a call that arrived over a connection on which the client presented
//! a certificate the record's truststore trusts carries that certificate's own facts under the
//! `$context.identity.clientCert` member paths API Gateway publishes for mutual TLS —
//! `subjectDN`, `issuerDN`, `serialNumber`, `clientCertPem` and `validity.notBefore` /
//! `validity.notAfter`, each read out of the PRESENTED leaf — and a call that presented no
//! certificate carries none of them at all, so a reference to one renders as nothing.** The
//! members are facts of the HANDSHAKE, so no header a client writes can become one.
//!
//! Nothing here is staged in a store: every certificate is minted by `rcgen` (something other
//! than the code under test), the serving certificate is brought in through Certificate
//! Manager's own `ImportCertificate`, the truststore is staged through Amazon S3's own
//! `PutObject`, and the api, stage, domain name and mapping are created through this service's
//! own API. The client is a real `rustls` client that dials the address the record published,
//! and what it is answered with is the stage's own `MOCK` integration rendering the members —
//! so a value not read out of the presented certificate cannot pass.
//!
//! The rows span what the rule generalises over: how many attributes the presented subject
//! carries and in which order the certificate encodes them, how wide its serial number is (one
//! octet, past a 64-bit integer, and an octet whose high bit is set), which authority of the
//! truststore signed it, the validity window it bears, and the two ways a call carries no
//! certificate at all (a record enforcing no mutual TLS, and a client that WRITES the
//! statement this emulator's own front door makes about a handshake).

use serde_json::{json, Value};
use service_com_amazonaws_apigateway_backplanecontrolservice::service::invoke::client_certificate::PRESENTED_CLIENT_CERTIFICATE_HEADER;

use crate::base_path_mapping::create_mapping;
use crate::domain_name_collection::created_domain;
use crate::execute_api_data_plane::{deploy, json_template, mock_resource};
use crate::regional_custom_domain_front_door::{
    import_certificate, leaf, named_authority, signed_client_identity, stage_truststore,
    tls_exchange, tls_request, Authority, Identity, Sent, TRUSTSTORE_BUCKET, TRUSTSTORE_KEY,
};
use crate::rest_api_lifecycle::{gateway_with_acm_and_s3, string_member, Gateway};

/// The custom domain name whose record ENFORCES mutual TLS, and the one that enforces none.
const MUTUAL_TLS_DOMAIN: &str = "mtls-context.example.com";
const OPEN_DOMAIN: &str = "open-context.example.com";

/// The resource the method under test answers, and the stage it is deployed to.
const RESOURCE: &str = "who";
const PATH: &str = "/who";
const STAGE: &str = "live";

/// The response template the stage's `MOCK` method renders: every `$context.identity.clientCert`
/// member API Gateway publishes for a mutual-TLS call except the certificate itself, which is
/// read back by the row that asserts the PEM.
const CONTEXT_TEMPLATE: &str = concat!(
    r#"{"subjectDN": "$context.identity.clientCert.subjectDN", "#,
    r#""issuerDN": "$context.identity.clientCert.issuerDN", "#,
    r#""serialNumber": "$context.identity.clientCert.serialNumber", "#,
    r#""notBefore": "$context.identity.clientCert.validity.notBefore", "#,
    r#""notAfter": "$context.identity.clientCert.validity.notAfter"}"#,
);

/// The response template of the second resource, which renders the presented certificate
/// itself — the one member whose value is the certificate's own bytes.
const PEM_TEMPLATE: &str = "$context.identity.clientCert.clientCertPem";
const PEM_RESOURCE: &str = "pem";
const PEM_PATH: &str = "/pem";

/// The value a client writes under the header the front door states its own observation in:
/// thirty-two characters of the alphabet this service draws an opaque handle from, which is
/// the SHAPE of a real token and names nothing.
const FORGED_TOKEN: &str = "abcdefghijklmnopqrstuvwxyz012345";

// ---------------------------------------------------------------------------
// The api, the record and the clients
// ---------------------------------------------------------------------------

/// The api with one deployed stage whose two resources render the members under test,
/// answering its api id.
///
/// Its default `execute-api` endpoint is DISABLED — "to require that clients use a custom
/// domain name to invoke your API, disable the default endpoint" — so the only way into the
/// stage is the custom domain name's own front door, which is the endpoint that observes a
/// client's certificate at all.
async fn deployed_api(gateway: &Gateway) -> String {
    let answer = gateway
        .call(
            "POST",
            "/restapis",
            Some(json!({
                "name": "mtls-client-cert-context",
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
    mock_resource(
        gateway,
        &api,
        &root,
        PEM_RESOURCE,
        "GET",
        "200",
        json_template(PEM_TEMPLATE),
    )
    .await;
    deploy(gateway, &api, STAGE).await;
    api
}

/// A REGIONAL custom domain name for `domain_name`, enforcing `truststore` where there is one,
/// mapped to the deployed stage of `api` — answering the address it published.
async fn published_domain(
    gateway: &Gateway,
    case: &str,
    domain_name: &str,
    api: &str,
    truststore: Option<Value>,
) -> String {
    let serving = leaf(domain_name);
    let certificate_arn = import_certificate(gateway, case, &serving).await;
    let mut request = json!({
        "endpointConfiguration": { "types": ["REGIONAL"] },
        "regionalCertificateArn": certificate_arn,
        "securityPolicy": "TLS_1_2",
    });
    if let Some(authentication) = truststore {
        request["mutualTlsAuthentication"] = authentication;
    }
    let created = created_domain(gateway, domain_name, request).await;
    let published = string_member(&created, "regionalDomainName", case);
    let answer = create_mapping(
        gateway,
        domain_name,
        json!({ "restApiId": api, "stage": STAGE }),
    )
    .await;
    assert_eq!(
        answer.status, 201,
        "case {case}: expected 201 from CreateBasePathMapping, got {} with {:?}",
        answer.status, answer.body
    );
    published
}

/// A client certificate signed by `authority` carrying `subject` as its distinguished name (in
/// the order the attributes are pushed, which is the order the certificate encodes them),
/// `serial` as its serial number and the two days as its validity window.
fn presented(
    signer: &Authority,
    subject: &[(rcgen::DnType, &str)],
    serial: &[u8],
    not_before: (i32, u8, u8),
    not_after: (i32, u8, u8),
) -> Identity {
    let mut params =
        rcgen::CertificateParams::new(Vec::<String>::new()).expect("certificate parameters");
    let mut name = rcgen::DistinguishedName::new();
    for (kind, value) in subject {
        name.push(kind.clone(), *value);
    }
    params.distinguished_name = name;
    params.is_ca = rcgen::IsCa::ExplicitNoCa;
    params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ClientAuth];
    params.serial_number = Some(rcgen::SerialNumber::from(serial.to_vec()));
    params.not_before = rcgen::date_time_ymd(not_before.0, not_before.1, not_before.2);
    params.not_after = rcgen::date_time_ymd(not_after.0, not_after.1, not_after.2);
    signed_client_identity(signer, params)
}

/// The BODY of an answer read off a published address — everything behind the header block.
///
/// The exchange reads an answer lowercased (a header is matched however the server cased its
/// name), so every expectation below is compared lowercased too.
fn body_of(answered: &str, case: &str) -> String {
    answered
        .split_once("\r\n\r\n")
        .unwrap_or_else(|| panic!("case {case}: expected a header block, got {answered:?}"))
        .1
        .trim()
        .to_string()
}

/// The body the template renders for a call carrying `members`, as the wire carries it.
fn rendered(
    subject_dn: &str,
    issuer_dn: &str,
    serial_number: &str,
    not_before: &str,
    not_after: &str,
) -> String {
    format!(
        "{{\"subjectDN\": \"{subject_dn}\", \"issuerDN\": \"{issuer_dn}\", \
         \"serialNumber\": \"{serial_number}\", \"notBefore\": \"{not_before}\", \
         \"notAfter\": \"{not_after}\"}}"
    )
    .to_lowercase()
}

// ---------------------------------------------------------------------------
// The cases
// ---------------------------------------------------------------------------

/// One row: the certificate a client presents, and the members the call then reports.
struct Row {
    case: &'static str,
    /// Which authority of the truststore signs it: `true` for the first, `false` for the
    /// second — both are trust anchors of the record's truststore.
    first_authority: bool,
    subject: Vec<(rcgen::DnType, &'static str)>,
    serial: Vec<u8>,
    not_before: (i32, u8, u8),
    not_after: (i32, u8, u8),
    subject_dn: &'static str,
    issuer_dn: &'static str,
    serial_number: &'static str,
    not_before_reported: &'static str,
    not_after_reported: &'static str,
}

/// RULE: every `$context.identity.clientCert` member of a mutual-TLS call is read out of the
/// certificate the handshake PRESENTED.
#[tokio::test]
async fn a_mutual_tls_call_reports_the_certificate_its_handshake_presented() {
    let gateway = gateway_with_acm_and_s3();
    let case = "the record under test";
    let first_ca = named_authority("trusted-ca.mtls-context.example.com");
    let second_ca = named_authority("another-ca.mtls-context.example.net");
    // ONE truststore holding both authorities, so which of them signed a client certificate is
    // a property of the certificate rather than of what is trusted.
    let bundle = format!(
        "{}{}",
        first_ca.certificate.pem(),
        second_ca.certificate.pem()
    );
    let truststore_version = stage_truststore(&gateway, &bundle).await;
    let api = deployed_api(&gateway).await;

    let mut authentication = json!({
        "truststoreUri": format!("s3://{TRUSTSTORE_BUCKET}/{TRUSTSTORE_KEY}"),
    });
    if let Some(version) = truststore_version.as_deref() {
        authentication["truststoreVersion"] = json!(version);
    }
    let published = published_domain(
        &gateway,
        case,
        MUTUAL_TLS_DOMAIN,
        &api,
        Some(authentication),
    )
    .await;

    let rows = [
        Row {
            case: "a single-attribute subject and a one-octet serial",
            first_authority: true,
            subject: vec![(rcgen::DnType::CommonName, "solo.mtls-context.example.com")],
            serial: vec![0x01],
            not_before: (2019, 5, 28),
            not_after: (2049, 8, 5),
            subject_dn: "CN=solo.mtls-context.example.com",
            issuer_dn: "CN=trusted-ca.mtls-context.example.com",
            serial_number: "1",
            not_before_reported: "May 28 00:00:00 2019 GMT",
            // The day of the month is space-padded, so a day under ten carries two spaces.
            not_after_reported: "Aug  5 00:00:00 2049 GMT",
        },
        Row {
            case: "an organization behind the common name, and a serial past a 64-bit integer",
            first_authority: true,
            subject: vec![
                (rcgen::DnType::CommonName, "ok.mtls-context.example.com"),
                (rcgen::DnType::OrganizationName, "Example Corp"),
            ],
            // 2^64, one octet past what a machine integer holds.
            serial: vec![0x01, 0, 0, 0, 0, 0, 0, 0, 0],
            not_before: (2024, 1, 2),
            not_after: (2099, 12, 31),
            // The attributes are rendered in the REVERSE of the order the certificate encodes
            // them, so the organization pushed last is written first.
            subject_dn: "O=Example Corp,CN=ok.mtls-context.example.com",
            issuer_dn: "CN=trusted-ca.mtls-context.example.com",
            serial_number: "18446744073709551616",
            not_before_reported: "Jan  2 00:00:00 2024 GMT",
            not_after_reported: "Dec 31 00:00:00 2099 GMT",
        },
        Row {
            case: "three attributes, the other authority of the truststore, and a high bit set",
            first_authority: false,
            subject: vec![
                (rcgen::DnType::CommonName, "deep.mtls-context.example.com"),
                (rcgen::DnType::OrganizationalUnitName, "Payments"),
                (rcgen::DnType::OrganizationName, "Example Corp"),
            ],
            serial: vec![0xff, 0xff],
            not_before: (2020, 2, 29),
            not_after: (2048, 10, 9),
            subject_dn: "O=Example Corp,OU=Payments,CN=deep.mtls-context.example.com",
            issuer_dn: "CN=another-ca.mtls-context.example.net",
            serial_number: "65535",
            not_before_reported: "Feb 29 00:00:00 2020 GMT",
            not_after_reported: "Oct  9 00:00:00 2048 GMT",
        },
    ];

    for row in rows {
        let case = row.case;
        let signer = match row.first_authority {
            true => &first_ca,
            false => &second_ca,
        };
        let identity = presented(
            signer,
            &row.subject,
            &row.serial,
            row.not_before,
            row.not_after,
        );
        let exchanged = tls_exchange(
            case,
            &published,
            MUTUAL_TLS_DOMAIN,
            Some(&identity),
            PATH,
        )
        .await;
        let answered = exchanged.answered(case);
        assert!(
            answered.starts_with("http/1.1 200"),
            "case {case}: expected the mapped stage to serve a trusted client certificate, \
             got {answered:?}"
        );
        let wanted = rendered(
            row.subject_dn,
            row.issuer_dn,
            row.serial_number,
            row.not_before_reported,
            row.not_after_reported,
        );
        assert_eq!(
            body_of(&answered, case),
            wanted,
            "case {case}: expected the call to report the presented certificate, got {answered:?}"
        );

        // And the certificate ITSELF, under the member that carries it: the PEM the call
        // reports is the very leaf this client presented.
        let presented_pem = tls_exchange(
            case,
            &published,
            MUTUAL_TLS_DOMAIN,
            Some(&identity),
            PEM_PATH,
        )
        .await
        .answered(case);
        assert_eq!(
            body_of(&presented_pem, case),
            identity.certificate_pem.trim().to_lowercase(),
            "case {case}: expected the presented certificate's own PEM, got {presented_pem:?}"
        );
    }
}

/// RULE: a call that presented NO certificate carries none of those members — neither on a
/// record enforcing no mutual TLS, nor for a client that writes the statement this emulator's
/// own front door makes about a handshake.
#[tokio::test]
async fn a_call_that_presented_no_certificate_reports_no_client_certificate() {
    let gateway = gateway_with_acm_and_s3();
    let case = "a record enforcing no mutual TLS";
    let api = deployed_api(&gateway).await;
    let published = published_domain(&gateway, case, OPEN_DOMAIN, &api, None).await;

    // What the template renders when every member it names is absent: the call has no value
    // for any of them, so each reference renders as nothing.
    let empty = rendered("", "", "", "", "");

    let answered = tls_exchange(case, &published, OPEN_DOMAIN, None, PATH)
        .await
        .answered(case);
    assert!(
        answered.starts_with("http/1.1 200"),
        "case {case}: expected the mapped stage to serve a client of a record that asks for no \
         certificate, got {answered:?}"
    );
    assert_eq!(
        body_of(&answered, case),
        empty,
        "case {case}: expected no client certificate to be reported, got {answered:?}"
    );

    // A client that WRITES the header the front door states a presented certificate in gets
    // the same answer: what the front door states is a token it holds the leaf under, and a
    // client can write no value that names a certificate.
    let case = "a client that states a token of its own";
    let answered = tls_request(
        case,
        &published,
        OPEN_DOMAIN,
        None,
        Sent {
            path: PATH,
            host: OPEN_DOMAIN,
            headers: &[(PRESENTED_CLIENT_CERTIFICATE_HEADER, FORGED_TOKEN)],
        },
    )
    .await
    .answered(case);
    assert!(
        answered.starts_with("http/1.1 200"),
        "case {case}: expected the mapped stage to answer, got {answered:?}"
    );
    assert_eq!(
        body_of(&answered, case),
        empty,
        "case {case}: expected a token a client wrote to report no certificate, got \
         {answered:?}"
    );
}
