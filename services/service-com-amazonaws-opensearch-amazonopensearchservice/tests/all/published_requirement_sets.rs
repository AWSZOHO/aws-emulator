// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH requirements a constraint refusal states, and how it quotes
//! the expression among them.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a renderer returns. The harness comes from [`super::domain_lifecycle`]
//! and the dissociate request helper from [`super::package_dissociation`]; this suite adds
//! no second copy of either.
//!
//! The rule under test, which holds for every member of every operation rather than for the
//! ones a report cited: a constraint clause states the requirement set the API PUBLISHES for
//! the member's shape — a collection member's clause the element shape's whole set, the
//! requirements a value satisfied as much as the one it broke — and quotes each `@pattern`
//! requirement as the API publishes that expression, which for part of this surface is the
//! model's text with its whole-value anchors.
//!
//! So the assertions span a SET of inputs: a scalar member whose published expression carries
//! the anchors, over values outside it in different ways — including one the UNANCHORED form
//! of that expression would admit, which is what the anchors are load-bearing for — the
//! collection members of two operations whose element shapes publish bounds the model
//! declares none of, over one and over several offending elements and at more than one filter
//! position, and values each member admits, which are not refused at all.

use serde_json::{json, Value};

use super::domain_lifecycle::{error_code, Answer, Emulator, PREFIX};
use super::package_dissociation::dissociate_many;

/// A published engine release, so a listing a row drives is answered rather than refused for
/// the version it named.
const PUBLISHED_VERSION: &str = "OpenSearch_2.19";

/// The expression the API publishes for an instance type, as this model declares it
/// (`smithy_query(query="shape",shape="InstanceTypeString")`), anchors included.
const INSTANCE_TYPE_PATTERN: &str = r"^.*\..*\.search$";

/// The whole requirement set the API publishes for a PACKAGE id, as one clause states it.
///
/// The expression is the model's (`smithy_query(query="shape",shape="PackageID")`); the
/// length bounds are the ones the API publishes for that shape, which this model declares
/// none of.
const PACKAGE_ID_SET: &str = "Member must satisfy constraint: [Member must have length less \
                              than or equal to 70, Member must have length greater than or \
                              equal to 1, Member must satisfy regular expression pattern: \
                              ^([FG][0-9]+)$|^(pkg-[a-f0-9]+)$]";

/// The whole requirement set the API publishes for one VALUE of a package listing's filter,
/// as one clause states it.
///
/// The expression is the model's
/// (`smithy_query(query="shape",shape="DescribePackagesFilterValue")`), quoted with the
/// anchors the API publishes it with; the length bounds and the closing not-null requirement
/// are the ones the API publishes for that shape, which this model declares none of.
const PACKAGE_FILTER_VALUE_SET: &str =
    "Member must satisfy constraint: [Member must have length less than or equal to 256, \
     Member must have length greater than or equal to 3, Member must satisfy regular \
     expression pattern: ^[0-9a-zA-Z\\*\\.\\_\\\\\\/\\?-]+$, Member must not be null]";

/// A `DomainName` the member admits, so a row about the package list is refused about that
/// list and nothing else.
const DOMAIN: &str = "published-set-probe";

/// `ListInstanceTypeDetails`: `GET /2021-01-01/opensearch/instanceTypeDetails/{EngineVersion}`,
/// with `query` as its query string.
async fn list_instance_types(emulator: &Emulator, query: &str) -> Answer {
    let uri = match query.is_empty() {
        true => format!("{PREFIX}/opensearch/instanceTypeDetails/{PUBLISHED_VERSION}"),
        false => {
            format!("{PREFIX}/opensearch/instanceTypeDetails/{PUBLISHED_VERSION}?{query}")
        }
    };
    emulator.call("GET", &uri, None).await
}

/// `DescribePackages`: `POST /2021-01-01/packages/describe`.
async fn describe_packages(emulator: &Emulator, body: Value) -> Answer {
    emulator
        .call("POST", &format!("{PREFIX}/packages/describe"), Some(body))
        .await
}

/// The `message` of a refusal, with the case named on failure.
fn message(answer: &Answer, case: &str) -> String {
    answer.body["message"]
        .as_str()
        .or_else(|| answer.body["Message"].as_str())
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a refusal message, got {:?}", answer.body)
        })
        .to_owned()
}

/// Assert that `answer` is the `ValidationException` stating `expected`.
fn assert_refused(answer: &Answer, case: &str, expected: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected 400, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        error_code(answer),
        "ValidationException",
        "case {case:?}: expected ValidationException, got {:?}",
        answer.body
    );
    let stated = message(answer, case);
    assert_eq!(
        stated, expected,
        "case {case:?}: expected {expected:?}, got {stated:?}"
    );
}

