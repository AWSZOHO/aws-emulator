// SPDX-License-Identifier: CC0-1.0

//! The TEXT a tag may carry, and who refuses a tag that carries other text.
//!
//! RULE: a tag this service is asked to attach is held by the shared tagging service behind
//! it, which takes only the published tag character set — Unicode letters, digits and
//! separators plus `_ . : / = + - @` — in a key and in a value alike, so a request carrying any
//! other character is refused with `InvalidRequestException` and the sentence that service's
//! own refusal reads, nothing is attached, and a later read of the secret reports none of the
//! refused pairs; a key claiming the namespace AWS keeps for its own tags, in ANY case the
//! prefix is spelled in, is this service's own refusal instead — `InvalidParameterException`
//! quoting the key — on the attach and on the removal alike.
//!
//! The rows differ along what the rule generalises over: WHICH member carries the text (the
//! key, the value), the CLASS of character (letters in any script, digits, separators, each
//! published punctuation mark, and the symbols outside the set), the CASE the reserved prefix
//! is spelled in, and WHICH call carries the tag (the create, the attach, the removal).
//!
//! The character set is the one the Amazon Web Services General Reference publishes under
//! "Service quotas for Tagging", which `TagResource`'s own documentation in this service's
//! Smithy model refers to for its "tag quotas and naming restrictions"; the model's own
//! `TagKeyType` / `TagValueType` state a length and no pattern
//! (`smithy_query(query="shape",shape="Tag")`), which is why nothing refuses this text at the
//! boundary.
//!
//! Every case drives real HTTP through the production front door
//! (`MultiServiceRouter::dispatch`).

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_secretsmanager_secretsmanager::state::{
    system_tag_message, DOWNSTREAM_TAGGING_REFUSAL_MESSAGE, TAG_PUNCTUATION,
};
use service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below signs for.
const REGION: &str = "us-west-2";

/// The wire error code the tagging service's own refusal carries.
const INVALID_REQUEST: &str = "InvalidRequestException";

/// The wire error code this service's reserved-namespace refusal carries.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// A version id of the modelled length (`SecretVersionIdType` is 32..64): a create that stores
/// a value stakes a version the caller has to name.
const VERSION_ID: &str = "tag-charset-version-00000000000000";

/// A tag a secret under test already carries, so every case also shows that a refused write
/// leaves the tags already attached exactly as they were.
const HELD_KEY: &str = "team";
const HELD_VALUE: &str = "platform";

/// A fresh emulator holding only this service, over its own engine.
fn emulator() -> MultiServiceRouter {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(EmulatedService::new(engine));
    router
}

/// Send one `awsJson1_1` request, and return its status and JSON body.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("secretsmanager.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/secretsmanager/\
                 aws4_request, SignedHeaders=host;x-amz-date, Signature=deadbeef"
            ),
        );
    let payload =
        bytes::Bytes::from(serde_json::to_vec(body).expect("the request body is serializable"));
    let response = router
        .dispatch(request.body(payload).expect("a valid request"))
        .await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The `__type` discriminator of an awsJson error body, without its namespace.
fn error_code(case: &str, parsed: &Value) -> String {
    let raw = parsed
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no __type in error body {parsed}"));
    raw.split('#').next_back().unwrap_or(raw).to_string()
}

