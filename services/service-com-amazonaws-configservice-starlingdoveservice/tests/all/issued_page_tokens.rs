// SPDX-License-Identifier: CC0-1.0

//! A `NextToken` is a page of a listing only if this service ISSUED it.
//!
//! The rule pinned here: **a page token is opaque, so the only thing that makes a value one
//! is that this service issued it. Every paged read resumes exactly at the page the token it
//! handed out names, and refuses any other value — however plausible its form — with the
//! modelled `InvalidNextTokenException` (HTTP 400) and the one sentence AWS words it with,
//! echoing nothing of the token.** A token that merely DECODES to something (base64 of a
//! resource name, of a key another read could resume at, or of this service's own envelope
//! with its check value changed) is not a token this service issued, so it is refused like
//! any other value.
//!
//! The rows differ along what the rule generalises over: which paged operation the token is
//! sent to — the compliance read, the aggregate conformance-pack summary, the rule listing,
//! the stored-query listing and the pending-request listing, whose tokens resume at keys of
//! four different shapes — and along the FORM of the value sent as a token: not base64 at
//! all, base64 of plausible text, base64 of the empty value, base64 of a key one of these
//! reads really does resume at (without the envelope that makes it a token), and a token
//! this service issued with the check value of its own envelope changed.
//!
//! Every case drives the emulator the way a client does — an `awsJson1_1` `POST /` through
//! the same `MultiServiceRouter` the production router builds, using the `Emulator` harness
//! `config_setup_and_rule_loop` defines.

use serde_json::{json, Value};
use service_com_amazonaws_configservice_starlingdoveservice::state::encode_page_token;

use crate::config_setup_and_rule_loop::Emulator;
use crate::pending_aggregation_requests::seed;

/// The one sentence AWS words `InvalidNextTokenException` with on these reads
/// (`smithy_query(query="shape", shape="InvalidNextTokenException")` carries the condition;
/// the sentence is the recorded one), pinned here rather than read off the service's own
/// constant so this suite holds the text.
const INVALID_NEXT_TOKEN: &str = "The nextToken provided is invalid";

/// The paged reads a token is sent to, each with the member it arrives under, as a request
/// carrying `token` and asking for nothing else.
fn paged_requests(token: &str) -> Vec<(&'static str, Value)> {
    vec![
        (
            "DescribeComplianceByConfigRule",
            json!({ "NextToken": token }),
        ),
        (
            "GetAggregateConformancePackComplianceSummary",
            json!({ "ConfigurationAggregatorName": "an-aggregator", "NextToken": token }),
        ),
        ("DescribeConfigRules", json!({ "NextToken": token })),
        ("ListStoredQueries", json!({ "NextToken": token })),
        (
            "DescribePendingAggregationRequests",
            json!({ "NextToken": token }),
        ),
    ]
}

/// The `(status, error code, message)` of a refusal.
async fn refusal(emulator: &Emulator, operation: &str, body: &Value) -> (u16, String, String) {
    let (status, parsed) = emulator.call(operation, body).await;
    let code = parsed["__type"]
        .as_str()
        .map(|wire| wire.rsplit('#').next().unwrap_or(wire).to_string())
        .unwrap_or_else(|| format!("<no __type in {parsed}>"));
    let message = parsed["message"].as_str().unwrap_or_default().to_string();
    (status, code, message)
}

/// `token` with the CHECK VALUE of this service's own token envelope changed, which is a
/// value the codec could have produced for no key.
fn with_a_changed_check(token: &str) -> String {
    let decoded = aws_smithy_types::base64::decode(token).expect("an issued token is base64");
    let mut text = String::from_utf8(decoded).expect("an issued token decodes to text");
    // The envelope's check value is a run of hexadecimal characters; changing one of them
    // leaves the envelope's shape intact and the check wrong.
    let index = text
        .char_indices()
        .find(|(_, held)| held.is_ascii_hexdigit())
        .map(|(index, _)| index)
        .expect("the envelope carries a check value");
    let changed = if text.as_bytes()[index] == b'0' { '1' } else { '0' };
    text.replace_range(index..index + 1, &changed.to_string());
    aws_smithy_types::base64::encode(text)
}

