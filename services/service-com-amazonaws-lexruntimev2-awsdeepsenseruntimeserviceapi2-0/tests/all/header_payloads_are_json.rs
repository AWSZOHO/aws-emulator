// SPDX-License-Identifier: CC0-1.0

//! What a client reads when it decodes an `x-amz-lex-*` response header the way
//! the model documents it.
//!
//! "The following response fields are compressed using gzip and then base64
//! encoded by Amazon Lex V2. Before you can use these fields, you must decode and
//! decompress them: `inputTranscript`, `interpretations`, `messages`,
//! `requestAttributes`, `sessionState`" (`smithy_query(query="operation",
//! operation="RecognizeUtterance")`, and the same sentence on each of those
//! members). The decode ends in a PARSE, so the payload under that encoding is
//! the member's own JSON whatever kind of shape the member targets: a JSON object
//! for a structure, a JSON array for a list, and a JSON STRING — quotes included
//! — for a member targeting a string, which `inputTranscript` is. Raw,
//! unquoted text is no JSON document, so a client decoding the documented way
//! could not read the turn at all.
//!
//! The rows span what the rule generalises over — the characters and the size of
//! the text the member carries, including text that spells a JSON value of
//! another type — and the two shapes of the same turn (one whose request carries
//! attributes of its own and whose utterance the bot has a message for, and ones
//! that carry neither), so every documented header is present in at least one
//! row and the table asserts that it was.

use bytes::Bytes;
use serde_json::{json, Value};
use std::collections::BTreeSet;

use crate::harness::{gzip_base64, Emulator};

/// The text `requestContentType` the model lists ("Text format — `text/plain;
/// charset=utf-8`").
const TEXT_REQUEST_CONTENT_TYPE: &str = "text/plain; charset=utf-8";

/// The response headers of this operation whose value the model documents as
/// "compressed using gzip and then base64 encoded", by their wire names, each
/// read off that member's `@httpHeader`
/// (`smithy_query(query="operation", operation="RecognizeUtterance")`).
const ENCODED_HEADERS: [&str; 5] = [
    "x-amz-lex-input-transcript",
    "x-amz-lex-interpretations",
    "x-amz-lex-messages",
    "x-amz-lex-request-attributes",
    "x-amz-lex-session-state",
];

/// One row: the utterance the request carries as its `inputStream`, and the
/// request attributes it carries on its own header.
#[derive(Debug, Clone)]
struct Case {
    name: &'static str,
    session_id: &'static str,
    utterance: String,
    request_attributes: Option<Value>,
}

/// The table. The utterances differ along the character classes and the size of
/// the text the transcript carries — a sentence, one word, non-ASCII text, text
/// that spells a JSON number, text that spells a JSON literal, text carrying the
/// characters JSON escapes, and the longest utterance a turn interprets (1024
/// characters, the bound the sibling `RecognizeText`'s `Text` member states).
fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "an utterance the bot has a message for, with attributes of its own",
            session_id: "prompted",
            utterance: "I want to order a pizza".to_string(),
            request_attributes: Some(json!({"channel": "web"})),
        },
        Case {
            name: "a sentence the bot has nothing authored for",
            session_id: "sentence",
            utterance: "I would like a banana smoothie".to_string(),
            request_attributes: None,
        },
        Case {
            name: "one word, with no attributes at all",
            session_id: "one-word",
            utterance: "banana".to_string(),
            request_attributes: None,
        },
        Case {
            name: "non-ASCII text",
            session_id: "non-ascii",
            utterance: "je voudrais une boisson — s'il vous plaît".to_string(),
            request_attributes: None,
        },
        Case {
            name: "text that spells a JSON number",
            session_id: "a-number",
            utterance: "42".to_string(),
            request_attributes: None,
        },
        Case {
            name: "text that spells a JSON literal",
            session_id: "a-literal",
            utterance: "null".to_string(),
            request_attributes: None,
        },
        Case {
            name: "text carrying the characters JSON escapes",
            session_id: "escapes",
            utterance: "a \"quoted\" word \\ a slash".to_string(),
            request_attributes: None,
        },
        Case {
            name: "the longest utterance a turn interprets",
            session_id: "longest",
            utterance: "x".repeat(1_024),
            request_attributes: None,
        },
    ]
}

