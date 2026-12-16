// SPDX-License-Identifier: CC0-1.0

//! The whole SEQUENCE a tag-driven inventory makes against ONE Amazon SNS topic: tag it,
//! discover it by that tag, fail to discover it by a value it does not carry, take the key
//! off, and fail to discover it again.
//!
//! THE RULE: `TagFilters` "restrict the output to only those resources that have tags with
//! the specified keys and, if included, the specified values", a filter that "contains more
//! than one value for a key" returns the resources that match "any of the specified values
//! for that key", a filter with no value returns "all resources that are tagged with that
//! key, with any or no value", and several filters return "only those resources that satisfy
//! all filters" (`GetResourcesInput$TagFilters`). An Amazon SNS topic holds ONE tag set —
//! whichever call wrote it — so each of those answers is read off that set as it stands at
//! the moment of the read: the topic is selected while the set carries the pair, is selected
//! nowhere once the key is taken off, and a selection that matches nothing is the modelled
//! success with an EMPTY `ResourceTagMappingList` and a walk that ENDS, never a refusal and
//! never a row invented to make the answer non-empty.
//!
//! What this suite adds over its siblings — [`crate::sns_tagged_resource_index`] and
//! [`crate::sns_tag_discovery_in_each_region`], which pin the positive half, the negative
//! half and the withdrawal as three separate reads — is the ORDER: one topic walked through
//! every leg of that sequence in turn, so a later leg is answered off the state the earlier
//! ones left. That is the shape a cost-allocation or tag-compliance client drives, and a
//! defect in it (a stale row that outlives the tag, an index that only answers the first
//! read, a filter that widens once something has been removed) is invisible to three
//! independent reads.
//!
//! The rows span what the rule generalises over: how the pair reached the topic (the
//! create's `Tags`, Amazon SNS's own tag plane, and a create's value OVERWRITTEN through
//! that plane), how many values the filter lists beside the held one, and the spellings a
//! tag key and value admit (plain, long and hyphenated, and the punctuation an AWS tag
//! admits beside letters and digits — `+ - = . _ : / @` and the space, per the
//! tag-restrictions reference). Every read is in a Region that is NOT the one this emulator
//! falls back to, so the Region the request names is what both halves of the answer read,
//! and every read is PAGINATED the way a client's paginator reads it.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The XML scraper this crate's suites share, so an owning service's answer is read one way
// for every suite.
use crate::elb_tagged_resource_index::require;
// The Region-aware calls and the paginated index reader this crate's one SNS harness
// publishes, so this suite carries only its own sequence and assertions.
use crate::sns_tag_discovery_in_each_region::{index, sns_ok, tagging};
// The router carrying this API beside Amazon SNS over ONE engine, which is this crate's one
// copy of that arrangement.
use crate::sns_tagged_resource_index::emulator;

/// The Region every call below is scoped to: one that is NOT the Region this emulator falls
/// back to, so a read that silently fell back to that one would select nothing.
const REGION: &str = "us-west-2";

/// The value a create writes for the key of the row whose pair is OVERWRITTEN afterwards —
/// so the tag the sequence queries by is the one the later write left, not the create's.
const OVERWRITTEN_VALUE: &str = "superseded-by-the-tag-plane";

/// A key no topic of this suite carries, for the filter that AND-s the held pair with one
/// nothing satisfies.
const ABSENT_KEY: &str = "sequence-key-no-topic-carries";

/// How the tag pair a row queries by reached its topic.
#[derive(Debug, Clone, Copy)]
enum Written {
    /// `CreateTopic$Tags` wrote it with the topic.
    AtCreate,
    /// Amazon SNS's own `TagResource` wrote it after the create.
    ByTagPlane,
    /// The create wrote [`OVERWRITTEN_VALUE`] for the key and `TagResource` replaced it.
    Overwritten,
}

/// One row: the case, the topic's name, the pair the sequence queries by, a value of that
/// key the topic is never tagged with, further values listed in a filter BESIDE the held
/// one, and how the pair reached the topic.
struct Row {
    case: &'static str,
    name: &'static str,
    key: &'static str,
    value: &'static str,
    never_applied: &'static str,
    beside: &'static [&'static str],
    written: Written,
}

