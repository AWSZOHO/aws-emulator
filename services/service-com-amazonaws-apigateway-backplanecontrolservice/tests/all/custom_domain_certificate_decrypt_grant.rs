// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the KMS grant that lets the TLS connection manager decrypt the
//! certificate a custom domain name PRESENTS.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — with Certificate Manager and AWS KMS
//! mounted beside this service on the same engine ([`gateway_with_acm_and_kms`]), so every
//! certificate a case names is brought in through Certificate Manager's OWN
//! `ImportCertificate` and every grant a case weighs is read back through KMS's OWN
//! `ListGrants` rather than out of a store by hand.
//!
//! THE RULE under test, one level above the recorded call:
//!
//! > A custom domain name served by an endpoint of this service completes TLS handshakes
//! > under the certificate its endpoint member names, and that certificate's private key is
//! > held encrypted under the account's Certificate Manager managed key — the key
//! > `alias/aws/acm` resolves to. So such a record holds exactly ONE grant on that key, for
//! > the TLS connection manager's regional service principal, permitting `Decrypt` and
//! > nothing else, constrained to an encryption context naming EXACTLY the certificate being
//! > decrypted and the domain name presenting it. A call that points the record at another
//! > certificate moves the grant to that certificate, a call that takes the record away
//! > retires it, and a record whose handshakes this service does not terminate holds none.
//!
//! The rows differ along what the rule generalises over: the endpoint type the record is
//! served by (`PRIVATE`, `REGIONAL`, `EDGE`), WHICH member names the certificate for that
//! endpoint, and the calls that move the permission (the create, the patch that rotates the
//! certificate, the patch that clears it, and the delete). Each record names its own
//! certificate, so a grant is read against the certificate it was taken for rather than
//! against the only one in the account.
//!
//! The last test drives the precondition that decides whether such a record exists at all: a
//! certificate Certificate Manager holds NO RECORD of is none of the calling account's, which
//! is refused before anything is minted, stored or granted on — while an answer that
//! establishes nothing (no Certificate Manager to ask at all) still refuses nothing.
//!
//! [`Gateway`], [`gateway_with_acm_and_kms`], [`assert_failure`], [`page_items`] and
//! [`string_member`] are this crate's one wire-test harness, and [`leaf`] /
//! [`import_certificate`] the front-door suite's one spelling of a real certificate brought
//! into Certificate Manager.

use serde_json::{json, Value};

use crate::regional_custom_domain_front_door::{import_certificate, leaf};
use crate::rest_api_lifecycle::{
    assert_failure, gateway_with_acm_and_kms, gateway_with_kms_only, page_items, string_member,
    Answer, Gateway,
};

/// The Region every call of this suite is signed for, which is the one the harness's
/// credential scope carries — so the domain name, the certificate and the key all answer at
/// one Region's endpoint.
const REGION: &str = "us-east-1";

/// The predefined alias of the Amazon Web Services managed key Certificate Manager keeps a
/// certificate's private key encrypted under: `alias/aws/<service-name>` is the form of such
/// an alias and `acm` is that service's own name.
const ACM_MANAGED_KEY_ALIAS: &str = "alias/aws/acm";

/// The service principal the grant is for, spelled out here rather than read from the crate:
/// it is what a client auditing the key filters the key's grants by, so this suite pins it
/// independently of the constant the handler carries.
fn tls_connection_manager() -> String {
    format!("tlsconnectionmanager.{REGION}.amazonaws.com")
}

/// The encryption-context key naming the CERTIFICATE whose material the grant permits
/// decrypting.
const CERTIFICATE_CONTEXT: &str = "aws:acm:arn";

/// The encryption-context key naming the DOMAIN NAME the grant was taken for.
const DOMAIN_NAME_CONTEXT: &str = "aws:apigateway:arn";

/// What such a grant permits, and all it permits.
const GRANT_OPERATIONS: &[&str] = &["Decrypt"];

/// The `TLS_1_2` security policy every case asks for, one of the values the model's
/// `SecurityPolicy` declares (`smithy_query(query="shape", shape="SecurityPolicy")`).
const SECURITY_POLICY: &str = "TLS_1_2";

