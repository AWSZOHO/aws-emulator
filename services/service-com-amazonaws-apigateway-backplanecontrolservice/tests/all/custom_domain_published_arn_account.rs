// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ARNs this service PUBLISHES for its custom-domain records: a
//! custom domain name (`DomainName$domainNameArn`) and a domain name access association of
//! one (`DomainNameAccessAssociation$domainNameAccessAssociationArn`).
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns.
//!
//! The RULE under test: an ARN this service publishes as one of those records' OWN identity
//! names the account that OWNS the record in the ARN's fifth field —
//! `arn:aws:apigateway:{region}:{account}:/domainnames/{domainName}` for a custom domain
//! name, plus the `+{domainNameId}` a private record is identified by, and the pair's own
//! portion for an access association of one. Those two members are identities carried
//! BETWEEN accounts rather than addresses inside one: a create of an access association
//! names its domain name by that very ARN, a rejection is decided on whether the pair of
//! ARNs it is given names one account or two, and the same value is what another service
//! publishes as the resource holding a certificate of this account open. So a consumer that
//! reads the owner out of the value, or compares it to an ARN it composed itself, gets the
//! account.
//!
//! It is the account-less TAGGING form (`arn:aws:apigateway:{region}::/restapis/{id}`) that
//! stays account-less, and reading either ARN back is account-INSENSITIVE, so an ARN this
//! service published still addresses the record it was built from.
//!
//! The rows span what the rule generalises over: every endpoint type a record may be created
//! with (including the request that names none), whether the record carries a minted
//! `domainNameId`, the form of the domain name (a plain name, a wildcard name, a deeply
//! nested one), the two widths of VPC endpoint id an association's source may carry, and
//! every operation that REPORTS one of the two members.
//!
//! [`Gateway`], [`string_member`] and [`page_items`] are this crate's one wire-test harness,
//! reused rather than standing a second emulator up another way; `created_domain` is the
//! domain-name suite's one create of a domain name, `association_body` /
//! `create_association` / `list_associations` the access-association suite's one create and
//! read of those records, `replace` / `patch` the patch suite's one spelling of a patch, and
//! `published_apigateway_arn` / `encode_label` / `get_tags` the tagging suite's spelling of
//! an ARN, of a path label and of a tag read.

use serde_json::{json, Value};

use crate::domain_name_access_associations::{
    association_body, create_association, list_associations,
};
use crate::domain_name_collection::created_domain;
use crate::patch_updates::{patch, replace};
use crate::rest_api_lifecycle::{page_items, string_member, Gateway};
use crate::tag_reads_by_arn::{encode_label, get_tags, published_apigateway_arn};

/// The one account this emulator serves, which is the account that owns every record it
/// stores — read from the emulator's own accessor rather than written out here.
fn account() -> &'static str {
    engine::emulator_account_id()
}

/// The ACCOUNT field of `arn`: an ARN's fifth colon-separated field, read the way a client
/// parsing the value reads it.
fn arn_account(arn: &str) -> String {
    let fields: Vec<&str> = arn.splitn(6, ':').collect();
    assert_eq!(
        fields.len(),
        6,
        "case arn_account({arn:?}): expected a six-field ARN, got {fields:?}"
    );
    fields[4].to_string()
}

/// The key a stored custom domain name is addressed by: its name, and for a PRIVATE record
/// the `domainNameId` that identifies it — the resource portion of its own ARN.
fn domain_name_key(created: &Value, case: &str) -> String {
    let name = string_member(created, "domainName", case);
    match created["domainNameId"].as_str() {
        Some(id) => format!("{name}+{id}"),
        None => name,
    }
}

/// `GetDomainName` for the record `created`, addressed the way its key is spelled: a private
/// record carries a `domainNameId`, so both members address it.
async fn read_back(gateway: &Gateway, created: &Value, case: &str) -> Value {
    let name = string_member(created, "domainName", case);
    let uri = match created["domainNameId"].as_str() {
        Some(id) => format!("/domainnames/{name}?domainNameId={id}"),
        None => format!("/domainnames/{name}"),
    };
    let answer = gateway.call("GET", &uri, None).await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected GetDomainName to answer 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body
}

