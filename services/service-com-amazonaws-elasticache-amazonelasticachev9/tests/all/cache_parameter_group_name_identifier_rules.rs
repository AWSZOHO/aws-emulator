// SPDX-License-Identifier: CC0-1.0

//! The identifier rule `CreateCacheParameterGroup` holds `CacheParameterGroupName` to.
//!
//! RULE: a name this service's identifier grammar does not admit names no cache parameter group
//! the real service could ever hold, so the create is REFUSED — HTTP 400,
//! `InvalidParameterValue`, with the sentence ElastiCache words for a member it names by its own
//! parameter label — and nothing is stored: the refused name appears in no later describe. The
//! grammar is the one every identifier of this service shares and the one the DELETE and the
//! RESET of a group already state for this very member ("Identifiers must begin with a letter;
//! must contain only ASCII letters, digits, and hyphens; and must not end with a hyphen or
//! contain two consecutive hyphens"), so a create cannot store a name those operations refuse to
//! resolve.
//!
//! The rows span what the grammar generalises over: the first character, the character set, a
//! hyphen's PLACEMENT (inner, doubled, trailing), the empty name, and a name at and past the
//! length bound the service publishes for its names — with accepted rows beside the refused
//! ones, because a rule that refused everything would pass a test that only asserted refusals.
//! The case the issue cited (a doubled hyphen) is one row of that table.
//!
//! Every assertion goes over the wire through the same router the production emulator mounts.

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::harness::{assert_refusal, params, Emulator};

/// The family every group of this suite is created for: one the service publishes, so the only
/// thing a row varies is the NAME.
const FAMILY: &str = "redis7";

/// How ElastiCache words a `CacheParameterGroupName` its identifier grammar does not admit.
///
/// Written out rather than read from the handler's own helper — a test that built the sentence
/// from the constant the handler reads would pass whatever that constant said. The member's
/// label is the one AWS names it by in this refusal.
const NOT_AN_IDENTIFIER: &str = "The parameter CacheParameterGroupName is not a valid identifier. \
                                 Identifiers must begin with a letter; must contain only ASCII \
                                 letters, digits, and hyphens; and must not end with a hyphen or \
                                 contain two consecutive hyphens.";

/// How it words one past the length bound: the same member's label, and the bound.
fn too_long(max_len: usize) -> String {
    format!(
        "The parameter CacheParameterGroupName is not a valid identifier because it is longer \
         than {max_len} characters."
    )
}

/// Create one cache parameter group named `name`.
async fn create(emulator: &Emulator, name: &str) -> crate::harness::Reply {
    emulator
        .call(
            "CreateCacheParameterGroup",
            &params(&[
                ("CacheParameterGroupName", name),
                ("CacheParameterGroupFamily", FAMILY),
                ("Description", "a group of this suite"),
            ]),
        )
        .await
}

/// Every name this account holds a cache parameter group for, as the describe reports them.
async fn held(emulator: &Emulator) -> Vec<String> {
    let listed = emulator
        .call(
            "DescribeCacheParameterGroups",
            &params(&[("MaxRecords", "100")]),
        )
        .await;
    assert_eq!(
        listed.status, 200,
        "DescribeCacheParameterGroups must answer 200, got {} {}",
        listed.status, listed.body
    );
    listed
        .all("CacheParameterGroupName")
        .into_iter()
        .map(str::to_string)
        .collect()
}

#[tokio::test]
async fn a_name_outside_the_identifier_grammar_is_refused_and_stores_nothing() {
    let emulator = Emulator::new();
    let at_the_bound = format!(
        "a{}",
        "b".repeat(state::PARAMETER_GROUP_NAME_MAX_LEN.saturating_sub(1))
    );
    let past_the_bound = format!("{at_the_bound}c");
    let long_refusal = too_long(state::PARAMETER_GROUP_NAME_MAX_LEN);

    // Each row: the case, the name sent, and the refusal it earns — `None` for a name the
    // grammar admits, which must be stored and read back.
    let rows: &[(&str, &str, Option<&str>)] = &[
        ("single inner hyphens", "pg-one-two", None),
        ("digits after the first letter", "pg7-2", None),
        ("a single letter", "p", None),
        ("two consecutive hyphens inside", "pg--ab", Some(NOT_AN_IDENTIFIER)),
        ("two consecutive hyphens at the front", "p--", Some(NOT_AN_IDENTIFIER)),
        ("a trailing hyphen", "pg-ab-", Some(NOT_AN_IDENTIFIER)),
        ("a leading hyphen", "-pg-ab", Some(NOT_AN_IDENTIFIER)),
        ("a leading digit", "7pg", Some(NOT_AN_IDENTIFIER)),
        ("an underscore", "pg_ab", Some(NOT_AN_IDENTIFIER)),
        ("a dot", "pg.ab", Some(NOT_AN_IDENTIFIER)),
        ("a space", "pg ab", Some(NOT_AN_IDENTIFIER)),
        ("a non-ASCII letter", "pgé", Some(NOT_AN_IDENTIFIER)),
        ("the empty name", "", Some(NOT_AN_IDENTIFIER)),
        ("at the published length bound", at_the_bound.as_str(), None),
        (
            "one past the published length bound",
            past_the_bound.as_str(),
            Some(long_refusal.as_str()),
        ),
    ];

    for (case, name, refusal) in rows {
        let reply = create(&emulator, name).await;
        let Some(message) = refusal else {
            assert_eq!(
                reply.status, 200,
                "case {case:?}: a name the grammar admits must be created, got {} {}",
                reply.status, reply.body
            );
            // Stored as a lowercase string, which is the identity a later read resolves.
            let stored = name.to_ascii_lowercase();
            assert_eq!(
                reply.text("CacheParameterGroup/CacheParameterGroupName"),
                Some(stored.as_str()),
                "case {case:?}: the answer must report the stored name, got {}",
                reply.body
            );
            assert!(
                held(&emulator).await.contains(&stored),
                "case {case:?}: {stored:?} must be held by the account after a 200"
            );
            continue;
        };
        assert_refusal(case, &reply, 400, "InvalidParameterValue", message);
        // And nothing was stored: a refused name is held by no group of the account, under the
        // spelling sent or under the lowercase one a create would have stored.
        let names = held(&emulator).await;
        for spelling in [name.to_string(), name.to_ascii_lowercase()] {
            assert!(
                !names.contains(&spelling),
                "case {case:?}: the refused name {spelling:?} must be held by no group, got \
                 {names:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_name_the_create_stores_is_one_the_delete_resolves() {
    let emulator = Emulator::new();
    // The rule holds the create to the SAME grammar the delete states, so a name a create
    // accepts can always be taken away again: the two cannot drift into a group nothing could
    // remove.
    for name in ["pg-round-trip", "PG-Mixed-Case", "p7"] {
        let created = create(&emulator, name).await;
        assert_eq!(
            created.status, 200,
            "case {name:?}: the create must be accepted, got {} {}",
            created.status, created.body
        );
        let deleted = emulator
            .call(
                "DeleteCacheParameterGroup",
                &params(&[("CacheParameterGroupName", name)]),
            )
            .await;
        assert_eq!(
            deleted.status, 200,
            "case {name:?}: a name the create stored must be one the delete resolves, got {} {}",
            deleted.status, deleted.body
        );
        assert!(
            !held(&emulator).await.contains(&name.to_ascii_lowercase()),
            "case {name:?}: the group must be gone once the delete answered"
        );
    }
}
