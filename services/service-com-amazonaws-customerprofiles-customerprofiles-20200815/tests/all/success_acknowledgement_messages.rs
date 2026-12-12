// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the operations whose whole successful answer is an
//! acknowledgement.
//!
//! The rule under test: an output `Message` that only acknowledges that the request
//! completed carries the FIXED value this API defines for that operation — the same text
//! for every successful call, with no part of it taken from the request or from stored
//! state. `DeleteDomainResponse$Message` and `DeleteProfileObjectTypeResponse$Message` are
//! each the whole payload of their operation and documented only as "a message that
//! indicates the delete request is done"; `MergeProfilesResponse$Message` is the only
//! member `MergeProfiles` answers at all. A caller therefore has nothing but that text to
//! recognise the outcome by, so a sentence the emulator words itself — one naming the
//! resource the request addressed, say — is a divergence a client sees.
//!
//! Each rule is asserted over a SET of inputs: the rows differ along the name the request
//! carries (both modelled bounds and the charset), what the resource being removed holds,
//! and how many profiles a merge folds together. Every acknowledgement is then shown to be
//! BACKED by the change it reports. Every case goes through the real router, so what is
//! asserted is the wire behaviour a client sees; the HTTP plumbing and the create helpers
//! are this crate's one test harness, in `tests/all/domain_profile_lifecycle.rs`.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::domain_profile_lifecycle::{error_code, Emulator};

/// The acknowledgement a completed delete of a domain, or of one of its object types,
/// answers with. Written out here rather than taken from the handler's own constant, so a
/// change to the wording has to be made in both places deliberately.
const DELETE_ACKNOWLEDGEMENT: &str = "Deleted";

/// The acknowledgement a completed merge answers with.
const MERGE_ACKNOWLEDGEMENT: &str = "Success!";

/// The longest `DomainName` the model admits: `name` is `@length(min: 1, max: 64)`.
const MAX_DOMAIN_NAME: usize = 64;

/// The longest `ObjectTypeName` the model admits: `typeName` is
/// `@length(min: 1, max: 255)`.
const MAX_OBJECT_TYPE_NAME: usize = 255;

/// `PutProfileObjectType` over the wire:
/// `PUT /domains/{DomainName}/object-types/{ObjectTypeName}`.
async fn put_object_type(emulator: &Emulator, domain: &str, name: &str) {
    let (status, body) = emulator
        .send(
            "PUT",
            &format!("/domains/{domain}/object-types/{name}"),
            Some(json!({ "Description": "a type the delete will remove" })),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {name:?}: expected PutProfileObjectType 200, got {status} {body:?}"
    );
}

/// `DeleteProfileObjectType` over the wire:
/// `DELETE /domains/{DomainName}/object-types/{ObjectTypeName}`.
async fn delete_object_type(emulator: &Emulator, domain: &str, name: &str) -> (u16, Value) {
    emulator
        .send(
            "DELETE",
            &format!("/domains/{domain}/object-types/{name}"),
            None,
        )
        .await
}

/// The `Message` of a success body.
fn acknowledgement(body: &Value) -> &str {
    body.get("Message").and_then(Value::as_str).unwrap_or("")
}

