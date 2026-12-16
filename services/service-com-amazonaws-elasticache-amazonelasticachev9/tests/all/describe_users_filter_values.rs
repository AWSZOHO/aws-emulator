// SPDX-License-Identifier: CC0-1.0

//! `DescribeUsers` filter VALUES are matched against the named property, never
//! validated.
//!
//! The rule under test: `Filter$Values` are "the property values to filter on",
//! so a describe compares them with the reported users' properties — any string
//! is a legal filter value, and one no stored user's property equals simply
//! selects nothing. Such a request is served (HTTP 200) with an empty `Users`
//! list inside the full response envelope, not refused: filtering is a match
//! operation and not a validating one, and what this operation refuses about a
//! filter is the property NAMED and not the value compared (the
//! `describe_users_filter_names` suite beside this one).
//!
//! Every assertion goes over the wire, through the same router the production
//! emulator mounts, and every user is put in the store by `CreateUser` over that
//! same wire; the harness and the seeded users are the `users` suite's, so this
//! target keeps one of each rather than a second copy that could drift.
//!
//! The tests are tables: each row is one filter value along the axis the rule
//! generalises over (how much whitespace it carries and where), crossed with
//! every property a filter may name, so no single recorded request is what makes
//! them pass.

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::harness::params;
use crate::users::{all_users, describe, emulator_with_users, SEEDS};

/// The filter values this suite sends that no stored user's property equals.
///
/// The axis: whitespace on its own in every form the wire can carry it (one
/// space, several, a tab, a newline), whitespace around a value a user DOES
/// carry — the shape a value sourced from user input or from another API has —
/// and whitespace inside one. Every row is legal input: the element of
/// `FilterValueList` (`smithy_query(query="shape", shape="FilterValue")`) models
/// a form with `@pattern("\\S")`, and a filter value is matched rather than held
/// to a form.
pub(crate) const UNMATCHED_VALUES: &[(&str, &str)] = &[
    ("one space", " "),
    ("three spaces", "   "),
    ("a tab", "\t"),
    ("a newline", "\n"),
    ("a space and a tab", " \t"),
    ("a stored id with a leading space", " alpha-reader"),
    ("a stored id with a trailing space", "alpha-reader "),
    ("a stored id with whitespace both sides", " alpha-reader "),
    ("a stored id with an inner space", "alpha reader"),
    ("a token no user carries", "no-such-user"),
];

/// One `DescribeUsers` narrowed by a single filter. Shared with the sibling
/// suite about filter NAMES, so both send the same kind of request.
pub(crate) fn filter_params(name: &str, value: &str) -> Vec<(String, String)> {
    params(&[
        ("Filters.member.1.Name", name),
        ("Filters.member.1.Values.member.1", value),
    ])
}

#[tokio::test]
async fn a_filter_value_no_user_carries_selects_nothing_and_is_not_refused() {
    let emulator = emulator_with_users().await;
    // The store really holds users, so an empty answer below is the filter's
    // doing and not an empty store's.
    let stored = all_users(&emulator, "unfiltered").await;
    assert!(
        stored.len() > SEEDS.len(),
        "the seeded users and the built-in one must be stored, got {stored:?}"
    );

    for property in state::USER_FILTER_NAMES {
        for (shape, value) in UNMATCHED_VALUES {
            let case = format!("filter {property} on {shape}");
            let reply = emulator
                .call("DescribeUsers", &filter_params(property, value))
                .await;
            assert_eq!(
                reply.status, 200,
                "case {case}: a filter value is matched, not validated, so the read must answer \
                 200, got {} and body {}",
                reply.status, reply.body
            );
            assert!(
                reply.all("UserId").is_empty(),
                "case {case}: the value matches no stored user, so the page must be empty, got \
                 {:?}",
                reply.all("UserId")
            );
            // The whole response envelope is there — the result element the
            // users would have been listed in, and the request id beside it —
            // rather than an error body.
            assert!(
                reply.body.contains("DescribeUsersResult"),
                "case {case}: the answer must carry the describe's result element, got {}",
                reply.body
            );
            assert!(
                reply.text("RequestId").is_some_and(|id| !id.is_empty()),
                "case {case}: the answer must carry a RequestId, got {}",
                reply.body
            );
            assert_eq!(
                reply.error_code(),
                "",
                "case {case}: the read must not be refused, got {:?}: {}",
                reply.error_code(),
                reply.body
            );
        }
    }
}

#[tokio::test]
async fn an_unmatched_value_beside_a_matching_one_still_selects_the_match() {
    let emulator = emulator_with_users().await;
    let stored = all_users(&emulator, "unfiltered").await;

    // A filter's values are alternatives, so a value that matches nothing
    // alongside one that matches a user keeps that user: the unmatched value is
    // neither a refusal nor a veto. The axis: which stored user is named, and
    // which unmatched value it is sent beside.
    for (id, engine) in &stored {
        for (shape, value) in UNMATCHED_VALUES {
            let case = format!("UserId {id} beside {shape}");
            let mut pairs = filter_params("UserId", value);
            pairs.extend(params(&[("Filters.member.1.Values.member.2", id)]));
            let (_, reported) = describe(&emulator, &case, &pairs).await;
            assert_eq!(
                reported,
                vec![(id.clone(), engine.clone())],
                "case {case}: the matching value must still select its user, got {reported:?}"
            );
        }
    }

    // And a filter on a property a user really carries still selects it when
    // the value is sent exactly: the rows above report nothing because nothing
    // matches, not because filtering stopped working.
    for (id, engine) in &stored {
        let case = format!("exact UserId {id}");
        let (_, reported) = describe(&emulator, &case, &filter_params("UserId", id)).await;
        assert_eq!(
            reported,
            vec![(id.clone(), engine.clone())],
            "case {case}: an exact value must select its user, got {reported:?}"
        );
    }
}