/// One row of the endpoint-type table: the case, the `endpointConfiguration.types` the
/// create carries (`None` for a request that names none), and the domain name it names.
struct Row {
    case: &'static str,
    types: Option<&'static [&'static str]>,
    domain_name: &'static str,
}

/// Every endpoint type the model declares for a custom domain name
/// (`smithy_query(query="shape", shape="EndpointType")`), plus the request that names none —
/// which the service completes with the edge-optimized default — crossed with the forms a
/// domain name takes.
const ROWS: &[Row] = &[
    Row {
        case: "no endpointConfiguration, the edge-optimized default",
        types: None,
        domain_name: "default.example.com",
    },
    Row {
        case: "an edge-optimized record",
        types: Some(&["EDGE"]),
        domain_name: "edge.example.com",
    },
    Row {
        case: "a regional record",
        types: Some(&["REGIONAL"]),
        domain_name: "regional.example.com",
    },
    Row {
        case: "a private record, which carries a minted domainNameId",
        types: Some(&["PRIVATE"]),
        domain_name: "private.example.com",
    },
    Row {
        case: "a private record carrying a wildcard name",
        types: Some(&["PRIVATE"]),
        domain_name: "*.wildcard.example.net",
    },
    Row {
        case: "a regional record carrying a deeply nested name",
        types: Some(&["REGIONAL"]),
        domain_name: "deeply.nested.api.example.co.uk",
    },
];

/// The create body for a row.
fn request(row: &Row) -> Value {
    match row.types {
        Some(types) => json!({ "endpointConfiguration": { "types": types } }),
        None => json!({}),
    }
}

#[tokio::test]
async fn a_published_domain_name_arn_names_the_owning_account() {
    let gateway = Gateway::new();
    for row in ROWS {
        let created = created_domain(&gateway, row.domain_name, request(row)).await;
        let key = domain_name_key(&created, row.case);
        let expected = published_apigateway_arn(&format!("/domainnames/{key}"));
        let reported = string_member(&created, "domainNameArn", row.case);
        assert_eq!(
            reported, expected,
            "case {:?}: expected CreateDomainName to publish {expected:?}, got {reported:?}",
            row.case
        );
        assert_eq!(
            arn_account(&reported),
            account(),
            "case {:?}: expected the owning account in the ARN's account field, got \
             {reported:?}",
            row.case
        );

        // The reading operations report the very same value: one record, read three ways.
        let read = read_back(&gateway, &created, row.case).await;
        assert_eq!(
            string_member(&read, "domainNameArn", row.case),
            expected,
            "case {:?}: expected GetDomainName to report {expected:?}, got {read:?}",
            row.case
        );
        let listed = gateway.call("GET", "/domainnames?limit=500", None).await;
        assert_eq!(
            listed.status, 200,
            "case {:?}: expected GetDomainNames to answer 200, got {} with {:?}",
            row.case, listed.status, listed.body
        );
        let published: Vec<String> = page_items(&listed.body, row.case)
            .iter()
            .map(|item| string_member(item, "domainNameArn", row.case))
            .collect();
        assert!(
            published.contains(&expected),
            "case {:?}: expected GetDomainNames to report {expected:?}, got {published:?}",
            row.case
        );

        // And the ARN it published resolves the record it was built from, through the reader
        // that addresses one of these records BY ARN.
        let tags = get_tags(&gateway, &expected).await;
        assert_eq!(
            tags.status, 200,
            "case {:?}: expected GetTags({expected:?}) to resolve the record, got {} with \
             {:?}",
            row.case, tags.status, tags.body
        );
    }
}

#[tokio::test]
async fn a_patched_domain_name_still_publishes_the_same_owner_named_arn() {
    let gateway = Gateway::new();
    // A record whose endpoint is in place the moment it is created, so the patch below is
    // the only thing that changes it.
    let created = created_domain(
        &gateway,
        "patched.example.com",
        json!({
            "endpointConfiguration": { "types": ["REGIONAL"] },
            "regionalCertificateName": "initial-regional-certificate",
        }),
    )
    .await;
    let case = "a patched regional record";
    let expected = published_apigateway_arn(&format!(
        "/domainnames/{}",
        domain_name_key(&created, case)
    ));
    let patched = patch(
        &gateway,
        "/domainnames/patched.example.com",
        vec![replace("/regionalCertificateName", "renewed-certificate")],
    )
    .await;
    assert_eq!(
        patched.status, 200,
        "case {case}: expected UpdateDomainName to answer 200, got {} with {:?}",
        patched.status, patched.body
    );
    assert_eq!(
        string_member(&patched.body, "domainNameArn", case),
        expected,
        "case {case}: expected the record's identity to survive the patch as {expected:?}, \
         got {:?}",
        patched.body
    );
}

