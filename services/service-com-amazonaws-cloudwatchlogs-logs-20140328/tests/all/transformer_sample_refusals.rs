// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the two refusals a transformer's PARSER earns: a configuration that
//! does not begin with one, and a sample the parser it begins with cannot read.
//!
//! RULE 1: a processor pipeline whose FIRST processor is not a parse-type one is refused with the
//! sentence CloudWatch Logs publishes for that condition — `Transformer config should begin with
//! parser. Allowed parsers are <the parsers it publishes, in the order it publishes them>` —
//! entirely fixed text, carrying nothing of the request. The sentence is a property of the RULE
//! rather than of one operation, so every surface that configures a pipeline states it: the
//! transformer put, the dry run of a configuration, and the account-level transformer policy.
//!
//! RULE 2: `TestTransformer` "lets you use a sample log event to test the transformations", so a
//! sample a parse-type processor of the configuration cannot read AS the format that processor
//! parses is the parameter being specified incorrectly: 400 `InvalidParameterException`,
//! `Failed to parse the log event for Processor: <the processor class that failed>. Error
//! occurred while parsing source value: null`. An INGEST of the same event has no caller to
//! answer, so it is stored — untransformed — exactly as it was before.
//!
//! The rows span what each rule generalises over: for RULE 1, every processor kind that is not a
//! parser leading a pipeline, a pipeline of one processor and of several, and the three surfaces
//! that take one; for RULE 2, the ways a sample is not a JSON document (bare text, a truncated
//! document, a trailing comma, an unquoted key, the empty string), the position of the offending
//! sample in the batch, a parser reading a NON-DEFAULT source, and the counter-cases a document
//! the parser does read — an object, and the JSON scalars that name no key to place.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a response
//! that is not computed from the shared store cannot pass.

use serde_json::{json, Value};

use crate::harness::{batch, group_with_stream, now_ms, Logs};

/// The operations under test.
const TEST_TRANSFORMER: &str = "TestTransformer";
const PUT_TRANSFORMER: &str = "PutTransformer";
const PUT_ACCOUNT_POLICY: &str = "PutAccountPolicy";
const PUT_EVENTS: &str = "PutLogEvents";
const GET_EVENTS: &str = "GetLogEvents";

/// The code CloudWatch Logs refuses an incorrectly specified parameter with.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The sentence CloudWatch Logs publishes for a configuration that does not begin with a
/// parser, written out here rather than read from the crate so the wording is pinned by the
/// test. The parsers it lists, and their order, are the set the service publishes in this very
/// sentence — which is more than the model's `Processor` structure declares.
fn leading_parser_sentence() -> String {
    "Transformer config should begin with parser. Allowed parsers are parsePostgres, parseWAF, \
     parseCloudfront, parseCloudfrontOCSF, parseRoute53, parseLambda, parseVPC, parseSyslog, \
     parseRDS, parseCiscoFTD, parseF5BigIP, parseCiscoISE, parseForescoutNac, parseInfobloxDDI, \
     parseToOCSF, parseJSON, grok, csv, parseKeyValue"
        .to_string()
}

/// The sentence a sample the `parseJSON` processor could not read is refused with.
fn json_parse_failure_sentence() -> String {
    "Failed to parse the log event for Processor: JsonParserProcessor. Error occurred while \
     parsing source value: null"
        .to_string()
}

/// A processor block naming `member` with a configuration every kind of it takes.
fn processor(member: &str) -> Value {
    match member {
        "grok" => json!({"grok": {"match": "%{WORD:verb}"}}),
        "csv" => json!({"csv": {}}),
        "parseJSON" => json!({"parseJSON": {}}),
        "addKeys" => json!({"addKeys": {"entries": [{"key": "env", "value": "prod"}]}}),
        "trimString" => json!({"trimString": {"withKeys": ["message"]}}),
        "upperCaseString" => json!({"upperCaseString": {"withKeys": ["message"]}}),
        "lowerCaseString" => json!({"lowerCaseString": {"withKeys": ["message"]}}),
        "deleteKeys" => json!({"deleteKeys": {"withKeys": ["env"]}}),
        "renameKeys" => json!({"renameKeys": {"entries": [{"key": "a", "renameTo": "b"}]}}),
        "copyValue" => json!({"copyValue": {"entries": [{"source": "a", "target": "b"}]}}),
        "splitString" => {
            json!({"splitString": {"entries": [{"source": "message", "delimiter": ","}]}})
        }
        "substituteString" => json!({"substituteString": {"entries": [
            {"source": "message", "from": "a", "to": "b"},
        ]}}),
        "typeConverter" => {
            json!({"typeConverter": {"entries": [{"key": "a", "type": "string"}]}})
        }
        other => panic!("the suite names no processor {other}"),
    }
}

