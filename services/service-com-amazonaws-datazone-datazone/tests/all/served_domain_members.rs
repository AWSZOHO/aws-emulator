// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the members every answer that reports one whole DOMAIN carries.
//!
//! Every case drives the service the way a client does — a real `restJson1` request through
//! the router, with only the response body as evidence — so a handler answering from a
//! hardcoded value instead of from the stored domain would fail here.
//!
//! The rules under test, each asserted over a TABLE of creates rather than one request:
//!
//! 1. Every domain HAS a single sign-on configuration, so every answer that reports a domain
//!    reports one: the configuration the create described, with each member it left out
//!    filled with what that member then means — the `type` of a configuration nothing
//!    described is the `AuthType` member that signs nobody in through an identity centre
//!    (`smithy_query(query="shape",shape="AuthType")`: IAM_IDC | DISABLED).
//! 2. The role a domain is taken on as is reported under `domainServiceRole` as well as
//!    under the modelled `serviceRole` (`smithy_query(query="operation",
//!    operation="CreateDomain,GetDomain")` declares only the latter), with one value: a
//!    domain taken on as no service role of its own reports neither name.
//! 3. The read of a domain reports the domain versions it supports under
//!    `supportedDomainVersions`: the version the domain was created at
//!    (`smithy_query(query="shape",shape="DomainVersion")`: V1 | V2), and nothing else.

use serde_json::{json, Value};

use crate::harness::Emulator;

/// The member name the wire reports the role a domain is taken on as under, beside the
/// modelled `serviceRole`.
const DOMAIN_SERVICE_ROLE: &str = "domainServiceRole";

/// The member name the wire reports the domain versions a domain supports under.
const SUPPORTED_DOMAIN_VERSIONS: &str = "supportedDomainVersions";

/// The `AuthType` a domain with no identity centre wired into it signs callers in with —
/// the member of `AuthType` (IAM_IDC | DISABLED) that configures no single sign-on.
const DISABLED: &str = "DISABLED";

/// One row: a `CreateDomain` request, and what the two rules it exercises say must come
/// back. The rows differ along what the rules generalise over — whether the request names a
/// service role, and whether that role carries a path; whether it describes a single sign-on
/// configuration, one member of one, or none; and which domain version the domain runs at.
struct DomainCase {
    label: &'static str,
    body: Value,
    /// What `singleSignOn` must report, on the create and on every later read.
    expect_single_sign_on: Value,
    /// The version the domain runs at, which is the only version it supports.
    expect_version: &'static str,
}

fn domain_cases() -> Vec<DomainCase> {
    vec![
        DomainCase {
            label: "no service role, no single sign-on, no version",
            body: json!({ "name": "served-members-plain" }),
            expect_single_sign_on: json!({ "type": DISABLED }),
            // `DomainVersion` is V1 | V2; a create naming none gets the older version.
            expect_version: "V1",
        },
        DomainCase {
            label: "a service role, an identity centre and V2",
            body: json!({
                "name": "served-members-idc",
                "domainVersion": "V2",
                "serviceRole": "arn:aws:iam::123456789012:role/DZService",
                "singleSignOn": { "type": "IAM_IDC", "userAssignment": "MANUAL" },
            }),
            expect_single_sign_on: json!({ "type": "IAM_IDC", "userAssignment": "MANUAL" }),
            expect_version: "V2",
        },
        DomainCase {
            label: "a service role with a path, and a configuration naming no type",
            body: json!({
                "name": "served-members-path",
                "domainVersion": "V1",
                "serviceRole": "arn:aws:iam::123456789012:role/service-role/DZService",
                "singleSignOn": { "userAssignment": "AUTOMATIC" },
            }),
            // The member the request left out is the one that means no identity centre.
            expect_single_sign_on: json!({ "type": DISABLED, "userAssignment": "AUTOMATIC" }),
            expect_version: "V1",
        },
        DomainCase {
            label: "no service role, single sign-on stated as disabled, V2",
            body: json!({
                "name": "served-members-disabled",
                "domainVersion": "V2",
                "singleSignOn": { "type": DISABLED },
            }),
            expect_single_sign_on: json!({ "type": DISABLED }),
            expect_version: "V2",
        },
    ]
}

/// Rules 1 and 2 on one answer, whichever operation wrote it.
fn assert_domain_members(case: &DomainCase, operation: &str, body: &Value) {
    assert_eq!(
        body.get("singleSignOn"),
        Some(&case.expect_single_sign_on),
        "case {:?} ({operation}): expected singleSignOn {:?}, got {:?}",
        case.label,
        case.expect_single_sign_on,
        body.get("singleSignOn")
    );
    // The served name reports the role the modelled member reports, and a domain taken on
    // as none reports neither name.
    let expected_role = case.body.get("serviceRole");
    assert_eq!(
        body.get("serviceRole"),
        expected_role,
        "case {:?} ({operation}): expected serviceRole {expected_role:?}, got {:?}",
        case.label,
        body.get("serviceRole")
    );
    assert_eq!(
        body.get(DOMAIN_SERVICE_ROLE),
        expected_role,
        "case {:?} ({operation}): expected {DOMAIN_SERVICE_ROLE} {expected_role:?}, got {:?}",
        case.label,
        body.get(DOMAIN_SERVICE_ROLE)
    );
}

