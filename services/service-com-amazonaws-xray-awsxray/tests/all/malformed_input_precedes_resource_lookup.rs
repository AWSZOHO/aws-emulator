// SPDX-License-Identifier: CC0-1.0

//! What X-Ray judges about the VALUES a request carries, and that it judges them
//! BEFORE it resolves the resource they name — end to end over the wire (the
//! shared harness in [`super::xray_wire`]), so every assertion is about an HTTP
//! response rather than internal state.
//!
//! One rule, in the four shapes this service's surface gives it: a value that
//! could never have named what the request asks for is refused as malformed
//! input, in the words AWS states for that input class, before the store is
//! consulted — so a client can tell an input it must fix from a resource it may
//! create. The classes, each checked over a table whose rows differ along what
//! the rule generalises over:
//!
//! * a `ResourceARN` that is not written in ARN form at all is refused
//!   `InvalidRequestException` (400) with the fixed
//!   [`INVALID_ARN_FORMAT_MESSAGE`], on every operation of the tagging surface,
//!   while an ARN-shaped value of this region keeps the missing-resource class
//!   (`ResourceNotFoundException`, 404);
//! * a `TraceId` whose unique field is not written in lower-case hexadecimal
//!   names no trace this service could hold and is refused by every read that
//!   takes a trace-id list, in that read's own words, while the id's TIME field
//!   is read as a hexadecimal number and so admits either case;
//! * a `PolicyName` outside the ASCII word class its modelled `@pattern` states
//!   is refused in the constraint envelope naming the member and quoting that
//!   expression, on every operation that takes one, where an ASCII name the
//!   account does not hold reaches the lookup and is answered by it;
//! * a `NextToken` handed to a read that serves no pagination is refused in that
//!   read's own words even when the resource it names does not exist, which is
//!   what shows the parameter is judged first.
//!
//! The fifth shape is the `RetrievalToken` the retrieval surface takes, whose
//! refusal is worded per operation: the rows here check the sentence each
//! operation states for a value of the token alphabet that does not verify, and
//! the sibling suites sweep the classes themselves
//! ([`super::malformed_retrieval_token_message`],
//! [`super::retrieval_token_exact_byte_integrity`]).

use serde_json::{json, Value};

use service_com_amazonaws_xray_awsxray::ops::get_insight::INSIGHT_NOT_FOUND;
use service_com_amazonaws_xray_awsxray::ops::get_trace_graph::TRACE_ID_NOT_FOUND;
use service_com_amazonaws_xray_awsxray::state::{
    is_trace_id, malformed_trace_id_message, no_such_policy_message, retrieval_token_check,
    EXECUTION_ID_MEMBER, INVALID_ARN_FORMAT_MESSAGE, INVALID_TRACE_ID_MESSAGE,
    PARAMETER_PAGINATION_UNSUPPORTED_MESSAGE, RETRIEVAL_TOKEN_HEX_DIGITS, RETRIEVAL_TOKEN_MEMBER,
};

use super::xray_wire::{Xray, DEFAULT_REGION};

/// Now, in the epoch seconds every instant on this wire travels as.
fn now() -> f64 {
    service_com_amazonaws_xray_awsxray::state::now_epoch_seconds().floor()
}

// =============================================================================
// 1. A `ResourceARN` is judged for its FORM before the resource is looked up
// =============================================================================

/// Every operation of the tagging surface, with the body each needs to reach its
/// `ResourceARN` check (`smithy_query(query="operation",operation="TagResource,
/// UntagResource,ListTagsForResource")`).
fn tagging_calls(arn: &str) -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "TagResource",
            "/TagResource",
            json!({"ResourceARN": arn, "Tags": [{"Key": "Stage", "Value": "Production"}]}),
        ),
        (
            "UntagResource",
            "/UntagResource",
            json!({"ResourceARN": arn, "TagKeys": ["Stage"]}),
        ),
        (
            "ListTagsForResource",
            "/ListTagsForResource",
            json!({"ResourceARN": arn}),
        ),
    ]
}

