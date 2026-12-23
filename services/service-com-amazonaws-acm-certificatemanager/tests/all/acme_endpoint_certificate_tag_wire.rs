// SPDX-License-Identifier: CC0-1.0

//! The WIRE form of an ACME endpoint's certificate tag list (`POST /`,
//! `X-Amz-Target: CertificateManager.<Op>`, awsJson1_1).
//!
//! RULE: every `Tag` the emulator serializes inside an ACME endpoint record's
//! `CertificateTags` carries the AWS JSON shape discriminator — the member `__type` whose
//! value is the serialized structure's shape name — beside the structure's own `Key` and
//! `Value`, for every element of a list of any length the member admits and in every
//! projection of that record.
//!
//! The model declares no member for the discriminator (`com.amazonaws.acm#Tag` has `Key`
//! and `Value` alone, `smithy_query(query="shape", shape="com.amazonaws.acm#Tag")`): it is
//! a fact of the protocol the response is served in, so its value is fixed by the shape
//! being serialized while `Key` and `Value` come from the request and the store. A client
//! that deserializes the document with a discriminator-aware decoder, or routes on
//! `__type`, otherwise sees an untyped object where AWS sends a `Tag`.
//!
//! The table below spans what the rule generalises over — the length of the list (its
//! modelled minimum of 1, a middling count, and its modelled maximum of 50), and the form
//! of the pair inside it (an empty value, a key and a value at their modelled length
//! bounds, non-ASCII text) — and both projections of the record read it back
//! (`DescribeAcmeEndpoint`'s `AcmeEndpoint` and `ListAcmeEndpoints`'
//! `AcmeEndpointSummary`), through operations other than the one that wrote it.
//!
//! The last test pins the SCOPE: the discriminator belongs to the certificate tag list of
//! an ACME endpoint's projections, so the endpoint's own resource tags — a different
//! member, read through `ListTagsForResource` — keep the two members the model declares.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::acme_endpoint_lifecycle::{create_endpoint, describe_endpoint, AUTHORIZATION_BEHAVIORS};
use crate::certificate_lifecycle::{call, router};

/// The value the discriminator carries for a certificate tag: the name of the structure
/// being serialized (`com.amazonaws.acm#Tag`, so `Tag`).
const TAG_SHAPE_NAME: &str = "Tag";

/// Every member a serialized certificate tag carries: the discriminator, plus the two the
/// model declares (`smithy_query(query="shape", shape="com.amazonaws.acm#Tag")`).
const TAG_WIRE_MEMBERS: &[&str] = &["__type", "Key", "Value"];

/// One case: what it exercises, and the `(key, value)` pairs its `CertificateTags` carry.
type TagListCase = (String, Vec<(String, String)>);

/// A `CreateAcmeEndpoint` body carrying `tags` as its `CertificateTags`.
fn create_body(tags: &[(String, String)]) -> Value {
    let certificate_tags: Vec<Value> = tags
        .iter()
        .map(|(key, value)| json!({ "Key": key, "Value": value }))
        .collect();
    json!({
        "AuthorizationBehavior": AUTHORIZATION_BEHAVIORS[0],
        "Contact": "REQUIRED",
        "CertificateAuthority": { "PublicCertificateAuthority": {} },
        "CertificateTags": certificate_tags,
    })
}

/// The rows of the table: tag lists differing in length and in the form of the pairs they
/// hold. The length bounds are `TagList`'s own (`@length` 1..50) and the pair's are
/// `TagKey`'s (1..128) and `TagValue`'s (max 256)
/// (`smithy_query(query="shape", shape="com.amazonaws.acm#TagList")` and
/// `smithy_query(query="shape", shape="com.amazonaws.acm#Tag")`).
fn tag_list_cases() -> Vec<TagListCase> {
    let pair = |key: &str, value: &str| (key.to_string(), value.to_string());
    vec![
        (
            "one tag, TagList's minimum length".to_string(),
            vec![pair("cost-center", "platform")],
        ),
        (
            "a key at TagKey's maximum length".to_string(),
            vec![pair(&"k".repeat(128), "at-the-key-bound")],
        ),
        (
            "a value at TagValue's maximum length".to_string(),
            vec![pair("long-value", &"v".repeat(256))],
        ),
        (
            "an empty value, which TagValue admits".to_string(),
            vec![pair("team", "")],
        ),
        (
            "non-ASCII key and value".to_string(),
            vec![pair("環境", "本番"), pair("propriétaire", "équipe-sécurité")],
        ),
        (
            "fifty tags, TagList's maximum length".to_string(),
            (1..=50)
                .map(|index| pair(&format!("cost-center-{index:02}"), &format!("team-{index:02}")))
                .collect(),
        ),
    ]
}

