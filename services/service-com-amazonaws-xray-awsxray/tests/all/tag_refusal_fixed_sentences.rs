// SPDX-License-Identifier: CC0-1.0

//! What X-Ray SAYS when it refuses a tag, end to end over the wire (the shared
//! harness in [`super::xray_wire`]).
//!
//! Three rules, each a FIXED sentence of the service with no part taken from the
//! request — the refused key, the offending character and how many tags were
//! sent all stay out of the message, so two callers that broke one rule are told
//! the same thing:
//!
//! * a tag key carrying the `aws:` prefix names a system tag only the service
//!   itself writes, and is refused `InvalidRequestException` (400) with the
//!   service's one sentence for that standing
//!   ([`SYSTEM_TAG_KEY_MESSAGE`]);
//! * a tag key or a tag value carrying a character outside the documented set is
//!   refused `InvalidRequestException` (400) with the sentence that states the
//!   whole published set ([`TAG_CHARACTER_SET_MESSAGE`]);
//! * a call that would leave a resource holding more than
//!   [`MAX_TAGS_PER_RESOURCE`] user tags is refused `InvalidRequestException`
//!   (400) — the request being invalid, not the modelled `TooManyTagsException`
//!   — with the sentence naming the ceiling the RESULTANT set broke
//!   ([`too_many_user_tags_message`]).
//!
//! The rows differ along what the rules generalise over: WHICH operation carried
//! the tag (a group create, a sampling-rule create, a tagging call, an untagging
//! call), which HALF of the tag is at fault (key or value), what the offending
//! text is (the prefix alone, the prefix with several suffixes, a punctuation
//! character, whitespace the set does not admit, a character outside ASCII) and
//! — for the ceiling — whether one call carries the resource past it or a second
//! call does.

use serde_json::{json, Value};

use service_com_amazonaws_xray_awsxray::state::{
    too_many_user_tags_message, MAX_TAGS_PER_RESOURCE, SYSTEM_TAG_KEY_MESSAGE,
    TAG_CHARACTER_SET_MESSAGE,
};

use crate::xray_wire::{Answer, Xray};

/// The `TagList` body for a set of `(key, value)` pairs.
fn tag_list<K: AsRef<str>, V: AsRef<str>>(tags: &[(K, V)]) -> Value {
    Value::Array(
        tags.iter()
            .map(|(key, value)| json!({"Key": key.as_ref(), "Value": value.as_ref()}))
            .collect(),
    )
}

/// Create a group and answer the ARN it was stored under. Every group carries a
/// filter expression, which `CreateGroup` requires; which one is irrelevant to
/// these cases.
async fn group_arn(xray: &Xray, name: &str) -> String {
    let created = xray
        .call(
            "/CreateGroup",
            &json!({"GroupName": name, "FilterExpression": "ok"}),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "creating group {name:?} must succeed, got {created:?}"
    );
    created
        .get("Group")
        .get("GroupARN")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("CreateGroup must answer a GroupARN, got {created:?}"))
        .to_string()
}

/// A `CreateSamplingRule` body carrying `tags`, with every member the model
/// requires of a `SamplingRule`.
fn sampling_rule_with_tags(name: &str, tags: &Value) -> Value {
    json!({
        "SamplingRule": {
            "RuleName": name,
            "ResourceARN": "*",
            "Priority": 100,
            "FixedRate": 0.5,
            "ReservoirSize": 1,
            "ServiceName": "*",
            "ServiceType": "*",
            "Host": "*",
            "HTTPMethod": "*",
            "URLPath": "*",
            // The model documents the sampling rule format as `1`.
            "Version": 1,
        },
        "Tags": tags,
    })
}

/// Assert one refusal: 400 `InvalidRequestException` carrying exactly `expected`.
fn assert_refused(case: &str, expected: &str, refused: &Answer) {
    assert_eq!(
        (
            refused.status,
            refused.error_type.as_deref(),
            refused.message()
        ),
        (400, Some("InvalidRequestException"), Some(expected)),
        "case {case:?}: expected 400 InvalidRequestException {expected:?}, got {refused:?}"
    );
}

// =============================================================================
// 1. A key the caller may not name: the one sentence, from every operation
// =============================================================================

/// Keys whose `aws:` prefix marks a system tag. The suffixes differ — none of
/// them reaches the message, which is the rule.
const SYSTEM_TAG_KEYS: [&str; 5] = [
    "aws:team",
    "aws:owner",
    "aws:cost-center",
    "aws:stage",
    // The prefix with nothing after it is still the prefix.
    "aws:",
];

