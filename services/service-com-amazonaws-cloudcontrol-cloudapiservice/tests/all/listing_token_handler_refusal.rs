// SPDX-License-Identifier: CC0-1.0

//! What a listing answers a continuation token no earlier call of it issued.
//!
//! The rule every case here holds the service to: **a listing of a type another service holds
//! the resources of IS that service's own enumeration call, so a `NextToken` inside the length
//! the model declares (`@length(min: 1, max: 4096)`) reaches the type's LIST handler and is
//! refused THERE: `InvalidRequestException` carrying the owning service's own refusal of the
//! token, inside that handler's client's account of the refused call — which service answered,
//! with what status, that call's own request id and the attempts made at it — all of it inside
//! the handler envelope, which names the `HandlerErrorCode` it failed with and the token of the
//! invocation. A type whose inventory this service answers on its own has no such handler to
//! reach, so its continuation plane states the refusal itself.**
//!
//! A caller that cannot tell the two apart does not know whether its request reached the
//! resource type at all, and has neither the request id nor the handler invocation's token to
//! correlate the failure by.
//!
//! The rows differ along what the rule generalises over: how the value fails to be a token of
//! this listing (a value a caller wrote, one at the modelled maximum length, hex of a minted
//! token's shape, a minted token with one character changed, a token minted for another type's
//! listing), and which type is being listed — two of the same owning service, whose list calls
//! publish different sentences, and one this service answers for itself.

use serde_json::{json, Value};

use super::emulator::{code, message, Emulator};

/// The type whose list handler is `logs:DescribeLogGroups`.
const LOG_GROUP: &str = "AWS::Logs::LogGroup";

/// The type whose list handler is `logs:DescribeLogStreams`, whose own refusal of a list
/// call's token is a sentence of its own.
const LOG_STREAM: &str = "AWS::Logs::LogStream";

/// A type whose inventory this service answers from its own store, so no handler of another
/// service is reached.
const KINESIS_STREAM: &str = "AWS::Kinesis::Stream";

/// The refusal Cloud Control API's own continuation plane states for such a token.
const CONTINUATION_PLANE_REFUSAL: &str =
    "Invalid request provided: NextToken is not a continuation token of this listing";

/// The longest a `NextToken` may be, as the model declares it
/// (`smithy_query(query="shape",shape="NextToken")`: `@length(min: 1, max: 4096)`).
const MAX_NEXT_TOKEN_CHARACTERS: usize = 4096;

/// The name the CloudWatch Logs client those handlers reach that service through carries.
const RELAYED_SERVICE: &str = "CloudWatchLogs";

/// The status that service answers a call it refuses with.
const REFUSAL_STATUS: u16 = 400;

/// The owning service's own refusal of a token its STREAM listing will not resume from.
fn stream_token_refusal() -> &'static str {
    service_com_amazonaws_cloudwatchlogs_logs_20140328::state::PAGINATION_TOKEN_INVALID_MESSAGE
}

/// Its refusal of one its GROUP listing will not resume from — a different sentence, which is
/// why each provider states its own.
fn group_token_refusal() -> &'static str {
    service_com_amazonaws_cloudwatchlogs_logs_20140328::state::INVALID_NEXT_TOKEN_MESSAGE
}

/// The tokens a case offers, each failing to be one of this listing in its own way.
fn candidates(minted: &str) -> Vec<(String, String)> {
    let mut tampered = minted.to_string();
    tampered.pop();
    tampered.push(if minted.ends_with('0') { '1' } else { '0' });
    vec![
        ("a value a caller wrote".to_string(), "not-a-token".to_string()),
        (
            "a value at the modelled maximum length".to_string(),
            "Tk".repeat(MAX_NEXT_TOKEN_CHARACTERS / 2),
        ),
        (
            "hex of a minted token's shape".to_string(),
            "00".repeat(40),
        ),
        (
            "a minted token with one character changed".to_string(),
            tampered,
        ),
    ]
}

