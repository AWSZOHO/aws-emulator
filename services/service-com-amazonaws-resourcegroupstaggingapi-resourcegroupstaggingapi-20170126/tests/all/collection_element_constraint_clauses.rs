// SPDX-License-Identifier: CC0-1.0

//! Three refusal rules this API states for a value its own published constraints rule out,
//! each asserted over a table rather than over one recorded request.
//!
//! * A constraint declared on a COLLECTION's ELEMENT shape is reported at the COLLECTION
//!   MEMBER — no position and no `member` step — quoting the collection that member held (the
//!   whole list, in the order the request carried it) and listing the element shape's WHOLE
//!   declared constraint set, so one offending collection is ONE validation error however many
//!   of its elements, or of one element's constraints, broke it.
//! * A constraint declared on a MAP's KEY shape is enforced before anything is written and
//!   reported at the MAP MEMBER the same way, with the key shape's whole declared set — the
//!   one constraint class no boundary walk reports, so a key outside it would otherwise be
//!   applied to a resource.
//! * Every clause quotes the value the request carried IN FULL, never a prefix of it with a
//!   byte count after it.
//!
//! The rows differ along how far past a bound a value is, which side of the bound it is on,
//! how many elements of one collection are offending, where an offending element sits among
//! admitted ones, which collection of a nested structure carries it, and how long the value
//! is; the published bounds themselves are rows of their own.
//!
//! Every test drives the real wire path — the router, `POST /` with an `X-Amz-Target` and an
//! awsJson1_1 body — so what is asserted is what an SDK client sees.

use std::sync::Arc;

use service_com_amazonaws_resourcegroupstaggingapi_resourcegroupstaggingapi_20170126::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for, and therefore the Region the endpoint
/// serves.
const REGION: &str = "us-east-1";

/// An ARN this service's own store is the tag home for, so no live resource is needed behind
/// it: every refused request below carries it, so nothing but the tags can be what the refusal
/// is about.
const SERVED: &str = "arn:aws:cloudwatch:us-east-1:000000000000:alarm/element-clause";

/// The declared bounds of a tag KEY.
///
/// Source: `smithy_query(query="shape",shape="TagKey")` — `@length 1..128`,
/// `@pattern ^[\s\S]*$` — which is what `TagKeyListForUntag`'s element member and `TagMap`'s
/// key member both target.
const TAG_KEY_MAX_LENGTH: usize = 128;

/// See [`TAG_KEY_MAX_LENGTH`].
const TAG_KEY_MIN_LENGTH: usize = 1;

/// The declared bounds of a tag VALUE.
///
/// Source: `smithy_query(query="shape",shape="TagValue")` — `@length 0..256`,
/// `@pattern ^[\s\S]*$` — which is what `TagValueList`'s element member targets.
const TAG_VALUE_MAX_LENGTH: usize = 256;

/// See [`TAG_VALUE_MAX_LENGTH`].
const TAG_VALUE_MIN_LENGTH: usize = 0;

/// The declared maximum of a pagination token.
///
/// Source: `smithy_query(query="shape",shape="PaginationToken")` — `@length 0..2048`,
/// `@pattern ^[\s\S]*$` — the shape `ListRequiredTags`' `NextToken` targets.
const PAGINATION_TOKEN_MAX_LENGTH: usize = 2048;

/// The constraint set a shape of `@length min..max` and the tag `@pattern` requires, as AWS's
/// clauses order it: the maximum, the minimum, then the expression — stated WITHOUT the
/// whole-value anchors the model writes it with, since what a caller is told is the expression
/// a value has to satisfy.
fn length_and_pattern_set(min: usize, max: usize) -> String {
    format!(
        "[Member must have length less than or equal to {max}, Member must have length greater \
         than or equal to {min}, Member must satisfy regular expression pattern: [\\s\\S]*]"
    )
}

/// The requirement a clause states at a COLLECTION member for a constraint its ELEMENTS broke.
fn element_set(min: usize, max: usize) -> String {
    format!(
        "Member must satisfy constraint: {}",
        length_and_pattern_set(min, max)
    )
}

/// The requirement a clause states at a MAP member for a constraint its KEYS broke.
fn map_key_set() -> String {
    format!(
        "Map keys must satisfy constraint: {}",
        length_and_pattern_set(TAG_KEY_MIN_LENGTH, TAG_KEY_MAX_LENGTH)
    )
}

/// The one-violation envelope, over the clause naming `member`, the value it held and the
/// requirement that value failed.
fn one_violation(value: &str, member: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member}' failed to satisfy \
         constraint: {requirement}"
    )
}