#[tokio::test]
async fn a_reserved_system_tag_key_is_refused_with_one_fixed_sentence() {
    for (index, key) in SYSTEM_TAG_KEYS.iter().enumerate() {
        let xray = Xray::new();
        let arn = group_arn(&xray, &format!("sysname{index}")).await;

        // Every operation that writes or removes a tag, each carrying the same
        // key beside a perfectly good tag, so the refusal is about the key.
        let calls: Vec<(&str, &str, Value)> = vec![
            (
                "CreateGroup",
                "/CreateGroup",
                json!({
                    "GroupName": format!("sysgroup{index}"),
                    "FilterExpression": "ok",
                    "Tags": tag_list(&[(*key, "v"), ("Fine", "yes")]),
                }),
            ),
            (
                "CreateSamplingRule",
                "/CreateSamplingRule",
                sampling_rule_with_tags(
                    &format!("sysrule{index}"),
                    &tag_list(&[(*key, "v"), ("Fine", "yes")]),
                ),
            ),
            (
                "TagResource",
                "/TagResource",
                json!({
                    "ResourceARN": arn.clone(),
                    "Tags": tag_list(&[(*key, "v"), ("Fine", "yes")]),
                }),
            ),
            (
                "UntagResource",
                "/UntagResource",
                json!({"ResourceARN": arn.clone(), "TagKeys": ["Fine", *key]}),
            ),
        ];

        for (operation, path, body) in calls {
            let case = format!("{operation} with {key:?}");
            let refused = xray.call(path, &body).await;
            assert_refused(&case, SYSTEM_TAG_KEY_MESSAGE, &refused);
            assert!(
                refused.message().is_some_and(|said| !said.contains(key)),
                "case {case:?}: the refused key must not reach the message, got {refused:?}"
            );
        }

        // And nothing the refused calls carried was stored.
        let listed = xray
            .call("/ListTagsForResource", &json!({"ResourceARN": arn.clone()}))
            .await;
        let count = listed.get("Tags").as_array().map_or(0, Vec::len);
        assert_eq!(
            (listed.status, count),
            (200, 0),
            "case {key:?}: a refused call must store nothing, got {listed:?}"
        );
    }
}

// =============================================================================
// 2. A character outside the documented set: the one sentence, either half
// =============================================================================

/// `(case, key, value)` rows whose key or value carries a character the
/// published set does not admit. The set is "a-z, A-Z, 0-9, space, and the
/// following characters: _ . : / = + - and @"
/// (`smithy_query(query="doc",shape="TagResourceRequest",member="Tags")`), so
/// every character below is outside it.
fn out_of_set_tags() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        ("a key carrying a hash", "cost#centre", "x"),
        // Every admitted special character beside one that is not.
        ("a long key ending in a hash", "Cost Ctr_9.a:b/c=d+e-f#g", "x"),
        ("a key carrying a comma", "a,b", "x"),
        ("a key carrying a brace", "{key}", "x"),
        ("a key carrying a tab", "a\tb", "x"),
        ("a value carrying a hash", "Fine", "bad#value"),
        ("a value carrying a percent sign", "Fine", "100%"),
        ("a value carrying a newline", "Fine", "a\nb"),
    ]
}

#[tokio::test]
async fn a_character_outside_the_published_set_is_refused_with_one_fixed_sentence() {
    for (index, (case, key, value)) in out_of_set_tags().iter().enumerate() {
        let xray = Xray::new();
        let arn = group_arn(&xray, &format!("charset{index}")).await;

        let created = xray
            .call(
                "/CreateGroup",
                &json!({
                    "GroupName": format!("chargroup{index}"),
                    "FilterExpression": "ok",
                    "Tags": tag_list(&[(*key, *value)]),
                }),
            )
            .await;
        assert_refused(
            &format!("CreateGroup with {case}"),
            TAG_CHARACTER_SET_MESSAGE,
            &created,
        );

        let tagged = xray
            .call(
                "/TagResource",
                &json!({
                    "ResourceARN": arn.clone(),
                    "Tags": tag_list(&[(*key, *value)]),
                }),
            )
            .await;
        assert_refused(
            &format!("TagResource with {case}"),
            TAG_CHARACTER_SET_MESSAGE,
            &tagged,
        );

        // `UntagResource` names keys only, so it is asked about the rows whose
        // KEY is at fault.
        if key.chars().any(|c| !is_published_tag_character(c)) {
            let untagged = xray
                .call(
                    "/UntagResource",
                    &json!({"ResourceARN": arn.clone(), "TagKeys": [*key]}),
                )
                .await;
            assert_refused(
                &format!("UntagResource with {case}"),
                TAG_CHARACTER_SET_MESSAGE,
                &untagged,
            );
        }
    }
}

