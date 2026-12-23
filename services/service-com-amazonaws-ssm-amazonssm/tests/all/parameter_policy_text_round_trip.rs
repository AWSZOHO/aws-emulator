// SPDX-License-Identifier: CC0-1.0

//! The `PolicyText` every read of a parameter reports for a stored policy: the policy's own
//! JSON text, as the put that stored it wrote it.
//!
//! RULE under test, one level more general than any one document: a `Policies` document is an
//! OPAQUE round-trip value — "one or more policies to apply to a parameter. This operation
//! takes a JSON array"
//! (`smithy_query(query="doc",shape="PutParameterRequest",member="Policies")`), and "the JSON
//! text of the policy"
//! (`smithy_query(query="doc",shape="ParameterInlinePolicy",member="PolicyText")`) is that
//! text — so what a read reports for one policy is the bytes the caller wrote for it, whatever
//! spacing, member order or spelling of a value they used, and in the order the document stated
//! them. Nothing about the text is a serializer's to choose: a client that stores a policy and
//! compares what it reads back byte for byte finds what it sent.
//!
//! The rows differ along what the rule generalises over: the SPELLING of the submitted document
//! (compact, spaced the way a JSON encoder writes it, indented over several lines), the ORDER
//! its members stand in, the form of a value inside it (a timestamp with and without
//! milliseconds, a count as text and as a JSON number), and how many policies one document
//! carries.
//!
//! Every call goes through the front door a client uses — `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body, dispatched by the
//! multi-service router (`OPERATIONS.md`, "Wire protocol") — and BOTH reads that report a
//! version's policies are asserted on, so a listing and a history cannot disagree about the
//! text they report.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, router};

