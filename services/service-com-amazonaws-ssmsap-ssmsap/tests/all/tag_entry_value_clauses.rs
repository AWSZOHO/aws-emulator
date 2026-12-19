// SPDX-License-Identifier: CC0-1.0

//! How this service states a modelled constraint broken by the VALUE of a tag map's ENTRY.
//!
//! RULE under test: a constraint declared on a MAP's value shape is broken by one ENTRY, and
//! the path the validating walk reports such a violation at is the map member followed by the
//! KEY the caller chose — never a position — so the clause names that entry's own path
//! (`tags.<key>`), states the requirement the value failed on its own (not nested as a list
//! element's), quotes the value that entry held (not a bracketed list), and one clause is
//! stated PER offending entry. Which member is a map and which a list is a property of the
//! model, so no entry is read as a list position however much the two are spelled alike: a
//! list element's path is its 1-based position followed by the collection step `member`, so a
//! key carrying that spelling inside it (`1.member`) leaves the reported path ending exactly
//! as an element's does.
//!
//! The rows span what the rule generalises over rather than one recorded request: the SPELLING
//! of the key (a word, digits alone, digits around a dot, the collection step written out
//! after a position and after a word, a digit at either end), which bound of the value shape is
//! broken (both of `TagValue`'s declared `@length(1..256)`, and one past each), how many
//! entries of one map break a rule (one, two breaking the same rule, two breaking different
//! ones), and which member the map arrived on (`TagResource$tags` and
//! `RegisterApplication$Tags`, which carry the same `TagMap`).
//!
//! Every case goes through the real router (the harness `tests/all/application_lifecycle.rs`
//! owns), so the restJson1 routing, the boundary constraint walk and this service's refusal
//! wording all run exactly as they do in the emulator binary. What a resource holds is only
//! believed when a `ListTagsForResource` call reports it back.

use serde_json::{json, Map, Value};

use crate::application_lifecycle::{tag_pairs, valid_registration, Emulator, Reply};
use crate::resource_tags::{
    application_arn, list_tags, register, registration, TAG_VALUE_MAX_LENGTH,
};
use crate::tag_resource::{pairs, tag};
use crate::validation_message_rendering::{message, VALIDATION_EXCEPTION};

/// The region the suite signs for; it is the region every expected ARN carries.
const REGION: &str = "us-east-1";

/// The shortest `TagValue` the model admits
/// (`smithy_query(query="shape", shape="TagValue")`: `@length(min: 1, max: 256)`).
const TAG_VALUE_MIN_LENGTH: usize = 1;

/// Key spellings every one of which the modelled `TagKey` expression admits
/// (`smithy_query(query="shape", shape="TagKey")`: `^[a-zA-Z+-=._:/]+$`, whose `+-=` range
/// spans `+ , - . / 0-9 : ; < =`, so digits and `.` are inside the class) — chosen for how
/// they are SPELLED against the walk's own path bookkeeping: a word no position could be, a
/// position a list really could have, one no 1-based list position is, digits around the
/// separator, and the collection step written out after a position and after a word, which
/// leaves the reported path ending exactly as a list element's does.
const KEY_SPELLINGS: &[(&str, &str)] = &[
    ("a word", "env"),
    ("a digit, spelled like the first position", "1"),
    ("digits, spelled like a later position", "42"),
    ("a zero, which no 1-based position is", "0"),
    ("digits around the separator", "1.1"),
    ("a position and the collection step", "1.member"),
    ("a later position and the collection step", "7.member"),
    ("two positions and the collection step", "1.2.member"),
    ("a word and the collection step", "env.member"),
    ("a key closing with a digit", "tier1"),
];

/// A value outside the modelled maximum: one character past it.
fn over_long_value() -> String {
    "a".repeat(TAG_VALUE_MAX_LENGTH + 1)
}

/// The requirement a value past the modelled maximum states.
fn too_long_requirement() -> String {
    format!("Member must have length less than or equal to {TAG_VALUE_MAX_LENGTH}")
}

/// The requirement a value short of the modelled minimum states.
fn too_short_requirement() -> String {
    format!("Member must have length greater than or equal to {TAG_VALUE_MIN_LENGTH}")
}

/// The clause a refusal states about the entry `key` held `value`, which failed
/// `requirement`: the entry's own path, the requirement on its own, and the value as it was
/// submitted.
fn entry_clause(key: &str, value: &str, requirement: &str) -> String {
    format!("Value '{value}' at 'tags.{key}' failed to satisfy constraint: {requirement}")
}