/// `DeleteDomain`'s acknowledgement, over a table whose rows differ along the domain's
/// name (each modelled bound of `name` and its charset) and along what the domain holds
/// when it is removed — so any interpolation of the request or of the store would show up
/// as a differing body.
#[tokio::test]
async fn every_successful_delete_domain_answers_one_fixed_acknowledgement() {
    let emulator = Emulator::new();

    // (case, DomainName, whether the domain holds profiles and an object type)
    let rows: Vec<(&str, String, bool)> = vec![
        ("the shortest name the model allows", "a".to_string(), false),
        (
            "the longest name the model allows",
            "d".repeat(MAX_DOMAIN_NAME),
            false,
        ),
        (
            "a name using the charset's underscore and hyphen",
            "my_doomed-domain_7".to_string(),
            false,
        ),
        (
            "a domain holding profiles and an object type",
            "fulldom".to_string(),
            true,
        ),
        (
            "a domain holding nothing but its own configuration",
            "baredom".to_string(),
            false,
        ),
    ];

    let mut acknowledgements: BTreeSet<String> = BTreeSet::new();
    for (case, domain, populated) in &rows {
        emulator.create_domain(domain, 90).await;
        if *populated {
            put_object_type(&emulator, domain, "Contact_Record").await;
            for first_name in ["Ada", "Grace"] {
                emulator
                    .create_profile(domain, json!({ "FirstName": first_name }))
                    .await;
            }
        }

        let (status, body) = emulator
            .send("DELETE", &format!("/domains/{domain}"), None)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DeleteDomain 200, got {status} {body:?}"
        );
        let message = acknowledgement(&body);
        assert_eq!(
            message, DELETE_ACKNOWLEDGEMENT,
            "case {case:?}: expected the fixed delete acknowledgement, got {message:?}"
        );
        assert_eq!(
            body.as_object().map(|members| members.len()),
            Some(1),
            "case {case:?}: expected the acknowledgement to be the whole payload, \
             got {body:?}"
        );
        acknowledgements.insert(message.to_string());

        // The acknowledgement is backed by the delete: the domain is gone, so reading it
        // is the domain-not-found refusal, which is a DIFFERENT sentence.
        let (status, read) = emulator
            .send("GET", &format!("/domains/{domain}"), None)
            .await;
        assert_eq!(
            (status, error_code(&read)),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected the deleted domain to read back absent, \
             got {status} {read:?}"
        );
    }

    assert_eq!(
        acknowledgements.len(),
        1,
        "expected every successful DeleteDomain to answer the same acknowledgement, got \
         {acknowledgements:?}"
    );
}

/// `DeleteProfileObjectType`'s acknowledgement, over a table whose rows differ along the
/// object type's name — each modelled bound of `typeName`, its leading-underscore form and
/// its hyphen-and-digit charset — and along the domain it is removed from.
#[tokio::test]
async fn every_successful_delete_profile_object_type_answers_one_fixed_acknowledgement() {
    let emulator = Emulator::new();
    for domain in ["ackobjdom", "otherobjdom"] {
        emulator.create_domain(domain, 30).await;
    }

    // (case, DomainName, ObjectTypeName)
    let rows: Vec<(&str, &str, String)> = vec![
        (
            "the shortest name the model allows",
            "ackobjdom",
            "A".to_string(),
        ),
        (
            "the longest name the model allows",
            "ackobjdom",
            format!("T{}", "y".repeat(MAX_OBJECT_TYPE_NAME - 1)),
        ),
        (
            "a leading-underscore name with hyphens and digits",
            "ackobjdom",
            "_Order-Type9".to_string(),
        ),
        (
            "a name in another domain of the same store",
            "otherobjdom",
            "Contact_Record".to_string(),
        ),
    ];

    let mut acknowledgements: BTreeSet<String> = BTreeSet::new();
    for (case, domain, name) in &rows {
        put_object_type(&emulator, domain, name).await;

        let (status, body) = delete_object_type(&emulator, domain, name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DeleteProfileObjectType 200, got {status} {body:?}"
        );
        let message = acknowledgement(&body);
        assert_eq!(
            message, DELETE_ACKNOWLEDGEMENT,
            "case {case:?}: expected the fixed delete acknowledgement, got {message:?}"
        );
        assert!(
            !message.contains(name.as_str()) && !message.contains(domain),
            "case {case:?}: expected an acknowledgement naming neither the object type \
             nor the domain, got {message:?}"
        );
        acknowledgements.insert(message.to_string());

        // Backed by the delete: the pair is gone, and the read of it is the
        // object-type-not-found refusal.
        let (status, read) = emulator
            .send("GET", &format!("/domains/{domain}/object-types/{name}"), None)
            .await;
        assert_eq!(
            (status, error_code(&read)),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected the deleted object type to read back absent, \
             got {status} {read:?}"
        );
    }

    assert_eq!(
        acknowledgements.len(),
        1,
        "expected every successful DeleteProfileObjectType to answer the same \
         acknowledgement, got {acknowledgements:?}"
    );
}

