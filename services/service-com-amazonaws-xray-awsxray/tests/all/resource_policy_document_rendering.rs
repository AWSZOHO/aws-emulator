// SPDX-License-Identifier: CC0-1.0

//! The SPELLING a stored resource policy is reported in: what `PutResourcePolicy`
//! answers and `ListResourcePolicies` reports for the document a caller submitted.
//!
//! The rule: a service that takes a policy document as a string member reports its own
//! rendering of the policy it stored rather than the bytes the caller submitted — the
//! whitespace between the document's JSON tokens is gone, and an element whose value the
//! IAM JSON policy language types as "String or Array of strings" (a statement's
//! `Action`/`NotAction` and `Resource`/`NotResource`, and the `AWS`/`Service`/`Federated`/
//! `CanonicalUser` lists inside `Principal`/`NotPrincipal`: AWS *IAM JSON policy element
//! reference*) is reported as that STRING where the caller submitted a one-element array
//! holding one string. Everything else is the caller's own data and survives: member
//! order, the `Statement` array itself, every array of two or more, the values a condition
//! key lists, and every byte inside a string literal.
//!
//! The rows below differ along which element carries the one-element array, how many
//! values it holds, where in the document it sits, and how the submitted text is spaced —
//! and each one is put TWICE, so the rendering is also shown to be a fixed point: a caller
//! that puts back the document it read gets the same bytes again.
//!
//! Every case drives the same front door the production router does, exactly as the suite
//! beside it does (`resource_policies.rs`, which owns the storage, limit, revision and
//! refusal rules of these three calls).

use serde_json::{json, Value};

use super::xray_wire::Xray;

/// The URIs of the calls under test, as their own `@http` bindings name them.
const PUT: &str = "/PutResourcePolicy";
const LIST: &str = "/ListResourcePolicies";
const DELETE: &str = "/DeleteResourcePolicy";