#[tokio::test]
async fn a_pattern_clause_quotes_the_expression_the_api_publishes() {
    let emulator = Emulator::new();

    // Each row is an instance type outside the published expression in a different way: the
    // legacy engine's own suffix, a value carrying the published fragment and then more
    // (which the expression WITHOUT its anchors admits, so this row is what pins the
    // anchors), the fragment at the START of the value, and a value whose suffix differs
    // only in case.
    let rows: [(&str, &str); 4] = [
        ("the legacy engine's suffix", "t3.small.elasticsearch"),
        ("the published fragment with more behind it", "t3.small.search.extra"),
        ("the published fragment at the front", "t3.small.search-probe"),
        ("the suffix in another case", "M5.LARGE.SEARCH"),
    ];

    for (case, instance_type) in rows {
        let answer = list_instance_types(&emulator, &format!("instanceType={instance_type}")).await;
        let expected = format!(
            "1 validation error detected: Value '{instance_type}' at 'instanceType' failed to \
             satisfy constraint: Member must satisfy regular expression pattern: \
             {INSTANCE_TYPE_PATTERN}"
        );
        assert_refused(&answer, case, &expected);
    }

    // The other half of the rule: a value the published expression admits is answered, so
    // what the clause quotes describes the class the service actually holds the member to.
    // Naming an instance type asks for that type's Availability Zone information, so the
    // narrowed view enables the flag that reports it.
    for instance_type in ["m5.large.search", "ultrawarm1.medium.search"] {
        let answer = list_instance_types(
            &emulator,
            &format!("instanceType={instance_type}&retrieveAZs=true"),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {instance_type:?}: expected the narrowed listing to be answered, got {} \
             with {:?}",
            answer.status, answer.body
        );
    }
}

#[tokio::test]
async fn a_collection_clause_states_its_element_shapes_whole_published_set() {
    let emulator = Emulator::new();

    // (case, the request body, the whole message the refusal must state). The rows differ
    // along what the rule generalises over: which operation's collection member carries the
    // value, which requirement of the element shape the value breaks, how many elements
    // offend, whether a valid element sits beside them, and which position in the enclosing
    // list the offending filter sits at.
    let rows: Vec<(&str, Value, String)> = vec![
        (
            "a package id outside its expression",
            json!({ "DomainName": DOMAIN, "PackageList": ["f00000000"] }),
            format!(
                "1 validation error detected: Value '[f00000000]' at 'packageList' failed to \
                 satisfy constraint: {PACKAGE_ID_SET}"
            ),
        ),
        (
            "two package ids outside their expression",
            json!({ "DomainName": DOMAIN, "PackageList": ["f00000000", "PKG-ABC"] }),
            format!(
                "1 validation error detected: Value '[f00000000, PKG-ABC]' at 'packageList' \
                 failed to satisfy constraint: {PACKAGE_ID_SET}"
            ),
        ),
        (
            "an offending package id beside a well-formed one",
            json!({ "DomainName": DOMAIN, "PackageList": ["pkg-0123456789abcdef", "nope"] }),
            format!(
                "1 validation error detected: Value '[nope]' at 'packageList' failed to \
                 satisfy constraint: {PACKAGE_ID_SET}"
            ),
        ),
    ];

    for (case, body, expected) in rows {
        let answer = dissociate_many(&emulator, body).await;
        assert_refused(&answer, case, &expected);
    }

    // The same rule on a second operation, over a second element shape whose published set
    // the model declares no part of.
    let filter_rows: Vec<(&str, Value, String)> = vec![
        (
            "a filter value carrying a character the class excludes",
            json!({ "Filters": [{ "Name": "PackageID", "Value": ["probe-pkg#x"] }] }),
            format!(
                "1 validation error detected: Value '[probe-pkg#x]' at 'filters.1.member.value' \
                 failed to satisfy constraint: {PACKAGE_FILTER_VALUE_SET}"
            ),
        ),
        (
            "two offending values in one filter",
            json!({ "Filters": [{ "Name": "PackageName", "Value": ["a#b", "c d"] }] }),
            format!(
                "1 validation error detected: Value '[a#b, c d]' at 'filters.1.member.value' \
                 failed to satisfy constraint: {PACKAGE_FILTER_VALUE_SET}"
            ),
        ),
        (
            "the offending filter at the second position",
            json!({
                "Filters": [
                    { "Name": "PackageID", "Value": ["pkg-abc"] },
                    { "Name": "PackageName", "Value": ["bad name"] },
                ],
            }),
            format!(
                "1 validation error detected: Value '[bad name]' at 'filters.2.member.value' \
                 failed to satisfy constraint: {PACKAGE_FILTER_VALUE_SET}"
            ),
        ),
    ];

    for (case, body, expected) in filter_rows {
        let answer = describe_packages(&emulator, body).await;
        assert_refused(&answer, case, &expected);
    }
}

#[tokio::test]
async fn a_collection_every_element_satisfies_is_not_refused_as_invalid_input() {
    let emulator = Emulator::new();

    // Each row is a filter whose every value the element shape admits, spanning the class it
    // describes: letters and digits, the wildcard, the separators it carries, and several
    // values together.
    let rows: Vec<(&str, Value)> = vec![
        ("letters and digits", json!(["probe1"])),
        ("the wildcard", json!(["pkg-*"])),
        ("the separators the class carries", json!(["a.b_c/d?e-f"])),
        ("several admitted values", json!(["probe1", "pkg-*"])),
    ];

    for (case, values) in rows {
        let answer = describe_packages(
            &emulator,
            json!({ "Filters": [{ "Name": "PackageName", "Value": values }] }),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: a filter every value of which satisfies its shape must not be \
             refused as invalid input, got {} with {:?}",
            answer.status, answer.body
        );
    }
}