/// Hold the answer to a token of `type_name`'s listing to the handler's own refusal carrying
/// `detail`, and answer the request id and the invocation token it named.
fn assert_handler_refusal(
    case: &str,
    status: u16,
    body: &Value,
    type_name: &str,
    detail: &str,
) -> (String, String) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
    );
    assert!(
        code(body).contains("InvalidRequestException"),
        "case {case:?}: expected InvalidRequestException, got {:?}",
        code(body)
    );
    let stated = message(body);
    let opening = format!(
        "{type_name} Handler returned status FAILED: {detail} (Service: {RELAYED_SERVICE}, \
         Status Code: {REFUSAL_STATUS}, Request ID: "
    );
    let rest = stated.strip_prefix(&opening).unwrap_or_else(|| {
        panic!("case {case:?}: expected a message opening {opening:?}, got {stated:?}")
    });
    let (request_id, rest) = rest
        .split_once(") (SDK Attempt Count: 1) (HandlerErrorCode: InvalidRequest, RequestToken: ")
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the attempts and the handler verdict around it, got \
                 {stated:?}"
            )
        });
    let token = rest.strip_suffix(')').unwrap_or_else(|| {
        panic!("case {case:?}: expected the message to close on the failing token, got {stated:?}")
    });
    assert!(
        !request_id.is_empty() && !token.is_empty(),
        "case {case:?}: expected the relayed call and the invocation to be identified, got \
         {stated:?}"
    );
    (request_id.to_string(), token.to_string())
}

#[tokio::test]
async fn a_token_no_call_of_the_listing_issued_reaches_the_types_list_handler() {
    let emulator = Emulator::with_cloudwatch_logs();
    let group = "token-handler-group";
    emulator
        .provision(LOG_GROUP, &json!({ "LogGroupName": group }))
        .await;
    for stream in ["host-1", "host-2"] {
        emulator
            .provision(
                LOG_STREAM,
                &json!({ "LogGroupName": group, "LogStreamName": stream }),
            )
            .await;
    }

    // A token this listing DID issue, which the rows tamper with and which the control below
    // resumes the listing with.
    let first = emulator.list(LOG_STREAM, Some(1), None).await;
    let minted = first["NextToken"].as_str().unwrap_or_default().to_string();
    assert!(
        !minted.is_empty(),
        "the first of two pages must carry a NextToken, got {first:?}"
    );

    let mut seen: Vec<(String, String)> = Vec::new();
    for (case, candidate) in candidates(&minted) {
        let (status, body) = emulator
            .cc(
                "ListResources",
                Emulator::list_request(LOG_STREAM, Some(1), Some(&candidate), None),
            )
            .await;
        let parts = assert_handler_refusal(
            &case,
            status,
            &body,
            LOG_STREAM,
            stream_token_refusal(),
        );
        // The request id belongs to the relayed CALL and the token to the handler invocation,
        // so no two refusals report either.
        assert!(
            !seen.contains(&parts),
            "case {case:?}: expected each refusal its own call and invocation, got {parts:?} twice"
        );
        seen.push(parts);
    }

    // A token minted for THIS listing still resumes it, so what the rows show is the refusal of
    // a token nothing issued rather than a listing that cannot be resumed.
    let resumed = emulator.list(LOG_STREAM, Some(1), Some(&minted)).await;
    assert_eq!(
        resumed["ResourceDescriptions"]
            .as_array()
            .map(Vec::len)
            .unwrap_or_default(),
        1,
        "case \"the token this listing issued\": expected the next page, got {resumed:?}"
    );

    // The same rule on a type of the same owning service whose list call publishes ANOTHER
    // sentence, so what a row pins is the owning service's own words rather than one sentence.
    let (status, body) = emulator
        .cc(
            "ListResources",
            Emulator::list_request(LOG_GROUP, Some(1), Some("not-a-token"), None),
        )
        .await;
    assert_handler_refusal(
        "a group listing's token",
        status,
        &body,
        LOG_GROUP,
        group_token_refusal(),
    );
    assert_ne!(
        stream_token_refusal(),
        group_token_refusal(),
        "the two list calls must publish their own sentences"
    );
}

#[tokio::test]
async fn a_type_this_service_lists_itself_keeps_the_continuation_planes_refusal() {
    // The control for the rule: no handler of another service is reached, so the refusal is
    // Cloud Control API's own — which is what makes the handler-framed one above say that the
    // request DID reach the resource type.
    let emulator = Emulator::new();
    let (status, body) = emulator
        .cc(
            "ListResources",
            Emulator::list_request(KINESIS_STREAM, Some(1), Some("not-a-token"), None),
        )
        .await;
    assert_eq!(
        status, 400,
        "expected HTTP 400, got {status} with body {body:?}"
    );
    assert!(
        code(&body).contains("InvalidRequestException"),
        "expected InvalidRequestException, got {:?}",
        code(&body)
    );
    assert_eq!(
        message(&body),
        CONTINUATION_PLANE_REFUSAL,
        "expected the continuation plane's own refusal, got {:?}",
        message(&body)
    );
}
