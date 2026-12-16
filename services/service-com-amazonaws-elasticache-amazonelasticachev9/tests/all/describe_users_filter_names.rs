// SPDX-License-Identifier: CC0-1.0

//! A `DescribeUsers` filter NAME is resolved to a property of the reported user.
//!
//! The rule under test: `Filter$Name` is "the property being filtered. For
//! example, UserId", so the name identifies a property of the resource by the
//! WORDS it is made of — a client naming it the way the model spells the member
//! (`UserId`) or the way this API's own filter names are written (`user-id`)
//! names the same property, so letter case and the punctuation between the words
//! are not part of the property's identity. A name that names no property of a
//! user at all is the one thing refused, with the class this service states a
//! value it cannot serve a request with (`InvalidParameterValue`, the class this
//! operation's `MaxRecords` and `Marker` are refused with too).
//!
//! The VALUES are the other half of the same filter, and are matched rather than
//! resolved — the `describe_users_filter_values` suite beside this one, whose
//! request builder this suite shares.
//!
//! Every assertion goes over the wire, through the same router the production
//! emulator mounts, and every user is put in the store by `CreateUser` over that
//! same wire; the harness and the seeded users are the `users` suite's.
//!
//! The tests are tables: each row is one spelling of one property's name, over
//! every property a filter of this operation may name, so no single recorded
//! request is what makes them pass.

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::describe_users_filter_values::filter_params;
use crate::harness::params;
use crate::users::{all_users, describe, emulator_with_users};

/// Names that name no property of a user, however they are read.
///
/// The axis: a word of no resource of this API, a property of ANOTHER resource
/// of it, two near misses of a real property's name, and a name made only of
/// the punctuation that separates words.
const UNKNOWN_NAMES: &[&str] = &["Shoesize", "CacheClusterId", "UserIds", "Users", "---"];

/// Every spelling of `property` this suite sends: the model's own, that name in
/// each letter case, and its words separated by each punctuation mark a filter
/// name is written with — the forms a client writes one property's name in.
fn spellings(property: &str) -> Vec<String> {
    let mut hyphenated = String::new();
    let mut underscored = String::new();
    for (position, character) in property.char_indices() {
        if position > 0 && character.is_ascii_uppercase() {
            hyphenated.push('-');
            underscored.push('_');
        }
        hyphenated.push(character.to_ascii_lowercase());
        underscored.push(character.to_ascii_lowercase());
    }
    vec![
        property.to_string(),
        property.to_ascii_lowercase(),
        property.to_ascii_uppercase(),
        hyphenated,
        underscored,
    ]
}

#[tokio::test]
async fn a_property_is_named_however_its_name_is_spelled() {
    let emulator = emulator_with_users().await;
    let stored = all_users(&emulator, "unfiltered").await;
    let one_id = stored
        .first()
        .expect("the store holds at least the built-in user")
        .0
        .clone();

    // One user read back whole, so each property's filter is sent the value that
    // user really carries. The element each value is read from is the property's
    // own name, which is what a filter names.
    let one_user = emulator
        .call("DescribeUsers", &params(&[("UserId", &one_id)]))
        .await;
    assert_eq!(
        one_user.status, 200,
        "reading {one_id} back must answer 200, got {} and body {}",
        one_user.status, one_user.body
    );

    for property in state::USER_FILTER_NAMES {
        let value = one_user
            .text(property)
            .unwrap_or_else(|| {
                panic!(
                    "the reported user must carry {property}, got {}",
                    one_user.body
                )
            })
            .to_string();
        // What the property's own spelling selects is the answer every other
        // spelling of the same property must give.
        let (_, expected) = describe(
            &emulator,
            &format!("filter {property}"),
            &filter_params(property, &value),
        )
        .await;
        assert!(
            expected.iter().any(|(id, _)| *id == one_id),
            "case filter {property} {value:?}: the user the value was read from must be selected, \
             got {expected:?}"
        );
        for spelling in spellings(property) {
            let case = format!("filter {property} spelled {spelling}");
            let (_, reported) = describe(&emulator, &case, &filter_params(&spelling, &value)).await;
            assert_eq!(
                reported, expected,
                "case {case}: every spelling names the same property, got {reported:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_name_that_names_no_property_is_refused_as_a_bad_parameter_value() {
    let emulator = emulator_with_users().await;

    for name in UNKNOWN_NAMES {
        let case = format!("filter name {name}");
        let reply = emulator
            .call("DescribeUsers", &filter_params(name, "any-value"))
            .await;
        assert_eq!(
            reply.status, 400,
            "case {case}: a filter on no property of a user must be refused with HTTP 400, got {} \
             and body {}",
            reply.status, reply.body
        );
        // The class this service models for a value a request cannot be served
        // with, which this operation's `MaxRecords` and `Marker` are refused
        // with too: `InvalidParameterValueException`, awsQuery code
        // `InvalidParameterValue`.
        assert_eq!(
            reply.error_code(),
            "InvalidParameterValue",
            "case {case}: must be refused as a bad parameter value, got {:?}: {}",
            reply.error_code(),
            reply.body
        );
    }
}
