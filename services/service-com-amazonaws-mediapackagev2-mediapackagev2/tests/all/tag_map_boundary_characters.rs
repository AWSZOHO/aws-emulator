// SPDX-License-Identifier: CC0-1.0

//! What a tag map CONTRIBUTES to a request's identity and to a resource's content, driven
//! over HTTP through the same router the emulator boots.
//!
//! RULE: a tag map's contribution to a create's idempotency fingerprint and to a
//! resource's stored content is a function of the MAP — of which keys it holds and which
//! value each key holds — and nothing else, so two DIFFERENT tag maps are never the same
//! request and never the same content, whatever characters their keys and values carry.
//! `TagKey` and `TagValue` carry no `@pattern` and no `@length` in this model
//! (`smithy_query(query="shape", shape="TagKey,TagValue")`) and the service's own tag
//! rules bound only how long a key and a value may be and reserve the `aws:` key prefix,
//! so every character — the `=` AWS permits in a key and a value, and the C0 controls
//! nothing excludes — is a character a request may legitimately carry.
//!
//! Two consequences, one per test below:
//!
//! * a repeat under a spent `ClientToken` that differs ONLY in its tags is a CHANGED
//!   request, so it is refused `ConflictException` (409) /
//!   `IDEMPOTENT_PARAMETER_MISMATCH` and stores nothing, while a byte-identical retry
//!   still replays;
//! * a tag write that really changed a resource's map commits a new version of it, so the
//!   entity tag rotates and `ModifiedAt` does not move backwards.
//!
//! The rows are PAIRS of tag maps chosen so that no rendering which joins the pairs into
//! one string can tell them apart: each pair differs in where a key ends and a value
//! begins, or in how many entries the map holds, using only characters a request may
//! carry. They span the two delimiter characters (`=` and U+001F) on both the key and the
//! value side, one through three entries, an empty value, and non-ASCII keys — so a pair
//! passes only because the service reads the map itself, not because the table agrees with
//! one rendering of it. The sibling `create_idempotency_optional_members` and
//! `control_plane_validation` suites own the non-tag members of the same fingerprint, and
//! `no_op_write_commits_nothing` the converse rule (a write that changed nothing commits
//! nothing).

use std::collections::BTreeMap;

use serde_json::{json, Value};

// The crate's shared test harness: the client and the error-envelope reader with the
// smallest acceptable `CreateOriginEndpoint` body (`channel_lifecycle`), and the tagging
// calls and tag-map helpers (`resource_tags`), so this suite adds no second client.
use crate::channel_lifecycle::{error_type, minimal_endpoint, Emulator};
use crate::resource_tags::{map_of, tag_map};

/// The parent chain every row hangs its resource off, and the name of the resource under
/// test — all matching the model's `ResourceName` pattern `^[a-zA-Z0-9_-]+$`.
const GROUP: &str = "tagsep-group";
const CHANNEL: &str = "tagsep-channel";
const RESOURCE: &str = "tagsep-resource";

/// The one token both attempts of a row carry: the identity of the attempt, which is what
/// makes the second request a repeat rather than a second create.
const TOKEN: &str = "tagsep-client-token";

/// The member every create RESPONSE reports its tag map in: `Tags` carries no
/// `@jsonName` on any of the three `Create*Response` shapes, unlike
/// `GetChannelGroupResponse$Tags` (see [`Level::get_tags_member`]).
const CREATED_TAGS_MEMBER: &str = "Tags";

/// The unit separator, a character `TagKey` and `TagValue` admit like any other.
const US: &str = "\u{1f}";

/// One pair of tag maps: two different maps that any rendering flattening the pairs into
/// one string would collapse onto each other.
struct Pair {
    label: &'static str,
    first: &'static [(&'static str, &'static str)],
    second: &'static [(&'static str, &'static str)],
    /// Whether `TagResource` with `second` over a resource carrying `first` leaves exactly
    /// `second` behind: true when every key of `first` is a key of `second`, since
    /// `TagResource` merges and removes nothing. The entity-tag test below runs these
    /// rows, where one call takes the map from `first` to `second`.
    merge_reaches_second: bool,
}