/// Store the policies `texts` state as the `Policies` of a new ADVANCED parameter named `name`,
/// and answer the document exactly as it was submitted.
///
/// The document is assembled from the per-policy texts the row states, so each element's own
/// bytes are known to the assertions: a `Policies` value is "a JSON array" of them.
/// "Standard parameters … can't be configured to use parameter policies"
/// (`smithy_query(query="doc",shape="PutParameterRequest",member="Tier")`), so every put here is
/// an advanced one.
async fn put_with_policies(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    texts: &[&str],
) -> String {
    let document = format!("[{}]", texts.join(","));
    let (status, response) = call(
        router,
        "PutParameter",
        &json!({
            "Name": name,
            "Value": "policy-text",
            "Type": "String",
            "Tier": "Advanced",
            "Policies": &document,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutParameter with {document} must succeed, got {status} {response}"
    );
    document
}

/// The policies `DescribeParameters` reports for `name`.
async fn listed_policies(router: &MultiServiceRouter, case: &str, name: &str) -> Vec<Value> {
    let (status, response) = call(
        router,
        "DescribeParameters",
        &json!({ "ParameterFilters": [{ "Key": "Name", "Values": [name] }] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeParameters must be served, got {status} {response}"
    );
    let parameters = response["Parameters"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        parameters.len(),
        1,
        "case {case:?}: the listing reports the one parameter written, got {response}"
    );
    parameters[0]["Policies"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The policies `GetParameterHistory` reports for the one version of `name`.
async fn history_policies(router: &MultiServiceRouter, case: &str, name: &str) -> Vec<Value> {
    let (status, response) = call(router, "GetParameterHistory", &json!({ "Name": name })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetParameterHistory must be served, got {status} {response}"
    );
    let entries = response["Parameters"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        entries.len(),
        1,
        "case {case:?}: the history reports the one version written, got {response}"
    );
    entries[0]["Policies"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The `PolicyText` of each policy a read reported, in the order it reported them.
fn texts_of(policies: &[Value]) -> Vec<String> {
    policies
        .iter()
        .map(|policy| {
            policy["PolicyText"]
                .as_str()
                .unwrap_or("<unset>")
                .to_string()
        })
        .collect()
}

/// RULE: every read reports each policy's own text, exactly as the put wrote it.
#[tokio::test]
async fn a_read_reports_each_policy_as_the_put_wrote_it() {
    // (case, the name the parameter is written under, the text of each policy the document
    // carries)
    let rows: Vec<(&str, &str, Vec<&str>)> = vec![
        (
            "one policy written compactly",
            "/PolicyText/compact",
            vec![r#"{"Type":"Expiration","Version":"1.0","Attributes":{"Timestamp":"2099-12-31T00:00:00Z"}}"#],
        ),
        (
            "one policy spaced the way a JSON encoder writes it",
            "/PolicyText/spaced",
            vec![r#"{"Type": "Expiration", "Version": "1.0", "Attributes": {"Timestamp": "2099-12-31T00:00:00Z"}}"#],
        ),
        (
            "a timestamp written with milliseconds",
            "/PolicyText/millis",
            vec![r#"{"Type":"Expiration","Version":"1.0","Attributes":{"Timestamp":"2099-12-31T00:00:00.000Z"}}"#],
        ),
        (
            "the members in another order, the attributes first",
            "/PolicyText/reordered",
            vec![r#"{"Attributes":{"Timestamp":"2099-12-31T00:00:00Z"},"Version":"1.0","Type":"Expiration"}"#],
        ),
        (
            "a policy indented over several lines",
            "/PolicyText/indented",
            vec![
                "{\n  \"Type\": \"Expiration\",\n  \"Version\": \"1.0\",\n  \"Attributes\": {\n    \"Timestamp\": \"2099-12-31T00:00:00Z\"\n  }\n}",
            ],
        ),
        (
            "two policies, each reported as its own text in document order",
            "/PolicyText/two",
            vec![
                r#"{"Type":"Expiration","Version":"1.0","Attributes":{"Timestamp":"2099-12-31T00:00:00Z"}}"#,
                r#"{"Type": "ExpirationNotification", "Version": "1.0", "Attributes": {"Before": "1", "Unit": "Days"}}"#,
            ],
        ),
        (
            "a notification whose count is a JSON number rather than text",
            "/PolicyText/number",
            vec![
                r#"{"Type":"Expiration","Version":"1.0","Attributes":{"Timestamp":"2099-12-31T00:00:00Z"}}"#,
                r#"{"Type":"ExpirationNotification","Version":"1.0","Attributes":{"Before":6,"Unit":"Hours"}}"#,
            ],
        ),
        (
            "a no-change notification, whose period the caller stated",
            "/PolicyText/no-change",
            vec![r#"{"Type": "NoChangeNotification", "Version": "1.0", "Attributes": {"After": "2", "Unit": "Days"}}"#],
        ),
    ];

    for (case, name, texts) in rows {
        let router = router();
        let document = put_with_policies(&router, case, name, &texts).await;
        let wanted: Vec<String> = texts.iter().map(|text| (*text).to_string()).collect();

        for (reader, reported) in [
            ("DescribeParameters", listed_policies(&router, case, name).await),
            ("GetParameterHistory", history_policies(&router, case, name).await),
        ] {
            assert_eq!(
                texts_of(&reported),
                wanted,
                "case {case:?}: {reader} reports each policy as the document {document} stated \
                 it, got {reported:?}"
            );
            // The text a read reports IS the policy it reports beside it: the type comes from
            // that very text, so a reader cannot report one policy's text under another's type.
            for policy in &reported {
                let text = policy["PolicyText"].as_str().unwrap_or_default();
                let parsed: Value = serde_json::from_str(text).unwrap_or_else(|_| {
                    panic!("case {case:?}: {reader} reports JSON text, got {policy}")
                });
                assert_eq!(
                    policy["PolicyType"],
                    parsed["Type"],
                    "case {case:?}: {reader} reports the type the policy's own text declares, \
                     got {policy}"
                );
            }
        }
    }
}

/// RULE, for the document a LATER put replaces the set with: what a read reports is the text of
/// the policies in force, not of the ones they replaced — so the round trip follows the store
/// rather than the first write.
#[tokio::test]
async fn a_replacing_put_is_read_back_as_its_own_text() {
    let case = "a put replacing the policy set of a parameter";
    let router = router();
    let name = "/PolicyText/replaced";
    let first = r#"{"Type":"Expiration","Version":"1.0","Attributes":{"Timestamp":"2099-12-31T00:00:00Z"}}"#;
    put_with_policies(&router, case, name, &[first]).await;

    let replacing = r#"{"Type": "Expiration", "Version": "1.0", "Attributes": {"Timestamp": "2098-06-30T12:00:00Z"}}"#;
    let (status, response) = call(
        &router,
        "PutParameter",
        &json!({
            "Name": name,
            "Value": "policy-text-again",
            "Type": "String",
            "Tier": "Advanced",
            "Overwrite": true,
            "Policies": format!("[{replacing}]"),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the replacing put must succeed, got {status} {response}"
    );

    let reported = listed_policies(&router, case, name).await;
    assert_eq!(
        texts_of(&reported),
        vec![replacing.to_string()],
        "case {case:?}: the listing reports the document in force, got {reported:?}"
    );

    // The version the first put wrote keeps its own document: a history entry reports the
    // policies THAT version was stored with.
    let (status, history) = call(&router, "GetParameterHistory", &json!({ "Name": name })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the history must be served, got {status} {history}"
    );
    let entries = history["Parameters"].as_array().cloned().unwrap_or_default();
    let per_version: Vec<Vec<String>> = entries
        .iter()
        .map(|entry| {
            texts_of(&entry["Policies"].as_array().cloned().unwrap_or_default())
        })
        .collect();
    assert_eq!(
        per_version,
        vec![vec![first.to_string()], vec![replacing.to_string()]],
        "case {case:?}: each version reports the policies its own put stored, got {history}"
    );
}
