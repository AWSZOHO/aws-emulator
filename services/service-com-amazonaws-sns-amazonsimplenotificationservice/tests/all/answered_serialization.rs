// SPDX-License-Identifier: CC0-1.0

//! WHICH SERIALIZATION this endpoint answers an AWS Query request in, driven over the wire:
//! every call below is an `awsQuery` HTTP request dispatched through the router the emulator
//! serves in production.
//!
//! RULE: the AWS Query protocol's own serialization is XML — `<{Action}Response>
//! <{Action}Result>…</{Action}Result><ResponseMetadata><RequestId/></ResponseMetadata>
//! </{Action}Response>` for a call it served and
//! `<ErrorResponse><Error><Type/><Code/><Message/></Error><RequestId/></ErrorResponse>` for one
//! it refused — and a caller that asks for nothing in particular (an SDK's request, which sends
//! no `Accept` or `*/*`) is answered that. A caller that ASKS for `application/json` is answered
//! the SAME document serialized as JSON instead:
//!
//! * `{"{Action}Response":{"{Action}Result":{…},"ResponseMetadata":{"RequestId":"…"}}}`
//! * `{"Error":{"Type":"…","Code":"…","Message":"…"},"RequestId":"…"}`
//!
//! and the JSON document carries the result's MEMBERS and not the query protocol's own
//! collection framing: a wrapped list (`<Topics><member>…</member></Topics>`) is the array of
//! what each item holds and a wrapped map (`<Attributes><entry><key/><value/></entry></Attributes>`)
//! is the object those pairs key. It also names every member the result DECLARES, not only the
//! ones the XML carried: a serialization of the modelled output states a member it has no value
//! for rather than leaving it out, so an absent optional member is `null` and a collection with
//! no items is the empty array. Nothing else changes — the status, the class and the sentence
//! are the ones this service answers either way.
//!
//! This is what a caller with no XML parser reads: code that signs this api's requests by hand,
//! and an API Gateway `AWS` integration placing a topic call for a client, which asks for
//! `application/json` on the integration request and forwards the answer to the client
//! unchanged.
//!
//! The rows vary what the rule generalises over: HOW the request states what it accepts (JSON
//! alone, JSON beside a quality parameter, JSON after another type, JSON spelled in another
//! case, nothing at all, anything at all, and the protocol's own XML named explicitly) crossed
//! with WHICH document the call is answered (a served listing, a refusal from a handler, a
//! refusal from a lookup miss, and a refusal from the ROUTING of an action this api does not
//! publish), and — in the second test — the KIND of collection the result carries.

use std::sync::Arc;

use service_com_amazonaws_sns_amazonsimplenotificationservice::state::{
    INVALID_NEXT_TOKEN_REFUSAL, TOPIC_DOES_NOT_EXIST,
};
use service_com_amazonaws_sns_amazonsimplenotificationservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use serde_json::{json, Value};

/// The region every request of this suite is addressed in.
const REGION: &str = "us-east-1";

/// The API version every request of this suite states: this service's model version
/// (`smithy_query(query="service_info")` gives `2010-03-31`).
const API_VERSION: &str = "2010-03-31";

/// The media type a caller asks for to be answered the JSON serialization, and the one such an
/// answer is announced under.
const JSON_MEDIA_TYPE: &str = "application/json";

/// The media type this protocol's own documents are announced under.
const XML_MEDIA_TYPE: &str = "text/xml";

/// What one answered call carries.
struct Answer {
    status: u16,
    media_type: Option<String>,
    body: String,
}

/// The emulator under test: one shared engine, one SNS service, one router.
struct Sns {
    router: MultiServiceRouter,
}

impl Sns {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// One `awsQuery` call of `action`, accepting `accepted` when the row states one — the
    /// form-encoded POST an SDK, a hand-rolled signer and an API Gateway `AWS` integration all
    /// send.
    async fn call(&self, action: &str, params: &[(&str, &str)], accepted: Option<&str>) -> Answer {
        let mut body = format!("Action={action}&Version={API_VERSION}");
        for (name, value) in params {
            body.push('&');
            body.push_str(name);
            body.push('=');
            body.push_str(&percent_encode(value));
        }
        let mut request = http::Request::builder()
            .method("POST")
            .uri("https://sns.amazonaws.com/")
            .header("host", format!("sns.{REGION}.amazonaws.com"))
            .header("content-type", "application/x-www-form-urlencoded")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDTESTTESTTESTTEST/20260101/{REGION}/sns/\
                     aws4_request, SignedHeaders=host, Signature=0000"
                ),
            );
        if let Some(accepted) = accepted {
            request = request.header("accept", accepted);
        }
        let request = request
            .body(bytes::Bytes::from(body))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        Answer {
            status: response.status().as_u16(),
            media_type: response
                .headers()
                .get("content-type")
                .and_then(|value| value.to_str().ok())
                .map(str::to_string),
            body: String::from_utf8_lossy(response.body()).to_string(),
        }
    }
}

