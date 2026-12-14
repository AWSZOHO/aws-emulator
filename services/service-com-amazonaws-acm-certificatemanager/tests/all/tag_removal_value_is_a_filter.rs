// SPDX-License-Identifier: CC0-1.0

//! What the VALUE half of a pair means on ACM's certificate tag-REMOVAL path, end to
//! end over the wire (`POST /`, `X-Amz-Target: CertificateManager.<Op>`, awsJson1_1),
//! read back through `ListTagsForCertificate`.
//!
//! RULE under test: on `RemoveTagsFromCertificate` the value a pair carries is only a
//! FILTER over the stored map — "If you specify a value, the tag is removed only if it
//! is associated with the specified value"
//! (`smithy_query(query="doc", shape="com.amazonaws.acm#RemoveTagsFromCertificate")`) —
//! and is never written anywhere, so the reserved-`aws:` screen, which is about what a
//! caller may STORE ("you cannot specify a tag value that begins with aws:",
//! `InvalidTagException` doc), does not apply to it: such a request is served HTTP 200
//! with an empty body, dropping the pairs it matches and leaving the rest. The KEY half
//! is what identifies a tag Amazon Web Services owns, so a key in the reserved namespace
//! stays refused here, and both halves stay refused on the paths that STORE tags.
//!
//! The table spans what the rule generalises over: the bare reserved prefix as a value,
//! a service-qualified one, a long one, a reserved value beside pairs that do match, a
//! reserved value on a key the certificate does not carry, and several reserved values
//! at once — each over a certificate carrying a tag set the request must leave intact
//! except for the pairs it matches.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::certificate_lifecycle::{call, error_code, error_message, request_certificate, router};

/// The prefix Amazon Web Services reserves for its own tags, as `InvalidTagException`
/// names it ("you cannot specify a tag value that begins with aws:").
const RESERVED_PREFIX: &str = "aws:";

/// The sentence ACM reports for a tag naming the reserved namespace, with the half of
/// the pair that carried it and that half's text quoted.
fn reserved_message(half: &str, offending: &str) -> String {
    format!(
        "Invalid Tag {half}: \"{offending}\". AWS internal tags cannot be changed with this API."
    )
}

/// A certificate carrying `tags`, created and tagged through the wire.
async fn tagged_certificate(
    router: &MultiServiceRouter,
    case: &str,
    domain: &str,
    tags: &[(&str, &str)],
) -> String {
    let arn = request_certificate(
        router,
        &json!({ "DomainName": domain, "ValidationMethod": "DNS" }),
    )
    .await;
    let body = Value::Array(
        tags.iter()
            .map(|(key, value)| json!({ "Key": key, "Value": value }))
            .collect(),
    );
    let (status, response) = call(
        router,
        "AddTagsToCertificate",
        &json!({ "CertificateArn": &arn, "Tags": body }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case}: seeding the certificate's tags must succeed, got {status} {response}"
    );
    arn
}

