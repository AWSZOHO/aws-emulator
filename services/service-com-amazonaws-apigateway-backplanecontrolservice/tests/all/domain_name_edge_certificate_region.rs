// SPDX-License-Identifier: CC0-1.0

//! WHERE the certificate an EDGE-OPTIMIZED custom domain name presents has to live, asserted
//! on the wire.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client sees.
//! [`Gateway`], [`Answer`] and [`assert_failure`] are this crate's one wire-test harness,
//! reused rather than standing a second emulator up another way.
//!
//! The RULE under test: **an edge-optimized custom domain name is served by a CloudFront
//! distribution, which reads the certificate it presents from `us-east-1` alone, so a request
//! that would leave such a record carrying a `certificateArn` of any other Region is refused
//! 400 `BadRequestException` with "Invalid certificate ARN: `<the ARN the request named>`.
//! Certificate must be in 'us-east-1'." and stores nothing** — on the create and on the patch
//! alike, since both configure the certificate the endpoint presents.
//!
//! The rows span what the rule generalises over: the Region the certificate ARN names (the
//! distribution's own, three others, none at all for a partition-global ARN), the endpoint
//! type the record resolved to (`EDGE`, the type a request configuring none resolves to,
//! `REGIONAL` and `PRIVATE` — neither of which is served by a distribution), and the member
//! that names the certificate (`certificateArn`, which an edge-optimized endpoint presents,
//! beside `regionalCertificateArn` and `ownershipVerificationCertificateArn`, which it does
//! not).
//!
//! Nothing here holds certificates: Certificate Manager is not mounted on this suite's
//! engine, so no certificate's STATE is established and the state gate the
//! `domain_name_certificate_state` suite owns refuses nothing — which is what leaves each row
//! about the Region alone.

use serde_json::{json, Value};
use service_com_amazonaws_apigateway_backplanecontrolservice::state::edge_certificate_region::CERTIFICATE_REGION;

use crate::patch_updates::{patch, replace};
use crate::rest_api_lifecycle::{assert_failure, Answer, Gateway};

const BAD_REQUEST: &str = "BadRequestException";
const NOT_FOUND: &str = "NotFoundException";

/// The ARN of one certificate of this account held in `region`, in the form a certificate
/// member has to name (`arn:<partition>:acm:<region>:<account>:certificate/<id>`).
fn certificate(region: &str) -> String {
    format!("arn:aws:acm:{region}:000000000000:certificate/11111111-2222-3333-4444-555555555555")
}

/// The sentence a refusal carries for `certificate_arn`: the fixed text around the ARN the
/// request named, and the Region a distribution reads certificates from.
fn refusal(certificate_arn: &str) -> String {
    format!("Invalid certificate ARN: {certificate_arn}. Certificate must be in '{CERTIFICATE_REGION}'.")
}

/// `CreateDomainName` with `body`.
async fn create_domain(gateway: &Gateway, body: Value) -> Answer {
    gateway.call("POST", "/domainnames", Some(body)).await
}

/// `GetDomainName` for `domain_name`, with the `domainNameId` a PRIVATE record is addressed
/// by as well when it has one.
async fn get_domain(gateway: &Gateway, domain_name: &str, domain_name_id: Option<&str>) -> Answer {
    let uri = match domain_name_id {
        Some(id) => format!("/domainnames/{domain_name}?domainNameId={id}"),
        None => format!("/domainnames/{domain_name}"),
    };
    gateway.call("GET", &uri, None).await
}