/// `MergeProfiles`' acknowledgement, over a table whose rows differ along how many
/// profiles the merge folds into the main one, what those profiles carry, and the domain
/// the merge runs in.
#[tokio::test]
async fn every_successful_merge_answers_one_fixed_acknowledgement() {
    let emulator = Emulator::new();
    for domain in ["ackmergedom", "othermergedom"] {
        emulator.create_domain(domain, 90).await;
    }

    // (case, DomainName, the main profile, the profiles merged into it)
    let rows: Vec<(&str, &str, Value, Vec<Value>)> = vec![
        (
            "one duplicate carrying one member",
            "ackmergedom",
            json!({ "FirstName": "Ada" }),
            vec![json!({ "LastName": "Lovelace" })],
        ),
        (
            "two duplicates carrying overlapping members",
            "ackmergedom",
            json!({ "FirstName": "Grace", "EmailAddress": "grace@example.invalid" }),
            vec![
                json!({ "FirstName": "G.", "PhoneNumber": "+15550100" }),
                json!({ "AccountNumber": "A-9", "Attributes": { "tier": "gold" } }),
            ],
        ),
        (
            "three duplicates, one of them carrying nothing but attributes",
            "ackmergedom",
            json!({ "AccountNumber": "A-1" }),
            vec![
                json!({ "Attributes": { "segment": "eu" } }),
                json!({ "BusinessName": "Analytical Engines" }),
                json!({ "LastName": "Babbage" }),
            ],
        ),
        (
            "a merge in another domain of the same store",
            "othermergedom",
            json!({ "FirstName": "Edsger" }),
            vec![json!({ "LastName": "Dijkstra" })],
        ),
    ];

    let mut acknowledgements: BTreeSet<String> = BTreeSet::new();
    for (case, domain, main, duplicates) in &rows {
        let main_id = emulator.create_profile(domain, main.clone()).await;
        let mut merged_ids: Vec<String> = Vec::with_capacity(duplicates.len());
        for duplicate in duplicates {
            merged_ids.push(emulator.create_profile(domain, duplicate.clone()).await);
        }

        let (status, body) = emulator
            .post(
                &format!("/domains/{domain}/profiles/objects/merge"),
                json!({ "MainProfileId": &main_id, "ProfileIdsToBeMerged": &merged_ids }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected MergeProfiles 200, got {status} {body:?}"
        );
        let message = acknowledgement(&body);
        assert_eq!(
            message, MERGE_ACKNOWLEDGEMENT,
            "case {case:?}: expected the fixed merge acknowledgement, got {message:?}"
        );
        assert!(
            !message.contains(main_id.as_str()) && !message.contains(domain),
            "case {case:?}: expected an acknowledgement naming neither the profile taken \
             nor the domain, got {message:?}"
        );
        acknowledgements.insert(message.to_string());

        // Backed by the merge: every profile folded in is gone, and the profile the merge
        // took is still there.
        for merged in &merged_ids {
            let (status, gone) = emulator.delete_profile(domain, merged).await;
            assert_eq!(
                (status, error_code(&gone)),
                (404, "ResourceNotFoundException"),
                "case {case:?}: expected the merged profile {merged} to be gone, \
                 got {status} {gone:?}"
            );
        }
        let (status, kept) = emulator
            .post(
                &format!("/domains/{domain}/batch-get-profiles"),
                json!({ "ProfileIds": [&main_id] }),
            )
            .await;
        let profiles = kept
            .get("Profiles")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            (status, profiles.len()),
            (200, 1),
            "case {case:?}: expected the main profile to still read back, \
             got {status} {kept:?}"
        );
    }

    assert_eq!(
        acknowledgements.len(),
        1,
        "expected every successful MergeProfiles to answer the same acknowledgement, got \
         {acknowledgements:?}"
    );
}