/// Percent-encode one parameter value for a form body: everything but the unreserved set.
fn percent_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(byte as char);
            }
            other => encoded.push_str(&format!("%{other:02X}")),
        }
    }
    encoded
}

/// What stands in for the request id a document names, which is a per-run value: every
/// `RequestId` member is replaced by it, and the ids it replaced are answered beside the
/// document.
const REQUEST_ID_PLACEHOLDER: &str = "<the request this document answers>";

/// `value` with every `RequestId` member replaced by [`REQUEST_ID_PLACEHOLDER`], and the ids
/// that were replaced, so the rest of the document can be compared member for member.
fn without_request_ids(value: &mut Value, found: &mut Vec<String>) {
    match value {
        Value::Object(members) => {
            for (name, member) in members.iter_mut() {
                if name == "RequestId" {
                    if let Value::String(id) = member {
                        found.push(id.clone());
                    }
                    *member = Value::String(REQUEST_ID_PLACEHOLDER.to_string());
                    continue;
                }
                without_request_ids(member, found);
            }
        }
        Value::Array(items) => {
            for item in items {
                without_request_ids(item, found);
            }
        }
        _ => {}
    }
}

/// Every member NAME the document uses, at any depth — what the framing rule is read off.
fn member_names(value: &Value, names: &mut Vec<String>) {
    match value {
        Value::Object(members) => {
            for (name, member) in members {
                names.push(name.clone());
                member_names(member, names);
            }
        }
        Value::Array(items) => {
            for item in items {
                member_names(item, names);
            }
        }
        _ => {}
    }
}

/// Every string VALUE the document carries, at any depth, past the request-id placeholder —
/// the values the XML of the same document has to state too.
fn stated_values(value: &Value, values: &mut Vec<String>) {
    match value {
        Value::String(text) if text != REQUEST_ID_PLACEHOLDER => values.push(text.clone()),
        Value::Object(members) => {
            for member in members.values() {
                stated_values(member, values);
            }
        }
        Value::Array(items) => {
            for item in items {
                stated_values(item, values);
            }
        }
        _ => {}
    }
}

/// One document a row is answered: the call that produces it, the status it carries, the root
/// element of its XML form, and the whole JSON document that XML carries.
struct Document {
    case: &'static str,
    action: &'static str,
    params: Vec<(String, String)>,
    status: u16,
    xml_root: &'static str,
    owed: Value,
}

/// How a row states what it accepts, and whether that asks for JSON in particular.
const ASKS: &[(&str, Option<&str>, bool)] = &[
    ("JSON alone", Some(JSON_MEDIA_TYPE), true),
    ("JSON beside a quality parameter", Some("application/json; q=0.9"), true),
    ("JSON after another type", Some("text/xml, application/json"), true),
    ("JSON spelled in another case", Some("Application/JSON"), true),
    ("nothing at all, as an SDK's request states", None, false),
    ("anything at all, as a command-line client states", Some("*/*"), false),
    ("this protocol's own XML, named explicitly", Some(XML_MEDIA_TYPE), false),
];

/// An action this api does not publish, which its ROUTING refuses rather than any handler.
const UNPUBLISHED_ACTION: &str = "NotAnAction";