/// The rows of the table, one sequence each.
const ROWS: &[Row] = &[
    Row {
        case: "a pair the create wrote",
        name: "tag-sequence-created",
        key: "owner",
        value: "payments",
        never_applied: "billing",
        beside: &["billing", "platform"],
        written: Written::AtCreate,
    },
    Row {
        case: "a pair the tag plane wrote, with a long hyphenated key and value",
        name: "tag-sequence-tag-plane",
        key: "sequence-key-4c71e0a9b8d3",
        value: "sequence-value-2f5a9c3e1b74",
        never_applied: "sequence-value-2f5a9c3e1b75",
        beside: &["sequence-value-2f5a9c3e1b76"],
        written: Written::ByTagPlane,
    },
    Row {
        case: "a value the tag plane overwrote, with the punctuation a tag admits",
        name: "tag-sequence-overwritten",
        key: "cost:centre/sub_unit.name",
        value: "a b+c=d.e_f:g/h@i-j",
        never_applied: "a b+c=d.e_f:g/h@i-k",
        beside: &["a b+c=d.e_f:g/h@i-l", "a b+c=d.e_f:g/h@i-m"],
        written: Written::Overwritten,
    },
    Row {
        case: "a pair the create wrote with an empty value",
        name: "tag-sequence-empty-value",
        key: "unset",
        value: "",
        never_applied: "set",
        beside: &["set"],
        written: Written::AtCreate,
    },
];

/// The topic of `row`, carrying exactly the pair that row queries by, with the ARN Amazon
/// SNS minted for it.
///
/// The awsQuery form carries a tag list as `Tags.member.<n>.Key`/`.Value`, which is the
/// spelling that model's `TagList` is serialized under.
async fn topic_carrying_the_pair(router: &MultiServiceRouter, row: &Row) -> String {
    let created = match row.written {
        Written::AtCreate => {
            sns_ok(
                router,
                row.case,
                REGION,
                "CreateTopic",
                &[
                    ("Name", row.name),
                    ("Tags.member.1.Key", row.key),
                    ("Tags.member.1.Value", row.value),
                ],
            )
            .await
        }
        Written::ByTagPlane => {
            sns_ok(router, row.case, REGION, "CreateTopic", &[("Name", row.name)]).await
        }
        Written::Overwritten => {
            sns_ok(
                router,
                row.case,
                REGION,
                "CreateTopic",
                &[
                    ("Name", row.name),
                    ("Tags.member.1.Key", row.key),
                    ("Tags.member.1.Value", OVERWRITTEN_VALUE),
                ],
            )
            .await
        }
    };
    let arn = require(&created, "TopicArn");
    if matches!(row.written, Written::ByTagPlane | Written::Overwritten) {
        let _ = sns_ok(
            router,
            row.case,
            REGION,
            "TagResource",
            &[
                ("ResourceArn", &arn),
                ("Tags.member.1.Key", row.key),
                ("Tags.member.1.Value", row.value),
            ],
        )
        .await;
    }
    arn
}

/// The filter forms that MUST select a topic carrying `row`'s pair: the key with that value,
/// the key with several values one of which is that value, and the key with no value at all.
fn selecting_filters(row: &Row) -> Vec<(String, Value)> {
    let mut several: Vec<&str> = row.beside.to_vec();
    several.push(row.value);
    vec![
        (
            "the key and the value it carries".to_string(),
            json!({ "TagFilters": [{ "Key": row.key, "Values": [row.value] }] }),
        ),
        (
            format!(
                "the key and {} values, the held one among them",
                several.len()
            ),
            json!({ "TagFilters": [{ "Key": row.key, "Values": several }] }),
        ),
        (
            "the key with no value at all".to_string(),
            json!({ "TagFilters": [{ "Key": row.key }] }),
        ),
    ]
}