#[tokio::test]
async fn a_resource_arn_that_is_no_arn_is_refused_for_its_form_before_any_lookup() {
    let xray = Xray::new();

    // Rows differ in HOW the value misses the six colon-delimited fields an ARN
    // is written in: a single character, prose, a path, the scheme alone, and an
    // ARN truncated after each of its fields in turn. `AmazonResourceName` is
    // modelled `@length` 1..1011 with no `@pattern`
    // (`smithy_query(query="shape",shape="AmazonResourceName")`), so every row
    // reaches the handler rather than the request layer.
    let malformed: Vec<(&str, String)> = vec![
        ("one character, the shortest the model allows", "g".to_string()),
        ("prose", "not-an-arn".to_string()),
        ("a resource path", "/aws/xray/group/orders".to_string()),
        ("a group name alone", "orders".to_string()),
        ("the scheme alone", "arn".to_string()),
        ("the scheme and a colon", "arn:".to_string()),
        ("a partition and no more", "arn:aws".to_string()),
        ("a service and no more", "arn:aws:xray".to_string()),
        (
            "every field but the resource",
            format!("arn:aws:xray:{DEFAULT_REGION}:000000000000"),
        ),
        (
            "an upper-case scheme, which no ARN carries",
            format!("ARN:aws:xray:{DEFAULT_REGION}:000000000000:group/orders/000000000000"),
        ),
        (
            "the longest value the model allows, carrying no colon",
            "g".repeat(1_011),
        ),
    ];

    for (case, arn) in &malformed {
        for (operation, path, body) in tagging_calls(arn) {
            let refused = xray.call(path, &body).await;
            assert_eq!(
                (refused.status, refused.error_type.as_deref()),
                (400, Some("InvalidRequestException")),
                "case {case:?} on {operation}: a value that is no ARN must be refused as \
                 malformed input, got {refused:?}"
            );
            assert_eq!(
                refused.message(),
                Some(INVALID_ARN_FORMAT_MESSAGE),
                "case {case:?} on {operation}: expected {INVALID_ARN_FORMAT_MESSAGE:?}, got \
                 {refused:?}"
            );
        }
    }

    // The boundary of the rule: a value that IS written in ARN form reaches the
    // lookup, which answers for it — the class a client distinguishes the
    // malformed input from. Rows differ in which resource the ARN names.
    for (case, arn) in [
        (
            "a group ARN of this region naming no group",
            format!("arn:aws:xray:{DEFAULT_REGION}:000000000000:group/absent/000000000000"),
        ),
        (
            "a sampling-rule ARN of this region naming no rule",
            format!("arn:aws:xray:{DEFAULT_REGION}:000000000000:sampling-rule/absent"),
        ),
        (
            "the shortest ARN of this region",
            format!("arn:aws:xray:{DEFAULT_REGION}::g"),
        ),
    ] {
        for (operation, path, body) in tagging_calls(&arn) {
            let refused = xray.call(path, &body).await;
            assert_eq!(
                (refused.status, refused.error_type.as_deref()),
                (404, Some("ResourceNotFoundException")),
                "case {case:?} on {operation}: an ARN-shaped value is answered by the lookup, \
                 got {refused:?}"
            );
        }
    }
}

// =============================================================================
// 2. A trace id's unique field is lower-case hexadecimal
// =============================================================================

/// The reads that take a `TraceIdList`, with the sentence each states for an id
/// that is not of the service's form
/// (`smithy_query(query="operation",operation="BatchGetTraces,GetTraceGraph")`).
const TRACE_ID_READS: [(&str, &str); 2] = [("BatchGetTraces", "/Traces"), ("GetTraceGraph", "/TraceGraph")];

/// The refusal `read` states for the malformed id `id`: the batch read names the
/// value, the graph read states the rule and the error code
/// ([`malformed_trace_id_message`], [`INVALID_TRACE_ID_MESSAGE`]).
fn malformed_id_refusal(read: &str, id: &str) -> String {
    if read == "BatchGetTraces" {
        malformed_trace_id_message(id)
    } else {
        INVALID_TRACE_ID_MESSAGE.to_string()
    }
}