/// The whole message a refusal over `clauses` states: the framework's envelope, singular for
/// one clause and plural with the count for several.
fn envelope(clauses: &[String]) -> String {
    match clauses.len() {
        1 => format!("1 validation error detected: {}", clauses[0]),
        n => format!("{n} validation errors detected: {}", clauses.join("; ")),
    }
}

/// `RegisterApplication` for `application_id` carrying `tags` — written without the
/// `registration` helper's emptiness check, so a row can carry a tag whose VALUE is the empty
/// string the model refuses.
async fn register_with_tags(
    emulator: &Emulator,
    application_id: &str,
    tags: &[(String, String)],
) -> Reply {
    let mut body = valid_registration(application_id, "HANA");
    let members = body
        .as_object_mut()
        .expect("a registration body is a JSON object");
    let mut map = Map::new();
    for (key, value) in tags {
        map.insert(key.clone(), json!(value));
    }
    members.insert("Tags".to_string(), Value::Object(map));
    emulator.send("/register-application", body).await
}

/// Assert `reply` is the modelled constraint refusal — HTTP 400 `ValidationException` —
/// stating exactly `expected`, with no list-element nesting and no list brackets around the
/// value a map entry held.
fn assert_refused(case: &str, reply: &Reply, expected: &str) {
    assert_eq!(
        reply.status, 400,
        "case {case:?}: expected 400, got {reply:?}"
    );
    assert_eq!(
        reply.code(),
        VALIDATION_EXCEPTION,
        "case {case:?}: expected {VALIDATION_EXCEPTION}, got {reply:?}"
    );
    let stated = message(reply);
    assert_eq!(
        stated, expected,
        "case {case:?}: expected {expected:?}, got {stated:?}"
    );
    assert!(
        !stated.contains("Member must satisfy constraint: ["),
        "case {case:?}: a map entry's requirement must not be nested as a list element's, got \
         {stated:?}"
    );
}

/// RULE: a tag value outside the modelled `@length` is refused at the ENTRY that carried it —
/// at `tags.<key>`, with that value's own requirement and the value as submitted — whatever the
/// key is spelled like, at either bound, and on both members the `TagMap` is carried on.
#[tokio::test]
async fn a_tag_values_broken_bound_is_stated_at_the_entry_that_carried_it() {
    let emulator = Emulator::new();
    let application_id = "tag-entry-clauses";
    register(
        &emulator,
        "the resource every row tags",
        registration(application_id, &pairs(&[("env", "dev")]), None),
    )
    .await;
    let arn = application_arn(REGION, application_id);
    let too_long = over_long_value();

    for (spelling, key) in KEY_SPELLINGS {
        // (what the value breaks, the value, the requirement it states)
        let rows = [
            (
                "a value past the maximum",
                too_long.as_str(),
                too_long_requirement(),
            ),
            (
                "a value short of the minimum",
                "",
                too_short_requirement(),
            ),
        ];
        for (broken, value, requirement) in rows {
            let expected = envelope(&[entry_clause(key, value, &requirement)]);

            let tagged = tag(&emulator, &arn, &pairs(&[(key, value)])).await;
            assert_refused(
                &format!("TagResource, {spelling}, {broken}"),
                &tagged,
                &expected,
            );

            let registered = register_with_tags(
                &emulator,
                "tag-entry-registered",
                &pairs(&[(key, value)]),
            )
            .await;
            assert_refused(
                &format!("RegisterApplication, {spelling}, {broken}"),
                &registered,
                &expected,
            );
        }
    }

    // A refused call attached nothing: the resource holds exactly the tag it was registered
    // with.
    let held = tag_pairs(list_tags(&emulator, &arn).await.member("tags"));
    assert_eq!(
        held.get("env").map(String::as_str),
        Some("dev"),
        "case \"a refused call attaches nothing\": expected the registered tag alone, got \
         {held:?}"
    );
    assert_eq!(
        held.len(),
        1,
        "case \"a refused call attaches nothing\": expected the registered tag alone, got \
         {held:?}"
    );
}

/// One call carrying several entries, and the clause each offending entry is expected to
/// state.
struct Row {
    /// How an assertion names the row.
    case: &'static str,
    /// The entries the call carries.
    entries: Vec<(String, String)>,
    /// One expected clause per offending entry, in no particular order.
    clauses: Vec<String>,
}