/// The `Message` an error body carries.
fn message(parsed: &Value) -> String {
    parsed
        .get("Message")
        .or_else(|| parsed.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The tags `DescribeSecret` reports for `secret_id`, as the map a client reads them as.
async fn described_tags(
    router: &MultiServiceRouter,
    case: &str,
    secret_id: &str,
) -> BTreeMap<String, String> {
    let (status, answered) = call(router, "DescribeSecret", &json!({"SecretId": secret_id})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeSecret({secret_id}) must answer 200, got {status} {answered}"
    );
    answered
        .get("Tags")
        .and_then(Value::as_array)
        .map(|tags| {
            tags.iter()
                .filter_map(|tag| {
                    let key = tag.get("Key").and_then(Value::as_str)?;
                    Some((
                        key.to_string(),
                        tag.get("Value")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Create a secret that already carries one tag of the client's own, and answer its name.
async fn secret_carrying_a_tag(router: &MultiServiceRouter, case: &str, name: &str) {
    let (status, created) = call(
        router,
        "CreateSecret",
        &json!({
            "Name": name,
            "ClientRequestToken": VERSION_ID,
            "SecretString": "a-value",
            "Tags": [{"Key": HELD_KEY, "Value": HELD_VALUE}],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the secret under test must be created, got {status} {created}"
    );
}

/// The tag set a secret created by [`secret_carrying_a_tag`] holds.
fn only_the_held_tag() -> BTreeMap<String, String> {
    [(HELD_KEY.to_string(), HELD_VALUE.to_string())]
        .into_iter()
        .collect()
}

/// One row: a tag, and whether the tagging service holds it.
struct Row {
    case: &'static str,
    key: &'static str,
    value: &'static str,
    /// Whether the pair is one every character of which the published set admits.
    held: bool,
}

/// The rows the character-set rule generalises over.
///
/// The admitted rows span the classes the published set names — letters in any script, digits,
/// separators, and every punctuation mark it lists, which is `state::TAG_PUNCTUATION` (the
/// `every published punctuation mark` row below is asserted against that constant, so the
/// catalogue and the case cannot drift apart). The refused rows carry a symbol outside the set
/// in the key or in the value: the number sign the recorded refusals used, and the comma, the
/// percent sign, the asterisk, the question mark and the tab the issue never cited.
const ROWS: &[Row] = &[
    Row {
        case: "letters and digits",
        key: "env9",
        value: "prod1",
        held: true,
    },
    Row {
        case: "letters outside ASCII",
        key: "ключ",
        value: "значение",
        held: true,
    },
    Row {
        case: "a separator inside both members",
        key: "cost center",
        value: "platform team",
        held: true,
    },
    Row {
        case: "every published punctuation mark",
        key: "_.:/=+-@",
        value: "_.:/=+-@",
        held: true,
    },
    Row {
        case: "the empty value",
        key: "empty-valued",
        value: "",
        held: true,
    },
    Row {
        case: "a key that merely contains the reserved prefix",
        key: "not-aws:prefixed",
        value: "v",
        held: true,
    },
    Row {
        case: "a number sign in the key",
        key: "bad#key",
        value: "v",
        held: false,
    },
    Row {
        case: "a number sign in the value",
        key: "okkey",
        value: "bad#value",
        held: false,
    },
    Row {
        case: "a comma in the key",
        key: "a,b",
        value: "v",
        held: false,
    },
    Row {
        case: "a percent sign in the value",
        key: "okkey",
        value: "100%",
        held: false,
    },
    Row {
        case: "an asterisk in the key",
        key: "star*key",
        value: "v",
        held: false,
    },
    Row {
        case: "a question mark in the value",
        key: "okkey",
        value: "which?",
        held: false,
    },
    Row {
        case: "a tab in the key",
        key: "two\tparts",
        value: "v",
        held: false,
    },
];

/// Every casing of the reserved prefix a key may claim the namespace by. The namespace is a
/// reservation of the name, so each of these claims it; the last row is the boundary, a key
/// that holds the letters without the colon that makes the prefix.
const RESERVED_KEYS: &[(&str, &str, bool)] = &[
    ("as AWS spells it", "aws:cloudformation:stack-name", true),
    ("in upper case", "AWS:Foo", true),
    ("in mixed case", "Aws:mixed", true),
    ("the bare prefix as the whole key", "aws:", true),
    ("the letters without the colon", "awsFoo", false),
];

/// `TagResource`: the tagging service holds a tag of the published character set and refuses
/// every other one with its own sentence, attaching nothing — which the secret's own read then
/// reports.
#[tokio::test]
async fn an_attach_carries_only_text_the_tagging_service_holds() {
    for row in ROWS {
        let case = row.case;
        let router = emulator();
        let name = "tag-charset-attached";
        secret_carrying_a_tag(&router, case, name).await;

        let (status, answered) = call(
            &router,
            "TagResource",
            &json!({
                "SecretId": name,
                "Tags": [{"Key": row.key, "Value": row.value}],
            }),
        )
        .await;
        let held = described_tags(&router, case, name).await;
        if row.held {
            assert_eq!(
                status, 200,
                "case {case:?}: TagResource must attach the tag, got {status} {answered}"
            );
            let mut expected = only_the_held_tag();
            expected.insert(row.key.to_string(), row.value.to_string());
            assert_eq!(
                held, expected,
                "case {case:?}: expected the whole set on the tagged secret, got {held:?}"
            );
        } else {
            assert_eq!(
                (status, error_code(case, &answered).as_str()),
                (400, INVALID_REQUEST),
                "case {case:?}: TagResource must refuse the tag, got {status} {answered}"
            );
            assert_eq!(
                message(&answered),
                DOWNSTREAM_TAGGING_REFUSAL_MESSAGE,
                "case {case:?}: expected the refusal to state \
                 {DOWNSTREAM_TAGGING_REFUSAL_MESSAGE:?}, got {answered}"
            );
            assert_eq!(
                held,
                only_the_held_tag(),
                "case {case:?}: a refused attach must attach nothing, got {held:?}"
            );
        }
    }
}

/// `CreateSecret$Tags`: the same character set on the call that attaches a tag while creating
/// the secret — and a refused create creates nothing.
#[tokio::test]
async fn a_create_carries_only_text_the_tagging_service_holds() {
    for row in ROWS {
        let case = row.case;
        let router = emulator();
        let name = "tag-charset-created";
        let (status, answered) = call(
            &router,
            "CreateSecret",
            &json!({
                "Name": name,
                "ClientRequestToken": VERSION_ID,
                "SecretString": "a-value",
                "Tags": [{"Key": row.key, "Value": row.value}],
            }),
        )
        .await;
        if row.held {
            assert_eq!(
                status, 200,
                "case {case:?}: CreateSecret must store the tag, got {status} {answered}"
            );
            let held = described_tags(&router, case, name).await;
            let expected: BTreeMap<String, String> =
                [(row.key.to_string(), row.value.to_string())]
                    .into_iter()
                    .collect();
            assert_eq!(
                held, expected,
                "case {case:?}: expected the created secret to carry the tag, got {held:?}"
            );
        } else {
            assert_eq!(
                (status, error_code(case, &answered).as_str()),
                (400, INVALID_REQUEST),
                "case {case:?}: CreateSecret must refuse the tag, got {status} {answered}"
            );
            assert_eq!(
                message(&answered),
                DOWNSTREAM_TAGGING_REFUSAL_MESSAGE,
                "case {case:?}: expected the refusal to state \
                 {DOWNSTREAM_TAGGING_REFUSAL_MESSAGE:?}, got {answered}"
            );
            let (status, refused) =
                call(&router, "DescribeSecret", &json!({"SecretId": name})).await;
            assert_eq!(
                (status, error_code(case, &refused).as_str()),
                (400, "ResourceNotFoundException"),
                "case {case:?}: a refused create must create nothing, got {status} {refused}"
            );
        }
    }
}

/// The namespace AWS keeps for its own tags is claimed by ANY casing of its prefix, and that
/// is this service's own refusal — on the attach and on the removal alike, quoting the key the
/// request named exactly as it named it.
#[tokio::test]
async fn the_reserved_namespace_is_refused_in_every_casing_of_its_prefix() {
    for (case, key, reserved) in RESERVED_KEYS {
        for operation in ["TagResource", "UntagResource"] {
            let case = format!("{case} on {operation}");
            let router = emulator();
            let name = "tag-charset-reserved";
            secret_carrying_a_tag(&router, &case, name).await;

            let body = if operation == "TagResource" {
                json!({"SecretId": name, "Tags": [{"Key": key, "Value": "v"}]})
            } else {
                json!({"SecretId": name, "TagKeys": [key]})
            };
            let (status, answered) = call(&router, operation, &body).await;
            if *reserved {
                assert_eq!(
                    (status, error_code(&case, &answered).as_str()),
                    (400, INVALID_PARAMETER),
                    "case {case:?}: the reserved key must be refused, got {status} {answered}"
                );
                let expected = system_tag_message(key);
                assert_eq!(
                    message(&answered),
                    expected,
                    "case {case:?}: expected the refusal to state {expected:?}, got {answered}"
                );
                let held = described_tags(&router, &case, name).await;
                assert_eq!(
                    held,
                    only_the_held_tag(),
                    "case {case:?}: a refused tag write must change no tag, got {held:?}"
                );
            } else {
                assert_eq!(
                    status, 200,
                    "case {case:?}: a key outside the namespace must be served, got {status} \
                     {answered}"
                );
            }
        }
    }
}

/// The punctuation the admitted rows above are drawn from is the catalogue this service states
/// the set from, so the case and the catalogue cannot drift apart.
#[test]
fn the_punctuation_case_carries_every_mark_the_catalogue_lists() {
    let case = ROWS
        .iter()
        .find(|row| row.case == "every published punctuation mark")
        .expect("the punctuation row is one of the rows");
    for mark in TAG_PUNCTUATION {
        assert!(
            case.key.contains(mark) && case.value.contains(mark),
            "the punctuation case must carry {mark:?}, got key {:?} and value {:?}",
            case.key,
            case.value
        );
    }
}