/// The processor kinds that are NOT parsers, each of which may lead no pipeline. Source: the
/// model's `Processor` members minus the parse-type ones.
const MUTATE_KINDS: [&str; 9] = [
    "addKeys",
    "copyValue",
    "deleteKeys",
    "lowerCaseString",
    "renameKeys",
    "splitString",
    "substituteString",
    "trimString",
    "typeConverter",
];

/// RULE 1: every surface that configures a processor pipeline refuses one that does not begin
/// with a parser, with the published sentence and nothing of the request in it.
#[tokio::test]
async fn a_pipeline_that_does_not_begin_with_a_parser_is_refused_with_the_published_sentence() {
    let logs = Logs::new();
    let group = "/transformer-sample/leading";
    logs.ok("CreateLogGroup", &json!({"logGroupName": group}))
        .await;
    let expected = leading_parser_sentence();

    for member in MUTATE_KINDS {
        // (case, operation, body) — the three surfaces that take a pipeline, each given a
        // pipeline this kind leads: one processor alone, and one with a parser behind it, so
        // what is refused is the FIRST position rather than the absence of a parser.
        let alone = json!([processor(member)]);
        let behind = json!([processor(member), processor("parseJSON")]);
        let rows: Vec<(String, &str, Value)> = vec![
            (
                format!("{member} alone, tested"),
                TEST_TRANSFORMER,
                json!({"transformerConfig": alone, "logEventMessages": ["{\"a\":1}"]}),
            ),
            (
                format!("{member} ahead of a parser, tested"),
                TEST_TRANSFORMER,
                json!({"transformerConfig": behind, "logEventMessages": ["{\"a\":1}"]}),
            ),
            (
                format!("{member} ahead of a parser, put on a log group"),
                PUT_TRANSFORMER,
                json!({"logGroupIdentifier": group, "transformerConfig": behind}),
            ),
            (
                format!("{member} ahead of a parser, in an account policy"),
                PUT_ACCOUNT_POLICY,
                json!({
                    "policyName": format!("transform-{member}"),
                    "policyType": "TRANSFORMER_POLICY",
                    "policyDocument": behind.to_string(),
                }),
            ),
        ];
        for (case, operation, body) in rows {
            let (code, message) = logs.refusal(operation, &body).await;
            assert_eq!(
                code, INVALID_PARAMETER,
                "case {case:?}: expected {INVALID_PARAMETER}, got {code} / {message:?}"
            );
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
            assert!(
                !message.contains(member),
                "case {case:?}: the sentence states nothing of the request, got {message:?}"
            );
        }
    }
}

/// One sample and what testing a `parseJSON` pipeline over it must answer.
struct Sample {
    /// What this row varies, named in every assertion.
    case: &'static str,
    /// The `logEventMessages` the test is handed.
    messages: Vec<&'static str>,
    /// Whether the configuration is refused for a sample its parser could not read.
    refused: bool,
}

/// Every row.
fn samples() -> Vec<Sample> {
    vec![
        Sample {
            case: "bare text",
            messages: vec!["plain text WARN 42"],
            refused: true,
        },
        Sample {
            case: "a truncated document",
            messages: vec!["{\"a\": 1"],
            refused: true,
        },
        Sample {
            case: "a document with a trailing comma",
            messages: vec!["{\"a\": 1,}"],
            refused: true,
        },
        Sample {
            case: "a document whose key is not quoted",
            messages: vec!["{a: 1}"],
            refused: true,
        },
        Sample {
            case: "the SECOND sample of the batch",
            messages: vec!["{\"a\": 1}", "not a document"],
            refused: true,
        },
        Sample {
            case: "a document the parser reads",
            messages: vec!["{\"a\": 1, \"b\": {\"c\": \"two\"}}"],
            refused: false,
        },
        Sample {
            case: "every sample of a batch a document",
            messages: vec!["{\"a\": 1}", "{\"b\": 2}", "{\"c\": 3}"],
            refused: false,
        },
        // A JSON scalar IS a document: it parses, and names no key to place at the root, so
        // the parse this rule is about did not fail.
        Sample {
            case: "a JSON number",
            messages: vec!["42"],
            refused: false,
        },
        Sample {
            case: "a JSON string",
            messages: vec!["\"text\""],
            refused: false,
        },
        Sample {
            case: "a JSON null",
            messages: vec!["null"],
            refused: false,
        },
    ]
}