/// The document the account's listing reports for `name`, if it holds one.
async fn listed_document(xray: &Xray, name: &str) -> Option<String> {
    let answer = xray.call(LIST, &json!({})).await;
    assert_eq!(
        answer.status, 200,
        "ListResourcePolicies must answer 200, got {answer:?}"
    );
    answer
        .get("ResourcePolicies")
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|policy| policy.get("PolicyName").and_then(Value::as_str) == Some(name))
        .and_then(|policy| {
            policy
                .get("PolicyDocument")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
}

/// Put `document` under `name` and report the document the answer carries.
async fn put_document(xray: &Xray, case: &str, name: &str, document: &str) -> String {
    let answer = xray
        .call(
            PUT,
            &json!({ "PolicyName": name, "PolicyDocument": document }),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: PutResourcePolicy must answer 200, got {answer:?}"
    );
    answer
        .get("ResourcePolicy")
        .get("PolicyDocument")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: the answer must carry the policy document"))
        .to_string()
}

#[tokio::test]
async fn a_stored_policy_is_reported_in_the_services_own_rendering_of_it() {
    let xray = Xray::new();
    // (case, the document the put carries, the document every reader reports)
    let rows: Vec<(&str, &str, &str)> = vec![
        (
            "a one-element Action array is reported as the action",
            r#"{"Version":"2012-10-17","Statement":[{"Sid":"SnsTraceWrite","Effect":"Allow","Principal":{"Service":"sns.amazonaws.com"},"Action":["xray:PutTraceSegments"],"Resource":"*","Condition":{"StringEquals":{"aws:SourceAccount":"000000000000"}}}]}"#,
            r#"{"Version":"2012-10-17","Statement":[{"Sid":"SnsTraceWrite","Effect":"Allow","Principal":{"Service":"sns.amazonaws.com"},"Action":"xray:PutTraceSegments","Resource":"*","Condition":{"StringEquals":{"aws:SourceAccount":"000000000000"}}}]}"#,
        ),
        (
            "an Action array of two stays the array the caller wrote",
            r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"sns.amazonaws.com"},"Action":["xray:PutTraceSegments","xray:PutTelemetryRecords"]}]}"#,
            r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"sns.amazonaws.com"},"Action":["xray:PutTraceSegments","xray:PutTelemetryRecords"]}]}"#,
        ),
        (
            "a one-element Resource array is reported as the resource",
            r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"arn:aws:iam::111111111111:root"},"Action":"xray:GetTraceSummaries","Resource":["*"]}]}"#,
            r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"arn:aws:iam::111111111111:root"},"Action":"xray:GetTraceSummaries","Resource":"*"}]}"#,
        ),
        (
            "a one-element principal list is reported as the principal, per type",
            r#"{"Statement":[{"Effect":"Allow","Principal":{"AWS":["arn:aws:iam::111111111111:root"],"Service":["sns.amazonaws.com"]},"Action":"xray:PutTraceSegments"}]}"#,
            r#"{"Statement":[{"Effect":"Allow","Principal":{"AWS":"arn:aws:iam::111111111111:root","Service":"sns.amazonaws.com"},"Action":"xray:PutTraceSegments"}]}"#,
        ),
        (
            "the complement elements are rendered alike",
            r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","NotPrincipal":{"AWS":["arn:aws:iam::111111111111:root"]},"NotAction":["xray:PutResourcePolicy"],"NotResource":["*"]}]}"#,
            r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","NotPrincipal":{"AWS":"arn:aws:iam::111111111111:root"},"NotAction":"xray:PutResourcePolicy","NotResource":"*"}]}"#,
        ),
        (
            "the one-statement Statement array is NOT collapsed to the statement",
            r#"{"Statement":[{"Effect":"Allow","Principal":{"AWS":"*"},"Action":"xray:PutTelemetryRecords"}]}"#,
            r#"{"Statement":[{"Effect":"Allow","Principal":{"AWS":"*"},"Action":"xray:PutTelemetryRecords"}]}"#,
        ),
        (
            "the whitespace between the document's tokens is gone",
            "{\n  \"Version\": \"2012-10-17\",\n  \"Statement\": [\n    {\n      \"Effect\": \"Allow\",\n      \"Principal\": { \"AWS\": [ \"arn:aws:iam::111111111111:root\" ] },\n      \"Action\": [ \"xray:PutTraceSegments\" ]\n    }\n  ]\n}",
            r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"arn:aws:iam::111111111111:root"},"Action":"xray:PutTraceSegments"}]}"#,
        ),
        (
            "a condition key's values are no such element, and member order is the caller's",
            r#"{"Statement":[{"Effect":"Allow","Principal":{"Service":"sns.amazonaws.com"},"Action":"xray:PutTraceSegments","Condition":{"StringEquals":{"aws:SourceAccount":["000000000000"]}}}],"Version":"2012-10-17"}"#,
            r#"{"Statement":[{"Effect":"Allow","Principal":{"Service":"sns.amazonaws.com"},"Action":"xray:PutTraceSegments","Condition":{"StringEquals":{"aws:SourceAccount":["000000000000"]}}}],"Version":"2012-10-17"}"#,
        ),
        (
            "every byte inside a string literal survives",
            r#"{"Version":"2012-10-17","Statement":[{"Sid":"spaces  and  \"quotes\"","Effect":"Allow","Principal":{"Service":["sns.amazonaws.com"]},"Action":"xray:PutTraceSegments","Condition":{"StringEquals":{"aws:PrincipalTag/team":"sre team ✓"}}}]}"#,
            r#"{"Version":"2012-10-17","Statement":[{"Sid":"spaces  and  \"quotes\"","Effect":"Allow","Principal":{"Service":"sns.amazonaws.com"},"Action":"xray:PutTraceSegments","Condition":{"StringEquals":{"aws:PrincipalTag/team":"sre team ✓"}}}]}"#,
        ),
    ];

    for (index, (case, submitted, expected)) in rows.iter().enumerate() {
        // One name at a time, so the account's five are never the subject here.
        let name = format!("rendering-{index}");

        let answered = put_document(&xray, case, &name, submitted).await;
        assert_eq!(
            &answered, expected,
            "case {case:?}: expected the put to report {expected:?}, got {answered:?}"
        );

        let reported = listed_document(&xray, &name)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: the listing must report the policy"));
        assert_eq!(
            &reported, expected,
            "case {case:?}: expected the listing to report {expected:?}, got {reported:?}"
        );

        // A fixed point: putting back what was read reports the same bytes again.
        let again = put_document(&xray, case, &name, expected).await;
        assert_eq!(
            &again, expected,
            "case {case:?}: expected re-putting the reported document to report \
             {expected:?}, got {again:?}"
        );

        let removed = xray.call(DELETE, &json!({ "PolicyName": name })).await;
        assert_eq!(
            removed.status, 200,
            "case {case:?}: expected the delete to be served, got {removed:?}"
        );
    }
}