/// A router carrying only this service, over its own fresh engine, so each test starts from an
/// empty store and observes the same state across requests.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The tests exercise handler and refusal behaviour, not SigV4: the `Authorization` header
    // below is present because it is what routes an awsJson request to the `tagging` signing
    // name.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// Call one operation and return its HTTP status and parsed JSON body.
async fn call(
    router: &MultiServiceRouter,
    operation: &str,
    body: String,
) -> (u16, serde_json::Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("ResourceGroupsTaggingAPI_20170126.{operation}"),
        )
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/tagging/aws4_request, \
                 SignedHeaders=host;x-amz-target, Signature=0"
            ),
        )
        .body(bytes::Bytes::from(body))
        .expect("build the request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: serde_json::Value = if response.body().is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    (status, parsed)
}

/// The error code an awsJson error body carries (`__type` minus its namespace).
fn error_code(body: &serde_json::Value) -> String {
    let raw = body["__type"]
        .as_str()
        .unwrap_or_else(|| panic!("an error body with no __type: {body}"));
    raw.rsplit(['#', ':']).next().unwrap_or(raw).to_string()
}

/// The message an error body carries, under either spelling of the member.
fn error_message(body: &serde_json::Value) -> String {
    body["message"]
        .as_str()
        .or_else(|| body["Message"].as_str())
        .unwrap_or_else(|| panic!("an error body with no message: {body}"))
        .to_string()
}

/// A JSON array of strings, written as the request carries it.
fn json_list(values: &[String]) -> String {
    let written: Vec<String> = values
        .iter()
        .map(|value| serde_json::Value::String(value.clone()).to_string())
        .collect();
    format!("[{}]", written.join(","))
}

/// The list a clause quotes: the elements in the order the request wrote them.
fn rendered(values: &[String]) -> String {
    format!("[{}]", values.join(", "))
}

/// A string of `length` copies of `filler`.
fn text_of(filler: char, length: usize) -> String {
    std::iter::repeat_n(filler, length).collect()
}

