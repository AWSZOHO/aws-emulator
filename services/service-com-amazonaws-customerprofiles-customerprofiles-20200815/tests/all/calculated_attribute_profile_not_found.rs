// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the wording of the refusals the per-profile calculated attribute read
//! answers an absent resource with.
//!
//! The rule under test: `GetCalculatedAttributeForProfile` refuses every resource its request
//! addresses by a path label and this service does not hold with `ResourceNotFoundException`
//! (404) whose `Message` is ONE fixed template — the resource kind, the identifier the label
//! carried, and "is not found" — so an absent profile reads "Profile <ProfileId> is not found"
//! exactly as an absent domain on the same read reads "Domain <DomainName> is not found". The
//! longer sentence the operations that address a profile to WRITE it are refused with belongs
//! to those operations (`tests/all/profile_not_found_message.rs`) and is not what this read
//! answers.
//!
//! The rule is asserted over a SET of inputs rather than for one request: the rows differ in
//! WHICH resource of the path is absent and, for the profile, in where the unknown id comes
//! from — hand-written ids at both ends of the modelled `^[a-f0-9]{32}$` pattern, an id this
//! domain minted and then deleted, and an id minted in another domain. Every case goes through
//! the real router, so what is asserted is the wire behaviour a client sees. The HTTP plumbing
//! and the create helpers are this crate's one test harness, in
//! `tests/all/domain_profile_lifecycle.rs`.

use serde_json::{json, Value};

use crate::calculated_attribute_values::{
    define_attribute, definition, domain_with_two_profiles, timestamp_range,
};
use crate::domain_profile_lifecycle::{error_code, error_message, Emulator};

/// The domain the refusals are asked for. Its name is distinctive so an assertion can check
/// the refusal does NOT carry it.
const DOMAIN: &str = "readwordingdom";

/// Another domain, so one row can use an id that was really minted but belongs elsewhere.
const OTHER_DOMAIN: &str = "readelsewheredom";

/// The definition every row addresses.
const ATTRIBUTE: &str = "Order_Count";

/// `GetCalculatedAttributeForProfile` over the wire:
/// `GET /domains/{DomainName}/profile/{ProfileId}/calculated-attributes/{CalculatedAttributeName}`.
async fn get_for_profile(
    emulator: &Emulator,
    domain: &str,
    profile_id: &str,
    name: &str,
) -> (u16, Value) {
    emulator
        .send(
            "GET",
            &format!("/domains/{domain}/profile/{profile_id}/calculated-attributes/{name}"),
            None,
        )
        .await
}

/// RULE: an id the domain holds no profile for is refused with the resource kind, that id and
/// "is not found" — over a table whose rows differ in where the unknown id came from.
#[tokio::test]
async fn an_id_the_domain_holds_no_profile_for_is_refused_with_the_fixed_sentence() {
    let emulator = Emulator::new();
    let (held, _) = domain_with_two_profiles(&emulator, DOMAIN).await;
    emulator.create_domain(OTHER_DOMAIN, 90).await;
    let mut body = definition("COUNT");
    body["Conditions"] = json!({ "Range": timestamp_range(None) });
    define_attribute(&emulator, DOMAIN, ATTRIBUTE, body).await;

    // An id this domain minted and then deleted: its own delete succeeded, so every later
    // lookup of it is the same absence as a made-up id.
    let deleted = emulator
        .create_profile(DOMAIN, json!({ "FirstName": "Grace" }))
        .await;
    let (status, removed) = emulator.delete_profile(DOMAIN, &deleted).await;
    assert_eq!(
        status, 200,
        "setup: expected DeleteProfile 200 for {deleted}, got {status} {removed:?}"
    );

    // An id minted in the other domain: a real profile id this domain does not hold.
    let foreign = emulator
        .create_profile(OTHER_DOMAIN, json!({ "FirstName": "Alan" }))
        .await;

    // (case, the id the request carries)
    let rows: Vec<(&str, String)> = vec![
        ("the lowest id the pattern allows", "0".repeat(32)),
        ("the highest id the pattern allows", "f".repeat(32)),
        (
            "an id mixing digits and hex letters",
            "a1b2c3d4e5f60718293a4b5c6d7e8f90".to_string(),
        ),
        ("an id this domain minted and then deleted", deleted.clone()),
        ("an id minted in another domain", foreign.clone()),
    ];

    for (case, profile_id) in rows {
        let (status, refusal) = get_for_profile(&emulator, DOMAIN, &profile_id, ATTRIBUTE).await;
        let expected = format!("Profile {profile_id} is not found");
        assert_eq!(
            (status, error_code(&refusal), error_message(&refusal)),
            (404, "ResourceNotFoundException", expected.as_str()),
            "case {case:?}: expected the not-found refusal {expected:?}, got {status} {refusal:?}"
        );
        assert!(
            !error_message(&refusal).contains(DOMAIN),
            "case {case:?}: expected the refusal not to name the domain {DOMAIN:?}, got {:?}",
            error_message(&refusal)
        );
    }

    // The profile the domain does hold still answers, so the refusals above are about what the
    // request addressed rather than about the operation failing wholesale.
    let (status, body) = get_for_profile(&emulator, DOMAIN, &held, ATTRIBUTE).await;
    assert_eq!(
        (status, body.get("Value").and_then(Value::as_str)),
        (200, Some("0")),
        "expected the held profile to be answered, got {status} {body:?}"
    );
}

/// RULE: every absent resource of this read states the SAME template — asserted across the
/// three path labels the request carries, so no one of them is worded on its own.
#[tokio::test]
async fn every_absent_resource_of_the_read_states_the_same_template() {
    let emulator = Emulator::new();
    let (held, _) = domain_with_two_profiles(&emulator, DOMAIN).await;
    let mut body = definition("COUNT");
    body["Conditions"] = json!({ "Range": timestamp_range(None) });
    define_attribute(&emulator, DOMAIN, ATTRIBUTE, body).await;
    let absent_profile = "0123456789abcdef0123456789abcdef";

    // (case, the domain addressed, the profile addressed, the definition addressed, the
    // sentence the refusal states)
    let rows: Vec<(&str, &str, &str, &str, String)> = vec![
        (
            "the domain is not stored",
            "nosuchreaddom",
            held.as_str(),
            ATTRIBUTE,
            "Domain nosuchreaddom is not found".to_string(),
        ),
        (
            "the definition is not stored",
            DOMAIN,
            held.as_str(),
            "Never_Defined",
            "Calculated attribute definition with name Never_Defined not found".to_string(),
        ),
        (
            "the profile is not stored",
            DOMAIN,
            absent_profile,
            ATTRIBUTE,
            format!("Profile {absent_profile} is not found"),
        ),
    ];

    for (case, domain, profile_id, name, expected) in rows {
        let (status, refusal) = get_for_profile(&emulator, domain, profile_id, name).await;
        assert_eq!(
            (status, error_code(&refusal), error_message(&refusal)),
            (404, "ResourceNotFoundException", expected.as_str()),
            "case {case:?}: expected {expected:?}, got {status} {refusal:?}"
        );
    }
}
