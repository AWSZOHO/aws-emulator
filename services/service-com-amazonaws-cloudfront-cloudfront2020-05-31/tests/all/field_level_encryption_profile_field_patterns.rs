// SPDX-License-Identifier: CC0-1.0

//! The FIELD PATTERNS one encryption entity of a field-level encryption profile may carry,
//! end to end over HTTP.
//!
//! The rule the model states on `EncryptionEntity$FieldPatterns`: "You can provide the full
//! field name, or any beginning characters followed by a wildcard (*). You can't overlap
//! field patterns. For example, you can't have both ABC* and AB*. Note that field patterns
//! are case-sensitive." So a pattern ending in the wildcard COVERS every field name beginning
//! with the characters in front of it, and an entity may not carry both that pattern and
//! another pattern it covers: such a configuration says nothing about which key encrypts a
//! field both patterns match, so the service refuses it with the `InvalidArgument` (HTTP 400)
//! the operation models and stores no profile.
//!
//! The scope is the ENTITY, which is the scope the sentence states: two entities of one
//! profile encrypt with different keys, so they are free to name the same field.
//!
//! The rows differ along what the rule generalises over: whether a pattern is a wildcard
//! pattern or a full field name, the ORDER the covering and the covered pattern stand in, how
//! many patterns the entity carries, the CASE of otherwise-overlapping patterns, and whether
//! the patterns sit together in one entity or one per entity. Checked on both payloads that
//! state a profile configuration — the create and the update.
//!
//! Beside the overlap rule, the COUNTS a profile's lists are held to: CloudFront's published
//! field-level encryption quotas for the encryption entities of one profile and the field
//! patterns of one entity, each row at the count and one past it, refused with the modelled
//! error for that list and its sentence.
//!
//! The harness is the profile lifecycle suite's, reused rather than copied.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::{
    MAX_FIELD_LEVEL_ENCRYPTION_ENCRYPTION_ENTITIES, MAX_FIELD_LEVEL_ENCRYPTION_FIELD_PATTERNS,
    OVERLAPPING_FIELD_PATTERNS_MESSAGE, TOO_MANY_ENCRYPTION_ENTITIES_MESSAGE,
    TOO_MANY_FIELD_PATTERNS_MESSAGE,
};

use crate::distribution_lifecycle::{call, emulator, Answer, API_VERSION};
use crate::field_level_encryption_profile_lifecycle::{
    create_profile, get_profile_config, upload_key, Entity, Profile,
};

/// `PUT /2020-05-31/field-level-encryption-profile/{Id}/config` with the profile
/// configuration `body` under the version token `if_match`.
async fn update_profile(
    router: &MultiServiceRouter,
    id: &str,
    body: &str,
    if_match: &str,
) -> Answer {
    call(
        router,
        "PUT",
        &format!("/{API_VERSION}/field-level-encryption-profile/{id}/config"),
        Some(body),
        Some(if_match),
    )
    .await
}

