// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a membership read reports once the segment definition it is
//! addressed by is gone.
//!
//! The rule under test: `DeleteSegmentDefinition` removes the definition it addressed, so
//! the membership read of that name — like the membership read of a name that was never
//! created — is `ResourceNotFoundException` (404) worded with the membership surface's own
//! fixed sentence, which names the resource KIND alone and interpolates no part of the
//! request into it, while the definitions the delete did not address still answer membership
//! from their criteria.
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees; the HTTP plumbing and the create helpers are this crate's one test harness,
//! in `tests/all/domain_profile_lifecycle.rs`.

use serde_json::{json, Value};

use crate::domain_profile_lifecycle::{error_code, error_message, Emulator};

/// The sentence the membership read refuses an absent segment definition with: the
/// service's fixed text for that resource kind, with no variable part. Written out here
/// rather than taken from the handler's own constant, so a change to the wording has to be
/// made in both places deliberately.
const NOT_FOUND_MESSAGE: &str = "Segment Definition not found.";

/// `GetSegmentMembership` over the wire:
/// `POST /domains/{DomainName}/segments/{SegmentDefinitionName}/membership`.
async fn membership(
    emulator: &Emulator,
    domain: &str,
    name: &str,
    profile_ids: &[&str],
) -> (u16, Value) {
    emulator
        .post(
            &format!("/domains/{domain}/segments/{name}/membership"),
            json!({ "ProfileIds": profile_ids }),
        )
        .await
}

/// `CreateSegmentDefinition` over the wire:
/// `POST /domains/{DomainName}/segment-definitions/{SegmentDefinitionName}`.
async fn create(emulator: &Emulator, domain: &str, name: &str, body: Value) -> (u16, Value) {
    emulator
        .post(&format!("/domains/{domain}/segment-definitions/{name}"), body)
        .await
}

/// `DeleteSegmentDefinition` over the wire:
/// `DELETE /domains/{DomainName}/segment-definitions/{SegmentDefinitionName}`.
async fn delete(emulator: &Emulator, domain: &str, name: &str) -> (u16, Value) {
    emulator
        .send(
            "DELETE",
            &format!("/domains/{domain}/segment-definitions/{name}"),
            None,
        )
        .await
}

/// Criteria a profile named Ada satisfies: one group over one profile attribute.
fn criteria_on_last_name(value: &str) -> Value {
    json!({
        "Include": "ALL",
        "Groups": [{
            "Type": "ALL",
            "SourceType": "ALL",
            "Dimensions": [{ "ProfileAttributes": {
                "LastName": { "DimensionType": "INCLUSIVE", "Values": [value] },
            }}],
        }],
    })
}

/// The names the rule is asserted over, each a distinct row along what the service lets a
/// `{SegmentDefinitionName}` label be: `name` is `@length(min: 1, max: 64)` with
/// `@pattern ^[a-zA-Z0-9_-]+$` (`GetSegmentMembershipRequest$SegmentDefinitionName`), so the
/// rows carry both published bounds beside the ordinary spellings, and the criteria differ
/// between the segment-group structure and a SQL query.
fn deletable_definitions() -> Vec<(&'static str, String, Value)> {
    vec![
        (
            "a classic definition on a profile attribute",
            "Loyal_Customers".to_string(),
            json!({
                "DisplayName": "Loyal customers",
                "SegmentGroups": criteria_on_last_name("Lovelace"),
            }),
        ),
        (
            "an enhanced definition built from a SQL query",
            "sql-segment".to_string(),
            json!({
                "DisplayName": "Everyone the query returns",
                "SegmentSqlQuery": "select profile_id from profiles",
            }),
        ),
        (
            "the shortest name the model admits",
            "S".to_string(),
            json!({
                "DisplayName": "one character",
                "SegmentGroups": criteria_on_last_name("Turing"),
            }),
        ),
        (
            "the longest name the model admits",
            "s".repeat(64),
            json!({
                "DisplayName": "sixty-four characters",
                "SegmentGroups": criteria_on_last_name("Hopper"),
            }),
        ),
    ]
}

/// A domain holding one profile and every definition above, returning the profile's id.
async fn given_domain(emulator: &Emulator, domain: &str) -> String {
    emulator.create_domain(domain, 90).await;
    let profile_id = emulator
        .create_profile(
            domain,
            json!({ "FirstName": "Ada", "LastName": "Lovelace" }),
        )
        .await;
    for (case, name, body) in deletable_definitions() {
        let (status, created) = create(emulator, domain, &name, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateSegmentDefinition 200, got {status} {created:?}"
        );
    }
    profile_id
}