/// Whether `c` is one of the characters the documentation admits in a tag key or
/// value (see [`out_of_set_tags`] for the source of the set).
fn is_published_tag_character(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '.' | ':' | '/' | '=' | '+' | '-' | '@')
}

#[tokio::test]
async fn every_character_the_set_admits_is_accepted() {
    let xray = Xray::new();
    let arn = group_arn(&xray, "admitted").await;
    // One key and one value built from the whole published set, so the rows
    // above refuse a character for being OUTSIDE the set rather than the check
    // refusing punctuation at large.
    let key = "Cost Ctr_9.a:b/c=d+e-f@g";
    let value = "Value 1_2.3:4/5=6+7-8@9";
    let applied = xray
        .call(
            "/TagResource",
            &json!({"ResourceARN": arn.clone(), "Tags": tag_list(&[(key, value)])}),
        )
        .await;
    assert_eq!(
        applied.status, 200,
        "every admitted character must be accepted, got {applied:?}"
    );
    let listed = xray
        .call("/ListTagsForResource", &json!({"ResourceARN": arn}))
        .await;
    let stored: Vec<(String, String)> = listed
        .get("Tags")
        .as_array()
        .map(|tags| {
            tags.iter()
                .map(|tag| {
                    (
                        tag.get("Key").and_then(Value::as_str).unwrap_or_default().to_string(),
                        tag.get("Value")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        stored,
        vec![(key.to_string(), value.to_string())],
        "the accepted tag must be stored as sent, got {listed:?}"
    );
}

// =============================================================================
// 3. The per-resource ceiling is an INVALID REQUEST, with the fixed count
// =============================================================================

#[tokio::test]
async fn a_tag_set_past_the_published_ceiling_is_refused_as_an_invalid_request() {
    // Rows differ in HOW the resultant set passes the ceiling: one call carrying
    // one too many, a resource already at the ceiling taking one more, and a
    // resource below it taking a batch that reaches past it.
    let rows: Vec<(&str, usize, usize)> = vec![
        ("one call, one key past the ceiling", 0, MAX_TAGS_PER_RESOURCE + 1),
        ("a resource at the ceiling, one more key", MAX_TAGS_PER_RESOURCE, 1),
        ("a resource at the ceiling, several more keys", MAX_TAGS_PER_RESOURCE, 4),
        (
            "a resource below the ceiling, a batch that reaches past it",
            MAX_TAGS_PER_RESOURCE - 2,
            5,
        ),
    ];

    for (index, (case, held, added)) in rows.iter().enumerate() {
        let xray = Xray::new();
        let arn = group_arn(&xray, &format!("ceiling{index}")).await;

        if *held > 0 {
            let seeded: Vec<(String, String)> = (0..*held)
                .map(|n| (format!("held{n:03}"), format!("v{n:03}")))
                .collect();
            let applied = xray
                .call(
                    "/TagResource",
                    &json!({"ResourceARN": arn.clone(), "Tags": tag_list(&seeded)}),
                )
                .await;
            assert_eq!(
                applied.status, 200,
                "case {case:?}: seeding {held} tags must be accepted, got {applied:?}"
            );
        }

        let extra: Vec<(String, String)> = (0..*added)
            .map(|n| (format!("extra{n:03}"), format!("v{n:03}")))
            .collect();
        let refused = xray
            .call(
                "/TagResource",
                &json!({"ResourceARN": arn.clone(), "Tags": tag_list(&extra)}),
            )
            .await;
        assert_refused(case, &too_many_user_tags_message(), &refused);

        // The refusal left the tag set exactly as it was.
        let listed = xray
            .call("/ListTagsForResource", &json!({"ResourceARN": arn}))
            .await;
        let count = listed.get("Tags").as_array().map_or(0, Vec::len);
        assert_eq!(
            count, *held,
            "case {case:?}: a refused call must store nothing, got {count} tags in {listed:?}"
        );
    }
}