/// The certificate tags of `tags` as `(discriminator, key, value, member names)` per
/// element, sorted by key so a projection's own ordering is not what is asserted.
fn wire_tags(case: &str, tags: &Value) -> Vec<(String, String, String, Vec<String>)> {
    let mut reported: Vec<(String, String, String, Vec<String>)> = tags
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a CertificateTags list, got {tags}"))
        .iter()
        .map(|tag| {
            let object = tag.as_object().unwrap_or_else(|| {
                panic!("case {case:?}: expected a Tag structure, got {tag}")
            });
            let mut members: Vec<String> = object.keys().cloned().collect();
            members.sort();
            (
                tag["__type"].as_str().unwrap_or_default().to_string(),
                tag["Key"].as_str().unwrap_or_default().to_string(),
                tag["Value"].as_str().unwrap_or_default().to_string(),
                members,
            )
        })
        .collect();
    reported.sort();
    reported
}

/// What every element of the list for `tags` must report, in the same shape
/// [`wire_tags`] reports it.
fn expected_wire_tags(tags: &[(String, String)]) -> Vec<(String, String, String, Vec<String>)> {
    let mut members: Vec<String> = TAG_WIRE_MEMBERS.iter().map(|m| m.to_string()).collect();
    members.sort();
    let mut expected: Vec<(String, String, String, Vec<String>)> = tags
        .iter()
        .map(|(key, value)| {
            (
                TAG_SHAPE_NAME.to_string(),
                key.clone(),
                value.clone(),
                members.clone(),
            )
        })
        .collect();
    expected.sort();
    expected
}

/// The `AcmeEndpointSummary` `ListAcmeEndpoints` reports for `arn`.
async fn summary_of(router: &MultiServiceRouter, case: &str, arn: &str) -> Value {
    let (status, response) = call(router, "ListAcmeEndpoints", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListAcmeEndpoints must succeed, got {status} {response}"
    );
    response["AcmeEndpoints"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected an AcmeEndpoints list, got {response}"))
        .iter()
        .find(|summary| summary["AcmeEndpointArn"].as_str() == Some(arn))
        .unwrap_or_else(|| panic!("case {case:?}: no summary for {arn} in {response}"))
        .clone()
}

/// RULE: every element of `AcmeEndpoint$CertificateTags` carries `__type` naming the
/// `Tag` structure beside the key and value the create stored, whatever the length of the
/// list and the form of the pairs in it.
#[tokio::test]
async fn described_certificate_tags_carry_the_shape_discriminator() {
    let router = router();

    for (case, tags) in tag_list_cases() {
        let arn = create_endpoint(&router, &case, &create_body(&tags)).await;
        let endpoint = describe_endpoint(&router, &case, &arn).await;
        let reported = wire_tags(&case, &endpoint["CertificateTags"]);
        assert_eq!(
            reported,
            expected_wire_tags(&tags),
            "case {case:?}: expected every certificate tag to carry __type {TAG_SHAPE_NAME:?} \
             beside its Key and Value, got {reported:?}"
        );
    }
}

/// RULE: the discriminator is a property of the record's projection, not of one
/// operation, so the summary `ListAcmeEndpoints` reports carries the same tag list the
/// detail does — element for element, member for member.
#[tokio::test]
async fn listed_certificate_tags_carry_the_same_discriminator() {
    let router = router();

    for (case, tags) in tag_list_cases() {
        let arn = create_endpoint(&router, &case, &create_body(&tags)).await;
        let summary = summary_of(&router, &case, &arn).await;
        let reported = wire_tags(&case, &summary["CertificateTags"]);
        assert_eq!(
            reported,
            expected_wire_tags(&tags),
            "case {case:?}: expected the listed summary to carry the same discriminated \
             tag list, got {reported:?}"
        );

        let endpoint = describe_endpoint(&router, &case, &arn).await;
        assert_eq!(
            summary["CertificateTags"], endpoint["CertificateTags"],
            "case {case:?}: expected one endpoint to report one tag list however it is \
             read, got {} listed and {} described",
            summary["CertificateTags"], endpoint["CertificateTags"]
        );
    }
}

/// RULE (the scope of the one above): the discriminator is carried by the certificate tag
/// list of an ACME endpoint's projections. The endpoint's OWN resource tags are a
/// different member, read through `ListTagsForResource`, and carry exactly the two members
/// the `Tag` structure declares.
#[tokio::test]
async fn resource_tags_carry_the_members_the_model_declares() {
    let router = router();
    let case = "an endpoint tagged on creation";

    let mut body = create_body(&[("cost-center".to_string(), "platform".to_string())]);
    body["Tags"] = json!([{ "Key": "owner", "Value": "platform" }]);
    let arn = create_endpoint(&router, case, &body).await;

    let (status, response) = call(&router, "ListTagsForResource", &json!({ "ResourceArn": arn })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListTagsForResource must succeed, got {status} {response}"
    );
    assert_eq!(
        response["Tags"],
        json!([{ "Key": "owner", "Value": "platform" }]),
        "case {case:?}: expected the resource's own tags to carry Key and Value alone, \
         got {response}"
    );
}