/// RULE: every response header of a turn that the model documents as gzip-then-
/// base64 encoded carries ONE JSON document — the member's own JSON, a JSON
/// string where the member targets a string — so the documented decode (base64,
/// gunzip, then parse) reads it back.
#[tokio::test]
async fn every_documented_header_of_a_turn_decodes_to_the_members_json() {
    let (emulator, bot) = Emulator::with_bot().await;
    // Which of the documented headers the table saw at all, so the coverage the
    // module doc claims is checked rather than assumed.
    let mut reported: BTreeSet<&str> = BTreeSet::new();

    for case in cases() {
        let path = bot.session_path(case.session_id);
        let encoded_attributes = case
            .request_attributes
            .as_ref()
            .map(|attributes| gzip_base64(&attributes.to_string()));
        let headers: Vec<(&str, &str)> = encoded_attributes
            .as_deref()
            .map(|value| vec![("x-amz-lex-request-attributes", value)])
            .unwrap_or_default();
        let reply = emulator
            .send_raw(
                "POST",
                &format!("{path}/utterance"),
                Bytes::from(case.utterance.clone()),
                TEXT_REQUEST_CONTENT_TYPE,
                &headers,
            )
            .await;
        assert_eq!(
            reply.status,
            200,
            "case {:?}: the turn must be served, got {} {:?}",
            case.name,
            reply.status,
            String::from_utf8_lossy(&reply.body)
        );

        // Each documented header the turn reports carries a JSON document.
        for name in ENCODED_HEADERS {
            if reply.header(name).is_none() {
                continue;
            }
            reported.insert(name);
            let payload = reply
                .lex_header_text(name)
                .unwrap_or_else(|| panic!("case {:?}: {name} is present", case.name));
            let document = serde_json::from_str::<Value>(&payload);
            assert!(
                document.is_ok(),
                "case {:?}: the payload of {name} must be one JSON document, got {payload:?}",
                case.name
            );
        }

        // The string-valued one: "the text used to process the request", read
        // back as the JSON string it is — not as the number or the literal its
        // characters happen to spell, and not as raw text.
        let transcript = reply.lex_header("x-amz-lex-input-transcript");
        assert_eq!(
            transcript,
            Some(Value::String(case.utterance.clone())),
            "case {:?}: expected the transcript as a JSON string, got {transcript:?}",
            case.name
        );

        // The structure-valued one stays a JSON object, which is what a client
        // inspects to decide the next turn.
        let state = reply.lex_header("x-amz-lex-session-state");
        assert!(
            state.as_ref().is_some_and(Value::is_object),
            "case {:?}: expected the session state as a JSON object, got {state:?}",
            case.name
        );
        let reported_state = state.unwrap_or(Value::Null);
        assert!(
            reported_state["intent"]["name"].as_str().is_some(),
            "case {:?}: the reported state names the intent the turn reached, \
             got {reported_state}",
            case.name
        );

        // The turn was taken against the session the headers report, so the
        // session a read reports is the one the turn advanced.
        let read = emulator.send("GET", &path, None).await;
        assert_eq!(
            read.status,
            200,
            "case {:?}: GetSession must find the session the turn advanced, got {} {:?}",
            case.name,
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        let session = read.json();
        assert_eq!(
            session.get("sessionId").and_then(Value::as_str),
            reply.header("x-amz-lex-session-id").as_deref(),
            "case {:?}: the turn and the read must name one session, got {session}",
            case.name
        );
    }

    // The table covers every member the rule names, so no header passes the
    // loop above merely by never being reported.
    let covered: BTreeSet<&str> = ENCODED_HEADERS.into_iter().collect();
    assert_eq!(
        reported, covered,
        "every documented header must be reported by at least one row, got {reported:?}"
    );
}