/// A constraint broken by one of a LIST's elements is reported at the LIST member, quoting the
/// whole list the request carried and listing the element shape's whole declared set — one
/// clause per offending LIST, not per offending element.
#[tokio::test]
async fn a_tag_key_outside_its_bounds_is_reported_at_the_list_with_the_whole_element_set() {
    let router = emulator();

    let over = text_of('k', TAG_KEY_MAX_LENGTH + 1);
    let far_over = text_of('k', TAG_KEY_MAX_LENGTH * 4);
    let other_over = text_of('j', TAG_KEY_MAX_LENGTH + 7);
    // Columns: the case, and the keys the request carries in the order it carries them.
    let cases: Vec<(&str, Vec<String>)> = vec![
        ("one character past the maximum", vec![over.clone()]),
        ("far past the maximum", vec![far_over]),
        (
            "below the minimum, an empty key",
            vec![String::new()],
        ),
        (
            "two offending elements in one list",
            vec![over.clone(), other_over],
        ),
        (
            "an offending element between admitted ones",
            vec!["env".to_string(), over.clone(), "owner".to_string()],
        ),
        (
            "an offending element after an admitted one at the maximum",
            vec![text_of('a', TAG_KEY_MAX_LENGTH), over.clone()],
        ),
    ];

    for (case, keys) in cases {
        let body = format!(
            "{{\"ResourceARNList\":[\"{SERVED}\"],\"TagKeys\":{}}}",
            json_list(&keys)
        );
        let (status, answer) = call(&router, "UntagResources", body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a tag key outside its bounds is refused, got {status} with {answer}"
        );
        assert_eq!(
            error_code(&answer),
            "ValidationException",
            "case {case:?}: got {answer}"
        );
        let expected = one_violation(
            &rendered(&keys),
            "tagKeys",
            &element_set(TAG_KEY_MIN_LENGTH, TAG_KEY_MAX_LENGTH),
        );
        let actual = error_message(&answer);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}

/// The same rule for a list declared on a NESTED structure: a tag-filter value past its
/// maximum is reported at that filter's own `values` member — carrying the 1-based position of
/// the filter it sat in and no position for the element — with `TagValue`'s whole set.
#[tokio::test]
async fn a_tag_filter_value_outside_its_bounds_is_reported_at_the_filters_own_collection() {
    let router = emulator();

    let over = text_of('q', TAG_VALUE_MAX_LENGTH + 1);
    let far_over = text_of('q', TAG_VALUE_MAX_LENGTH * 4);
    let at_max = text_of('a', TAG_VALUE_MAX_LENGTH);
    // Columns: the case, the filters the request carries (key, values), and the 1-based
    // position of the filter whose values the clause is stated at.
    type Filters = Vec<(&'static str, Vec<String>)>;
    let cases: Vec<(&str, Filters, usize)> = vec![
        (
            "the first filter, one character past the maximum",
            vec![("env", vec![over.clone()])],
            1,
        ),
        (
            "the second filter, after one with no values at all",
            vec![("env", Vec::new()), ("owner", vec![over.clone()])],
            2,
        ),
        (
            "far past the maximum",
            vec![("env", vec![far_over])],
            1,
        ),
        (
            "an offending value between admitted ones",
            vec![(
                "env",
                vec!["prod".to_string(), over.clone(), String::new()],
            )],
            1,
        ),
        (
            "two offending values in one filter",
            vec![("env", vec![over.clone(), over.clone()])],
            1,
        ),
        (
            "an offending value beside one at the maximum",
            vec![("env", vec![at_max, over.clone()])],
            1,
        ),
    ];

    for (case, filters, offending) in cases {
        let written: Vec<String> = filters
            .iter()
            .map(|(key, values)| {
                format!("{{\"Key\":\"{key}\",\"Values\":{}}}", json_list(values))
            })
            .collect();
        let body = format!("{{\"TagFilters\":[{}]}}", written.join(","));
        let (status, answer) = call(&router, "GetResources", body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a tag-filter value past its maximum is refused, got {status} with \
             {answer}"
        );
        assert_eq!(
            error_code(&answer),
            "ValidationException",
            "case {case:?}: got {answer}"
        );
        let values = &filters[offending - 1].1;
        let expected = one_violation(
            &rendered(values),
            &format!("tagFilters.{offending}.member.values"),
            &element_set(TAG_VALUE_MIN_LENGTH, TAG_VALUE_MAX_LENGTH),
        );
        let actual = error_message(&answer);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}

/// The published bounds themselves are admitted, so the clauses above report values the model
/// really excludes rather than ones the bounds include.
#[tokio::test]
async fn a_tag_key_and_a_tag_filter_value_at_each_published_bound_are_admitted() {
    let router = emulator();

    // A key at each end of `TagKey`'s declared length, on the untagging surface.
    let keys: &[(&str, usize)] = &[
        ("the declared maximum", TAG_KEY_MAX_LENGTH),
        ("the declared minimum", TAG_KEY_MIN_LENGTH),
    ];
    for (case, length) in keys {
        let body = format!(
            "{{\"ResourceARNList\":[\"{SERVED}\"],\"TagKeys\":[\"{}\"]}}",
            text_of('k', *length)
        );
        let (status, answer) = call(&router, "UntagResources", body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a key inside the declared bounds is admitted, got {status} with \
             {answer}"
        );
    }

    // A filter value at each end of `TagValue`'s declared length.
    let values: &[(&str, usize)] = &[
        ("the declared maximum", TAG_VALUE_MAX_LENGTH),
        ("the declared minimum", TAG_VALUE_MIN_LENGTH),
    ];
    for (case, length) in values {
        let body = format!(
            "{{\"TagFilters\":[{{\"Key\":\"env\",\"Values\":[\"{}\"]}}]}}",
            text_of('v', *length)
        );
        let (status, answer) = call(&router, "GetResources", body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a filter value inside the declared bounds is admitted, got {status} \
             with {answer}"
        );
    }
}

/// A clause quotes the value the request carried IN FULL, however long it is — asserted on the
/// one scalar member of this API whose declared maximum is longer than the framework's own
/// echo ceiling, so a prefix would be visible.
#[tokio::test]
async fn an_over_long_pagination_token_is_echoed_in_full() {
    let router = emulator();

    let cases: &[(&str, usize)] = &[
        ("one character past the maximum", PAGINATION_TOKEN_MAX_LENGTH + 1),
        ("far past the maximum", PAGINATION_TOKEN_MAX_LENGTH * 3),
    ];
    for (case, length) in cases {
        let token = text_of('A', *length);
        let (status, answer) = call(
            &router,
            "ListRequiredTags",
            format!("{{\"NextToken\":\"{token}\"}}"),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a token past its maximum is refused, got {status} with {answer}"
        );
        assert_eq!(
            error_code(&answer),
            "ValidationException",
            "case {case:?}: got {answer}"
        );
        let expected = one_violation(
            &token,
            "nextToken",
            &format!(
                "Member must have length less than or equal to {PAGINATION_TOKEN_MAX_LENGTH}"
            ),
        );
        let actual = error_message(&answer);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the whole token echoed, got {actual:?}"
        );
    }

    // The bound itself is admitted, so the refusals above are about a token the model really
    // excludes. A token at the maximum is well-formed as a LENGTH; whatever this endpoint
    // answers about the token's own contents, it is not the length clause above.
    let at_bound = text_of('A', PAGINATION_TOKEN_MAX_LENGTH);
    let (_, answer) = call(
        &router,
        "ListRequiredTags",
        format!("{{\"NextToken\":\"{at_bound}\"}}"),
    )
    .await;
    let message = answer["message"]
        .as_str()
        .or_else(|| answer["Message"].as_str())
        .unwrap_or_default();
    assert!(
        !message.contains("Member must have length less than or equal to"),
        "case \"the declared maximum\": a token at the bound is not refused for its length, got \
         {answer}"
    );
}

/// A tag KEY outside `TagKey`'s declared set is refused at the MAP member, with the key shape's
/// whole set — and nothing is written, so a later read holds only the admitted keys.
#[tokio::test]
async fn a_tag_key_outside_its_bounds_is_refused_at_the_map_and_writes_nothing() {
    let router = emulator();

    let over = text_of('k', TAG_KEY_MAX_LENGTH + 1);
    let at_max = text_of('k', TAG_KEY_MAX_LENGTH);
    // Columns: the case, and the tags the request carries in the order it carries them.
    let cases: Vec<(&str, Vec<(String, String)>)> = vec![
        (
            "one character past the maximum",
            vec![(over.clone(), "v".to_string())],
        ),
        (
            "far past the maximum",
            vec![(text_of('k', TAG_KEY_MAX_LENGTH * 4), "v".to_string())],
        ),
        (
            "below the minimum, an empty key",
            vec![(String::new(), "v".to_string())],
        ),
        (
            "two offending keys in one map",
            vec![
                (over.clone(), "v".to_string()),
                (String::new(), "w".to_string()),
            ],
        ),
        (
            "an offending key between admitted ones",
            vec![
                ("before".to_string(), "v".to_string()),
                (over.clone(), "v".to_string()),
                ("after".to_string(), String::new()),
            ],
        ),
    ];

    for (case, tags) in cases {
        let written: Vec<String> = tags
            .iter()
            .map(|(key, value)| {
                format!(
                    "{}:{}",
                    serde_json::Value::String(key.clone()),
                    serde_json::Value::String(value.clone())
                )
            })
            .collect();
        let body = format!(
            "{{\"ResourceARNList\":[\"{SERVED}\"],\"Tags\":{{{}}}}}",
            written.join(",")
        );
        let (status, answer) = call(&router, "TagResources", body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a tag key outside its bounds is refused, got {status} with {answer}"
        );
        assert_eq!(
            error_code(&answer),
            "ValidationException",
            "case {case:?}: got {answer}"
        );
        let quoted: Vec<String> = tags
            .iter()
            .map(|(key, value)| format!("{key}={value}"))
            .collect();
        let expected = one_violation(
            &format!("{{{}}}", quoted.join(", ")),
            "tags",
            &map_key_set(),
        );
        let actual = error_message(&answer);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }

    // A key AT the maximum is applied, so the refusals above are about keys the model really
    // excludes.
    let (status, answer) = call(
        &router,
        "TagResources",
        format!("{{\"ResourceARNList\":[\"{SERVED}\"],\"Tags\":{{\"{at_max}\":\"kept\"}}}}"),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the declared maximum\": a key at the bound is applied, got {status} with {answer}"
    );

    // None of the refused maps above reached state: the resource holds the at-limit key alone.
    let (status, page) = call(
        &router,
        "GetResources",
        format!("{{\"ResourceARNList\":[\"{SERVED}\"]}}"),
    )
    .await;
    assert_eq!(
        status, 200,
        "case read-back: expected HTTP 200, got {status} with {page}"
    );
    let mapping = page["ResourceTagMappingList"]
        .as_array()
        .unwrap_or_else(|| panic!("a GetResources body with no ResourceTagMappingList: {page}"))
        .iter()
        .find(|mapping| mapping["ResourceARN"] == serde_json::json!(SERVED))
        .unwrap_or_else(|| panic!("{SERVED} is not in the page: {page}"));
    let mut held: Vec<String> = mapping["Tags"]
        .as_array()
        .unwrap_or_else(|| panic!("a mapping with no Tags: {mapping}"))
        .iter()
        .map(|tag| tag["Key"].as_str().expect("Tag.Key").to_string())
        .collect();
    held.sort();
    assert_eq!(
        held,
        vec![at_max],
        "case read-back: a refused map writes no tag, got {held:?}"
    );
}