#[tokio::test]
async fn a_trace_id_whose_unique_field_is_not_lower_case_names_no_trace() {
    let xray = Xray::new();

    // Rows differ along WHERE an upper-case digit sits and HOW MANY there are:
    // the time field is read as a hexadecimal number, so either case of a digit
    // names the same instant, while the unique field is the identifier's own
    // lower-case text. Every row is 35 characters, the width `TraceId`'s
    // `@length` admits (`smithy_query(query="shape",shape="TraceId")`), so each
    // reaches the handler rather than the request layer.
    let rows: Vec<(&str, &str, bool)> = vec![
        (
            "both fields in lower case",
            "1-6a1c3f0e-b7e24d9c0fa15e83c6d2a947",
            true,
        ),
        (
            "one upper-case digit in the time field",
            "1-6A1c3f0e-b7e24d9c0fa15e83c6d2a947",
            true,
        ),
        (
            "the whole time field in upper case",
            "1-6A1C3F0E-b7e24d9c0fa15e83c6d2a947",
            true,
        ),
        (
            "one upper-case digit opening the unique field",
            "1-6a1c3f0e-B7e24d9c0fa15e83c6d2a947",
            false,
        ),
        (
            "one upper-case digit closing the unique field",
            "1-6a1c3f0e-b7e24d9c0fa15e83c6d2a94F",
            false,
        ),
        (
            "the whole unique field in upper case",
            "1-6a1c3f0e-B7E24D9C0FA15E83C6D2A947",
            false,
        ),
        (
            "every hexadecimal digit of both fields in upper case",
            "1-6A1C3F0E-B7E24D9C0FA15E83C6D2A947",
            false,
        ),
    ];

    for (case, id, well_formed) in rows {
        // The service's own reading of the form answers the same way, so a caller
        // and the store agree on which ids exist.
        assert_eq!(
            is_trace_id(id),
            well_formed,
            "case {case:?}: expected {id:?} to be a trace id={well_formed}, got {}",
            is_trace_id(id)
        );
        for (read, path) in TRACE_ID_READS {
            let answer = xray.call(path, &json!({"TraceIds": [id]})).await;
            let malformed = malformed_id_refusal(read, id);
            if well_formed {
                // An id of the service's form is never refused for its FORMAT:
                // the batch read serves the call and the graph read, which
                // answers for a trace it holds, reports the id it could not
                // resolve instead.
                assert_ne!(
                    answer.message(),
                    Some(malformed.as_str()),
                    "case {case:?} on {read}: {id:?} is a trace id, so it is never refused for \
                     its format, got {answer:?}"
                );
                let served = if read == "BatchGetTraces" {
                    (200, None)
                } else {
                    (400, Some(TRACE_ID_NOT_FOUND))
                };
                assert_eq!(
                    (answer.status, answer.message()),
                    served,
                    "case {case:?} on {read}: expected the read's own answer for an id nothing \
                     is stored under, got {answer:?}"
                );
            } else {
                assert_eq!(
                    (answer.status, answer.error_type.as_deref()),
                    (400, Some("InvalidRequestException")),
                    "case {case:?} on {read}: an id of the wrong format must be refused rather \
                     than answered as a miss, got {answer:?}"
                );
                assert_eq!(
                    answer.message(),
                    Some(malformed.as_str()),
                    "case {case:?} on {read}: expected {malformed:?}, got {answer:?}"
                );
            }
        }
    }
}

// =============================================================================
// 3. A `PolicyName` is held to its modelled expression before the policy lookup
// =============================================================================

/// The operations that take a `PolicyName`, with the body each needs to reach it
/// (`smithy_query(query="operation",operation="PutResourcePolicy,
/// DeleteResourcePolicy")`). `PolicyDocument` is `@required` on the put, so it
/// carries a well-formed grant: the name is judged before the document is read.
fn policy_calls(name: &str) -> Vec<(&'static str, &'static str, Value)> {
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "CrossAccountTraceIngestion",
            "Effect": "Allow",
            "Principal": { "AWS": "arn:aws:iam::111111111111:root" },
            "Action": ["xray:PutTraceSegments"]
        }]
    })
    .to_string();
    vec![
        (
            "PutResourcePolicy",
            "/PutResourcePolicy",
            json!({"PolicyName": name, "PolicyDocument": document}),
        ),
        (
            "DeleteResourcePolicy",
            "/DeleteResourcePolicy",
            json!({"PolicyName": name}),
        ),
    ]
}

