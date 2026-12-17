// SPDX-License-Identifier: CC0-1.0

//! WHICH tag keys Amazon Data Lifecycle Manager accepts, on the wire.
//!
//! One rule, asserted over every operation whose input carries a key of the tag
//! key shape and over every dimension the rule generalises along, rather than the
//! one request an issue cited:
//!
//! > A value a request states for a member whose shape declares constraints is
//! > accepted only when it satisfies ALL of them. `TagKey` is `@length(min: 1,
//! > max: 128)` and `@pattern(^(?!aws:)[a-zA-Z+-=._:/]+$)`
//! > (`smithy_query(query="shape", shape="TagKey")`), whose character class is
//! > the ASCII letters plus the range from `+` (U+002B) to `=` (U+003D) — the
//! > digits and `+ , - . / : ; < =` — plus `_`, so a key holding any other
//! > character, or none, or more than 128 of them, is a parameter the service
//! > refuses: HTTP 400 `InvalidRequestException` carrying that class's `Code` and
//! > a `Message` naming the parameter it refused and the value it held, exactly as
//! > every other parameter outside a modelled constraint is refused. A key the
//! > shape does admit is stored and read back unchanged.
//!
//! The rows differ along the character that puts the key outside the class (one
//! on each side of the range's bounds, punctuation, whitespace, text outside
//! ASCII), the key's length (each published bound and one past it), the operation
//! that carries the key (`TagResource` and `CreateLifecyclePolicy` carry a
//! `TagMap`, `UntagResource` a `TagKeyList`), how many keys the request carries
//! and where the refused one sits among them.
//!
//! Every row goes through the router, so each case exercises routing, the query
//! or body binding of the keys, the member-constraint walk, the handler and the
//! persisted state — the same path a client takes.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_dlm_dlm_20180112::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every call here is signed for.
const REGION: &str = "us-east-2";

/// The modelled class a refused parameter is stated in, its `@httpError` status
/// and the `Code` that class reports (`smithy_query(query="shape",
/// shape="InvalidRequestException")`). Spelled out here rather than read from the
/// crate, so a wrong constant cannot make this test pass.
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";
const INVALID_REQUEST_STATUS: u16 = 400;
const INVALID_PARAMETER_CODE: &str = "InvalidParameter";

/// The class the service states a key under the reserved prefix in, and its
/// status (see `reserved_tag_key_refusal_class`): the refusal that is answered
/// first when a key is outside the shape on both counts.
const BAD_REQUEST_EXCEPTION: &str = "BadRequestException";
const BAD_REQUEST_STATUS: u16 = 400;

/// The bounds `TagKey`'s `@length` publishes.
const TAG_KEY_MIN_LENGTH: usize = 1;
const TAG_KEY_MAX_LENGTH: usize = 128;

/// The status a served `TagResource` / `UntagResource` answers
/// (`OPERATIONS.md`).
const TAG_RESOURCE_STATUS: u16 = 204;
const UNTAG_RESOURCE_STATUS: u16 = 200;

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the status, the `x-amzn-errortype` header and the
/// JSON body.
#[derive(Debug)]
struct Answer {
    status: u16,
    error_type: String,
    body: Value,
}

impl Answer {
    /// The error shape this answer names, as a restJson1 client resolves it: the
    /// `x-amzn-errortype` header, falling back to the body's `__type`, with any
    /// `namespace#` prefix stripped.
    fn error_shape(&self) -> &str {
        let named = if self.error_type.is_empty() {
            self.body["__type"].as_str().unwrap_or_default()
        } else {
            self.error_type.as_str()
        };
        named.rsplit('#').next().unwrap_or_default()
    }
}

/// A SigV4 credential scope naming this service in `REGION`; it is what routes a
/// request to dlm.
fn signed_for(region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/dlm/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("dlm.{REGION}.amazonaws.com"))
        .header("authorization", signed_for(REGION));
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer {
        status,
        error_type,
        body,
    }
}

/// `/tags/{ResourceArn}` for `arn`. The label is a single path segment, so the
/// ARN's `/` is percent-encoded.
fn tags_uri(arn: &str) -> String {
    format!("/tags/{}", arn.replace('/', "%2F"))
}

