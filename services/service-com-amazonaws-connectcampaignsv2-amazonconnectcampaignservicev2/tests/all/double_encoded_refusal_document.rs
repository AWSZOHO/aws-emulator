// SPDX-License-Identifier: CC0-1.0

//! What the one-member document `PutOutboundRequestBatch` states its refusals in is
//! MADE of, over the characters a refused value can carry.
//!
//! One rule: the document is the clause NESTED TEXTUALLY — the fixed `{ "message": "`
//! and `" }` around the envelope, with the padding the recorded refusal shows — so
//! every character of the clause, the refused value's own included, travels into it
//! verbatim; the escaping that makes the RESPONSE a JSON document is the protocol
//! serializer's, applied once to the whole message.
//!
//! That the nesting is textual and not a second serialization is what the recorded
//! refusal of this operation states: the clause it carries quotes `ClientToken`'s
//! `@pattern` body with the expression's own backslash standing bare inside the quoted
//! member (`[a-zA-Z0-9_\-.]*`), which one pass of JSON escaping over the nested text
//! would have doubled, and the single spaces inside the braces are not what a JSON
//! serializer writes either. So the rows below span the characters a JSON string would
//! have to escape — a quote, a backslash, a newline, a tab — and pin that each one
//! reaches the document as the caller sent it, while the response carrying it stays a
//! JSON document the client can parse.

use serde_json::{json, Value};

use super::common::{call, error_code, error_message, router};

/// The region every row signs for: nothing in this rule is region-dependent.
const REGION: &str = "us-east-1";

/// A campaign id inside `CampaignId`'s `@pattern` that the store does not hold.
///
/// Every row here is refused for the value in its BODY, which the boundary weighs
/// before any campaign is resolved, so no row needs an onboarded instance or a created
/// campaign — only an id the URI can carry.
const UNKNOWN_CAMPAIGN: &str = "999999999999";

/// `ClientToken`'s modelled `@pattern` body, from `^[a-zA-Z0-9_\-.]*$` (source:
/// `smithy_query(query="shape", shape="ClientToken")`) — the expression the refusal
/// quotes, anchors dropped.
const CLIENT_TOKEN_PATTERN_BODY: &str = r"[a-zA-Z0-9_\-.]*";

/// One outbound request carrying `client_token`: the members `OutboundRequest`
/// requires, for telephony, with everything but the token inside its shape so the token
/// is the only member any row is refused for.
fn telephony_request(client_token: &str) -> Value {
    json!({
        "clientToken": client_token,
        "expirationTime": "2099-01-01T00:00:00Z",
        "channelSubtypeParameters": {
            "telephony": {"destinationPhoneNumber": "+15555550100", "attributes": {}}
        }
    })
}

/// RULE: this operation's refusal document nests the clause verbatim — a refused value
/// carrying a character a JSON string escapes arrives in it as the caller sent it — and
/// the response that document travels in is escaped exactly once, by the protocol
/// serializer, so it stays a JSON document whatever the clause carries.
///
/// The rows differ along the character the refused value carries: none, a double quote,
/// a backslash, a newline, a tab, and all three of the first ones at once.
#[tokio::test]
async fn the_refusal_document_nests_the_clause_verbatim() {
    let router = router();
    let path = format!("/v2/campaigns/{UNKNOWN_CAMPAIGN}/outbound-requests");

    // (case, the clientToken the batch sends)
    let rows: [(&str, &str); 6] = [
        (
            "a value with no character JSON escapes",
            "bad token! not allowed",
        ),
        ("a double quote", "bad\"token"),
        ("a backslash", r"a\b"),
        ("a newline", "a\nb"),
        ("a tab", "a\tb"),
        ("a quote, a backslash and a newline together", "\"a\\\nb"),
    ];

    for (case, token) in rows {
        let body = json!({"outboundRequests": [telephony_request(token)]});
        let (status, response) = call(&router, REGION, "PUT", &path, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?} (clientToken {token:?}): expected HTTP 400, got {status} {response}"
        );
        // The BODY parsed at all: the one escaping pass the response gets is the
        // protocol serializer's, so a clause carrying a quote or a control character
        // still reaches the client as a JSON document (the harness hands back
        // `Value::Null` for a body it could not parse).
        assert!(
            response.is_object(),
            "case {case:?} (clientToken {token:?}): expected the response body to be a JSON \
             document, got {response:?}"
        );
        assert_eq!(
            error_code(&response),
            "ValidationException",
            "case {case:?} (clientToken {token:?}): expected ValidationException, got {response}"
        );
        // The clause, spelled out here rather than read back out of the crate, and the
        // document spelled out around it: the value as the caller sent it, the member
        // the boundary walk names, and the pattern body with its own backslash bare.
        let clause = format!(
            "1 validation error detected: Value '{token}' at \
             'outboundRequests.1.member.clientToken' failed to satisfy constraint: Member must \
             satisfy regular expression pattern: {CLIENT_TOKEN_PATTERN_BODY}"
        );
        let expected = format!("{{ \"message\": \"{clause}\" }}");
        let message = error_message(&response);
        assert_eq!(
            message, expected,
            "case {case:?} (clientToken {token:?}): expected {expected:?}, got {message:?}"
        );
    }
}