/// What the rule says of one request.
enum Verdict {
    /// The record this request would leave is one its endpoint could serve, so it is stored.
    Stored,
    /// The record would present a certificate its distribution could not read, so the request
    /// is refused — with the sentence for this ARN.
    Refused(&'static str),
}

/// One create the rule is asserted over.
struct Row {
    case: &'static str,
    /// The create body, without its `domainName` (the case's own name is put in).
    body: Value,
    verdict: Verdict,
}

/// The rows, spanning the Region the certificate names crossed with the endpoint type the
/// record resolved to and the member that named the certificate.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an edge-optimized endpoint with a certificate of another Region",
            body: json!({
                "endpointConfiguration": { "types": ["EDGE"] },
                "certificateArn": certificate("us-west-2"),
            }),
            verdict: Verdict::Refused("us-west-2"),
        },
        Row {
            case: "an edge-optimized endpoint with a certificate of a Region in another \
                   partition's shape",
            body: json!({
                "endpointConfiguration": { "types": ["EDGE"] },
                "certificateArn": certificate("eu-central-1"),
            }),
            verdict: Verdict::Refused("eu-central-1"),
        },
        Row {
            // The endpoint type a request that configures none resolves to is the
            // edge-optimized one, so it is held to the same Region.
            case: "no endpoint configuration, with a certificate of another Region",
            body: json!({ "certificateArn": certificate("ap-southeast-2") }),
            verdict: Verdict::Refused("ap-southeast-2"),
        },
        Row {
            case: "an edge-optimized endpoint with a certificate of the distribution's Region",
            body: json!({
                "endpointConfiguration": { "types": ["EDGE"] },
                "certificateArn": certificate(CERTIFICATE_REGION),
            }),
            verdict: Verdict::Stored,
        },
        Row {
            case: "no endpoint configuration, with a certificate of the distribution's Region",
            body: json!({ "certificateArn": certificate(CERTIFICATE_REGION) }),
            verdict: Verdict::Stored,
        },
        Row {
            // A partition-global ARN names no Region at all, so it is reachable from every
            // one.
            case: "an edge-optimized endpoint with a certificate naming no Region",
            body: json!({
                "endpointConfiguration": { "types": ["EDGE"] },
                "certificateArn": "arn:aws:acm::000000000000:certificate/global",
            }),
            verdict: Verdict::Stored,
        },
        Row {
            // A REGIONAL record is served by the Region's own API Gateway endpoint, which
            // reads its certificate where the record lives.
            case: "a regional endpoint with a certificate of another Region",
            body: json!({
                "endpointConfiguration": { "types": ["REGIONAL"] },
                "regionalCertificateArn": certificate("us-west-2"),
            }),
            verdict: Verdict::Stored,
        },
        Row {
            case: "a regional endpoint with an ownership certificate of another Region",
            body: json!({
                "endpointConfiguration": { "types": ["REGIONAL"] },
                "regionalCertificateArn": certificate("us-west-2"),
                "ownershipVerificationCertificateArn": certificate("eu-west-3"),
            }),
            verdict: Verdict::Stored,
        },
        Row {
            // A PRIVATE record is reached through the VPC endpoints its configuration names,
            // which is no distribution either.
            case: "a private endpoint with a certificate of another Region",
            body: json!({
                "endpointConfiguration": { "types": ["PRIVATE"] },
                "certificateArn": certificate("us-west-2"),
            }),
            verdict: Verdict::Stored,
        },
    ]
}

/// RULE: a create that would leave an edge-optimized record presenting a certificate of any
/// Region but the distribution's is refused, and nothing is stored for the name it was sent
/// for; every other record is stored and reads back.
#[tokio::test]
async fn a_created_edge_domain_name_takes_only_a_certificate_of_the_distribution_region() {
    let gateway = Gateway::new();

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let domain_name = format!("edge-region-{index}.example.com");
        let mut request = row.body;
        request["domainName"] = json!(domain_name);
        let answer = create_domain(&gateway, request).await;
        match row.verdict {
            Verdict::Stored => {
                assert_eq!(
                    answer.status, 201,
                    "case {case:?}: expected 201 from CreateDomainName, got {} with {:?}",
                    answer.status, answer.body
                );
                // Read back through the operation a client reads a record with — a private
                // record by the `domainNameId` its create minted, which is what addresses one
                // — so what the create reported is what the store holds.
                let read = get_domain(
                    &gateway,
                    &domain_name,
                    answer.body["domainNameId"].as_str(),
                )
                .await;
                assert_eq!(
                    read.status, 200,
                    "case {case:?}: expected 200 from GetDomainName, got {} with {:?}",
                    read.status, read.body
                );
                assert_eq!(
                    read.body["domainName"].as_str(),
                    Some(domain_name.as_str()),
                    "case {case:?}: expected the stored record, got {:?}",
                    read.body
                );
            }
            Verdict::Refused(region) => {
                assert_failure(&answer, 400, BAD_REQUEST, case);
                let expected = refusal(&certificate(region));
                assert_eq!(
                    answer.body["message"].as_str(),
                    Some(expected.as_str()),
                    "case {case:?}: expected {expected:?}, got {:?}",
                    answer.body
                );
                // Nothing was stored, so the name the refused create was sent for still
                // resolves to nothing.
                let read = get_domain(&gateway, &domain_name, None).await;
                assert_failure(&read, 404, NOT_FOUND, case);
            }
        }
    }
}