/// Percent-encode one tag key for the query string: a URI carries ASCII only and
/// a tag key is arbitrary text, so every byte outside the unreserved set is
/// escaped and reaches the handler as the byte the caller sent.
fn encoded(key: &str) -> String {
    let mut encoded = String::new();
    for byte in key.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(*byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// `DELETE /tags/{arn}?tagKeys=...` naming `keys`, one query entry each.
fn untag_uri(arn: &str, keys: &[&str]) -> String {
    let query = keys
        .iter()
        .map(|key| format!("tagKeys={}", encoded(key)))
        .collect::<Vec<_>>()
        .join("&");
    format!("{}?{query}", tags_uri(arn))
}

/// The role every policy here names: one this account may pass.
fn role_arn() -> String {
    format!(
        "arn:aws:iam::{}:role/AWSDataLifecycleManagerDefaultRole",
        engine::emulator_account_id()
    )
}

/// A well-formed `CreateLifecyclePolicy` request, as a client sends it.
fn create_request(description: &str) -> Value {
    json!({
        "ExecutionRoleArn": role_arn(),
        "Description": description,
        "State": "ENABLED",
        "PolicyDetails": {
            "PolicyType": "EBS_SNAPSHOT_MANAGEMENT",
            "ResourceTypes": ["VOLUME"],
            "TargetTags": [{"Key": "backup", "Value": "daily"}],
            "Schedules": [{
                "Name": "Daily",
                "CreateRule": {"Interval": 24, "IntervalUnit": "HOURS", "Times": ["03:00"]},
                "RetainRule": {"Count": 1},
            }],
        },
    })
}

/// Create one policy, asserting it was accepted, and answer its id and its stored
/// `PolicyArn`.
async fn created_policy(router: &MultiServiceRouter, description: &str) -> (String, String) {
    let created = call(router, "POST", "/policies", Some(create_request(description))).await;
    assert_eq!(
        created.status, 200,
        "case {description:?}: the subject policy must be created, got {} with {:?}",
        created.status, created.body
    );
    let id = created.body["PolicyId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {description:?}: a create must report a PolicyId, got {:?}",
                created.body
            )
        })
        .to_string();
    let arn = policy(router, &id).await["PolicyArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {description:?}: a policy must report its ARN"))
        .to_string();
    (id, arn)
}

/// The policy `GetLifecyclePolicy` reports for `id`.
async fn policy(router: &MultiServiceRouter, id: &str) -> Value {
    let read = call(router, "GET", &format!("/policies/{id}"), None).await;
    assert_eq!(
        read.status, 200,
        "case {id:?}: the policy must be readable, got {} with {:?}",
        read.status, read.body
    );
    read.body["Policy"].clone()
}

/// The tags `ListTagsForResource` reports for `arn`.
async fn listed_tags(router: &MultiServiceRouter, arn: &str) -> Value {
    let listed = call(router, "GET", &tags_uri(arn), None).await;
    assert_eq!(
        listed.status, 200,
        "case {arn:?}: the tags must be listable, got {} with {:?}",
        listed.status, listed.body
    );
    listed.body["Tags"].clone()
}

/// How many lifecycle policies the calling region holds.
async fn policy_count(router: &MultiServiceRouter) -> usize {
    let listed = call(router, "GET", "/policies", None).await;
    assert_eq!(
        listed.status, 200,
        "the policies must be listable, got {} with {:?}",
        listed.status, listed.body
    );
    listed.body["Policies"].as_array().map_or(0, Vec::len)
}

/// Assert `answer` is this service's refusal of a parameter: the modelled class,
/// its status, its `Code`, and `Message` as `expected_message` spells it.
fn assert_parameter_refused(case: &str, answer: &Answer, expected_message: &str) {
    assert_eq!(
        answer.status, INVALID_REQUEST_STATUS,
        "case {case:?}: expected HTTP {INVALID_REQUEST_STATUS}, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_shape(),
        INVALID_REQUEST_EXCEPTION,
        "case {case:?}: expected the modelled {INVALID_REQUEST_EXCEPTION}, got {:?} with {:?}",
        answer.error_type,
        answer.body
    );
    assert_eq!(
        answer.body["Code"],
        json!(INVALID_PARAMETER_CODE),
        "case {case:?}: expected Code {INVALID_PARAMETER_CODE:?}, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.body["Message"],
        json!(expected_message),
        "case {case:?}: expected Message {expected_message:?}, got {:?}",
        answer.body
    );
}

