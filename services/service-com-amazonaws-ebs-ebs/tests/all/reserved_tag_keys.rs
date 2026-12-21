// SPDX-License-Identifier: CC0-1.0

//! Which tag KEYS a `StartSnapshot` may write, and in which words a tag set it cannot take is
//! refused.
//!
//! RULE: a caller may not write a tag whose key sits in the namespace AWS reserves for the
//! tags it authors itself — the `aws:` prefix the Amazon EBS tag reference keeps for Amazon
//! Web Services use, these being tags of an EC2 snapshot — so such a request is refused with
//! the modelled `ValidationException` (400,
//! `smithy_query(query="operation",operation="StartSnapshot")`) under the reason the model
//! declares for a tag the service will not take, `INVALID_TAG`
//! (`smithy_query(query="shape",shape="com.amazonaws.ebs#ValidationExceptionReason")`), naming
//! the key it rejected — and no snapshot is minted.
//!
//! The rows span what the rule generalises over: WHERE in the list the reserved key sits
//! (alone, first, last, in the middle, several of them), what follows the prefix (a word, a
//! namespaced word, nothing at all), the VALUE beside it (which the rule says nothing about),
//! and which other members travel with the list. The controls beside them are keys that only
//! LOOK reserved — a different case, the prefix without its colon, the prefix inside the key
//! rather than at its head — each of which is accepted and reaches the snapshot's tag set, so
//! the refusal is about the reserved namespace and not about the letters `aws`.
//!
//! The second rule here is the WORDING of the other refusal a tag set earns: a request
//! carrying more tags than one snapshot may hold is refused with a fixed sentence that states
//! nothing of the request, which is a different sentence from the one a reserved key earns —
//! so a client matching on the message can tell the two refusals apart. (How many tags the
//! ceiling admits is `tag_count_per_snapshot.rs`'s rule; what is asserted here is only that
//! the two sentences differ and that each refusal carries its own.)

use serde_json::json;
use service_com_amazonaws_ebs_ebs::state::{service_state, MAX_TAGS_PER_SNAPSHOT};

use crate::declared_block_inputs::assert_validation;
use crate::snapshot_block_loop::{member, router_with_engine, start_snapshot};

/// The namespace AWS reserves for the tags it authors itself, spelled out here rather than
/// read from the implementation so a change to either fails this test. Source: the Amazon EBS
/// `Tag` reference's "the `aws:` prefix is reserved for Amazon Web Services use".
const RESERVED_PREFIX: &str = "aws:";

/// The sentence AWS words for a tag key in that namespace: the rejected key and nothing else.
fn reserved_key_refusal(tag_key: &str) -> String {
    format!("Invalid tag key specified: {tag_key}")
}

/// The sentence AWS words for a request carrying more tags than one snapshot may hold: fixed
/// text echoing nothing of the request.
const TOO_MANY_TAGS_REFUSAL: &str = "Too many tags specified.";

/// How many snapshots this service's store holds.
fn stored_snapshots(engine: &engine::InMemoryEngine, case: &str) -> usize {
    let state = service_state(engine)
        .unwrap_or_else(|| panic!("case {case:?}: this service's store must be reachable"));
    let count = state.lock().snapshots.len();
    count
}

/// The `(Key, Value)` pairs the store kept for `snapshot_id`.
fn stored_tags(
    engine: &engine::InMemoryEngine,
    case: &str,
    snapshot_id: &str,
) -> Vec<(String, String)> {
    let state = service_state(engine)
        .unwrap_or_else(|| panic!("case {case:?}: this service's store must be reachable"));
    let store = state.lock();
    let snapshot = store
        .snapshots
        .get(snapshot_id)
        .unwrap_or_else(|| panic!("case {case:?}: {snapshot_id} must be stored"));
    snapshot
        .tags
        .iter()
        .map(|tag| {
            (
                tag.key.clone().unwrap_or_default(),
                tag.value.clone().unwrap_or_default(),
            )
        })
        .collect()
}

/// One row of the refusing table: the tag list the request carries, and the key the refusal
/// must name.
struct Reserved {
    case: &'static str,
    /// The `(Key, Value)` pairs, in the order the request lists them.
    tags: &'static [(&'static str, &'static str)],
    /// The key the refusal names: the FIRST reserved one, since a tag set is applied as one
    /// and the refusal names the key the caller has to change.
    rejected: &'static str,
}