const BAD_REQUEST: &str = "BadRequestException";

/// The sentence AWS answers a call naming a certificate the account does not own with.
///
/// Spelled out here rather than read from the crate, for the reason the principal above is:
/// it is the wording a client's error handling keys on. Fixed text with no variable part.
const CERTIFICATE_NOT_OWNED: &str =
    "The certificate provided must be owned by the account creating the domain.";

// ---------------------------------------------------------------------------
// The two services mounted beside this one
// ---------------------------------------------------------------------------

/// One call to the AWS KMS service mounted beside this one, answering the status and the JSON
/// body it answered with.
///
/// That service speaks `awsJson1_1`: a POST carrying the operation in `x-amz-target`. The
/// request goes through the SAME router the apigateway calls go through, so both services
/// read one engine.
///
/// `pub(crate)` for the sibling suite that observes the same service through it — the
/// `kms_service_integration` suite, whose methods front key actions — so the wire facts of that
/// api live in ONE place in this test target, as the sibling per-service callers do
/// (`dynamodb_service_integration::dynamodb`).
pub(crate) async fn kms_call(gateway: &Gateway, operation: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("kms.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("TrentService.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/kms/\
                 aws4_request, SignedHeaders=host;x-amz-target, Signature=0"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("the kms request is well formed");
    let response = gateway.send(request).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(&response.into_body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// The same call, asserting KMS served it.
async fn kms(gateway: &Gateway, operation: &str, body: Value, case: &str) -> Value {
    let (status, parsed) = kms_call(gateway, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to answer 200, got {status} with {parsed:?}"
    );
    parsed
}

/// One call to the Certificate Manager service mounted beside this one.
async fn acm(gateway: &Gateway, operation: &str, body: Value, case: &str) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("acm.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("CertificateManager.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/acm/\
                 aws4_request, SignedHeaders=host;x-amz-target, Signature=0"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("the certificate manager request is well formed");
    let response = gateway.send(request).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(&response.into_body()).unwrap_or(Value::Null);
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to answer 200, got {status} with {parsed:?}"
    );
    parsed
}

/// The key `alias/aws/acm` resolves to, read through KMS's own `DescribeKey` — which also
/// asserts the key behind the predefined alias is one Amazon Web Services manages rather than
/// one a caller created. Answers `(key id, key ARN)`.
async fn acm_managed_key(gateway: &Gateway, case: &str) -> (String, String) {
    let answered = kms(
        gateway,
        "DescribeKey",
        json!({ "KeyId": ACM_MANAGED_KEY_ALIAS }),
        case,
    )
    .await;
    let metadata = &answered["KeyMetadata"];
    assert_eq!(
        metadata["KeyManager"],
        json!("AWS"),
        "case {case:?}: expected {ACM_MANAGED_KEY_ALIAS:?} to name an Amazon Web Services \
         managed key, got {metadata:?}"
    );
    (
        string_member(metadata, "KeyId", case),
        string_member(metadata, "Arn", case),
    )
}

/// Every grant KMS holds for the key `key`, read through its own `ListGrants` and paged to the
/// end the way a client reads them.
async fn grants_on(gateway: &Gateway, key: &str, case: &str) -> Vec<Value> {
    let mut listed: Vec<Value> = Vec::new();
    let mut marker: Option<String> = None;
    loop {
        let mut body = json!({ "KeyId": key });
        if let Some(marker) = marker.as_deref() {
            body["Marker"] = json!(marker);
        }
        let answered = kms(gateway, "ListGrants", body, case).await;
        listed.extend(
            answered["Grants"]
                .as_array()
                .cloned()
                .unwrap_or_default(),
        );
        marker = match answered["Truncated"].as_bool() {
            Some(true) => answered["NextMarker"].as_str().map(str::to_string),
            _ => None,
        };
        if marker.is_none() {
            return listed;
        }
    }
}

/// The grants among `listed` the TLS connection manager holds for the domain name
/// `domain_name_arn` — which is what a client looking for one record's dependency on the key
/// filters by.
fn for_domain_name(listed: &[Value], domain_name_arn: &str) -> Vec<Value> {
    listed
        .iter()
        .filter(|grant| {
            grant["GranteePrincipal"] == json!(tls_connection_manager())
                && grant["Constraints"]["EncryptionContextEquals"][DOMAIN_NAME_CONTEXT]
                    == json!(domain_name_arn)
        })
        .cloned()
        .collect()
}

/// Assert `grant` is the grant a record presenting `certificate_arn` holds: whose it is, what
/// it permits, which material it permits it for, and which key it is on.
fn assert_decrypt_grant(
    grant: &Value,
    key_id: &str,
    certificate_arn: &str,
    domain_name_arn: &str,
    case: &str,
) {
    let principal = tls_connection_manager();
    assert_eq!(
        grant["GranteePrincipal"],
        json!(principal),
        "case {case:?}: expected the grant to be for {principal:?}, got {grant:?}"
    );
    assert_eq!(
        grant["Operations"],
        json!(GRANT_OPERATIONS),
        "case {case:?}: expected the grant to permit {GRANT_OPERATIONS:?} and nothing else, \
         got {grant:?}"
    );
    assert_eq!(
        grant["Constraints"]["EncryptionContextEquals"],
        json!({
            CERTIFICATE_CONTEXT: certificate_arn,
            DOMAIN_NAME_CONTEXT: domain_name_arn,
        }),
        "case {case:?}: expected the context of exactly the certificate and the domain name, \
         got {grant:?}"
    );
    let on_the_key = format!(":key/{key_id}");
    let reported = grant["KeyId"].as_str().unwrap_or_default();
    assert!(
        reported.ends_with(&on_the_key),
        "case {case:?}: expected the grant to be on a key ending {on_the_key:?}, got \
         {reported:?}"
    );
}

// ---------------------------------------------------------------------------
// The calls under test
// ---------------------------------------------------------------------------

/// A create body for `domain_name` served by `endpoint_type`, with `member` set to
/// `certificate_arn`.
fn create_body(
    domain_name: &str,
    endpoint_type: &str,
    member: &str,
    certificate_arn: &str,
) -> Value {
    let mut body = json!({
        "domainName": domain_name,
        "endpointConfiguration": { "types": [endpoint_type] },
        "securityPolicy": SECURITY_POLICY,
    });
    body[member] = json!(certificate_arn);
    body
}

/// `CreateDomainName` with `body`.
async fn create_domain(gateway: &Gateway, body: Value) -> Answer {
    gateway.call("POST", "/domainnames", Some(body)).await
}

/// `CreateDomainName` with `body`, asserting it was accepted and answering the record's own
/// `domainNameArn` and the identifier a later call addresses it by.
async fn created_domain(gateway: &Gateway, body: Value, case: &str) -> (String, String) {
    let answer = create_domain(gateway, body).await;
    assert_eq!(
        answer.status, 201,
        "case {case:?}: expected CreateDomainName to answer 201, got {} with {:?}",
        answer.status, answer.body
    );
    let arn = string_member(&answer.body, "domainNameArn", case);
    let addressed = match answer.body["domainNameId"].as_str() {
        Some(id) => format!(
            "{}?domainNameId={id}",
            string_member(&answer.body, "domainName", case)
        ),
        None => string_member(&answer.body, "domainName", case),
    };
    (arn, addressed)
}

/// `UpdateDomainName` for the record `addressed` names, with one `replace` of `path`.
async fn patch_domain(gateway: &Gateway, addressed: &str, path: &str, value: &str) -> Answer {
    gateway
        .call(
            "PATCH",
            &format!("/domainnames/{addressed}"),
            Some(json!({
                "patchOperations": [{ "op": "replace", "path": path, "value": value }]
            })),
        )
        .await
}

/// `DeleteDomainName` for the record `addressed` names.
async fn delete_domain(gateway: &Gateway, addressed: &str, case: &str) {
    let answer = gateway
        .call("DELETE", &format!("/domainnames/{addressed}"), None)
        .await;
    assert_eq!(
        answer.status, 202,
        "case {case:?}: expected DeleteDomainName to answer 202, got {} with {:?}",
        answer.status, answer.body
    );
}

/// Every `domainName` the account holds.
async fn listed_names(gateway: &Gateway, case: &str) -> Vec<String> {
    let listed = gateway.call("GET", "/domainnames?limit=500", None).await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: expected GetDomainNames to answer 200, got {} with {:?}",
        listed.status, listed.body
    );
    page_items(&listed.body, case)
        .iter()
        .map(|item| string_member(item, "domainName", case))
        .collect()
}

// ---------------------------------------------------------------------------
// The rule
// ---------------------------------------------------------------------------

/// One row: the endpoint type the record is served by, the member that names its endpoint's
/// certificate, and whether this service's own endpoint terminates its handshakes.
struct Row {
    case: &'static str,
    domain_name: &'static str,
    endpoint_type: &'static str,
    member: &'static str,
    granted: bool,
}

/// The rows span every endpoint type a custom domain name is served by, each with the member
/// that names the certificate THAT endpoint presents.
const ROWS: &[Row] = &[
    Row {
        case: "a private domain name",
        domain_name: "private.grant.example.com",
        endpoint_type: "PRIVATE",
        member: "certificateArn",
        granted: true,
    },
    Row {
        case: "a regional domain name",
        domain_name: "regional.grant.example.com",
        endpoint_type: "REGIONAL",
        member: "regionalCertificateArn",
        granted: true,
    },
    Row {
        // Served by the CloudFront distribution API Gateway puts in front of it, which is
        // another service's endpoint: nothing of this service decrypts the certificate.
        case: "an edge-optimized domain name",
        domain_name: "edge.grant.example.com",
        endpoint_type: "EDGE",
        member: "certificateArn",
        granted: false,
    },
];

#[tokio::test]
async fn a_domain_name_this_service_terminates_holds_one_decrypt_grant_on_the_acm_key() {
    let gateway = gateway_with_acm_and_kms();
    let (key_id, key_arn) = acm_managed_key(&gateway, "the certificate manager managed key").await;

    let mut expected_grants = 0;
    for row in ROWS {
        let certificate =
            import_certificate(&gateway, row.case, &leaf(row.domain_name)).await;
        let (domain_name_arn, _addressed) = created_domain(
            &gateway,
            create_body(
                row.domain_name,
                row.endpoint_type,
                row.member,
                &certificate,
            ),
            row.case,
        )
        .await;

        let listed = grants_on(&gateway, &key_arn, row.case).await;
        let held = for_domain_name(&listed, &domain_name_arn);
        if row.granted {
            expected_grants += 1;
            assert_eq!(
                held.len(),
                1,
                "case {:?}: expected exactly one TLS connection manager grant for the record, \
                 got {held:?}",
                row.case
            );
            assert_decrypt_grant(
                &held[0],
                &key_id,
                &certificate,
                &domain_name_arn,
                row.case,
            );
        } else {
            assert!(
                held.is_empty(),
                "case {:?}: expected no grant for a record this service does not terminate, \
                 got {held:?}",
                row.case
            );
        }
        // And no grant anywhere names a certificate nothing decrypts for this record.
        let naming = listed
            .iter()
            .filter(|grant| {
                grant["Constraints"]["EncryptionContextEquals"][CERTIFICATE_CONTEXT]
                    == json!(certificate)
            })
            .count();
        assert_eq!(
            naming,
            usize::from(row.granted),
            "case {:?}: expected {} grant(s) naming the certificate, got {naming} in {listed:?}",
            row.case,
            usize::from(row.granted)
        );
    }

    // The key carries exactly the grants the records need and nothing more: no create took a
    // second grant, and no record this service does not terminate took one.
    let listed = grants_on(&gateway, &key_arn, "after the creates").await;
    assert_eq!(
        listed.len(),
        expected_grants,
        "case \"after the creates\": expected {expected_grants} grant(s) on the key, got \
         {listed:?}"
    );
}

#[tokio::test]
async fn repointing_the_record_at_another_certificate_moves_the_grant() {
    let gateway = gateway_with_acm_and_kms();
    let (key_id, key_arn) = acm_managed_key(&gateway, "the certificate manager managed key").await;
    let domain_name = "rotated.grant.example.com";
    let first = import_certificate(&gateway, "the first certificate", &leaf(domain_name)).await;
    let second = import_certificate(&gateway, "the second certificate", &leaf(domain_name)).await;

    let (domain_name_arn, addressed) = created_domain(
        &gateway,
        create_body(domain_name, "PRIVATE", "certificateArn", &first),
        "the record under test",
    )
    .await;

    // Each step: the certificate the record presents after it, and the case it stands for.
    // The rows are the calls that MOVE the permission — a rotation onto another certificate,
    // a re-statement of the certificate the record already presents (which takes no second
    // grant), and a rotation back.
    let steps: &[(&str, Option<&str>)] = &[
        ("the create", Some(first.as_str())),
        ("a rotation onto the second certificate", Some(second.as_str())),
        (
            "a patch re-stating the certificate already presented",
            Some(second.as_str()),
        ),
        ("a rotation back onto the first", Some(first.as_str())),
    ];
    for (index, (case, presented)) in steps.iter().enumerate() {
        // The first row is the state the create left; every later row is reached by the patch
        // that names its certificate.
        if index > 0 {
            let presented = presented.expect("every patch row names a certificate");
            let answer = patch_domain(&gateway, &addressed, "/certificateArn", presented).await;
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected UpdateDomainName to answer 200, got {} with {:?}",
                answer.status, answer.body
            );
        }
        let listed = grants_on(&gateway, &key_arn, case).await;
        let held = for_domain_name(&listed, &domain_name_arn);
        assert_eq!(
            held.len(),
            1,
            "case {case:?}: expected exactly one grant for the record, got {held:?}"
        );
        let presented = presented.expect("every row names a certificate");
        assert_decrypt_grant(&held[0], &key_id, presented, &domain_name_arn, case);
        // The certificate the record no longer presents has nothing left on the key.
        let retired = if presented == first.as_str() {
            second.as_str()
        } else {
            first.as_str()
        };
        let naming = listed
            .iter()
            .filter(|grant| {
                grant["Constraints"]["EncryptionContextEquals"][CERTIFICATE_CONTEXT]
                    == json!(retired)
            })
            .count();
        assert_eq!(
            naming, 0,
            "case {case:?}: expected no grant naming the certificate the record stopped \
             presenting, got {naming} in {listed:?}"
        );
    }
}