/// RULE (the patch): the same record cannot be PATCHED into presenting a certificate its
/// distribution could not read — whichever member the list writes, the certificate or the
/// endpoint type the record is served by — and a refused list leaves the record as it stood.
#[tokio::test]
async fn a_patched_edge_domain_name_takes_only_a_certificate_of_the_distribution_region() {
    let gateway = Gateway::new();
    let edge = "edge-patched.example.com";
    let held = certificate(CERTIFICATE_REGION);
    let created = create_domain(
        &gateway,
        json!({
            "domainName": edge,
            "endpointConfiguration": { "types": ["EDGE"] },
            "certificateArn": held,
        }),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "setup CreateDomainName({edge:?}): expected 201, got {} with {:?}",
        created.status, created.body
    );
    // A REGIONAL record carrying an edge-optimized certificate of another Region, which the
    // row below migrates onto an edge-optimized endpoint.
    let regional = "regional-patched.example.com";
    let elsewhere = certificate("us-west-2");
    let created = create_domain(
        &gateway,
        json!({
            "domainName": regional,
            "endpointConfiguration": { "types": ["REGIONAL"] },
            "regionalCertificateArn": certificate("us-west-2"),
            "certificateArn": elsewhere,
        }),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "setup CreateDomainName({regional:?}): expected 201, got {} with {:?}",
        created.status, created.body
    );

    // (case, the record patched, the operations, the refusal expected of the list)
    let rows: Vec<(&str, &str, Vec<Value>, Option<String>)> = vec![
        (
            "replacing the certificate with one of another Region",
            edge,
            vec![replace("/certificateArn", elsewhere.as_str())],
            Some(refusal(&elsewhere)),
        ),
        (
            "replacing it with one of a third Region",
            edge,
            vec![replace("/certificateArn", certificate("sa-east-1").as_str())],
            Some(refusal(&certificate("sa-east-1"))),
        ),
        (
            "replacing it with one of the distribution's own Region",
            edge,
            vec![replace("/certificateArn", certificate(CERTIFICATE_REGION).as_str())],
            None,
        ),
        (
            "migrating a record that carries a certificate of another Region onto the \
             edge-optimized endpoint",
            regional,
            vec![replace("/endpointConfiguration/types/REGIONAL", "EDGE")],
            Some(refusal(&elsewhere)),
        ),
    ];

    for (case, domain_name, operations, expected) in rows {
        let before = get_domain(&gateway, domain_name, None).await;
        let answer = patch(
            &gateway,
            &format!("/domainnames/{domain_name}"),
            operations,
        )
        .await;
        match expected {
            Some(expected) => {
                assert_failure(&answer, 400, BAD_REQUEST, case);
                assert_eq!(
                    answer.body["message"].as_str(),
                    Some(expected.as_str()),
                    "case {case:?}: expected {expected:?}, got {:?}",
                    answer.body
                );
                // The refused list wrote nothing: the record reads back exactly as it stood.
                let after = get_domain(&gateway, domain_name, None).await;
                assert_eq!(
                    after.body["certificateArn"], before.body["certificateArn"],
                    "case {case:?}: expected the stored certificate to be untouched, got {:?}",
                    after.body
                );
                assert_eq!(
                    after.body["endpointConfiguration"], before.body["endpointConfiguration"],
                    "case {case:?}: expected the stored endpoint to be untouched, got {:?}",
                    after.body
                );
            }
            None => {
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: expected 200 from UpdateDomainName, got {} with {:?}",
                    answer.status, answer.body
                );
            }
        }
    }
}