/// RULE: once the definition is deleted, the membership read of that name reports the absent
/// resource — 404 `ResourceNotFoundException` with the membership surface's fixed sentence —
/// and the definitions the delete did not address still answer membership from their
/// criteria.
#[tokio::test]
async fn membership_of_a_deleted_definition_is_not_found() {
    let names: Vec<String> = deletable_definitions()
        .into_iter()
        .map(|(_, name, _)| name)
        .collect();

    // One domain per row, so each row deletes a DIFFERENT definition out of a domain that
    // holds all of them.
    for (index, (case, deleted, _)) in deletable_definitions().into_iter().enumerate() {
        let emulator = Emulator::new();
        let domain = format!("memdeldom{index}");
        let profile_id = given_domain(&emulator, &domain).await;
        let requested = [profile_id.as_str()];

        // Before the delete the definition answers the read, so what the row proves is the
        // delete and not a definition that never worked.
        let (status, body) = membership(&emulator, &domain, &deleted, &requested).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetSegmentMembership 200 before the delete, \
             got {status} {body:?}"
        );

        let (status, body) = delete(&emulator, &domain, &deleted).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DeleteSegmentDefinition 200, got {status} {body:?}"
        );

        let (status, refused) = membership(&emulator, &domain, &deleted, &requested).await;
        assert_eq!(
            (status, error_code(&refused)),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected GetSegmentMembership 404 ResourceNotFoundException, \
             got {status} {refused:?}"
        );
        assert_eq!(
            error_message(&refused),
            NOT_FOUND_MESSAGE,
            "case {case:?}: expected {NOT_FOUND_MESSAGE:?}, got {:?}",
            error_message(&refused)
        );

        for name in names.iter().filter(|name| **name != deleted) {
            let (status, body) = membership(&emulator, &domain, name, &requested).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected {name} to still answer membership, \
                 got {status} {body:?}"
            );
        }
    }
}

/// RULE: the delete frees the name, so a membership read of it answers again once a
/// definition of that name is created — from the criteria the LAST create carried, not the
/// ones the delete removed — and reports the absent resource in between.
#[tokio::test]
async fn membership_after_a_re_create_reads_the_new_definition() {
    let emulator = Emulator::new();
    let profile_id = given_domain(&emulator, "memrecreate").await;
    let requested = [profile_id.as_str()];

    /// The `QueryResult` reported for the first requested profile, or `None` when the
    /// answer carries no result for it.
    fn query_result(body: &Value) -> Option<&str> {
        body.get("Profiles")
            .and_then(Value::as_array)
            .and_then(|profiles| profiles.first())
            .and_then(|entry| entry.get("QueryResult"))
            .and_then(Value::as_str)
    }

    // The seeded definition of this name selects the stored profile, so each row's answer
    // can only come from the criteria that row created.
    let (status, body) = membership(&emulator, "memrecreate", "Loyal_Customers", &requested).await;
    assert_eq!(
        (status, query_result(&body)),
        (200, Some("PRESENT")),
        "case \"the seeded definition\": expected PRESENT, got {status} {body:?}"
    );

    for (case, criteria, expected) in [
        ("criteria no stored profile satisfies", "Turing", "ABSENT"),
        (
            "criteria the stored profile satisfies again",
            "Lovelace",
            "PRESENT",
        ),
    ] {
        let (status, body) = delete(&emulator, "memrecreate", "Loyal_Customers").await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DeleteSegmentDefinition 200, got {status} {body:?}"
        );

        // Between the delete and the next create the name resolves to nothing at all.
        let (status, refused) =
            membership(&emulator, "memrecreate", "Loyal_Customers", &requested).await;
        assert_eq!(
            (status, error_code(&refused), error_message(&refused)),
            (404, "ResourceNotFoundException", NOT_FOUND_MESSAGE),
            "case {case:?}: expected 404 ResourceNotFoundException {NOT_FOUND_MESSAGE:?}, \
             got {status} {refused:?}"
        );

        let (status, created) = create(
            &emulator,
            "memrecreate",
            "Loyal_Customers",
            json!({
                "DisplayName": "created again",
                "SegmentGroups": criteria_on_last_name(criteria),
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the re-create to be 200, got {status} {created:?}"
        );

        let (status, body) =
            membership(&emulator, "memrecreate", "Loyal_Customers", &requested).await;
        assert_eq!(
            (status, query_result(&body)),
            (200, Some(expected)),
            "case {case:?}: expected QueryResult {expected:?}, got {status} {body:?}"
        );
    }
}