/// The rows. Each `first`/`second` pair holds the same characters in a different
/// arrangement of keys and values.
fn pairs() -> Vec<Pair> {
    vec![
        Pair {
            label: "an equals sign on the value side against one inside the key",
            first: &[("a", "b=c")],
            second: &[("a=b", "c")],
            merge_reaches_second: false,
        },
        Pair {
            label: "a unit separator inside a value against a second entry",
            first: &[("k", "1\u{1f}z=9")],
            second: &[("k", "1"), ("z", "9")],
            merge_reaches_second: true,
        },
        Pair {
            label: "an empty value under a key ending in an equals sign",
            first: &[("t=", "")],
            second: &[("t", "=")],
            merge_reaches_second: false,
        },
        Pair {
            label: "non-ASCII keys, one entry against two",
            first: &[("é", "1\u{1f}ü=2")],
            second: &[("é", "1"), ("ü", "2")],
            merge_reaches_second: true,
        },
        Pair {
            label: "three entries against one value holding all three",
            first: &[("a", "1\u{1f}b=2\u{1f}c=3")],
            second: &[("a", "1"), ("b", "2"), ("c", "3")],
            merge_reaches_second: true,
        },
        Pair {
            label: "an equals sign ending a key against one opening a value",
            first: &[("p=q", "r=s")],
            second: &[("p", "q=r=s")],
            merge_reaches_second: false,
        },
        Pair {
            label: "a unit separator inside a KEY against a second entry",
            first: &[("x=\u{1f}y=z", "w")],
            second: &[("x", ""), ("y=z", "w")],
            merge_reaches_second: false,
        },
    ]
}

/// The taggable levels a create exists at. Each takes its tag map on its own create and
/// carries a tag map of its own, so each is a row of both tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Level {
    Group,
    Channel,
    Endpoint,
}

impl Level {
    const ALL: [Level; 3] = [Level::Group, Level::Channel, Level::Endpoint];

    /// The collection the create posts to.
    fn collection(self) -> String {
        match self {
            Self::Group => "/channelGroup".to_string(),
            Self::Channel => format!("/channelGroup/{GROUP}/channel"),
            Self::Endpoint => format!("/channelGroup/{GROUP}/channel/{CHANNEL}/originEndpoint"),
        }
    }

    /// The member the created resource is named by.
    fn name_member(self) -> &'static str {
        match self {
            Self::Group => "ChannelGroupName",
            Self::Channel => "ChannelName",
            Self::Endpoint => "OriginEndpointName",
        }
    }

    /// The member a level's create takes its tag map in, and the member its `Get*` reports
    /// it in: the model puts `@jsonName("tags")` on some of them and not others — source
    /// `smithy_query(query="operation", operation="CreateChannelGroup,CreateChannel,CreateOriginEndpoint,GetChannelGroup,GetChannel,GetOriginEndpoint")`.
    fn create_tags_member(self) -> &'static str {
        match self {
            Self::Group | Self::Channel => "tags",
            Self::Endpoint => "Tags",
        }
    }

    fn get_tags_member(self) -> &'static str {
        match self {
            Self::Group => "tags",
            Self::Channel | Self::Endpoint => "Tags",
        }
    }

    /// The smallest acceptable body at this level, before a row adds its name and tags.
    fn base(self) -> Value {
        match self {
            Self::Group | Self::Channel => json!({}),
            Self::Endpoint => minimal_endpoint("TS"),
        }
    }

    /// Read the resource under test back through its own `Get*`.
    async fn read(self, emulator: &Emulator, case: &str) -> Value {
        let (status, body) = match self {
            Self::Group => emulator.get_group(RESOURCE).await,
            Self::Channel => emulator.get_channel(GROUP, RESOURCE).await,
            Self::Endpoint => emulator.get_endpoint(GROUP, CHANNEL, RESOURCE).await,
        };
        assert_eq!(
            status, 200,
            "case {case}: the {self:?} read expected 200, got {status} {body}"
        );
        body
    }
}