#[tokio::test]
async fn a_request_asking_for_json_is_answered_the_same_document_as_json() {
    let sns = Sns::new();
    let created = sns
        .call("CreateTopic", &[("Name", "asked-serialization")], None)
        .await;
    assert_eq!(
        created.status, 200,
        "setup CreateTopic: expected 200, got {} / {}",
        created.status, created.body
    );
    let topic = element(&created.body, "TopicArn")
        .unwrap_or_else(|| panic!("setup CreateTopic: no TopicArn in {}", created.body));
    let absent = format!("arn:aws:sns:{REGION}:000000000000:no-such-topic");

    let documents: Vec<Document> = vec![
        Document {
            case: "a served listing, whose result carries a wrapped list of structures",
            action: "ListTopics",
            params: Vec::new(),
            status: 200,
            xml_root: "ListTopicsResponse",
            owed: json!({
                "ListTopicsResponse": {
                    "ListTopicsResult": {
                        "Topics": [{ "TopicArn": topic.clone() }],
                        // The listing minted no continuation token for this page, and a
                        // document serialized as JSON states the member it has no value for
                        // rather than leaving it out.
                        "NextToken": Value::Null,
                    },
                    "ResponseMetadata": { "RequestId": REQUEST_ID_PLACEHOLDER },
                },
            }),
        },
        Document {
            case: "a refusal a handler raised: a pagination token this listing never minted",
            action: "ListTopics",
            params: vec![("NextToken".to_string(), "bogus".to_string())],
            status: 400,
            xml_root: "ErrorResponse",
            owed: json!({
                "Error": {
                    "Type": "Sender",
                    "Code": "InvalidParameter",
                    "Message": INVALID_NEXT_TOKEN_REFUSAL,
                },
                "RequestId": REQUEST_ID_PLACEHOLDER,
            }),
        },
        Document {
            case: "a refusal a lookup miss raised: a topic this account does not have",
            action: "GetTopicAttributes",
            params: vec![("TopicArn".to_string(), absent.clone())],
            status: 404,
            xml_root: "ErrorResponse",
            owed: json!({
                "Error": {
                    "Type": "Sender",
                    "Code": "NotFound",
                    "Message": TOPIC_DOES_NOT_EXIST,
                },
                "RequestId": REQUEST_ID_PLACEHOLDER,
            }),
        },
        Document {
            case: "a refusal the ROUTING raised: an action this api does not publish",
            action: UNPUBLISHED_ACTION,
            params: Vec::new(),
            status: 400,
            xml_root: "ErrorResponse",
            owed: json!({
                "Error": {
                    "Type": "Sender",
                    "Code": "InvalidAction",
                    "Message": ::service_common::query_unresolved_action::unresolved_pair_message(
                        UNPUBLISHED_ACTION,
                        API_VERSION,
                    ),
                },
                "RequestId": REQUEST_ID_PLACEHOLDER,
            }),
        },
    ];

    for document in &documents {
        let params: Vec<(&str, &str)> = document
            .params
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        for (ask, accepted, asks_for_json) in ASKS {
            let case = format!("{} / accepting {ask}", document.case);
            let answered = sns.call(document.action, &params, *accepted).await;
            let body = &answered.body;
            assert_eq!(
                answered.status, document.status,
                "case {case:?}: expected HTTP {}, got {} / {body}",
                document.status, answered.status
            );
            match asks_for_json {
                true => {
                    assert_eq!(
                        answered.media_type.as_deref(),
                        Some(JSON_MEDIA_TYPE),
                        "case {case:?}: expected the media type the caller asked for, got {:?} \
                         / {body}",
                        answered.media_type
                    );
                    let mut read: Value = serde_json::from_str(body)
                        .unwrap_or_else(|error| panic!("case {case:?}: {error}: {body}"));
                    let mut ids = Vec::new();
                    without_request_ids(&mut read, &mut ids);
                    assert_eq!(
                        read, document.owed,
                        "case {case:?}: expected {}, got {read}",
                        document.owed
                    );
                    assert!(
                        ids.len() == 1
                            && !ids[0].is_empty()
                            && ids[0] == ids[0].to_ascii_lowercase(),
                        "case {case:?}: expected the document to name the one request it \
                         answers, got {ids:?} / {body}"
                    );
                }
                false => {
                    assert_eq!(
                        answered.media_type.as_deref(),
                        Some(XML_MEDIA_TYPE),
                        "case {case:?}: expected this protocol's own media type, got {:?} / \
                         {body}",
                        answered.media_type
                    );
                    assert!(
                        past_prolog(body).starts_with(&format!("<{}", document.xml_root)),
                        "case {case:?}: expected the <{}> document, got {body}",
                        document.xml_root
                    );
                    let mut values = Vec::new();
                    stated_values(&document.owed, &mut values);
                    for value in &values {
                        assert!(
                            body.contains(value),
                            "case {case:?}: expected the same document to state {value:?}, got \
                             {body}"
                        );
                    }
                }
            }
        }
    }
}

