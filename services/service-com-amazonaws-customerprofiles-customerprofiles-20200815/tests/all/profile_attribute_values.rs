// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `ListProfileAttributeValues`.
//!
//! The rule under test: the values of a profile attribute are the DISTINCT values the
//! profiles of the domain addressed carry for it — the standard profile member of that name,
//! or the entry of the profile's own `Attributes` map — derived from the stored profiles on
//! every call. A value is reported once however many profiles carry it, a declared attribute
//! no profile carries a value for reports none, and the values of one domain's profiles are
//! that domain's alone. A domain the store does not hold is `ResourceNotFoundException`
//! (404), and a name that is an attribute of no profile of that domain — neither one the
//! standard profile declares nor a custom attribute the domain's profiles carry — is
//! `BadRequestException` (400).
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees. The HTTP plumbing and the create helpers are this crate's one test harness,
//! in `tests/all/domain_profile_lifecycle.rs`.

use serde_json::{json, Value};
use std::collections::BTreeSet;

use crate::domain_profile_lifecycle::{error_code, error_message, Emulator};

/// `ListProfileAttributeValues` over the wire:
/// `GET /domains/{DomainName}/profile-attributes/{AttributeName}/values`.
async fn list_values(emulator: &Emulator, domain: &str, attribute: &str) -> (u16, Value) {
    emulator
        .send(
            "GET",
            &format!("/domains/{domain}/profile-attributes/{attribute}/values"),
            None,
        )
        .await
}

/// One listing, asserting it succeeded.
async fn listed(emulator: &Emulator, domain: &str, attribute: &str) -> Value {
    let (status, body) = list_values(emulator, domain, attribute).await;
    assert_eq!(
        status, 200,
        "listing {attribute} values of {domain}: expected 200, got {status} {body:?}"
    );
    body
}