#[tokio::test]
async fn a_next_token_this_service_did_not_issue_is_refused_on_every_paged_read() {
    let emulator = Emulator::new();

    // Rows differ along the FORM of the value sent as a token. None of them is a token this
    // service issued, which is the only thing that makes a value one.
    let forged: Vec<(&str, String)> = vec![
        ("not base64 at all", "**not a token**".to_string()),
        ("a hyphenated word", "forged-token-abc".to_string()),
        (
            "base64 of a resource name",
            aws_smithy_types::base64::encode("a-config-rule"),
        ),
        (
            "base64 of a single space",
            aws_smithy_types::base64::encode(" "),
        ),
        (
            "base64 of a key a paged read resumes at, without the envelope",
            aws_smithy_types::base64::encode("210987654321#us-east-1"),
        ),
        (
            "base64 of a count-and-group key, without the envelope",
            aws_smithy_types::base64::encode("3|AWS::S3::Bucket"),
        ),
        (
            "a token this service issued with its check value changed",
            with_a_changed_check(&encode_page_token(
                "DescribeConfigRules",
                "a-config-rule",
            )),
        ),
    ];

    for (case, token) in forged {
        for (operation, body) in paged_requests(&token) {
            let (status, code, message) = refusal(&emulator, operation, &body).await;
            assert_eq!(
                (status, code.as_str()),
                (400, "InvalidNextTokenException"),
                "case {case:?} at {operation}: expected HTTP 400 InvalidNextTokenException, \
                 got {status} {code} with {message:?}"
            );
            assert_eq!(
                message, INVALID_NEXT_TOKEN,
                "case {case:?} at {operation}: expected the one fixed sentence, got {message:?}"
            );
            assert!(
                !message.contains(token.as_str()),
                "case {case:?} at {operation}: the sentence echoes nothing of the token, got \
                 {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn the_token_a_paged_read_issued_resumes_the_listing_it_came_from() {
    let emulator = Emulator::new();
    // Three pending requests, so a one-per-page walk takes a token twice and ends without
    // one. No operation of this API mints a pending aggregation request, so the inventory
    // is seeded through the store a handler reaches, the way its own suite seeds it.
    let seeded: Vec<(String, String)> = vec![
        ("210987654321".to_string(), "us-east-1".to_string()),
        ("333344445555".to_string(), "eu-west-3".to_string()),
        ("999988887777".to_string(), "ap-southeast-2".to_string()),
    ];
    seed(&emulator, &seeded);

    // Rows differ along the page size the walk asks for: one entry per page, two of three,
    // and every entry at once.
    for size in [1, 2, 3] {
        let case = format!("{size} request(s) per page");
        let mut reported: Vec<(String, String)> = Vec::new();
        let mut next_token: Option<String> = None;
        let mut pages = 0;
        loop {
            let mut request = json!({ "Limit": size });
            if let Some(token) = &next_token {
                request["NextToken"] = json!(token);
            }
            let body = emulator
                .ok("DescribePendingAggregationRequests", &request)
                .await;
            let page = body["PendingAggregationRequests"]
                .as_array()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected PendingAggregationRequests, got {body}")
                })
                .clone();
            assert!(
                page.len() <= size,
                "case {case:?}: a page carries at most the size asked for, got {}",
                page.len()
            );
            for entry in &page {
                let text = |member: &str| {
                    entry[member]
                        .as_str()
                        .unwrap_or_else(|| {
                            panic!("case {case:?}: expected {member}, got {entry}")
                        })
                        .to_string()
                };
                reported.push((text("RequesterAccountId"), text("RequesterAwsRegion")));
            }
            next_token = body["NextToken"].as_str().map(str::to_string);
            pages += 1;
            assert!(
                pages <= seeded.len() + 1,
                "case {case:?}: the walk must end, got {reported:?} after {pages} pages"
            );
            if next_token.is_none() {
                break;
            }
        }
        let mut expected = seeded.clone();
        expected.sort();
        reported.sort();
        assert_eq!(
            reported, expected,
            "case {case:?}: the walk reports every pending request exactly once, got \
             {reported:?}"
        );
    }
}
