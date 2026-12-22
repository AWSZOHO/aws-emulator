// SPDX-License-Identifier: CC0-1.0

//! The TAG PLANE addressed through a DATASET ARN
//! (`arn:aws:bedrock-agentcore:{region}:{account}:dataset/{datasetId}`), and the rules a
//! submitted tag KEY is held to, driven end to end over the wire path.
//!
//! RULE: a family of this control plane whose own create takes a `tags` map carries a tag
//! plane — the evaluation DATASET is one (`CreateDataset$tags`,
//! `smithy_query(query="shape",shape="CreateDatasetRequest")`) — so `TagResource` merges
//! the submitted keys into the set the dataset's own record holds, `ListTagsForResource`
//! reports exactly that set and `UntagResource` removes exactly the keys it names. Over
//! that plane, three rules decide which keys a caller may write:
//!
//! * a tag key is CASE-SENSITIVE, so two keys that differ only in letter case are two tags;
//! * a key beginning `aws:`, in any letter case, is AWS's own to apply and is refused, while
//!   a key that merely begins with the letters `aws` is the caller's;
//! * a resource holds at most the fifty tags `TagsMap` admits
//!   (`smithy_query(query="shape",shape="TagsMap")`), counted on the set the write would
//!   LEAVE on the resource rather than on the one request.
//!
//! The tables span what each rule generalises over: the letter case a key is written in,
//! where the reserved prefix appears, and the size of the set a write would leave.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use bytes::Bytes;
use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::harness::{authorization, error_code, router, text};

/// `DatasetSchemaType`'s AgentCore predefined schema, one of the values a create may name
/// (`smithy_query(query="shape",shape="DatasetSchemaType")`).
const SCHEMA_TYPE: &str = "AGENTCORE_EVALUATION_PREDEFINED_V1";

/// How many tags one resource holds at most: `TagsMap`'s own ceiling, `len 0..50`.
const MAX_TAGS_PER_RESOURCE: usize = 50;

/// How this plane words a key a caller may not write, and a write that would leave the
/// resource over its ceiling — the two answers this plane SERVES with the error code
/// `BadRequestException` while the model declares no shape of that name.
const RESERVED_KEY: &str =
    "Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)";
const OVER_THE_CEILING: &str = "The resultant tag set must not have more than 50 user tags.";

/// How long a row waits for a condition the clock owes, and how long it pauses between two
/// looks: the wait is for the CONDITION, so a slower host only looks again.
const POLL_DEADLINE: Duration = Duration::from_secs(60);
const POLL_PAUSE: Duration = Duration::from_millis(25);

async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization())
        .header("host", "bedrock-agentcore-control.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let response = router
        .dispatch(request.body(payload).expect("a well-formed request"))
        .await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Percent-encode every byte a URI component may not carry literally, leaving RFC 3986's
/// unreserved set alone.
fn percent_encoded(value: &str) -> String {
    const UNRESERVED: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'.')
        .remove(b'_')
        .remove(b'~');
    utf8_percent_encode(value, UNRESERVED).to_string()
}

fn tags_uri(arn: &str) -> String {
    format!("/tags/{}", percent_encoded(arn))
}

/// The `tags` map as the wire carries it.
fn tag_object(tags: &BTreeMap<String, String>) -> Value {
    let mut map = Map::new();
    for (key, value) in tags {
        map.insert(key.clone(), Value::String(value.clone()));
    }
    Value::Object(map)
}

async fn tag(
    router: &MultiServiceRouter,
    arn: &str,
    tags: &BTreeMap<String, String>,
) -> (u16, Value) {
    let body = json!({"tags": tag_object(tags)});
    send(router, "POST", &tags_uri(arn), Some(&body)).await
}

async fn list_tags(router: &MultiServiceRouter, arn: &str) -> (u16, Value) {
    send(router, "GET", &tags_uri(arn), None).await
}

async fn untag(router: &MultiServiceRouter, arn: &str, keys: &[&str]) -> (u16, Value) {
    let query = keys
        .iter()
        .map(|key| format!("tagKeys={}", percent_encoded(key)))
        .collect::<Vec<String>>()
        .join("&");
    send(
        router,
        "DELETE",
        &format!("{}?{query}", tags_uri(arn)),
        None,
    )
    .await
}