/// A fresh emulator holding only the parents the level needs, so the resource under test
/// is the only one a create at that level could match a token against.
async fn emulator_for(level: Level, case: &str) -> Emulator {
    let emulator = Emulator::new();
    if matches!(level, Level::Channel | Level::Endpoint) {
        let (status, body) = emulator.create_group(GROUP, json!({})).await;
        assert_eq!(
            status, 200,
            "case {case}: the parent group expected 200, got {status} {body}"
        );
    }
    if matches!(level, Level::Endpoint) {
        let (status, body) = emulator.create_channel(GROUP, CHANNEL, json!({})).await;
        assert_eq!(
            status, 200,
            "case {case}: the parent channel expected 200, got {status} {body}"
        );
    }
    emulator
}

/// The row's create body, carrying `tags`. Deterministic in its arguments, so two calls
/// with the same map are two byte-identical requests.
fn request(level: Level, tags: &BTreeMap<String, String>) -> Value {
    let mut body = level.base();
    body[level.name_member()] = json!(RESOURCE);
    body[level.create_tags_member()] = json!(tags);
    body
}

/// The row's create, under the one token the idempotency rule is about.
async fn create_under_token(
    emulator: &Emulator,
    level: Level,
    tags: &BTreeMap<String, String>,
) -> (u16, Value) {
    emulator
        .call_with_headers(
            "POST",
            &level.collection(),
            Some(request(level, tags)),
            &[("x-amzn-client-token", TOKEN)],
        )
        .await
}

/// The `Arn` a create reported.
fn arn_of(created: &Value, case: &str) -> String {
    created["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: a create must report an Arn, got {created}"))
        .to_string()
}

/// A body's `ModifiedAt` as epoch seconds.
fn modified_at(body: &Value, case: &str) -> f64 {
    body["ModifiedAt"]
        .as_f64()
        .unwrap_or_else(|| panic!("case {case}: expected a ModifiedAt timestamp, got {body}"))
}

/// A label for the row, so every assertion names the case it failed on with the separator
/// spelled rather than printed.
fn case_label(pair: &Pair, level: Level) -> String {
    format!("{:?}/{} ", level, pair.label)
}

/// A tag map as a printable string, with the unit separator spelled out.
fn shown(tags: &BTreeMap<String, String>) -> String {
    format!("{tags:?}").replace(US, "<US>")
}