#[tokio::test]
async fn a_record_that_stops_presenting_a_certificate_holds_no_grant() {
    let gateway = gateway_with_acm_and_kms();
    let (key_id, key_arn) = acm_managed_key(&gateway, "the certificate manager managed key").await;

    // Two records, so what the calls under test take away is read against a grant that must
    // STAY: a permission is one record's, not the account's.
    let kept_name = "kept.grant.example.com";
    let kept_certificate =
        import_certificate(&gateway, "the record that stays", &leaf(kept_name)).await;
    let (kept_arn, kept_addressed) = created_domain(
        &gateway,
        create_body(kept_name, "PRIVATE", "certificateArn", &kept_certificate),
        "the record that stays",
    )
    .await;

    let deleted_name = "deleted.grant.example.com";
    let deleted_certificate =
        import_certificate(&gateway, "the record that is deleted", &leaf(deleted_name)).await;
    let (deleted_arn, deleted_addressed) = created_domain(
        &gateway,
        create_body(
            deleted_name,
            "PRIVATE",
            "certificateArn",
            &deleted_certificate,
        ),
        "the record that is deleted",
    )
    .await;

    let case = "both records created";
    let listed = grants_on(&gateway, &key_arn, case).await;
    for (held_case, arn, certificate) in [
        ("the record that stays", &kept_arn, &kept_certificate),
        ("the record that is deleted", &deleted_arn, &deleted_certificate),
    ] {
        let held = for_domain_name(&listed, arn);
        assert_eq!(
            held.len(),
            1,
            "case {held_case:?}: expected exactly one grant while the record exists, got \
             {held:?}"
        );
        assert_decrypt_grant(&held[0], &key_id, certificate, arn, held_case);
    }

    // The delete retires that record's grant and leaves the other record's where it is.
    delete_domain(&gateway, &deleted_addressed, "the delete").await;
    let case = "after the delete";
    let listed = grants_on(&gateway, &key_arn, case).await;
    let gone = for_domain_name(&listed, &deleted_arn);
    assert!(
        gone.is_empty(),
        "case {case:?}: expected the deleted record's grant to be retired, got {gone:?}"
    );
    let kept = for_domain_name(&listed, &kept_arn);
    assert_eq!(
        kept.len(),
        1,
        "case {case:?}: expected the other record to keep its grant, got {kept:?}"
    );

    // And a record whose certificate member is CLEARED presents nothing, so its permission
    // goes back too — the same rule as the delete, reached by a patch.
    let case = "the certificate member cleared";
    let answer = gateway
        .call(
            "PATCH",
            &format!("/domainnames/{kept_addressed}"),
            Some(json!({
                "patchOperations": [{ "op": "remove", "path": "/certificateArn" }]
            })),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected UpdateDomainName to answer 200, got {} with {:?}",
        answer.status, answer.body
    );
    let listed = grants_on(&gateway, &key_arn, case).await;
    let held = for_domain_name(&listed, &kept_arn);
    assert!(
        held.is_empty(),
        "case {case:?}: expected no grant for a record that presents no certificate, got \
         {held:?}"
    );
}