/// How a refused parameter is stated: the parameter, then the value it held in
/// braces, the parameters joined by `, ` after the fixed text.
fn invalid_parameters(parameters: &[String]) -> String {
    format!(
        "The following parameter(s) are invalid: {}",
        parameters.join(", ")
    )
}

/// The `Message` a refused key of a `TagMap` produces: the map member
/// subscripted by the entry's key, then the key as the value it held.
fn refused_map_key(key: &str) -> String {
    invalid_parameters(&[format!("Tags[{key}] {{{key}}}")])
}

/// The `Message` a refused member of a `TagKeyList` produces: the list member
/// subscripted by the element's 1-based position, then the key.
fn refused_list_key(position: usize, key: &str) -> String {
    invalid_parameters(&[format!("TagKeys[{position}] {{{key}}}")])
}

/// Every tag key the `TagKey` shape does NOT admit, by the dimension that puts it
/// outside: the characters on each side of the range the class spans, punctuation
/// and whitespace the class leaves out, text outside ASCII, and each published
/// length bound overstepped. The character class and its bounds are
/// `smithy_query(query="shape", shape="TagKey")`'s `@pattern`,
/// `^(?!aws:)[a-zA-Z+-=._:/]+$`.
fn keys_outside_the_shape() -> Vec<(&'static str, String)> {
    vec![
        ("a space inside the key", "my key".to_string()),
        ("a space alone", " ".to_string()),
        ("a tab inside the key", "my\tkey".to_string()),
        ("an exclamation mark", "tag!".to_string()),
        // `*` is U+002A, one below the `+` the range opens at.
        ("the character one below the range", "a*b".to_string()),
        // `>` is U+003E, one above the `=` the range closes at.
        ("the character one above the range", "a>b".to_string()),
        ("an at sign", "team@example".to_string()),
        ("a hash", "team#one".to_string()),
        ("a question mark", "team?".to_string()),
        ("a backslash", "team\\one".to_string()),
        ("a brace", "team{one}".to_string()),
        ("a percent sign", "100%".to_string()),
        ("text outside ASCII", "ключ".to_string()),
        ("an accented letter", "clé".to_string()),
        ("an emoji", "🔑".to_string()),
        // The length bounds, each overstepped by one.
        (
            "one character fewer than the minimum",
            String::new(),
        ),
        (
            "one character more than the maximum",
            "k".repeat(TAG_KEY_MAX_LENGTH + 1),
        ),
    ]
}

/// Every tag key the shape DOES admit: one entry per character the class spans —
/// including the ones no issue cited — and each published length bound exactly.
fn keys_inside_the_shape() -> Vec<(&'static str, String)> {
    vec![
        ("lower-case letters", "team".to_string()),
        ("upper-case letters", "TEAM".to_string()),
        ("digits", "team2".to_string()),
        ("the plus the range opens at", "a+b".to_string()),
        ("a comma", "a,b".to_string()),
        ("a hyphen", "a-b".to_string()),
        ("a full stop", "a.b".to_string()),
        ("a solidus", "a/b".to_string()),
        ("a colon", "a:b".to_string()),
        ("a semicolon", "a;b".to_string()),
        ("a less-than sign", "a<b".to_string()),
        ("the equals the range closes at", "a=b".to_string()),
        ("an underscore", "a_b".to_string()),
        // The reservation is on the prefix `aws:`, so the three letters alone are
        // a key like any other.
        ("the reserved prefix without its colon", "aws".to_string()),
        ("exactly the minimum length", "k".repeat(TAG_KEY_MIN_LENGTH)),
        ("exactly the maximum length", "k".repeat(TAG_KEY_MAX_LENGTH)),
    ]
}