/// The constraint clause a value outside `PolicyName`'s modelled expression is
/// refused with: the framework's envelope, the member path the walk spells, and
/// the expression as a refusal advertises it — without the anchors a whole-value
/// pattern wraps it in.
fn policy_name_clause(name: &str) -> String {
    format!(
        "1 validation error detected: Value '{name}' at 'policyName' failed to satisfy \
         constraint: Member must satisfy regular expression pattern: [\\w+=,.@-]+"
    )
}

#[tokio::test]
async fn a_policy_name_outside_the_modelled_expression_is_refused_before_the_lookup() {
    let xray = Xray::new();

    // `PolicyName` is `@pattern` `^[\w+=,.@-]+$` and `@length` 1..128
    // (`smithy_query(query="shape",shape="PolicyName")`), and the `\w` an
    // ECMA-262 expression writes is the ASCII word class. Rows differ in HOW a
    // name reaches outside it and WHERE that character sits: a letter of another
    // script, an accented letter, a combining mark, a digit of another script, a
    // space and a punctuation mark the class does not list — each as the whole
    // value, at the end, and inside.
    let mut outside: Vec<(String, String)> = Vec::new();
    for (what, character) in [
        ("a letter of another script", '\u{30c8}'),
        ("an accented letter", 'é'),
        ("a combining mark", '\u{0301}'),
        ("a digit of another script", '\u{0661}'),
        ("a space", ' '),
        ("an exclamation mark", '!'),
    ] {
        for (place, name) in [
            ("as the whole name", character.to_string()),
            ("at the end", format!("team-policy{character}")),
            ("inside", format!("team{character}policy")),
        ] {
            outside.push((format!("{what} {place}"), name));
        }
    }

    for (case, name) in &outside {
        for (operation, path, body) in policy_calls(name) {
            let refused = xray.call(path, &body).await;
            assert_eq!(
                (refused.status, refused.error_type.as_deref()),
                (400, Some("ValidationException")),
                "case {case:?} on {operation}: a name the expression does not admit is a \
                 constraint refusal, got {refused:?}"
            );
            let expected = policy_name_clause(name);
            assert_eq!(
                refused.message(),
                Some(expected.as_str()),
                "case {case:?} on {operation}: expected {expected:?}, got {refused:?}"
            );
        }
    }

    // The boundary of the rule: a name the expression DOES admit is judged by the
    // policy store instead. Rows differ along the characters the class lists
    // beside the word class, and along the length either end of its bound.
    for (case, name) in [
        ("a plain name", "team-policy".to_string()),
        ("every literal the class lists", "a_b+c=d,e.f@g-h".to_string()),
        ("one character, the shortest the model allows", "p".to_string()),
        (
            "the longest name the model allows",
            "p".repeat(128),
        ),
    ] {
        let refused = xray
            .call("/DeleteResourcePolicy", &json!({"PolicyName": &name}))
            .await;
        assert_eq!(
            (refused.status, refused.error_type.as_deref()),
            (400, Some("InvalidRequestException")),
            "case {case:?}: an admitted name reaches the policy lookup, got {refused:?}"
        );
        assert_eq!(
            refused.message(),
            Some(no_such_policy_message(&name).as_str()),
            "case {case:?}: expected the lookup's own refusal, got {refused:?}"
        );
    }
}

// =============================================================================
// 4. A `NextToken` is judged before the resource the request names
// =============================================================================

