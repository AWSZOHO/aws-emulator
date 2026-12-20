// SPDX-License-Identifier: CC0-1.0

//! The two sentences AppConfig refuses a tag write with, over HTTP.
//!
//! RULE 1: a tag key under the prefix AWS reserves for its own tags is refused with the
//! modelled `BadRequestException` (HTTP 400) carrying the service's own FIXED text, which
//! names nothing of the request — not the offending key, not the resource. The prefix is a
//! prefix: a key that merely carries `aws:` somewhere after its first character is a key of
//! the caller's own and is stored.
//!
//! RULE 2: a write that would leave a resource carrying more user tags than one resource may
//! hold ("You can specify a maximum of 50 tags for a resource",
//! `smithy_query(query="operation",operation="TagResource")`, which is also the `TagMap`
//! `@length` maximum) is refused with the same code and status, carrying the fixed sentence
//! whose only variable part is that ceiling — the resource, the keys submitted and the count
//! the write would have produced are not named.
//!
//! Both sentences belong to the tag WRITE rather than to one operation, so the rows below
//! drive them through `TagResource` and through the `Tags` member of a create, and span what
//! the rules generalise over rather than one recorded call: the form of the reserved key, the
//! near misses that are accepted, and HOW a write passes the ceiling (one key past it, several
//! at once, and filled over more than one call).

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_appconfig_amazonappconfig::state as appconfig;

use crate::appconfig_workflow::{create_application, json_call, router, Answer};
use crate::resource_tags::{arn, list_tags, pct, tag};

/// A JSON object of `count` distinct pairs, keyed from `first`.
fn pairs(first: usize, count: usize) -> Value {
    Value::Object(
        (first..first + count)
            .map(|index| (format!("key{index}"), Value::from(format!("value{index}"))))
            .collect(),
    )
}

/// A JSON object of one pair, for a row that varies the KEY.
fn one_pair(key: &str, value: &str) -> Value {
    Value::Object(
        [(key.to_string(), Value::from(value))]
            .into_iter()
            .collect(),
    )
}

/// The tags `ListTagsForResource` reports for `resource_arn`.
async fn held(router: &MultiServiceRouter, case: &str, resource_arn: &str) -> BTreeMap<String, String> {
    let answer = list_tags(router, resource_arn).await;
    assert_eq!(
        answer.status,
        200,
        "case {case:?}: ListTagsForResource expected 200, got {} / {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    answer
        .json()
        .get("Tags")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|(key, value)| (key, value.as_str().unwrap_or_default().to_string()))
        .collect()
}

/// Assert `answer` is the modelled 400 `BadRequestException` carrying exactly `message`.
fn assert_refused(case: &str, answer: &Answer, message: &str) {
    assert_eq!(
        answer.status,
        400,
        "case {case:?}: expected 400, got {} / {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    assert!(
        answer.error_code().contains("BadRequestException"),
        "case {case:?}: expected the modelled BadRequestException, got {:?}",
        answer.error_code()
    );
    assert_eq!(
        answer.string("Message").unwrap_or_default(),
        message,
        "case {case:?}: expected the refusal {message:?}, got {:?}",
        answer.string("Message")
    );
}

/// RULE 1: a reserved key is refused with the fixed sentence, and a near miss is stored.
#[tokio::test]
async fn a_reserved_tag_key_is_refused_with_the_services_own_sentence() {
    let router = router();
    let application = create_application(&router, "reserved-keys").await;
    let resource = arn(&format!("application/{application}"));
    // The sentence AWS sends for this refusal, spelled out here rather than read off the
    // implementation: it is the WORDING that is under test.
    let reserved = "Internal error";

    // (case, the key, whether the pair is stored)
    let rows: [(&str, &str, bool); 6] = [
        ("a reserved key", "aws:owner", false),
        ("a reserved key with a nested namespace", "aws:cloudformation:stack-name", false),
        ("the prefix alone", "aws:", false),
        ("the prefix with nothing after the colon", "aws::", false),
        ("a key carrying the prefix later on", "team-aws:owner", true),
        ("a key that starts with the letters alone", "awsowner", true),
    ];

    for (case, key, stored) in rows {
        let answer = tag(&router, &resource, &one_pair(key, "platform")).await;
        let after = held(&router, case, &resource).await;
        if stored {
            assert_eq!(
                answer.status,
                204,
                "case {case:?}: a key of the caller's own expected 204, got {} / {}",
                answer.status,
                String::from_utf8_lossy(&answer.body)
            );
            assert_eq!(
                after.get(key).map(String::as_str),
                Some("platform"),
                "case {case:?}: expected the pair to be stored, got {after:?}"
            );
            continue;
        }
        assert_refused(case, &answer, reserved);
        assert!(
            !after.contains_key(key),
            "case {case:?}: a refused write must store nothing, got {after:?}"
        );
        // The refusal names nothing of the request: not the key it refused, as the message the
        // answer carried shows.
        let answered = answer.string("Message").unwrap_or_default();
        assert!(
            !answered.contains(key) && !answered.contains(&resource),
            "case {case:?}: the refusal must echo neither the key nor the resource, got \
             {answered:?}"
        );
    }

    // The same key through the `Tags` member of a create, which writes tags too: the create
    // is refused with the same sentence and stores no application.
    let created = json_call(
        &router,
        "POST",
        "/applications",
        &json!({ "Name": "reserved-on-create", "Tags": { "aws:owner": "platform" } }),
    )
    .await;
    assert_refused("a reserved key on a create", &created, reserved);
}