/// RULE: the JSON document names every member the result DECLARES, carrying the result's own
/// members and not the query protocol's collection framing — so a client reads a list as an
/// array, a map as an object, and a member the answer has no value for as `null` rather than as
/// an absent key it cannot tell from a misspelled one.
///
/// The rows differ along the KIND of collection the result carries: a wrapped list of
/// structures, a wrapped map of attributes, a listing that mints a continuation token beside
/// its list, and a listing with nothing at all to report.
#[tokio::test]
async fn the_json_document_carries_the_results_own_members() {
    let sns = Sns::new();
    let created = sns
        .call("CreateTopic", &[("Name", "member-framing")], None)
        .await;
    let topic = element(&created.body, "TopicArn")
        .unwrap_or_else(|| panic!("setup CreateTopic: no TopicArn in {}", created.body));
    let named = sns
        .call(
            "SetTopicAttributes",
            &[
                ("TopicArn", topic.as_str()),
                ("AttributeName", "DisplayName"),
                ("AttributeValue", "orders"),
            ],
            None,
        )
        .await;
    assert_eq!(
        named.status, 200,
        "setup SetTopicAttributes: expected 200, got {} / {}",
        named.status, named.body
    );
    let subscribed = sns
        .call(
            "Subscribe",
            &[
                ("TopicArn", topic.as_str()),
                ("Protocol", "email"),
                ("Endpoint", "orders@example.com"),
            ],
            None,
        )
        .await;
    assert_eq!(
        subscribed.status, 200,
        "setup Subscribe: expected 200, got {} / {}",
        subscribed.status, subscribed.body
    );

    // A wrapped LIST of structures: the array of what each item holds.
    let listed = document(&sns, "ListTopics", &[]).await;
    assert_eq!(
        listed["ListTopicsResponse"]["ListTopicsResult"]["Topics"],
        json!([{ "TopicArn": topic.clone() }]),
        "case \"a wrapped list of structures\": expected the array of what each item holds, \
         got {listed}"
    );

    // A wrapped MAP: the object its pairs key. The attribute set is the topic's own, so the
    // two members asserted are the ones this setup put there.
    let attributes = document(&sns, "GetTopicAttributes", &[("TopicArn", topic.as_str())]).await;
    let read = &attributes["GetTopicAttributesResponse"]["GetTopicAttributesResult"]["Attributes"];
    assert_eq!(
        (
            read["TopicArn"].as_str(),
            read["DisplayName"].as_str(),
            read.is_object()
        ),
        (Some(topic.as_str()), Some("orders"), true),
        "case \"a wrapped map\": expected the object its pairs key, got {attributes}"
    );

    // A listing that MINTS a continuation token states it beside its list, which is what makes
    // paging possible for a client reading the JSON document.
    let subscriptions = document(&sns, "ListSubscriptions", &[]).await;
    let result = &subscriptions["ListSubscriptionsResponse"]["ListSubscriptionsResult"];
    assert_eq!(
        (
            result["Subscriptions"]
                .as_array()
                .map(|items| items.len()),
            result["Subscriptions"][0]["TopicArn"].as_str(),
            result["NextToken"].as_str().is_some(),
        ),
        (Some(1), Some(topic.as_str()), true),
        "case \"a listing that mints a continuation token\": expected the array beside the \
         token, got {subscriptions}"
    );

    // None of the three documents leaves the protocol's own framing in the JSON.
    for (case, read) in [
        ("a wrapped list of structures", &listed),
        ("a wrapped map", &attributes),
        ("a listing that mints a continuation token", &subscriptions),
    ] {
        let mut names = Vec::new();
        member_names(read, &mut names);
        for framing in ["member", "entry", "key", "value"] {
            assert!(
                !names.iter().any(|name| name == framing),
                "case {case:?}: expected no {framing:?} wrapper in the JSON document, got {read}"
            );
        }
    }

    // A listing with NOTHING to report still names every member its result declares: the
    // collection the protocol spelled as an element with no items is the empty array, and the
    // continuation token it minted none of is stated as having no value.
    let bare = sns
        .call("CreateTopic", &[("Name", "member-framing-bare")], None)
        .await;
    let bare = element(&bare.body, "TopicArn")
        .unwrap_or_else(|| panic!("setup CreateTopic: no TopicArn in {}", bare.body));
    let empty = document(&sns, "ListSubscriptionsByTopic", &[("TopicArn", bare.as_str())]).await;
    assert_eq!(
        empty["ListSubscriptionsByTopicResponse"]["ListSubscriptionsByTopicResult"],
        json!({ "Subscriptions": [], "NextToken": Value::Null }),
        "case \"a listing with nothing to report\": expected every member the result declares, \
         got {empty}"
    );
}

/// The JSON document `action` is answered with, asked for as JSON.
async fn document(sns: &Sns, action: &str, params: &[(&str, &str)]) -> Value {
    let answered = sns.call(action, params, Some(JSON_MEDIA_TYPE)).await;
    assert_eq!(
        answered.status, 200,
        "case {action:?}: expected 200, got {} / {}",
        answered.status, answered.body
    );
    serde_json::from_str(&answered.body)
        .unwrap_or_else(|error| panic!("case {action:?}: {error}: {}", answered.body))
}

/// The text of the first `<tag>…</tag>` element of an XML body, which the setup calls above
/// read the topic they created out of.
fn element(body: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = body.find(&open)? + open.len();
    let end = body[start..].find(&close)? + start;
    Some(body[start..end].to_string())
}

/// `body` past an XML prolog (`<?xml …?>`), which a renderer may write ahead of the document's
/// own root element; `body` itself for a document written without one.
fn past_prolog(body: &str) -> &str {
    match body.strip_prefix("<?") {
        Some(_) => body
            .split_once("?>")
            .map_or(body, |(_prolog, document)| document),
        None => body,
    }
}