/// RULE, the count: a clause is stated PER offending entry, so two entries of one map are two
/// clauses and the envelope reports two — whether they broke the same rule or different ones,
/// and whatever their keys are spelled like.
#[tokio::test]
async fn every_offending_entry_of_one_map_is_its_own_clause() {
    let emulator = Emulator::new();
    let application_id = "tag-entry-counts";
    register(
        &emulator,
        "the resource every row tags",
        registration(application_id, &pairs(&[("env", "dev")]), None),
    )
    .await;
    let arn = application_arn(REGION, application_id);
    let too_long = over_long_value();

    // One row per call: the entries it carries, and the clause each offending entry states.
    let rows: Vec<Row> = vec![
        Row {
            case: "two keys spelled like element steps, breaking the same rule",
            entries: pairs(&[
                ("1.member", too_long.as_str()),
                ("2.member", too_long.as_str()),
            ]),
            clauses: vec![
                entry_clause("1.member", &too_long, &too_long_requirement()),
                entry_clause("2.member", &too_long, &too_long_requirement()),
            ],
        },
        Row {
            case: "two keys spelled like element steps, breaking different rules",
            entries: pairs(&[("1.member", too_long.as_str()), ("2.member", "")]),
            clauses: vec![
                entry_clause("1.member", &too_long, &too_long_requirement()),
                entry_clause("2.member", "", &too_short_requirement()),
            ],
        },
        Row {
            case: "two word keys breaking the same rule",
            entries: pairs(&[("env", too_long.as_str()), ("owner", too_long.as_str())]),
            clauses: vec![
                entry_clause("env", &too_long, &too_long_requirement()),
                entry_clause("owner", &too_long, &too_long_requirement()),
            ],
        },
        Row {
            case: "three keys spelled like element steps, one of them inside the bounds",
            entries: pairs(&[
                ("1.member", too_long.as_str()),
                ("2.member", "fine"),
                ("3.member", ""),
            ]),
            clauses: vec![
                entry_clause("1.member", &too_long, &too_long_requirement()),
                entry_clause("3.member", "", &too_short_requirement()),
            ],
        },
    ];

    for Row {
        case,
        entries,
        clauses: expected,
    } in rows
    {
        let reply = tag(&emulator, &arn, &entries).await;
        assert_eq!(
            reply.status, 400,
            "case {case:?}: expected 400, got {reply:?}"
        );
        let stated = message(&reply);
        assert!(
            stated.starts_with(&format!("{} validation errors detected: ", expected.len())),
            "case {case:?}: expected the envelope over {} clauses, got {stated:?}",
            expected.len()
        );
        for clause in &expected {
            assert!(
                stated.contains(clause),
                "case {case:?}: expected the clause {clause:?}, got {stated:?}"
            );
        }
        assert_eq!(
            stated.matches("; ").count(),
            expected.len() - 1,
            "case {case:?}: expected {} clauses joined with `; `, got {stated:?}",
            expected.len()
        );
    }
}

/// RULE, the other side: a tag value INSIDE the modelled bounds is not refused for them — at
/// either bound, under a key spelled like a position as much as under a word — and the entry
/// is persisted under exactly the key the caller sent.
#[tokio::test]
async fn a_tag_value_inside_the_modelled_bounds_is_attached_under_the_key_as_sent() {
    let emulator = Emulator::new();
    let application_id = "tag-entry-admitted";
    register(
        &emulator,
        "the resource every row tags",
        registration(application_id, &pairs(&[("env", "dev")]), None),
    )
    .await;
    let arn = application_arn(REGION, application_id);

    // (case, the value) — one at each modelled bound. The rows attach one entry per key, well
    // inside the store's own ceiling of MAX_TAGS_PER_RESOURCE entries.
    let values = [
        ("the shortest value", "v".repeat(TAG_VALUE_MIN_LENGTH)),
        ("the longest value", "v".repeat(TAG_VALUE_MAX_LENGTH)),
    ];
    for (spelling, key) in KEY_SPELLINGS {
        for (bound, value) in &values {
            let case = format!("{spelling}, {bound}");
            let reply = tag(&emulator, &arn, &pairs(&[(key, value.as_str())])).await;
            assert_eq!(
                reply.status, 200,
                "case {case:?}: expected 200 from TagResource, got {reply:?}"
            );
            let held = tag_pairs(list_tags(&emulator, &arn).await.member("tags"));
            assert_eq!(
                held.get(*key),
                Some(value),
                "case {case:?}: expected the value to be reported under the key as sent, got \
                 {held:?}"
            );
        }
    }
}