/// A repeat under a spent client token that differs ONLY in its tags is the modelled
/// parameter mismatch, at every level that takes tags on create.
#[tokio::test]
async fn a_repeat_whose_tags_differ_is_the_modelled_mismatch() {
    for pair in pairs() {
        for level in Level::ALL {
            let case = case_label(&pair, level);
            let first = map_of(pair.first);
            let second = map_of(pair.second);
            assert_ne!(
                first,
                second,
                "case {case}: the row must carry two DIFFERENT tag maps, both {}",
                shown(&first)
            );

            let emulator = emulator_for(level, &case).await;
            let (status, created) = create_under_token(&emulator, level, &first).await;
            assert_eq!(
                status, 200,
                "case {case}: the first create expected 200, got {status} {created}"
            );
            assert_eq!(
                tag_map(&created, CREATED_TAGS_MEMBER),
                first,
                "case {case}: the create must store {}, got {created}",
                shown(&first)
            );

            // The rule must not break a true retry: the SAME request under the same token
            // is still the same attempt, and is replayed verbatim.
            let (status, replay) = create_under_token(&emulator, level, &first).await;
            assert_eq!(
                status, 200,
                "case {case}: an identical retry expected a 200 replay, got {status} {replay}"
            );
            assert_eq!(
                replay, created,
                "case {case}: an identical retry must replay the first response verbatim"
            );

            // The repeat differs from the first attempt in its tags and in nothing else.
            let (status, refused) = create_under_token(&emulator, level, &second).await;
            assert_eq!(
                status,
                409,
                "case {case}: a repeat carrying {} expected 409, got {status} {refused}",
                shown(&second)
            );
            assert_eq!(
                error_type(&refused),
                "ConflictException",
                "case {case}: expected ConflictException, got {refused}"
            );
            assert_eq!(
                refused["ConflictExceptionType"],
                json!("IDEMPOTENT_PARAMETER_MISMATCH"),
                "case {case}: expected IDEMPOTENT_PARAMETER_MISMATCH, got {refused}"
            );

            // A refused repeat stored nothing: the resource still carries the FIRST
            // attempt's tags, under the entity tag that attempt was answered with.
            let stored = level.read(&emulator, &case).await;
            assert_eq!(
                tag_map(&stored, level.get_tags_member()),
                first,
                "case {case}: a refused repeat must leave the tags alone, expected {}, got \
                 {stored}",
                shown(&first)
            );
            assert_eq!(
                stored["ETag"], created["ETag"],
                "case {case}: a refused repeat must not rotate the entity tag, got {} where {} \
                 was answered",
                stored["ETag"], created["ETag"]
            );

            // The repeat is a perfectly good create on its own — sent first, into a store
            // holding no such resource, it is accepted under that same token. That is what
            // makes the refusal above about the token it reused rather than about its tags.
            let fresh = emulator_for(level, &case).await;
            let (status, accepted) = create_under_token(&fresh, level, &second).await;
            assert_eq!(
                status,
                200,
                "case {case}: {} as a first create expected 200, got {status} {accepted}",
                shown(&second)
            );
            assert_eq!(
                tag_map(&accepted, CREATED_TAGS_MEMBER),
                second,
                "case {case}: the create must store {}, got {accepted}",
                shown(&second)
            );
        }
    }
}

/// A tag write that really CHANGED the map commits a new version of the resource: the
/// entity tag rotates, `ModifiedAt` does not move backwards, and both the tag listing and
/// the resource's own read report the new map.
#[tokio::test]
async fn a_tag_write_that_changed_the_map_rotates_the_entity_tag() {
    for pair in pairs() {
        if !pair.merge_reaches_second {
            // `TagResource` merges and removes nothing, so a row whose second map drops a
            // key of the first cannot be reached by one call; its maps are covered by the
            // idempotency table above.
            continue;
        }
        for level in Level::ALL {
            let case = case_label(&pair, level);
            let first = map_of(pair.first);
            let second = map_of(pair.second);

            let emulator = emulator_for(level, &case).await;
            let (status, created) = create_under_token(&emulator, level, &first).await;
            assert_eq!(
                status, 200,
                "case {case}: the create expected 200, got {status} {created}"
            );
            let arn = arn_of(&created, &case);
            let before = level.read(&emulator, &case).await;

            let (status, answered) = emulator.tag(&arn, &second).await;
            assert_eq!(
                status, 204,
                "case {case}: the tag write expected 204, got {status} {answered}"
            );

            let (status, listed) = emulator.list_tags(&arn).await;
            assert_eq!(
                status, 200,
                "case {case}: ListTagsForResource expected 200, got {status} {listed}"
            );
            assert_eq!(
                tag_map(&listed, "tags"),
                second,
                "case {case}: expected the written map {}, got {listed}",
                shown(&second)
            );

            let after = level.read(&emulator, &case).await;
            assert_eq!(
                tag_map(&after, level.get_tags_member()),
                second,
                "case {case}: the resource must report the written map {}, got {after}",
                shown(&second)
            );
            assert_ne!(
                after["ETag"], before["ETag"],
                "case {case}: a tag write that changed the map must rotate the entity tag, got \
                 {} twice",
                after["ETag"]
            );
            assert!(
                modified_at(&after, &case) >= modified_at(&before, &case),
                "case {case}: ModifiedAt {} must not precede the one before the commit, {}",
                modified_at(&after, &case),
                modified_at(&before, &case)
            );
        }
    }
}