/// The rows, differing along where the reserved key sits, what follows the prefix, the value
/// beside it, and how many of them the list carries.
const RESERVED_ROWS: &[Reserved] = &[
    Reserved {
        case: "one reserved key, alone",
        tags: &[("aws:purpose", "x")],
        rejected: "aws:purpose",
    },
    Reserved {
        case: "a reserved key first, an ordinary one after it",
        tags: &[("aws:owner", "team"), ("owner", "team")],
        rejected: "aws:owner",
    },
    Reserved {
        case: "a reserved key last",
        tags: &[("project", "atlas"), ("aws:project", "atlas")],
        rejected: "aws:project",
    },
    Reserved {
        case: "a reserved key between two ordinary ones",
        tags: &[("a", "1"), ("aws:cloudformation:stack-name", "s"), ("b", "2")],
        rejected: "aws:cloudformation:stack-name",
    },
    Reserved {
        case: "several reserved keys: the first is the one named",
        tags: &[("aws:one", "1"), ("aws:two", "2")],
        rejected: "aws:one",
    },
    Reserved {
        case: "the bare prefix with nothing after it",
        tags: &[("aws:", "")],
        rejected: "aws:",
    },
    Reserved {
        case: "a reserved key whose value is empty",
        tags: &[("aws:ebs:managed", "")],
        rejected: "aws:ebs:managed",
    },
];

/// A tag list as the wire carries it.
fn tag_list(tags: &[(&str, &str)]) -> serde_json::Value {
    json!(tags
        .iter()
        .map(|(key, value)| json!({ "Key": key, "Value": value }))
        .collect::<Vec<_>>())
}

/// RULE, the refusing half: a request carrying a key in the reserved namespace is refused
/// with the modelled `ValidationException`, the `INVALID_TAG` reason and the sentence naming
/// the key — and mints no snapshot, whatever else the request carried.
#[tokio::test]
async fn a_tag_key_in_the_reserved_namespace_is_refused_and_persists_nothing() {
    for row in RESERVED_ROWS {
        let case = row.case;
        let (router, engine) = router_with_engine();
        let reply = start_snapshot(
            &router,
            &json!({ "VolumeSize": 1, "Timeout": 60, "Tags": tag_list(row.tags) }),
        )
        .await;
        assert_validation(case, &reply, "INVALID_TAG", &reserved_key_refusal(row.rejected));

        let held = stored_snapshots(&engine, case);
        assert_eq!(
            held, 0,
            "case {case:?}: a refused request must mint no snapshot, got {held}"
        );
    }
}

/// The same rows, each with every reserved key rewritten to the key WITHOUT the reserved
/// prefix: the control that shows the refusals above are about the namespace and not about
/// the rest of the request, since the very same shape of request is accepted once the key
/// leaves it — and the accepted tag set reaches the snapshot whole.
#[tokio::test]
async fn the_same_tag_sets_outside_the_reserved_namespace_are_accepted_and_persisted() {
    for row in RESERVED_ROWS {
        let case = row.case;
        let (router, engine) = router_with_engine();
        let rewritten: Vec<(String, String)> = row
            .tags
            .iter()
            .map(|(key, value)| {
                (
                    key.strip_prefix(RESERVED_PREFIX)
                        // The bare prefix leaves an empty key, which `TagKey`'s own
                        // `@length` 0..127 admits but its `@pattern` `^[\S\s]+$` does not, so
                        // that row's control carries a key of one character instead.
                        .filter(|rest| !rest.is_empty())
                        .unwrap_or("reserved-no-more")
                        .to_string(),
                    (*value).to_string(),
                )
            })
            .collect();
        let borrowed: Vec<(&str, &str)> = rewritten
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();

        let reply = start_snapshot(
            &router,
            &json!({ "VolumeSize": 1, "Timeout": 60, "Tags": tag_list(&borrowed) }),
        )
        .await;
        assert_eq!(
            reply.status,
            201,
            "case {case:?}: the same request with no reserved key must be accepted 201, got {} \
             with body {}",
            reply.status,
            String::from_utf8_lossy(&reply.body)
        );
        let snapshot_id = member(&reply, "SnapshotId");
        let kept = stored_tags(&engine, case, &snapshot_id);
        assert_eq!(
            kept, rewritten,
            "case {case:?}: the store must keep the tags the request sent, got {kept:?}"
        );
    }
}