/// RULES 1, 2 and 3: the create and the read of a domain report its single sign-on
/// configuration and the role it is taken on as, and the read also reports the versions the
/// domain supports.
#[tokio::test]
async fn the_create_and_read_of_a_domain_report_its_served_members() {
    let dz = Emulator::new();

    for case in domain_cases() {
        let created = dz.create_domain(case.body.clone()).await;
        assert_eq!(
            created.status, 201,
            "case {:?}: creating the domain: expected 201, got {} {:?}",
            case.label, created.status, created.body
        );
        assert_domain_members(&case, "CreateDomain", &created.body);
        // The versions the domain supports are reported by the READ of one: the create's
        // recorded answer carries no such member.
        assert_eq!(
            created.body.get(SUPPORTED_DOMAIN_VERSIONS),
            None,
            "case {:?}: CreateDomain reports no {SUPPORTED_DOMAIN_VERSIONS}, got {:?}",
            case.label,
            created.body.get(SUPPORTED_DOMAIN_VERSIONS)
        );

        let domain = created.s("id");
        let read = dz.call("GET", &format!("/v2/domains/{domain}"), None).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: reading the domain back: expected 200, got {} {:?}",
            case.label, read.status, read.body
        );
        assert_domain_members(&case, "GetDomain", &read.body);
        assert_eq!(
            read.body.get("domainVersion").and_then(Value::as_str),
            Some(case.expect_version),
            "case {:?}: expected domainVersion {:?}, got {:?}",
            case.label,
            case.expect_version,
            read.body.get("domainVersion")
        );
        assert_eq!(
            read.body.get(SUPPORTED_DOMAIN_VERSIONS),
            Some(&json!([case.expect_version])),
            "case {:?}: expected {SUPPORTED_DOMAIN_VERSIONS} [{:?}], got {:?}",
            case.label,
            case.expect_version,
            read.body.get(SUPPORTED_DOMAIN_VERSIONS)
        );

        // A read changes nothing a later caller sees, the served members included.
        let again = dz.call("GET", &format!("/v2/domains/{domain}"), None).await;
        assert_eq!(
            again.body, read.body,
            "case {:?}: reading a domain twice must answer identically",
            case.label
        );
    }
}

/// RULES 1 and 2 on the IDEMPOTENT replay: a repeat carrying a `clientToken` already seen
/// answers the domain that token created, read from the store rather than from this request,
/// so it reports the same served members as the create did.
#[tokio::test]
async fn an_idempotent_repeat_reports_the_same_served_members() {
    let dz = Emulator::new();

    for (index, case) in domain_cases().into_iter().enumerate() {
        // `ClientToken` is 1..128 of `^[\x21-\x7E]+$` (smithy_query shape="ClientToken").
        let token = format!("served-members-token-{index}");
        let mut body = case.body.clone();
        if let Some(object) = body.as_object_mut() {
            object.insert("clientToken".to_string(), json!(token));
        }
        let created = dz.create_domain(body.clone()).await;
        assert_eq!(
            created.status, 201,
            "case {:?}: creating the domain: expected 201, got {} {:?}",
            case.label, created.status, created.body
        );
        assert_domain_members(&case, "CreateDomain", &created.body);

        // The repeat answers the FIRST domain, not a second one, and reports it the same way.
        let repeat = dz.create_domain(body).await;
        assert_eq!(
            (repeat.status, repeat.s("id")),
            (201, created.s("id")),
            "case {:?}: the repeat must answer the domain the token created, got {} {:?}",
            case.label,
            repeat.status,
            repeat.body
        );
        assert_domain_members(&case, "CreateDomain (repeat)", &repeat.body);
    }
}

/// The served members are a DOMAIN's: an answer that reports something else carries neither,
/// so nothing is added to a body by the shape of its own members.
#[tokio::test]
async fn an_answer_that_reports_no_domain_carries_neither_served_member() {
    let dz = Emulator::new();
    let domain = dz.available_domain("served-members-scope").await;
    let project = dz.project(&domain, "served members owner").await;

    for (label, uri) in [
        ("the domain listing", "/v2/domains".to_string()),
        (
            "a project read",
            format!("/v2/domains/{domain}/projects/{project}"),
        ),
    ] {
        let answer = dz.call("GET", &uri, None).await;
        assert_eq!(
            answer.status, 200,
            "case {label:?}: expected 200, got {} {:?}",
            answer.status, answer.body
        );
        for member in [DOMAIN_SERVICE_ROLE, SUPPORTED_DOMAIN_VERSIONS] {
            assert_eq!(
                answer.body.get(member),
                None,
                "case {label:?}: expected no {member}, got {:?}",
                answer.body.get(member)
            );
        }
    }
}