/// A key outside the shape is refused by every operation whose input carries one,
/// and nothing it would have written is written.
#[tokio::test]
async fn a_tag_key_outside_the_shape_is_refused_wherever_the_shape_is_carried() {
    let router = emulator();
    let (subject, arn) = created_policy(&router, "the tag subject").await;
    // One key the shape admits, so a refused request is seen to leave the tags
    // it would have changed exactly as they were.
    let tagged = call(
        &router,
        "POST",
        &tags_uri(&arn),
        Some(json!({"Tags": {"team": "backups"}})),
    )
    .await;
    assert_eq!(
        tagged.status, TAG_RESOURCE_STATUS,
        "the subject must be tagged, got {} with {:?}",
        tagged.status, tagged.body
    );
    let tags_before = listed_tags(&router, &arn).await;

    for (case, key) in keys_outside_the_shape() {
        // TagResource: the key is a `TagMap` key, named by the entry it keys.
        let refused = call(
            &router,
            "POST",
            &tags_uri(&arn),
            Some(json!({"Tags": {key.clone(): "v"}})),
        )
        .await;
        assert_parameter_refused(
            &format!("TagResource: {case}"),
            &refused,
            &refused_map_key(&key),
        );
        assert_eq!(
            listed_tags(&router, &arn).await,
            tags_before,
            "case {case:?}: a refused TagResource must leave the stored tags at {tags_before:?}"
        );

        // UntagResource: the same shape, reached as a `TagKeyList` member, named
        // by its 1-based position.
        let refused = call(&router, "DELETE", &untag_uri(&arn, &[&key]), None).await;
        assert_parameter_refused(
            &format!("UntagResource: {case}"),
            &refused,
            &refused_list_key(1, &key),
        );
        assert_eq!(
            listed_tags(&router, &arn).await,
            tags_before,
            "case {case:?}: a refused UntagResource must leave the stored tags at {tags_before:?}"
        );
    }

    // CreateLifecyclePolicy: the same `TagMap`, on the path that MINTS the
    // record, so a refused request must store no policy at all.
    for (index, (case, key)) in keys_outside_the_shape().into_iter().enumerate() {
        let before = policy_count(&router).await;
        // `PolicyDescription` is `^[0-9A-Za-z _-]+$`, so the row is named by its
        // index rather than by the key under test.
        let mut request = create_request(&format!("tagged at create {index}"));
        request["Tags"] = json!({key.clone(): "v"});
        let refused = call(&router, "POST", "/policies", Some(request)).await;
        assert_parameter_refused(
            &format!("CreateLifecyclePolicy: {case}"),
            &refused,
            &refused_map_key(&key),
        );
        assert_eq!(
            policy_count(&router).await,
            before,
            "case {case:?}: a refused create must store no policy, so the region must still \
             hold {before} of them"
        );
    }

    // And the subject still reads back exactly the tag it was given.
    assert_eq!(
        policy(&router, &subject).await["Tags"],
        tags_before,
        "the refused requests must have left the stored policy's tags at {tags_before:?}"
    );
}

/// A key the shape admits is accepted, stored and read back unchanged — and
/// removed again by the operation that carries the same shape.
#[tokio::test]
async fn a_tag_key_the_shape_admits_round_trips() {
    let router = emulator();
    let (subject, arn) = created_policy(&router, "the admitted subject").await;

    for (case, key) in keys_inside_the_shape() {
        let tagged = call(
            &router,
            "POST",
            &tags_uri(&arn),
            Some(json!({"Tags": {key.clone(): "backups"}})),
        )
        .await;
        assert_eq!(
            tagged.status, TAG_RESOURCE_STATUS,
            "case {case:?}: expected HTTP {TAG_RESOURCE_STATUS} for the key {key:?}, got {} \
             with {:?}",
            tagged.status, tagged.body
        );
        assert_eq!(
            listed_tags(&router, &arn).await[&key],
            json!("backups"),
            "case {case:?}: the key {key:?} must be read back from the tags of the resource"
        );
        assert_eq!(
            policy(&router, &subject).await["Tags"][&key],
            json!("backups"),
            "case {case:?}: the key {key:?} must be read back from the stored policy"
        );

        let untagged = call(&router, "DELETE", &untag_uri(&arn, &[&key]), None).await;
        assert_eq!(
            untagged.status, UNTAG_RESOURCE_STATUS,
            "case {case:?}: expected HTTP {UNTAG_RESOURCE_STATUS} removing the key {key:?}, \
             got {} with {:?}",
            untagged.status, untagged.body
        );
        assert_eq!(
            listed_tags(&router, &arn).await[&key],
            Value::Null,
            "case {case:?}: the key {key:?} must be gone once it is removed"
        );
    }

    // The same key through the path that MINTS a record, read back off the
    // policy it created.
    let admitted: Value = keys_inside_the_shape()
        .into_iter()
        .map(|(_, key)| (key, json!("backups")))
        .collect();
    let mut request = create_request("every admitted key at create");
    request["Tags"] = admitted.clone();
    let created = call(&router, "POST", "/policies", Some(request)).await;
    assert_eq!(
        created.status, 200,
        "a create carrying every admitted key must be served, got {} with {:?}",
        created.status, created.body
    );
    let id = created.body["PolicyId"].as_str().unwrap_or_default();
    assert_eq!(
        policy(&router, id).await["Tags"],
        admitted,
        "a create must store every key the shape admits"
    );
}