/// RULE, the boundary of the namespace: a key that only LOOKS reserved is an ordinary key —
/// the refusal is for the prefix at the HEAD of the key, spelled exactly as AWS reserves it.
#[tokio::test]
async fn a_key_that_only_looks_reserved_is_an_ordinary_key() {
    // Rows differ along HOW the key is not in the reserved namespace: the letters in another
    // case, the prefix without its colon, the colon without the letters, the prefix somewhere
    // other than the head, and a key that merely starts with the same letters.
    let rows: &[(&str, &str)] = &[
        ("the reserved letters upper-cased", "AWS:purpose"),
        ("the reserved letters mixed-cased", "Aws:purpose"),
        ("the letters without the colon", "awspurpose"),
        ("the colon without the letters", ":purpose"),
        ("the prefix inside the key, not at its head", "my-aws:purpose"),
        ("a key that merely starts with the letters", "awsome"),
        ("a key that is the letters alone", "aws"),
    ];

    for (case, key) in rows {
        let (router, engine) = router_with_engine();
        let reply = start_snapshot(
            &router,
            &json!({ "VolumeSize": 1, "Tags": tag_list(&[(key, "v")]) }),
        )
        .await;
        assert_eq!(
            reply.status,
            201,
            "case {case:?}: the key {key:?} is outside the reserved namespace and must be \
             accepted 201, got {} with body {}",
            reply.status,
            String::from_utf8_lossy(&reply.body)
        );
        let snapshot_id = member(&reply, "SnapshotId");
        let kept = stored_tags(&engine, case, &snapshot_id);
        assert_eq!(
            kept,
            vec![((*key).to_string(), "v".to_string())],
            "case {case:?}: the store must keep the key as the request spelled it, got {kept:?}"
        );
    }
}

/// RULE: the two refusals a tag set earns carry DIFFERENT sentences — a reserved key names the
/// key, a list past the ceiling states only that too many tags were sent — so a client that
/// matches on the message can tell which of the two it hit, and neither sentence states the
/// other's fact.
#[tokio::test]
async fn each_tag_refusal_carries_its_own_sentence() {
    let (router, engine) = router_with_engine();

    // One tag past the ceiling, none of them reserved: the count refusal, in fixed text that
    // echoes neither the count nor the ceiling.
    let over: Vec<(String, String)> = (0..=MAX_TAGS_PER_SNAPSHOT)
        .map(|n| (format!("key-{n:05}"), format!("value-{n:05}")))
        .collect();
    let borrowed: Vec<(&str, &str)> = over
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    let reply = start_snapshot(
        &router,
        &json!({ "VolumeSize": 1, "Tags": tag_list(&borrowed) }),
    )
    .await;
    let case = "one tag past the ceiling";
    assert_validation(case, &reply, "INVALID_TAG", TOO_MANY_TAGS_REFUSAL);
    assert!(
        !TOO_MANY_TAGS_REFUSAL.contains(&MAX_TAGS_PER_SNAPSHOT.to_string()),
        "case {case:?}: the ceiling refusal must echo nothing, not even the ceiling, got \
         {TOO_MANY_TAGS_REFUSAL:?}"
    );

    // And a list INSIDE the ceiling whose last key is reserved: the key refusal, naming that
    // key — so the two conditions are answered by their own sentences rather than by one.
    let mut inside: Vec<(&str, &str)> = borrowed[..MAX_TAGS_PER_SNAPSHOT - 1].to_vec();
    inside.push(("aws:last", "v"));
    let reply = start_snapshot(
        &router,
        &json!({ "VolumeSize": 1, "Tags": tag_list(&inside) }),
    )
    .await;
    let case = "a reserved key inside the ceiling";
    assert_validation(case, &reply, "INVALID_TAG", &reserved_key_refusal("aws:last"));

    let held = stored_snapshots(&engine, case);
    assert_eq!(
        held, 0,
        "case {case:?}: neither refused request may mint a snapshot, got {held}"
    );
}