#[tokio::test]
async fn a_published_access_association_arn_names_the_owning_account() {
    let gateway = Gateway::new();
    // A private custom domain name is the one kind an access association is defined for, and
    // the two widths of the hexadecimal part of a VPC endpoint id come from EC2's own id
    // pattern (`^vpce-([0-9a-f]{8}|[0-9a-f]{17})$`).
    let rows: Vec<(&str, &str, &str)> = vec![
        ("the shorter source id width", "pair-a.example.com", "vpce-0a1b2c3d"),
        (
            "the longer source id width",
            "pair-b.example.com",
            "vpce-0123456789abcdef0",
        ),
        (
            "a wildcard domain name",
            "*.pair.example.net",
            "vpce-00000000000000009",
        ),
    ];

    for (case, domain_name, source) in rows {
        let created = created_domain(
            &gateway,
            domain_name,
            json!({ "endpointConfiguration": { "types": ["PRIVATE"] } }),
        )
        .await;
        let key = domain_name_key(&created, case);
        let domain_arn = string_member(&created, "domainNameArn", case);

        // The create names its domain name by the very ARN the domain name was published
        // under, and reports the association's own ARN under the same owner.
        let answer = create_association(&gateway, association_body(&domain_arn, source)).await;
        assert_eq!(
            answer.status, 201,
            "case {case}: expected CreateDomainNameAccessAssociation to answer 201, got {} \
             with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            string_member(&answer.body, "domainNameArn", case),
            domain_arn,
            "case {case}: expected the domain name it was created against, got {:?}",
            answer.body
        );
        let expected = published_apigateway_arn(&format!(
            "/domainnameaccessassociations/domainname/{key}/vpcesource/{source}"
        ));
        let reported = string_member(&answer.body, "domainNameAccessAssociationArn", case);
        assert_eq!(
            reported, expected,
            "case {case}: expected the pair's own ARN {expected:?}, got {reported:?}"
        );
        assert_eq!(
            arn_account(&reported),
            account(),
            "case {case}: expected the owning account in the ARN's account field, got \
             {reported:?}"
        );

        // The collection reports the same value, and the ARN resolves the record it names.
        let listed = list_associations(&gateway, "limit=500").await;
        assert_eq!(
            listed.status, 200,
            "case {case}: expected GetDomainNameAccessAssociations to answer 200, got {} \
             with {:?}",
            listed.status, listed.body
        );
        let published: Vec<String> = page_items(&listed.body, case)
            .iter()
            .map(|item| string_member(item, "domainNameAccessAssociationArn", case))
            .collect();
        assert!(
            published.contains(&expected),
            "case {case}: expected the collection to report {expected:?}, got {published:?}"
        );
        let tags = get_tags(&gateway, &expected).await;
        assert_eq!(
            tags.status, 200,
            "case {case}: expected GetTags({expected:?}) to resolve the record, got {} with \
             {:?}",
            tags.status, tags.body
        );

        // The two published ARNs name ONE account, which is what a rejection of this pair is
        // decided on: it is the same-account refusal rather than a cross-account rejection,
        // so the record is still the account's afterwards.
        let rejected = gateway
            .call(
                "POST",
                &format!(
                    "/rejectdomainnameaccessassociations\
                     ?domainNameAccessAssociationArn={}&domainNameArn={}",
                    encode_label(&reported),
                    encode_label(&domain_arn)
                ),
                None,
            )
            .await;
        assert_eq!(
            rejected.status, 400,
            "case {case}: expected a pair of published ARNs to be one account, got {} with \
             {:?}",
            rejected.status, rejected.body
        );
    }
}