/// The tag set a read reports, as a map.
fn reported_tags(body: &Value) -> BTreeMap<String, String> {
    body.get("tags")
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .map(|(key, value)| {
                    (
                        key.clone(),
                        value.as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

fn tags_of(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

/// Create a dataset carrying `tags`, wait for it to settle, and hand back its ARN.
async fn dataset(
    router: &MultiServiceRouter,
    name: &str,
    tags: &BTreeMap<String, String>,
) -> String {
    let mut body = json!({
        "datasetName": name,
        "schemaType": SCHEMA_TYPE,
        "source": {"inlineExamples": {"examples": [
            {"scenario_id": "scenario-0", "turns": [{"role": "user", "content": "hello"}]}
        ]}},
    });
    if !tags.is_empty() {
        body["tags"] = tag_object(tags);
    }
    let (status, created) = send(router, "POST", "/datasets", Some(&body)).await;
    assert_eq!(
        status, 202,
        "setup {name:?}: expected HTTP 202 from CreateDataset, got {status} ({created})"
    );
    let id = text(&created, "datasetId");
    let arn = text(&created, "datasetArn");
    // The dataset is tagged once it has settled, exactly as a client would: the status is
    // the clock's, so the wait looks for the condition.
    let started = Instant::now();
    loop {
        let (_, read) = send(router, "GET", &format!("/datasets/{id}"), None).await;
        if text(&read, "status") == "ACTIVE" || started.elapsed() > POLL_DEADLINE {
            return arn;
        }
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// RULE: a dataset carries a tag plane like every other taggable family of this service —
/// the set its create persisted is what a read reports, a write merges into it and an
/// untag removes from it.
#[tokio::test]
async fn a_datasets_tags_round_trip_through_the_tag_plane() {
    let router = router();
    let created_with = tags_of(&[("team", "eval")]);
    let arn = dataset(&router, "tagged_dataset", &created_with).await;

    let (status, read) = list_tags(&router, &arn).await;
    assert_eq!(
        (status, reported_tags(&read)),
        (200, created_with.clone()),
        "case \"the set the create persisted\": expected HTTP 200 reporting it, got {status} \
         ({read})"
    );

    let written = tags_of(&[("stage", "dev"), ("team", "evaluation")]);
    let (status, answered) = tag(&router, &arn, &written).await;
    assert_eq!(
        status, 204,
        "case \"a write over the create's set\": expected HTTP 204, got {status} ({answered})"
    );
    let (status, merged) = list_tags(&router, &arn).await;
    assert_eq!(
        (status, reported_tags(&merged)),
        (200, tags_of(&[("stage", "dev"), ("team", "evaluation")])),
        "case \"a write over the create's set\": the submitted keys are merged in and a held \
         key takes the submitted value, got {status} ({merged})"
    );

    let (status, answered) = untag(&router, &arn, &["stage"]).await;
    assert_eq!(
        status, 204,
        "case \"an untag\": expected HTTP 204, got {status} ({answered})"
    );
    let (status, left) = list_tags(&router, &arn).await;
    assert_eq!(
        (status, reported_tags(&left)),
        (200, tags_of(&[("team", "evaluation")])),
        "case \"an untag\": exactly the named key is removed, got {status} ({left})"
    );
}

/// RULE: a tag key is case-sensitive, so keys differing only in letter case are distinct
/// tags, each with its own value, and an untag removes only the spelling it names.
#[tokio::test]
async fn tag_keys_differing_only_in_letter_case_are_distinct_tags() {
    let router = router();
    let arn = dataset(&router, "case_dataset", &BTreeMap::new()).await;

    // The spellings differ along where the case differs: the first letter, the whole key,
    // and a letter inside it.
    let written = tags_of(&[
        ("owner", "lower"),
        ("Owner", "capitalised"),
        ("OWNER", "upper"),
        ("ownEr", "mixed"),
    ]);
    let (status, answered) = tag(&router, &arn, &written).await;
    assert_eq!(
        status, 204,
        "case \"four spellings of one name\": expected HTTP 204, got {status} ({answered})"
    );
    let (status, read) = list_tags(&router, &arn).await;
    assert_eq!(
        (status, reported_tags(&read)),
        (200, written.clone()),
        "case \"four spellings of one name\": each spelling is its own tag, got {status} ({read})"
    );

    let (status, answered) = untag(&router, &arn, &["Owner"]).await;
    assert_eq!(
        status, 204,
        "case \"an untag of one spelling\": expected HTTP 204, got {status} ({answered})"
    );
    let (status, left) = list_tags(&router, &arn).await;
    assert_eq!(
        (status, reported_tags(&left)),
        (
            200,
            tags_of(&[("owner", "lower"), ("OWNER", "upper"), ("ownEr", "mixed")])
        ),
        "case \"an untag of one spelling\": only that spelling is removed, got {status} ({left})"
    );
}

/// RULE: a key in the namespace AWS keeps for itself — one beginning `aws:` in ANY letter
/// case — is refused, and nothing of the request is written; a key that merely begins with
/// the letters `aws`, or carries the prefix somewhere other than its start, is the
/// caller's own.
#[tokio::test]
async fn a_key_under_the_reserved_prefix_is_refused_and_writes_nothing() {
    let router = router();
    let arn = dataset(&router, "reserved_dataset", &BTreeMap::new()).await;
    let held = tags_of(&[("team", "eval")]);
    let (status, answered) = tag(&router, &arn, &held).await;
    assert_eq!(
        status, 204,
        "setup: the resource's own tags are written, got {status} ({answered})"
    );

    // (case, the key the write carries, whether it is the caller's to write). The rows
    // differ along the letter case of the prefix and along where in the key it appears.
    let rows: [(&str, &str, bool); 11] = [
        ("the reserved prefix", "aws:owner", false),
        ("the reserved prefix in upper case", "AWS:owner", false),
        ("the reserved prefix in mixed case", "Aws:Owner", false),
        ("the reserved prefix and nothing else", "aws:", false),
        (
            "the reserved prefix with several segments after it",
            "aws:cloudformation:stack-id",
            false,
        ),
        ("the letters without the separator", "awsowner", true),
        ("the letters followed by a dash", "aws-owner", true),
        ("the prefix away from the start", "team:aws:owner", true),
        // A key the framework's constraint walk does not reach, because a map KEY is not a
        // constrained leaf: the prefix is read over bytes, so a multi-byte character where
        // the prefix would end is answered rather than sliced.
        ("a multi-byte character after two letters", "aw✓ner", true),
        ("a key of multi-byte characters alone", "日本語", true),
        ("the prefix followed by a multi-byte character", "aws:✓", false),
    ];

    // The set the resource holds as the rows run: an accepted key joins it, and every
    // refused row must leave it exactly as it was.
    let mut expected = held.clone();
    for (case, key, is_the_callers) in rows {
        let (status, answered) = tag(&router, &arn, &tags_of(&[(key, "x")])).await;
        if is_the_callers {
            assert_eq!(
                status, 204,
                "case {case:?}: a key of the caller's own is written, got {status} ({answered})"
            );
            expected.insert(key.to_string(), "x".to_string());
            let (_, read) = list_tags(&router, &arn).await;
            assert_eq!(
                reported_tags(&read),
                expected,
                "case {case:?}: the key the write carried must be held beside the rest, got {read}"
            );
        } else {
            assert_eq!(
                (
                    status,
                    error_code(&answered).as_str(),
                    text(&answered, "message")
                ),
                (400, "BadRequestException", RESERVED_KEY.to_string()),
                "case {case:?}: expected the reserved-prefix refusal, got {status} ({answered})"
            );
            let (_, read) = list_tags(&router, &arn).await;
            assert_eq!(
                reported_tags(&read),
                expected,
                "case {case:?}: a refused write leaves the held set alone, got {read}"
            );
        }
    }
}

/// RULE: a resource holds at most the fifty tags the model admits, counted on the set the
/// write would LEAVE on it — so a key the resource already carries is replaced rather than
/// added, and a write past the ceiling is refused with nothing written.
#[tokio::test]
async fn a_write_past_the_fifty_tag_ceiling_is_refused() {
    let router = router();
    let arn = dataset(&router, "ceiling_dataset", &BTreeMap::new()).await;

    // Exactly the ceiling, in one write.
    let full: BTreeMap<String, String> = (0..MAX_TAGS_PER_RESOURCE)
        .map(|index| (format!("key{index:02}"), index.to_string()))
        .collect();
    let (status, answered) = tag(&router, &arn, &full).await;
    assert_eq!(
        status, 204,
        "case \"the ceiling in one write\": expected HTTP 204, got {status} ({answered})"
    );
    let (_, read) = list_tags(&router, &arn).await;
    assert_eq!(
        reported_tags(&read).len(),
        MAX_TAGS_PER_RESOURCE,
        "case \"the ceiling in one write\": the resource holds every key, got {read}"
    );

    // A key the resource already carries is REPLACED, so the set stays at the ceiling.
    let (status, answered) = tag(&router, &arn, &tags_of(&[("key00", "rewritten")])).await;
    assert_eq!(
        status, 204,
        "case \"a key the resource already carries\": expected HTTP 204, got {status} \
         ({answered})"
    );

    // The fifty-first user tag: refused, and the held set is untouched.
    let (status, answered) = tag(&router, &arn, &tags_of(&[("key50", "one too many")])).await;
    assert_eq!(
        (
            status,
            error_code(&answered).as_str(),
            text(&answered, "message")
        ),
        (400, "BadRequestException", OVER_THE_CEILING.to_string()),
        "case \"the fifty-first tag\": expected the ceiling refusal, got {status} ({answered})"
    );
    let (_, read) = list_tags(&router, &arn).await;
    let left = reported_tags(&read);
    assert_eq!(
        (left.len(), left.get("key00").cloned()),
        (MAX_TAGS_PER_RESOURCE, Some("rewritten".to_string())),
        "case \"the fifty-first tag\": the refused write left the set as the replacement did, \
         got {read}"
    );
}