/// A request carrying SEVERAL keys outside the shape names each of them, and a
/// key beside one that is refused is not stored either. A map's entries carry no
/// order, so the message does not vary with the order they arrived in: the same
/// request is sent repeatedly, each time parsed into a fresh map.
#[tokio::test]
async fn several_refused_keys_are_all_named_in_one_fixed_order() {
    let router = emulator();
    let (_, arn) = created_policy(&router, "the multiple subject").await;
    let tags_before = listed_tags(&router, &arn).await;
    // Stated in the one order the refusal fixes: `' '` (U+0020) sorts below `'!'`
    // (U+0021), which sorts below `'~'` (U+007E).
    let expected = invalid_parameters(&[
        "Tags[a b] {a b}".to_string(),
        "Tags[a!b] {a!b}".to_string(),
        "Tags[a~b] {a~b}".to_string(),
    ]);

    for attempt in 1..=8 {
        let refused = call(
            &router,
            "POST",
            &tags_uri(&arn),
            Some(json!({"Tags": {
                "a~b": "v",
                "team": "backups",
                "a b": "v",
                "a!b": "v",
            }})),
        )
        .await;
        assert_parameter_refused(&format!("attempt {attempt}"), &refused, &expected);
        assert_eq!(
            listed_tags(&router, &arn).await,
            tags_before,
            "attempt {attempt}: a refused request must store none of its keys, so the tags \
             must still be {tags_before:?}"
        );
    }
}

/// The reserved prefix keeps the class the service answers it in, even when the
/// key is outside the character class as well: the reservation is judged first,
/// so one key is refused once and in one class.
#[tokio::test]
async fn the_reserved_prefix_is_answered_in_its_own_class() {
    let router = emulator();
    let (_, arn) = created_policy(&router, "the precedence subject").await;

    // (case, a key under the reserved prefix that is ALSO outside the character
    // class)
    let cases = [
        ("the prefix before text outside ASCII", "aws:ключ"),
        ("the prefix before a space", "aws:my key"),
        ("the prefix before punctuation outside the class", "AWS:a!b"),
    ];

    for (case, key) in cases {
        for (operation, method, uri) in [
            ("TagResource", "POST", tags_uri(&arn)),
            ("UntagResource", "DELETE", untag_uri(&arn, &[key])),
        ] {
            let body = (method == "POST").then(|| json!({"Tags": {key: "v"}}));
            let refused = call(&router, method, &uri, body).await;
            assert_eq!(
                refused.status, BAD_REQUEST_STATUS,
                "case {case:?} on {operation}: expected HTTP {BAD_REQUEST_STATUS}, got {} \
                 with {:?}",
                refused.status, refused.body
            );
            assert_eq!(
                refused.error_shape(),
                BAD_REQUEST_EXCEPTION,
                "case {case:?} on {operation}: expected the error type \
                 {BAD_REQUEST_EXCEPTION}, got {:?} with {:?}",
                refused.error_type,
                refused.body
            );
        }
    }
}