/// RULE 2: a sample `parseJSON` cannot read is refused, naming the processor class that failed;
/// a sample it reads is transformed and reported.
#[tokio::test]
async fn a_sample_the_parser_cannot_read_is_refused_naming_the_processor() {
    let logs = Logs::new();
    let expected = json_parse_failure_sentence();
    for sample in samples() {
        let case = sample.case;
        let body = json!({
            "transformerConfig": [processor("parseJSON")],
            "logEventMessages": sample.messages,
        });
        if sample.refused {
            let (code, message) = logs.refusal(TEST_TRANSFORMER, &body).await;
            assert_eq!(
                code, INVALID_PARAMETER,
                "case {case:?}: expected {INVALID_PARAMETER}, got {code} / {message:?}"
            );
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
            for submitted in &sample.messages {
                assert!(
                    !message.contains(submitted),
                    "case {case:?}: the sentence carries nothing of the sample, got {message:?}"
                );
            }
            continue;
        }
        let answered = logs.ok(TEST_TRANSFORMER, &body).await;
        let reported = answered["transformedLogs"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: a test reports transformedLogs, got {answered}"))
            .len();
        assert_eq!(
            reported,
            sample.messages.len(),
            "case {case:?}: expected one entry per sample, got {answered}"
        );
    }
}

/// RULE 2 over a NON-DEFAULT source: the parser reads the field its configuration names, so
/// what decides the refusal is the text at THAT field — not the sample's own form.
#[tokio::test]
async fn the_parse_that_fails_is_the_one_at_the_source_the_processor_names() {
    let logs = Logs::new();
    let expected = json_parse_failure_sentence();
    // A first `parseJSON` lifts the document's members to the root; the second reads one of
    // them. (case, the sample, whether the nested text at `inner` is a document)
    let rows = [
        ("a nested document", r#"{"inner": "{\"deep\": 1}"}"#, false),
        ("nested text that is no document", r#"{"inner": "deep=1"}"#, true),
    ];
    let config = json!([
        {"parseJSON": {}},
        {"parseJSON": {"source": "inner", "destination": "parsed"}},
    ]);
    for (case, sample, refused) in rows {
        let body = json!({"transformerConfig": config, "logEventMessages": [sample]});
        if refused {
            let (code, message) = logs.refusal(TEST_TRANSFORMER, &body).await;
            assert_eq!(
                code, INVALID_PARAMETER,
                "case {case:?}: expected {INVALID_PARAMETER}, got {code} / {message:?}"
            );
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
            continue;
        }
        let answered = logs.ok(TEST_TRANSFORMER, &body).await;
        let produced = answered["transformedLogs"][0]["transformedEventMessage"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a transformed message is text, got {answered}"))
            .to_string();
        let parsed: Value = serde_json::from_str(&produced)
            .unwrap_or_else(|_| panic!("case {case:?}: the transformed event is a document, got {produced}"));
        assert_eq!(
            parsed["parsed"]["deep"],
            json!(1),
            "case {case:?}: the nested document is parsed under the destination, got {parsed}"
        );
    }
}

/// An INGEST of a sample the transformer's parser cannot read is NOT refused: there is no
/// caller to answer, so the event is stored as it arrived and read back unchanged.
#[tokio::test]
async fn an_ingested_event_the_parser_cannot_read_is_stored_untransformed() {
    let logs = Logs::new();
    let group = "/transformer-sample/ingest";
    let stream = "events";
    group_with_stream(&logs, group, stream, None).await;
    logs.ok(
        PUT_TRANSFORMER,
        &json!({"logGroupIdentifier": group, "transformerConfig": [processor("parseJSON")]}),
    )
    .await;

    let at = now_ms() - 60 * 1_000;
    let message = "plain text the parser cannot read";
    logs.ok(
        PUT_EVENTS,
        &json!({
            "logGroupName": group,
            "logStreamName": stream,
            "logEvents": batch(&[(at, message)]),
        }),
    )
    .await;

    let read = logs
        .ok(
            GET_EVENTS,
            &json!({"logGroupName": group, "logStreamName": stream}),
        )
        .await;
    assert_eq!(
        read["events"][0]["message"].as_str(),
        Some(message),
        "an ingested event is stored as it arrived, got {read}"
    );
}