/// RULE 2: the write that takes a resource past the tags-per-resource ceiling is refused
/// with the fixed sentence, whatever the shape of that write, and stores nothing.
#[tokio::test]
async fn a_write_past_the_tag_ceiling_is_refused_with_the_services_own_sentence() {
    // How many tags one resource holds: the model fixes `TagMap` at `@length` max 50 and the
    // operation's own documentation states the same number, so the sentence AWS sends is
    // spelled out whole here rather than built from the crate's constant.
    let expected = "The resultant tag set must not have more than 50 user tags.";
    let ceiling = appconfig::MAX_TAGS_PER_RESOURCE;
    assert_eq!(
        ceiling, 50,
        "the tags-per-resource ceiling under test is the published 50, got {ceiling}"
    );

    // (case, how many tags the resource is filled to first, how many NEW keys the refused
    // write names)
    let rows: [(&str, usize, usize); 3] = [
        ("one key past the ceiling", ceiling, 1),
        ("several keys past the ceiling", ceiling, 4),
        ("a write that crosses the ceiling", ceiling - 2, 3),
    ];

    for (case, fill, added) in rows {
        let router = router();
        let application = create_application(&router, "tag-ceiling").await;
        let resource = arn(&format!("application/{application}"));

        // Filled over TWO calls, so what the ceiling applies to is the MERGED map rather than
        // one request's `TagMap` (which the model itself bounds at the same number).
        let half = fill / 2;
        for (part, first, count) in [("first part", 0, half), ("second part", half, fill - half)] {
            let answer = tag(&router, &resource, &pairs(first, count)).await;
            assert_eq!(
                answer.status,
                204,
                "case {case:?} / {part}: TagResource expected 204, got {} / {}",
                answer.status,
                String::from_utf8_lossy(&answer.body)
            );
        }
        let filled = held(&router, case, &resource).await;
        assert_eq!(
            filled.len(),
            fill,
            "case {case:?}: expected {fill} tags held, got {}",
            filled.len()
        );

        let refused = tag(&router, &resource, &pairs(fill, added)).await;
        assert_refused(case, &refused, expected);
        // The sentence the ANSWER carried names nothing of the request: neither the resource it
        // was addressed at nor the count the write would have produced.
        let answered = refused.string("Message").unwrap_or_default();
        assert!(
            !answered.contains(&resource) && !answered.contains(&(fill + added).to_string()),
            "case {case:?}: the refusal must name neither the resource nor the resulting \
             count, got {answered:?}"
        );
        assert_eq!(
            held(&router, case, &resource).await,
            filled,
            "case {case:?}: a refused write must store nothing"
        );

        // A write that only re-states keys the resource already carries does not grow it, so
        // it is accepted at the ceiling.
        if fill == ceiling {
            let overwrite = tag(&router, &resource, &json!({ "key0": "rewritten" })).await;
            assert_eq!(
                overwrite.status,
                204,
                "case {case:?}: re-valuing a carried key at the ceiling expected 204, got {} / {}",
                overwrite.status,
                String::from_utf8_lossy(&overwrite.body)
            );
        }
    }
}

/// The same ceiling on the `Tags` member of a create: a create naming more keys than one
/// resource may hold is refused before anything is stored.
#[tokio::test]
async fn a_create_naming_more_tags_than_the_ceiling_is_refused() {
    let router = router();
    let ceiling = appconfig::MAX_TAGS_PER_RESOURCE;
    let case = "a create at the ceiling";
    let accepted = json_call(
        &router,
        "POST",
        "/applications",
        &json!({ "Name": "tagged-at-the-ceiling", "Tags": pairs(0, ceiling) }),
    )
    .await;
    assert_eq!(
        accepted.status,
        201,
        "case {case:?}: {ceiling} tags are the published maximum and must be accepted, got {} / {}",
        accepted.status,
        String::from_utf8_lossy(&accepted.body)
    );
    let application = accepted
        .string("Id")
        .unwrap_or_else(|| panic!("case {case:?}: CreateApplication answered no Id"));
    let resource = arn(&format!("application/{application}"));
    assert_eq!(
        held(&router, case, &resource).await.len(),
        ceiling,
        "case {case:?}: expected the whole set to be stored"
    );

    // One key more than the resource may hold, named by a later write.
    let case = "one key past a resource created at the ceiling";
    let refused = json_call(
        &router,
        "POST",
        &format!("/tags/{}", pct(&resource)),
        &json!({ "Tags": pairs(ceiling, 1) }),
    )
    .await;
    assert_refused(
        case,
        &refused,
        "The resultant tag set must not have more than 50 user tags.",
    );
}