/// The certificate's stored tags as sorted `(key, value)` pairs, read back through
/// `ListTagsForCertificate`.
async fn stored_tags(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
) -> Vec<(String, String)> {
    let (status, response) = call(
        router,
        "ListTagsForCertificate",
        &json!({ "CertificateArn": arn }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case}: ListTagsForCertificate must succeed, got {status} {response}"
    );
    let mut pairs: Vec<(String, String)> = response["Tags"]
        .as_array()
        .map(|tags| {
            tags.iter()
                .map(|tag| {
                    (
                        tag["Key"].as_str().unwrap_or_default().to_string(),
                        tag["Value"].as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    pairs.sort();
    pairs
}

/// `(key, value)` pairs sorted the way [`stored_tags`] reports them.
fn expect(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut expected: Vec<(String, String)> = pairs
        .iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect();
    expected.sort();
    expected
}

/// The tag set every row of the table starts from.
const SEED: &[(&str, &str)] = &[
    ("env", "dev"),
    ("team", "platform"),
    ("owner", "certificates"),
];

/// One row of the filter table: what it exercises, the `Tags` the removal request
/// names, and the pairs the certificate must carry afterwards.
type FilterCase = (&'static str, Value, Vec<(String, String)>);

/// RULE: a removal request whose pairs carry values in the reserved namespace is served
/// with HTTP 200 and an empty body — the value only selects what to drop, so such a pair
/// matches nothing and removes nothing, while every other pair of the same request is
/// applied as usual.
#[tokio::test]
async fn a_reserved_value_on_the_removal_path_is_served_as_a_filter_that_matches_nothing() {
    let router = router();

    // Rows differ along the form of the reserved value, how many pairs carry one, which
    // key they sit on, and what else the same request asks to remove.
    let long_reserved = format!("{RESERVED_PREFIX}{}", "z".repeat(120));
    let rows: Vec<FilterCase> = vec![
        (
            "the bare reserved prefix as a value on a stored key",
            json!([{ "Key": "team", "Value": RESERVED_PREFIX }]),
            expect(SEED),
        ),
        (
            "a service-qualified reserved value on a stored key",
            json!([{ "Key": "env", "Value": "aws:cloudformation:stack-name" }]),
            expect(SEED),
        ),
        (
            "a long reserved value on a stored key",
            json!([{ "Key": "owner", "Value": long_reserved }]),
            expect(SEED),
        ),
        (
            "a reserved value on a key the certificate does not carry",
            json!([{ "Key": "absent", "Value": "aws:internal" }]),
            expect(SEED),
        ),
        (
            "two reserved values at once",
            json!([
                { "Key": "env", "Value": "aws:one" },
                { "Key": "team", "Value": "aws:two" },
            ]),
            expect(SEED),
        ),
        (
            "a reserved value beside a pair that does match",
            json!([
                { "Key": "env", "Value": "aws:internal" },
                { "Key": "team", "Value": "platform" },
            ]),
            expect(&[("env", "dev"), ("owner", "certificates")]),
        ),
        (
            "a reserved value beside a key named without one",
            json!([
                { "Key": "team", "Value": "aws:internal" },
                { "Key": "owner" },
            ]),
            expect(&[("env", "dev"), ("team", "platform")]),
        ),
    ];

    for (index, (case, tags, expected)) in rows.into_iter().enumerate() {
        let arn = tagged_certificate(
            &router,
            case,
            &format!("filter{index}.probe-domain.net"),
            SEED,
        )
        .await;

        let (status, response) = call(
            &router,
            "RemoveTagsFromCertificate",
            &json!({ "CertificateArn": &arn, "Tags": tags }),
        )
        .await;
        assert_eq!(
            (status, &response),
            (200, &json!({})),
            "case {case}: the removal must be served with an empty body, got {status} {response}"
        );

        let actual = stored_tags(&router, case, &arn).await;
        assert_eq!(
            actual, expected,
            "case {case}: expected the stored tags {expected:?}, got {actual:?}"
        );

        // Idempotence: the same request again is served and leaves the same map.
        let (status, response) = call(
            &router,
            "RemoveTagsFromCertificate",
            &json!({ "CertificateArn": &arn, "Tags": tags }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case}: a repeated removal must be served, got {status} {response}"
        );
        let repeated = stored_tags(&router, case, &arn).await;
        assert_eq!(
            repeated, expected,
            "case {case}: expected a repeated removal to leave {expected:?}, got {repeated:?}"
        );
    }
}

/// RULE, from the other side: the screen is about what a caller may STORE, so the same
/// value is refused by the operations that write it, and the KEY half — which is what
/// identifies a tag Amazon Web Services owns — is refused on the removal path too.
#[tokio::test]
async fn the_reserved_namespace_still_refuses_a_stored_value_and_a_named_key() {
    let router = router();
    let arn = tagged_certificate(
        &router,
        "the reserved namespace",
        "reserved.probe-domain.net",
        SEED,
    )
    .await;
    let before = stored_tags(&router, "the reserved namespace", &arn).await;

    // Rows: the operation, the `Tags` it is handed, and the half of the pair the
    // refusal must quote.
    let rows: &[(&str, &str, Value, &str, &str)] = &[
        (
            "a reserved value on the path that stores tags",
            "AddTagsToCertificate",
            json!([{ "Key": "probe", "Value": "aws:internal" }]),
            "Value",
            "aws:internal",
        ),
        (
            "a reserved value beside an allowed pair, on the path that stores tags",
            "AddTagsToCertificate",
            json!([
                { "Key": "probe", "Value": "allowed" },
                { "Key": "other", "Value": "aws:cloudformation:stack-id" },
            ]),
            "Value",
            "aws:cloudformation:stack-id",
        ),
        (
            "a reserved key on the path that stores tags",
            "AddTagsToCertificate",
            json!([{ "Key": "aws:internal", "Value": "x" }]),
            "Key",
            "aws:internal",
        ),
        (
            "a reserved key named for removal",
            "RemoveTagsFromCertificate",
            json!([{ "Key": "aws:internal" }]),
            "Key",
            "aws:internal",
        ),
        (
            "a reserved key named for removal beside a removable pair",
            "RemoveTagsFromCertificate",
            json!([{ "Key": "env" }, { "Key": "aws:cloudformation:stack-name" }]),
            "Key",
            "aws:cloudformation:stack-name",
        ),
    ];

    for (case, operation, tags, half, offending) in rows {
        let (status, response) = call(
            &router,
            operation,
            &json!({ "CertificateArn": &arn, "Tags": tags }),
        )
        .await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "InvalidTagException"),
            "case {case}: expected 400 InvalidTagException, got {status} {response}"
        );
        let message = error_message(&response);
        assert_eq!(
            message,
            reserved_message(half, offending),
            "case {case}: expected the refusal to quote the {half} half, got {message:?}"
        );

        let after = stored_tags(&router, case, &arn).await;
        assert_eq!(
            after, before,
            "case {case}: a refused request must leave the stored tags {before:?}, got {after:?}"
        );
    }
}