/// The filter forms that must select NOTHING of it, however it is tagged: a value of the key
/// it never carried, several values none of which it carries, and the held pair AND-ed with
/// a key nothing carries.
fn excluding_filters(row: &Row) -> Vec<(String, Value)> {
    vec![
        (
            "a value the topic never carried".to_string(),
            json!({ "TagFilters": [{ "Key": row.key, "Values": [row.never_applied] }] }),
        ),
        (
            "several values, none of them the held one".to_string(),
            json!({ "TagFilters": [{ "Key": row.key, "Values": row.beside }] }),
        ),
        (
            "the held pair AND-ed with a key nothing carries".to_string(),
            json!({ "TagFilters": [
                { "Key": row.key, "Values": [row.value] },
                { "Key": ABSENT_KEY }
            ] }),
        ),
    ]
}

/// One `GetResources` read asserted to be the modelled success with an EMPTY
/// `ResourceTagMappingList` and a walk that ends: a filter nothing satisfies answers 200 with
/// nothing in it, rather than a refusal or a token that keeps a client reading.
async fn selects_nothing(router: &MultiServiceRouter, case: &str, form: &str, filter: &Value) {
    let (status, body) = tagging(router, REGION, "GetResources", filter).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetResources {filter} ({form}) must answer 200, got {status} with \
         {body}"
    );
    let mappings = body["ResourceTagMappingList"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: a GetResources answer with no ResourceTagMappingList: {body}")
        });
    assert!(
        mappings.is_empty(),
        "case {case:?}: expected {form} to select nothing at all, got {mappings:?}"
    );
    assert_eq!(
        body["PaginationToken"],
        json!(""),
        "case {case:?}: an answer with nothing more to serve must end the walk under {form}, \
         got {body}"
    );
}

/// THE RULE over the whole sequence: each row's topic is discovered by every filter form
/// that names the pair it holds, is discovered by no form that does not, and — once Amazon
/// SNS's `UntagResource` has taken the key off the one tag set it has — is discovered by
/// none of them, while that service's own reader reports the tag gone where it is HELD.
#[tokio::test]
async fn one_topic_is_discovered_filtered_and_withdrawn_in_that_order() {
    let router = emulator();

    for row in ROWS {
        let case = row.case;
        let arn = topic_carrying_the_pair(&router, row).await;
        let expected: BTreeMap<String, String> =
            [(row.key.to_string(), row.value.to_string())].into();

        // Discovered: every selecting form reports the ARN Amazon SNS minted, carrying
        // exactly the tag set that service holds for it.
        for (form, filter) in selecting_filters(row) {
            let selected = index(&router, case, REGION, &filter).await;
            let reported = selected.get(&arn).unwrap_or_else(|| {
                panic!("case {case:?}: expected {form} to select {arn}, got {selected:?}")
            });
            assert_eq!(
                reported, &expected,
                "case {case:?}: expected {arn} to carry {expected:?} under {form}, got \
                 {reported:?}"
            );
        }

        // Filtered: no excluding form selects it, and each of those answers is the modelled
        // success with an empty list.
        for (form, filter) in excluding_filters(row) {
            selects_nothing(&router, case, &form, &filter).await;
        }

        // Withdrawn: the key comes off through the OWNING service's tag plane.
        let _ = sns_ok(
            &router,
            case,
            REGION,
            "UntagResource",
            &[("ResourceArn", &arn), ("TagKeys.member.1", row.key)],
        )
        .await;

        for (form, filter) in selecting_filters(row) {
            let withdrawn = index(&router, case, REGION, &filter).await;
            assert!(
                !withdrawn.contains_key(&arn),
                "case {case:?}: expected {arn} to leave the selection of {form} once the key \
                 was removed, got {withdrawn:?}"
            );
            selects_nothing(&router, case, &form, &filter).await;
        }

        // The round trip on the write: the tag is gone where it is HELD, not only where it
        // is reported.
        let held = sns_ok(
            &router,
            case,
            REGION,
            "ListTagsForResource",
            &[("ResourceArn", &arn)],
        )
        .await;
        assert!(
            !held.contains(row.key),
            "case {case:?}: expected Amazon SNS to hold no {:?} tag for {arn}, got {held}",
            row.key
        );
    }
}