/// The ids `ListFieldLevelEncryptionProfiles` reports, which is what says whether a refused
/// create stored anything.
async fn listed_profile_ids(router: &MultiServiceRouter) -> Vec<String> {
    let listed = call(
        router,
        "GET",
        &format!("/{API_VERSION}/field-level-encryption-profile"),
        None,
        None,
    )
    .await;
    assert_eq!(
        listed.status, 200,
        "expected HTTP 200 from ListFieldLevelEncryptionProfiles, got {} with {}",
        listed.status, listed.raw
    );
    listed
        .root()
        .children_named("Items")
        .first()
        .map(|items| {
            items
                .children_named("FieldLevelEncryptionProfileSummary")
                .iter()
                .filter_map(|summary| summary.text_at("Id").map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The pattern sets one entity is run over: `(case, the patterns, whether the service stores
/// the profile)`.
///
/// `ABC*` with `AB*` is the example the model itself gives; the rest span the same rule at the
/// other shapes a pattern set takes.
fn pattern_rows() -> Vec<(&'static str, Vec<&'static str>, bool)> {
    vec![
        ("the covering pattern last", vec!["ABC*", "AB*"], false),
        ("the covering pattern first", vec!["AB*", "ABC*"], false),
        (
            "a full field name under a wildcard pattern",
            vec!["AB*", "ABCDE"],
            false,
        ),
        (
            "a wildcard pattern repeated",
            vec!["AB*", "AB*"],
            false,
        ),
        (
            "a covering pattern among disjoint ones",
            vec!["CD*", "ABC*", "EF*", "AB*"],
            false,
        ),
        (
            "a wildcard pattern that covers everything",
            vec!["*", "ABC"],
            false,
        ),
        ("disjoint wildcard patterns", vec!["AB*", "CD*"], true),
        (
            "full field names that share a prefix",
            vec!["ABC", "ABCDE", "AB"],
            true,
        ),
        (
            "patterns that overlap only in another case",
            vec!["AB*", "ab*", "Ab*"],
            true,
        ),
        ("a single wildcard pattern", vec!["AB*"], true),
        (
            "one pattern per field, none of them a wildcard",
            vec!["creditCardNumber", "creditCardExpiry"],
            true,
        ),
    ]
}

/// A create whose entity carries overlapping patterns is refused, and the same patterns one
/// per profile are stored: the rule is about the patterns of ONE entity.
#[tokio::test]
async fn an_entity_may_not_carry_overlapping_field_patterns() {
    let router = emulator();
    let first_key = upload_key(&router, 0).await;
    let second_key = upload_key(&router, 1).await;

    for (index, (case, patterns, stored)) in pattern_rows().into_iter().enumerate() {
        let before = listed_profile_ids(&router).await;
        let profile = Profile::new(
            case,
            &format!("overlap-{index}"),
            Some("the field pattern overlap suite"),
            vec![Entity::new(&first_key, "provider-one", &patterns)],
        );
        let answer = create_profile(&router, &profile.xml()).await;
        if stored {
            assert_eq!(
                answer.status, 201,
                "case {case}: expected HTTP 201 for patterns {patterns:?}, got {} with {}",
                answer.status, answer.raw
            );
            let id = answer
                .root()
                .find_text("Id")
                .unwrap_or_else(|| panic!("case {case}: the created profile reports an id"))
                .to_string();
            let read = get_profile_config(&router, &id).await;
            // `GetFieldLevelEncryptionProfileConfig` answers with the configuration itself as
            // the document's root.
            profile.assert_matches(read.root(), "after the create", &read.raw);
            continue;
        }

        assert_eq!(
            (answer.status, answer.error_code()),
            (400, "InvalidArgument"),
            "case {case}: expected a 400 InvalidArgument for patterns {patterns:?}, got {} / \
             {:?} with {}",
            answer.status,
            answer.error_code(),
            answer.raw
        );
        assert_eq!(
            answer.root().find_text("Message"),
            Some(OVERLAPPING_FIELD_PATTERNS_MESSAGE),
            "case {case}: expected the sentence {OVERLAPPING_FIELD_PATTERNS_MESSAGE:?}, got {:?}",
            answer.root().find_text("Message")
        );
        assert_eq!(
            listed_profile_ids(&router).await,
            before,
            "case {case}: the refused create stored a profile"
        );

        // The SAME patterns, one per entity, describe which key encrypts each field — so each
        // of them is stored, which is what makes the entity's own pattern set the scope of
        // the rule. A profile carries one encryption entity, so the entities are split over
        // one profile each.
        for (position, pattern) in patterns.iter().enumerate() {
            let key = if position % 2 == 0 {
                &first_key
            } else {
                &second_key
            };
            let split = Profile::new(
                case,
                &format!("overlap-split-{index}-{position}"),
                Some("the field pattern overlap suite"),
                vec![Entity::new(key, &format!("provider-{position}"), &[pattern])],
            );
            let accepted = create_profile(&router, &split.xml()).await;
            assert_eq!(
                accepted.status, 201,
                "case {case}: expected HTTP 201 with the pattern {pattern:?} alone in its \
                 entity, got {} with {}",
                accepted.status, accepted.raw
            );
        }
    }
}

/// One profile configuration: `entities` encryption entities, each carrying `patterns`
/// disjoint field patterns, so nothing here is refused for overlapping instead.
fn sized_profile(case: &str, reference: &str, key: &str, entities: usize, patterns: usize) -> Profile {
    let named: Vec<Vec<String>> = (0..entities)
        .map(|entity| {
            (0..patterns)
                .map(|pattern| format!("field-{entity}-{pattern}"))
                .collect()
        })
        .collect();
    Profile::new(
        case,
        reference,
        Some("the field pattern count suite"),
        named
            .iter()
            .enumerate()
            .map(|(entity, fields)| {
                Entity::new(
                    key,
                    &format!("provider-{entity}"),
                    &fields.iter().map(String::as_str).collect::<Vec<_>>(),
                )
            })
            .collect(),
    )
}

/// The counts a profile's lists are held to, on the CREATE: a list past the count CloudFront
/// publishes for it is refused with the modelled error for that list and its sentence, and the
/// count itself is admissible. The counts are checked BEFORE the patterns are compared with
/// one another, so what admitting a profile costs is bounded, and the refusal writes nothing.
#[tokio::test]
async fn the_lists_of_a_profile_are_held_to_their_counts() {
    let router = emulator();
    let key = upload_key(&router, 3).await;

    for (index, row) in count_rows().into_iter().enumerate() {
        let CountRow {
            case,
            entities,
            patterns,
            refusal,
        } = row;
        let before = listed_profile_ids(&router).await;
        let profile = sized_profile(case, &format!("counts-{index}"), &key, entities, patterns);
        let answer = create_profile(&router, &profile.xml()).await;
        match refusal {
            Some((code, message)) => {
                assert_eq!(
                    (answer.status, answer.error_code()),
                    (400, code),
                    "case {case}: expected a 400 {code}, got {} / {:?} with {}",
                    answer.status,
                    answer.error_code(),
                    answer.raw
                );
                assert_eq!(
                    answer.root().find_text("Message"),
                    Some(message),
                    "case {case}: expected the sentence {message:?}, got {:?}",
                    answer.root().find_text("Message")
                );
                assert_eq!(
                    listed_profile_ids(&router).await,
                    before,
                    "case {case}: the refused create stored a profile"
                );
            }
            None => assert_eq!(
                answer.status, 201,
                "case {case}: expected HTTP 201, got {} with {}",
                answer.status, answer.raw
            ),
        }
    }
}

/// The same counts on the UPDATE, because a configuration is held to them on every payload
/// that states one: a configuration past a count is refused with the same error and sentence
/// and the stored profile is left exactly as it was — the configuration it last accepted, at
/// the version token the caller still holds.
#[tokio::test]
async fn an_update_past_a_count_is_refused_and_leaves_the_profile_alone() {
    let router = emulator();
    let key = upload_key(&router, 4).await;

    let stored = sized_profile("the stored profile", "counts-update", &key, 1, 2);
    let created = create_profile(&router, &stored.xml()).await;
    assert_eq!(
        created.status, 201,
        "expected HTTP 201 from CreateFieldLevelEncryptionProfile, got {} with {}",
        created.status, created.raw
    );
    let id = created
        .root()
        .find_text("Id")
        .expect("the created profile reports an id")
        .to_string();
    let mut current = created.header("etag").to_string();

    for row in count_rows() {
        let CountRow {
            case,
            entities,
            patterns,
            refusal,
        } = row;
        // The stored profile keeps its own name and caller reference, so only the counts
        // differ from the configuration it already holds.
        let body = Profile {
            case: case.to_string(),
            ..sized_profile(case, "counts-update", &key, entities, patterns)
        };
        let answer = update_profile(&router, &id, &body.xml(), &current).await;
        match refusal {
            Some((code, message)) => {
                assert_eq!(
                    (answer.status, answer.error_code()),
                    (400, code),
                    "case {case}: expected a 400 {code} from the update, got {} / {:?} with {}",
                    answer.status,
                    answer.error_code(),
                    answer.raw
                );
                assert_eq!(
                    answer.root().find_text("Message"),
                    Some(message),
                    "case {case}: expected the sentence {message:?}, got {:?}",
                    answer.root().find_text("Message")
                );
                let read = get_profile_config(&router, &id).await;
                assert_eq!(
                    read.header("etag"),
                    current,
                    "case {case}: the refused update minted a new version: {}",
                    read.raw
                );
                stored.assert_matches(read.root(), "after the refused update", &read.raw);
            }
            None => {
                assert_eq!(
                    answer.status, 200,
                    "case {case}: expected HTTP 200 from the update, got {} with {}",
                    answer.status, answer.raw
                );
                // The accepted update moved the version on, so the configuration this suite
                // compares against is put back for the rows that follow.
                let restored =
                    update_profile(&router, &id, &stored.xml(), answer.header("etag")).await;
                assert_eq!(
                    restored.status, 200,
                    "case {case}: expected the restoring update to land, got {} with {}",
                    restored.status, restored.raw
                );
                current = restored.header("etag").to_string();
            }
        }
    }
}

/// One count case: the shape of the configuration submitted, and what the service answers.
struct CountRow {
    /// What this row is a case of, named in every assertion it drives.
    case: &'static str,
    /// How many encryption entities the configuration carries.
    entities: usize,
    /// How many field patterns each of those entities carries.
    patterns: usize,
    /// The modelled error code and the sentence it carries, or `None` for a configuration the
    /// service stores.
    refusal: Option<(&'static str, &'static str)>,
}

/// The rows both count cases run over: each list at the count CloudFront publishes for it, one
/// past it and well past it, with the modelled error and the sentence the service answers
/// with.
fn count_rows() -> Vec<CountRow> {
    let too_many_entities = Some((
        "TooManyFieldLevelEncryptionEncryptionEntities",
        TOO_MANY_ENCRYPTION_ENTITIES_MESSAGE,
    ));
    let too_many_patterns = Some((
        "TooManyFieldLevelEncryptionFieldPatterns",
        TOO_MANY_FIELD_PATTERNS_MESSAGE,
    ));
    vec![
        CountRow {
            case: "one entity of one pattern",
            entities: 1,
            patterns: 1,
            refusal: None,
        },
        CountRow {
            case: "entities at the count",
            entities: MAX_FIELD_LEVEL_ENCRYPTION_ENCRYPTION_ENTITIES,
            patterns: 1,
            refusal: None,
        },
        CountRow {
            case: "one entity past the count",
            entities: MAX_FIELD_LEVEL_ENCRYPTION_ENCRYPTION_ENTITIES + 1,
            patterns: 1,
            refusal: too_many_entities,
        },
        CountRow {
            case: "well past the entity count",
            entities: MAX_FIELD_LEVEL_ENCRYPTION_ENCRYPTION_ENTITIES + 4,
            patterns: 1,
            refusal: too_many_entities,
        },
        CountRow {
            case: "patterns at the count",
            entities: 1,
            patterns: MAX_FIELD_LEVEL_ENCRYPTION_FIELD_PATTERNS,
            refusal: None,
        },
        CountRow {
            case: "one pattern past the count",
            entities: 1,
            patterns: MAX_FIELD_LEVEL_ENCRYPTION_FIELD_PATTERNS + 1,
            refusal: too_many_patterns,
        },
        CountRow {
            case: "well past the pattern count",
            entities: 1,
            patterns: MAX_FIELD_LEVEL_ENCRYPTION_FIELD_PATTERNS * 3,
            refusal: too_many_patterns,
        },
    ]
}

/// An UPDATE is held to the same rule, and the profile it would have moved is left exactly as
/// it was.
#[tokio::test]
async fn an_update_onto_overlapping_field_patterns_is_refused() {
    let router = emulator();
    let key = upload_key(&router, 2).await;

    let stored = Profile::new(
        "the stored profile",
        "overlap-update",
        Some("the field pattern overlap suite"),
        vec![Entity::new(&key, "provider-one", &["AB*", "CD*"])],
    );
    let created = create_profile(&router, &stored.xml()).await;
    assert_eq!(
        created.status, 201,
        "expected HTTP 201 from CreateFieldLevelEncryptionProfile, got {} with {}",
        created.status, created.raw
    );
    let id = created
        .root()
        .find_text("Id")
        .expect("the created profile reports an id")
        .to_string();
    let etag = created.header("etag").to_string();

    let moved = Profile {
        entities: vec![Entity::new(&key, "provider-one", &["AB*", "ABC*"])],
        entities_quantity: 1,
        ..stored.clone()
    };
    let refused = update_profile(&router, &id, &moved.xml(), &etag).await;
    assert_eq!(
        (refused.status, refused.error_code()),
        (400, "InvalidArgument"),
        "expected a 400 InvalidArgument from the update, got {} / {:?} with {}",
        refused.status,
        refused.error_code(),
        refused.raw
    );
    assert_eq!(
        refused.root().find_text("Message"),
        Some(OVERLAPPING_FIELD_PATTERNS_MESSAGE),
        "expected the sentence {OVERLAPPING_FIELD_PATTERNS_MESSAGE:?}, got {:?}",
        refused.root().find_text("Message")
    );

    let read = get_profile_config(&router, &id).await;
    assert_eq!(
        read.header("etag"),
        etag,
        "the refused update minted a new version: {}",
        read.raw
    );
    stored.assert_matches(read.root(), "after the refused update", &read.raw);
}