#[tokio::test]
async fn a_certificate_the_manager_holds_no_record_of_is_refused_and_granted_nothing() {
    let gateway = gateway_with_acm_and_kms();
    let (_key_id, key_arn) = acm_managed_key(&gateway, "the certificate manager managed key").await;

    // The rows differ along HOW the account came not to own the certificate: one that was
    // imported and then deleted, and one that never existed.
    let domain_name = "unowned.grant.example.com";
    let deleted = import_certificate(&gateway, "a deleted certificate", &leaf(domain_name)).await;
    acm(
        &gateway,
        "DeleteCertificate",
        json!({ "CertificateArn": deleted }),
        "a deleted certificate",
    )
    .await;
    let never = engine::emulator_arn(
        "acm",
        REGION,
        "certificate/11111111-2222-3333-4444-555555555555",
    );

    for (index, (case, certificate)) in [
        ("a certificate that was deleted", deleted.as_str()),
        ("a certificate that never existed", never.as_str()),
    ]
    .iter()
    .enumerate()
    {
        let name = format!("unowned{index}.grant.example.com");
        let answer = create_domain(
            &gateway,
            create_body(&name, "PRIVATE", "certificateArn", certificate),
        )
        .await;
        assert_failure(&answer, 400, BAD_REQUEST, case);
        let message = string_member(&answer.body, "message", case);
        assert_eq!(
            message, CERTIFICATE_NOT_OWNED,
            "case {case:?}: expected the ownership refusal, got {message:?}"
        );
        let listed = listed_names(&gateway, case).await;
        assert!(
            !listed.contains(&name),
            "case {case:?}: expected no record for a refused create, got {listed:?}"
        );
        let grants = grants_on(&gateway, &key_arn, case).await;
        let naming = grants
            .iter()
            .filter(|grant| {
                grant["Constraints"]["EncryptionContextEquals"][CERTIFICATE_CONTEXT]
                    == json!(certificate)
            })
            .count();
        assert_eq!(
            naming, 0,
            "case {case:?}: expected no grant for a certificate the account does not own, got \
             {naming} in {grants:?}"
        );
    }

    // And an answer that establishes NOTHING still refuses nothing: with no Certificate
    // Manager to ask, the hop reaches no service at all, which is not that service reporting
    // the certificate is missing.
    let case = "no certificate manager to ask";
    let silent = gateway_with_kms_only();
    let answer = create_domain(
        &silent,
        create_body(
            "unasked.grant.example.com",
            "PRIVATE",
            "certificateArn",
            never.as_str(),
        ),
    )
    .await;
    assert_eq!(
        answer.status, 201,
        "case {case:?}: expected CreateDomainName to answer 201, got {} with {:?}",
        answer.status, answer.body
    );
}