#[tokio::test]
async fn an_unsupported_next_token_is_refused_before_the_insight_is_resolved() {
    let xray = Xray::new();
    // An id of the UUID form `InsightId`'s `@pattern` states
    // (`smithy_query(query="shape",shape="InsightId")`) that names no stored
    // insight: nothing in the X-Ray API creates one, so the store holds none and
    // the lookup can only refuse.
    let insight_id = "12345678-1234-4567-8901-123456789012";
    let window = (now() - 3_600.0, now());

    // Rows differ along the token's shape and width: prose, a reference into a
    // graph, and each bound of the modelled `Token` (@length 1..2000).
    for (case, token) in [
        ("prose", "not-a-reference".to_string()),
        ("a reference into a graph", "1".to_string()),
        ("the shortest token the model allows", "t".to_string()),
        ("the longest token the model allows", "t".repeat(2_000)),
    ] {
        let refused = xray
            .call(
                "/InsightImpactGraph",
                &json!({
                    "InsightId": insight_id,
                    "StartTime": window.0,
                    "EndTime": window.1,
                    "NextToken": token,
                }),
            )
            .await;
        assert_eq!(
            (refused.status, refused.error_type.as_deref()),
            (400, Some("InvalidRequestException")),
            "case {case:?}: a token must be refused, got {refused:?}"
        );
        assert_eq!(
            refused.message(),
            Some(PARAMETER_PAGINATION_UNSUPPORTED_MESSAGE),
            "case {case:?}: the parameter is judged before the insight is resolved, so the \
             refusal is about the parameter, got {refused:?}"
        );
    }

    // The same call WITHOUT a token reaches the lookup, which reports the insight
    // it could not resolve — so the sentence above is about the parameter and not
    // about what the store holds.
    let resolved = xray
        .call(
            "/InsightImpactGraph",
            &json!({"InsightId": insight_id, "StartTime": window.0, "EndTime": window.1}),
        )
        .await;
    assert_eq!(
        (resolved.status, resolved.message()),
        (400, Some(INSIGHT_NOT_FOUND)),
        "without a token the insight lookup answers, got {resolved:?}"
    );
}

// =============================================================================
// 5. A `RetrievalToken` that does not verify is refused in its operation's words
// =============================================================================

#[tokio::test]
async fn a_retrieval_token_that_does_not_verify_is_refused_in_its_operations_words() {
    let xray = Xray::new();

    // Rows differ in how the value of the token alphabet misses an issued one:
    // the minted width carrying a check half nothing derives, a width either side
    // of it, and the longest value the modelled `RetrievalToken` admits (@length
    // 0..1020). Every row is written in the alphabet a token is encoded in, so
    // each was READ as an encoded execution id and then rejected.
    let decoded: Vec<(&str, String)> = vec![
        (
            "the minted width, carrying no check",
            "0".repeat(RETRIEVAL_TOKEN_HEX_DIGITS),
        ),
        (
            "a mintable value whose check half is another's",
            format!("{}{}", "0123456789abcdef", retrieval_token_check("fedcba9876543210")),
        ),
        (
            "one digit short of the minted width",
            "a".repeat(RETRIEVAL_TOKEN_HEX_DIGITS - 1),
        ),
        (
            "one digit past the minted width",
            "a".repeat(RETRIEVAL_TOKEN_HEX_DIGITS + 1),
        ),
        (
            "the longest value the model allows",
            "0123456789abcdef".repeat(1_020 / 16),
        ),
    ];

    // The member each operation's outer clause names: the cancel names the
    // parameter, the two reads name the execution id encoded in it — and the
    // decoder's clause names the rejected value again only where that outer
    // clause has not named the execution id already.
    let operations = [
        ("CancelTraceRetrieval", "/CancelTraceRetrieval", RETRIEVAL_TOKEN_MEMBER),
        ("ListRetrievedTraces", "/ListRetrievedTraces", EXECUTION_ID_MEMBER),
        (
            "GetRetrievedTracesGraph",
            "/GetRetrievedTracesGraph",
            EXECUTION_ID_MEMBER,
        ),
    ];

    for (case, token) in &decoded {
        for (operation, path, member) in operations {
            let mut body = json!({"RetrievalToken": token});
            if path == "/ListRetrievedTraces" {
                body["TraceFormat"] = json!("XRAY");
            }
            let refused = xray.call(path, &body).await;
            assert_eq!(
                (refused.status, refused.error_type.as_deref()),
                (400, Some("InvalidRequestException")),
                "case {case:?} on {operation}: a value this service could not have issued is a \
                 bad request, got {refused:?}"
            );
            let expected = if member == EXECUTION_ID_MEMBER {
                format!("Invalid {member} {token} passed: Invalid Execution Id")
            } else {
                format!("Invalid {member} {token} passed: Invalid execution id provided: {token}")
            };
            assert_eq!(
                refused.message(),
                Some(expected.as_str()),
                "case {case:?} on {operation}: expected {expected:?}, got {refused:?}"
            );
        }
    }
}