/// The `Value` of each item, in the order the response reported them.
fn reported_values(body: &Value) -> Vec<String> {
    body.get("Items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| {
            item.get("Value")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// The three profiles the value tests create: they share a city and a loyalty tier, carry
/// their own names, and one of them carries members the others do not.
async fn seed_profiles(emulator: &Emulator, domain: &str) {
    emulator
        .create_profile(
            domain,
            json!({
                "FirstName": "Ada",
                "LastName": "Lovelace",
                "PartyType": "INDIVIDUAL",
                "EmailAddress": "ada@example.com",
                "Address": { "City": "Seattle", "Country": "US" },
                "Attributes": { "loyaltyTier": "gold", "channel": "web" },
            }),
        )
        .await;
    emulator
        .create_profile(
            domain,
            json!({
                "FirstName": "Grace",
                "PartyType": "INDIVIDUAL",
                "EmailAddress": "grace@example.com",
                "Address": { "City": "Seattle" },
                "Attributes": { "loyaltyTier": "gold" },
            }),
        )
        .await;
    emulator
        .create_profile(
            domain,
            json!({
                "FirstName": "Katherine",
                "BusinessName": "Analysis Co",
                "EmailAddress": "katherine@example.com",
                "Address": { "City": "Hampton" },
                "Attributes": { "loyaltyTier": "silver", "channel": "phone" },
            }),
        )
        .await;
}

/// An attribute reports the DISTINCT values the domain's profiles carry for it — over a table
/// spanning a member every profile carries, a member only one carries, a value two profiles
/// share, an enumerated member written in its enum form, a nested address member, a custom
/// attribute named by its key and under the container the rest of the API spells it with, and
/// names no profile carries a value for.
#[tokio::test]
async fn an_attribute_reports_each_value_its_profiles_carry_once() {
    let emulator = Emulator::new();
    emulator.create_domain("profattrdom", 90).await;
    seed_profiles(&emulator, "profattrdom").await;

    let rows: Vec<(&str, &str, Vec<&str>)> = vec![
        (
            "a member every profile carries its own of",
            "FirstName",
            vec!["Ada", "Grace", "Katherine"],
        ),
        ("a member one profile carries", "LastName", vec!["Lovelace"]),
        (
            "a member whose value two profiles share",
            "PartyType",
            vec!["INDIVIDUAL"],
        ),
        (
            "the string alternative of that same member",
            "PartyTypeString",
            vec!["INDIVIDUAL"],
        ),
        (
            "a nested address member two profiles share",
            "Address.City",
            vec!["Hampton", "Seattle"],
        ),
        (
            "an address member only one profile carries",
            "Address.Country",
            vec!["US"],
        ),
        (
            "a custom attribute named by its key",
            "loyaltyTier",
            vec!["gold", "silver"],
        ),
        (
            "the same custom attribute under its container",
            "Attributes.loyaltyTier",
            vec!["gold", "silver"],
        ),
        (
            "a custom attribute only some profiles carry",
            "channel",
            vec!["phone", "web"],
        ),
        (
            "a standard member no profile carries",
            "MobilePhoneNumber",
            vec![],
        ),
        (
            "a standard address member no profile carries",
            "BillingAddress.PostalCode",
            vec![],
        ),
    ];

    for (case, attribute, expected) in rows {
        let body = listed(&emulator, "profattrdom", attribute).await;
        let reported = reported_values(&body);
        let distinct: BTreeSet<String> = reported.iter().cloned().collect();
        let wanted: BTreeSet<String> = expected.iter().map(|value| (*value).to_string()).collect();
        assert_eq!(
            distinct, wanted,
            "case {case:?}: expected the values {wanted:?} for {attribute}, got {body:?}"
        );
        assert_eq!(
            reported.len(),
            distinct.len(),
            "case {case:?}: no value may be reported twice, got {body:?}"
        );
        assert_eq!(
            (
                body.get("DomainName").and_then(Value::as_str),
                body.get("AttributeName").and_then(Value::as_str),
            ),
            (Some("profattrdom"), Some(attribute)),
            "case {case:?}: the response names the attribute and domain addressed, \
             got {body:?}"
        );
    }
}

/// The values of an attribute belong to the domain whose profiles carry them: a second domain
/// reports its own, a domain holding no profiles reports none, and the same attribute of the
/// same two domains never reports the other domain's values.
#[tokio::test]
async fn profile_attribute_values_are_scoped_to_their_own_domain() {
    let emulator = Emulator::new();
    emulator.create_domain("scopedomone", 90).await;
    emulator.create_domain("scopedomtwo", 90).await;
    emulator.create_domain("scopedomnil", 90).await;
    seed_profiles(&emulator, "scopedomone").await;
    emulator
        .create_profile(
            "scopedomtwo",
            json!({
                "FirstName": "Mary",
                "Address": { "City": "Oxford" },
                "Attributes": { "loyaltyTier": "bronze" },
            }),
        )
        .await;

    // Each row is one (domain, attribute) pair and the values that domain's own profiles
    // carry for it.
    let rows: Vec<(&str, &str, &str, Vec<&str>)> = vec![
        (
            "a member of the first domain's profiles",
            "scopedomone",
            "FirstName",
            vec!["Ada", "Grace", "Katherine"],
        ),
        (
            "the same member of the second domain's profile",
            "scopedomtwo",
            "FirstName",
            vec!["Mary"],
        ),
        (
            "a custom attribute both domains' profiles carry",
            "scopedomone",
            "loyaltyTier",
            vec!["gold", "silver"],
        ),
        (
            "the same custom attribute in the second domain",
            "scopedomtwo",
            "loyaltyTier",
            vec!["bronze"],
        ),
        (
            "a nested address member in the second domain",
            "scopedomtwo",
            "Address.City",
            vec!["Oxford"],
        ),
        (
            "a domain holding no profiles at all",
            "scopedomnil",
            "FirstName",
            vec![],
        ),
    ];

    for (case, domain, attribute, expected) in rows {
        let body = listed(&emulator, domain, attribute).await;
        let reported: BTreeSet<String> = reported_values(&body).into_iter().collect();
        let wanted: BTreeSet<String> = expected.iter().map(|value| (*value).to_string()).collect();
        assert_eq!(
            reported, wanted,
            "case {case:?}: expected {domain}'s own values {wanted:?} for {attribute}, \
             got {body:?}"
        );
    }
}

/// The values are DERIVED from the stored profiles rather than kept beside them: a profile
/// written after a listing adds its value to the next one, an update replaces the value the
/// profile used to carry, and deleting the profile takes its values with it.
#[tokio::test]
async fn the_values_follow_the_profiles_the_domain_holds() {
    let emulator = Emulator::new();
    emulator.create_domain("derivedom", 90).await;

    let before = reported_values(&listed(&emulator, "derivedom", "FirstName").await);
    assert!(
        before.is_empty(),
        "a domain with no profiles carries no values, got {before:?}"
    );

    let profile_id = emulator
        .create_profile(
            "derivedom",
            json!({ "FirstName": "Ada", "Attributes": { "loyaltyTier": "gold" } }),
        )
        .await;
    assert_eq!(
        reported_values(&listed(&emulator, "derivedom", "FirstName").await),
        vec!["Ada".to_string()],
        "a profile written after the first listing is reported by the next one"
    );

    let (status, body) = emulator
        .send(
            "PUT",
            "/domains/derivedom/profiles",
            Some(json!({ "ProfileId": profile_id.clone(), "FirstName": "Augusta" })),
        )
        .await;
    assert_eq!(
        status, 200,
        "UpdateProfile: expected 200, got {status} {body:?}"
    );
    assert_eq!(
        reported_values(&listed(&emulator, "derivedom", "FirstName").await),
        vec!["Augusta".to_string()],
        "the value the profile now carries replaces the one it used to"
    );

    let (status, body) = emulator
        .post(
            "/domains/derivedom/profiles/delete",
            json!({ "ProfileId": profile_id }),
        )
        .await;
    assert_eq!(
        status, 200,
        "DeleteProfile: expected 200, got {status} {body:?}"
    );
    // The declared attribute the deleted profile carried a value for now carries none, and the
    // CUSTOM attribute went with the profile that was the only one declaring it: nothing of
    // the domain names it any more, so it is no attribute of this domain's profiles.
    let reported = reported_values(&listed(&emulator, "derivedom", "FirstName").await);
    assert!(
        reported.is_empty(),
        "the deleted profile's FirstName value goes with it, got {reported:?}"
    );
    let (status, body) = list_values(&emulator, "derivedom", "loyaltyTier").await;
    assert_eq!(
        (status, error_code(&body), error_message(&body)),
        (
            400,
            "BadRequestException",
            "loyaltyTier is not an allowed attribute."
        ),
        "the custom attribute of the deleted profile is no longer an attribute of the \
         domain, got {status} {body:?}"
    );
}

/// The refusals: a domain the store does not hold is the absent resource this request
/// addressed, and an attribute name outside the modelled length is a bad request.
#[tokio::test]
async fn the_listing_refuses_an_absent_domain_and_an_unmodelled_name() {
    let emulator = Emulator::new();
    emulator.create_domain("refusedom", 90).await;
    seed_profiles(&emulator, "refusedom").await;
    // A custom attribute whose key is exactly the longest the map admits — `Attributes` is a
    // map of `string1To255` to `string1To255` (`smithy_query(query="shape",
    // shape="Attributes")`) — so the published bound of `AttributeName` is spanned by a name
    // that IS an attribute of this domain's profiles.
    let longest = "a".repeat(255);
    emulator
        .create_profile(
            "refusedom",
            json!({ "FirstName": "Boundary", "Attributes": { longest.clone(): "carried" } }),
        )
        .await;

    let (status, body) = list_values(&emulator, "nosuchdomain", "FirstName").await;
    assert_eq!(
        (status, error_code(&body), error_message(&body)),
        (
            404,
            "ResourceNotFoundException",
            "Domain with name nosuchdomain could not be found."
        ),
        "a domain that is not stored is refused, got {status} {body:?}"
    );

    // `AttributeName` is a `string1To255` (`smithy_query(query="shape",
    // shape="ProfileAttributeValuesRequest")`), so the published bound and one character past
    // it are the two rows that span it.
    let rows: Vec<(&str, String, u16)> = vec![
        ("exactly the longest name the member admits", longest, 200),
        ("one character past that length", "a".repeat(256), 400),
    ];
    for (case, attribute, expected_status) in rows {
        let (status, body) = list_values(&emulator, "refusedom", &attribute).await;
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {status} {body:?}"
        );
        if expected_status == 400 {
            assert_eq!(
                error_code(&body),
                "BadRequestException",
                "case {case:?}: expected the constraint refusal, got {body:?}"
            );
        }
    }
}

/// Which attributes the values may be read for: a name the standard profile DECLARES an
/// attribute under, or a custom attribute the addressed domain declares — one an object type
/// of that domain maps a field onto, or one a profile of that domain carries. Any other name
/// is refused with `BadRequestException` (400) naming it, rather than answered with an empty
/// list — over a table spanning the declared members, the declared address members, a custom
/// attribute by its key and under its container, one declared by an object type's mapping
/// alone, a container named on its own, a nested member named without its container, the
/// profile's identifier, a name nothing carries and a name whose case does not match the
/// declaration.
#[tokio::test]
async fn only_an_attribute_the_profiles_can_carry_is_listed() {
    let emulator = Emulator::new();
    emulator.create_domain("allowdom", 90).await;
    emulator.create_domain("allowdomtwo", 90).await;
    seed_profiles(&emulator, "allowdom").await;
    emulator
        .create_profile("allowdomtwo", json!({ "FirstName": "Mary" }))
        .await;
    // An object type of the FIRST domain maps a field onto a custom attribute no profile
    // carries a value for: "the target of the attribute to be mapped to the standard profile
    // model … For example: _profile.Address.PostalCode"
    // (`smithy_query(query="shape",shape="ObjectTypeField")`), so a mapping onto the
    // `Attributes` container declares that attribute for the domain.
    let (status, body) = emulator
        .send(
            "PUT",
            "/domains/allowdom/object-types/visits",
            Some(json!({
                "Description": "a type mapping a field onto a custom profile attribute",
                "AllowProfileCreation": true,
                "Fields": {
                    "visit": {
                        "ContentType": "STRING",
                        "Source": "_source.visit",
                        "Target": "_profile.Attributes.lastVisit",
                    },
                },
            })),
        )
        .await;
    assert_eq!(
        status, 200,
        "PutProfileObjectType: expected 200, got {status} {body:?}"
    );

    // Each row is one (domain, attribute) pair and the status the listing answers it with.
    // The declared names come from the model
    // (`smithy_query(query="shape",shape="Profile,ProfileAttributes,Address")`); the custom
    // ones are the keys `seed_profiles` writes and the one the mapping above declares.
    let rows: Vec<(&str, &str, &str, u16)> = vec![
        (
            "a declared member the domain's profiles carry",
            "allowdom",
            "FirstName",
            200,
        ),
        (
            "a declared member no profile of the domain carries",
            "allowdom",
            "MiddleName",
            200,
        ),
        (
            "the string alternative of a declared enumerated member",
            "allowdom",
            "GenderString",
            200,
        ),
        (
            "a declared member of one of the four addresses",
            "allowdom",
            "ShippingAddress.State",
            200,
        ),
        (
            "a custom attribute the domain's profiles carry",
            "allowdom",
            "loyaltyTier",
            200,
        ),
        (
            "that same custom attribute under its container",
            "allowdom",
            "Attributes.loyaltyTier",
            200,
        ),
        (
            "a custom attribute only an object type's mapping declares",
            "allowdom",
            "lastVisit",
            200,
        ),
        (
            "that mapped attribute under its container",
            "allowdom",
            "Attributes.lastVisit",
            200,
        ),
        (
            "an address member named without its container",
            "allowdom",
            "City",
            400,
        ),
        (
            "another address member named without its container",
            "allowdom",
            "PostalCode",
            400,
        ),
        (
            "an address container named on its own",
            "allowdom",
            "Address",
            400,
        ),
        (
            "the custom attribute container named on its own",
            "allowdom",
            "Attributes",
            400,
        ),
        (
            "the identifier of a profile rather than an attribute of one",
            "allowdom",
            "ProfileId",
            400,
        ),
        (
            "a name no profile of the domain carries",
            "allowdom",
            "neverWritten",
            400,
        ),
        (
            "a declared member whose case does not match",
            "allowdom",
            "firstname",
            400,
        ),
        (
            "a custom attribute of another domain's profiles",
            "allowdomtwo",
            "loyaltyTier",
            400,
        ),
        (
            "the mapped attribute of another domain",
            "allowdomtwo",
            "lastVisit",
            400,
        ),
        (
            "a declared member of a domain holding no custom attributes",
            "allowdomtwo",
            "LastName",
            200,
        ),
    ];

    for (case, domain, attribute, expected_status) in rows {
        let (status, body) = list_values(&emulator, domain, attribute).await;
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected HTTP {expected_status} for {attribute}, got {status} \
             {body:?}"
        );
        if expected_status == 400 {
            let expected = format!("{attribute} is not an allowed attribute.");
            assert_eq!(
                (error_code(&body), error_message(&body)),
                ("BadRequestException", expected.as_str()),
                "case {case:?}: expected the refusal naming {attribute}, got {body:?}"
            );
        }
    }
}
