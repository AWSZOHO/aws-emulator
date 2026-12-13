// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what the applications listing says about a pagination token it
//! cannot unwrap.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The harness comes from [`super::domain_lifecycle`];
//! this suite adds no second copy of it, and leaves the PAGING itself (the pages of any
//! size concatenating to the whole listing) to [`super::application_listing`].
//!
//! The rule, asserted over a SET of tokens rather than one recorded call: a `nextToken`
//! the listing never issued is refused with the modelled `ValidationException` stating
//! the operation the unwrapping belongs to and the payload-wrapping schema number the
//! token's first two decoded bytes form — so a client can tell a corrupt token from one
//! another operation minted — and the token the previous page DID issue goes on naming
//! the place it named.

use serde_json::{json, Value};

use super::control_plane_refusal_wording::message;
use super::domain_lifecycle::{error_code, string_member, Answer, Emulator, PREFIX};

/// The internal operation the service's pagination-token refusal names for this listing.
/// Spelled out here rather than read from the implementation: the WORDING is the
/// requirement, so an expectation that imported the constant the handler states would
/// pass whatever that constant said.
const PAGINATION_OPERATION: &str = "ListWebApps";

/// The sentence under test, whose variable parts are the operation and the schema number
/// read from the token.
fn unreadable_token(operation: &str, schema: u16) -> String {
    format!("Pagination token exception in operation '{operation}': invalid payload wrapping schema {schema}")
}

/// `ListApplications`: `GET /2021-01-01/opensearch/list-applications`.
async fn list_applications(emulator: &Emulator, query: &str) -> Answer {
    let uri = if query.is_empty() {
        format!("{PREFIX}/opensearch/list-applications")
    } else {
        format!("{PREFIX}/opensearch/list-applications?{query}")
    };
    emulator.call("GET", &uri, None).await
}

/// `CreateApplication`: `POST /2021-01-01/opensearch/application`, answering the id the
/// create minted.
async fn create_application(emulator: &Emulator, name: &str) -> String {
    let answer = emulator
        .call(
            "POST",
            &format!("{PREFIX}/opensearch/application"),
            Some(json!({ "name": name })),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case CreateApplication({name}): expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    string_member(&answer.body, "id", name)
}

/// The `id`s a listing answer reports, in the order it reported them.
fn listed_ids(answer: &Answer, case: &str) -> Vec<String> {
    answer.body["ApplicationSummaries"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case}: expected an ApplicationSummaries list, got {:?}",
                answer.body
            )
        })
        .iter()
        .map(|row| string_member(row, "id", case))
        .collect()
}

/// A token built from the bytes it is to decode to, so the schema number each case
/// expects is known BY CONSTRUCTION rather than recomputed by the test.
fn token_of(bytes: &[u8]) -> String {
    ::aws_smithy_types::base64::encode(bytes)
}

/// RULE: a `nextToken` the listing never issued is refused with the modelled
/// `ValidationException`, stating the operation the unwrapping belongs to and the
/// payload-wrapping schema number formed from the first two bytes of the token's base64
/// decoding; the listing itself is left alone.
#[tokio::test]
async fn an_unissued_pagination_token_is_refused_with_the_schema_it_states() {
    let emulator = Emulator::new();
    let mut created: Vec<String> = Vec::new();
    for index in 0..3 {
        created.push(create_application(&emulator, &format!("token-ui-{index}")).await);
    }

    // The token a real page issued: a client walking the listing holds this one, and it
    // must go on naming the place it names however many unreadable tokens are sent.
    let first = list_applications(&emulator, "maxResults=1").await;
    let issued = string_member(&first.body, "nextToken", "the first page");

    // (case, the token sent, the schema number its first two decoded bytes form). The
    // rows differ along what the rule generalises over: the VALUE of those two bytes
    // (both bounds and values between them), how many bytes the token decodes to (two,
    // more than two, one, none), and whether it decodes at all.
    let rows: Vec<(&str, String, u16)> = vec![
        ("two zero bytes", token_of(&[0x00, 0x00]), 0),
        ("two bytes counting up", token_of(&[0x01, 0x02]), 258),
        (
            "two bytes, then a payload the service cannot unwrap",
            token_of(&[0x01, 0x02, 0x03, 0x04, 0x05]),
            258,
        ),
        ("the largest schema two bytes state", token_of(&[0xFF, 0xFF]), 65_535),
        (
            "one past the largest schema the low byte states",
            token_of(&[0x00, 0xFF, 0x00]),
            255,
        ),
        // A value a client might send in place of a token it was never given: text,
        // base64-encoded the way a token is.
        (
            "text a client base64-encoded itself",
            token_of(b"not-a-token-this-listing-issued"),
            0x6E6F,
        ),
        // A token that decodes to fewer than two bytes states the one byte it holds: the
        // byte the decoding did not produce counts as zero.
        ("a single byte", token_of(&[0x07]), 0x0700),
        // ... and a value that does not decode at all holds no bytes to read a schema
        // from, so the number stated is zero.
        ("a value that is not base64 at all", "never-issued!!".to_string(), 0),
        ("a word with no padding a decoder accepts", "nosuchtoken".to_string(), 0),
    ];

    for (case, token, schema) in &rows {
        for query in [
            format!("nextToken={token}"),
            format!("maxResults=1&nextToken={token}"),
        ] {
            let case = format!("ListApplications({case}, {query})");
            let answer = list_applications(&emulator, &query).await;
            assert_eq!(
                (answer.status, error_code(&answer).as_str()),
                (400, "ValidationException"),
                "case {case}: expected the modelled validation refusal, got {} with {:?}",
                answer.status,
                answer.body
            );
            assert_eq!(
                message(&answer),
                unreadable_token(PAGINATION_OPERATION, *schema),
                "case {case}: expected the service's pagination-token sentence, got {:?}",
                answer.body
            );

            // The token itself is not quoted back, and neither is the modelled name the
            // request was made under: the sentence names the internal operation.
            assert!(
                !message(&answer).contains(token.as_str())
                    && !message(&answer).contains("ListApplications"),
                "case {case}: the sentence carries neither the token nor the modelled \
                 operation name, got {:?}",
                message(&answer)
            );
        }
    }

    // A refused token changed nothing: the token the first page issued still names the
    // application the next page starts at, and the whole listing is still reported.
    let resumed = list_applications(&emulator, &format!("maxResults=1&nextToken={issued}")).await;
    assert_eq!(
        listed_ids(&resumed, "the resumed page"),
        vec![created[1].clone()],
        "case the resumed page: expected the page the issued token names, got {:?}",
        resumed.body
    );
    let whole = list_applications(&emulator, "").await;
    assert_eq!(
        listed_ids(&whole, "after the refusals"),
        created,
        "case after the refusals: expected the listing the refused requests left alone, got {:?}",
        whole.body
    );
    assert_eq!(
        whole.body["nextToken"],
        Value::Null,
        "case after the refusals: a listing that ended carries no token, got {:?}",
        whole.body
    );
}
