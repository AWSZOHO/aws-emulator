// SPDX-License-Identifier: CC0-1.0

//! RULE: the ZONE half of a key-signing key's address is resolved before the rest of the
//! request is held to its shape — so a key-addressed request naming a zone that does not
//! exist is told THAT (`NoSuchKeySigningKey`, HTTP 404, naming the zone), whatever its
//! `Name` looks like.
//!
//! The three operations addressed by `(HostedZoneId, Name)` — the activate, the deactivate
//! and the delete — resolve that address in order, and each step answers what it finds:
//!
//! 1. the zone id's own shape — a value outside `ResourceId`'s `@length 0..32` is a fault of
//!    the request (`InvalidInput`, HTTP 400, stating the field that identifier type is
//!    reported at; `identifier_field_tokens` owns that rule);
//! 2. the ZONE — an id no zone of the account carries is `NoSuchKeySigningKey` (404) stating
//!    the one sentence this service reports an unknown zone with, whatever the name is;
//! 3. the key's `Name` — held to `SigningKeyName`'s `@length 3..128`
//!    (`smithy_query(query="shape",shape="SigningKeyName")`) only once the zone resolved;
//! 4. the KEY — a name the zone carries no key for is `NoSuchKeySigningKey` (404) naming the
//!    name.
//!
//! The rows span what the rule generalises over: the operation (all three), the name's own
//! form (below the modelled minimum, above its maximum, and a well-formed name), and whether
//! the zone exists — which is what decides whether step 2 or step 3 answers.
//!
//! The harness, the KMS key and the key creation come from the suites that own them.

use smithy_server_runtime::MultiServiceRouter;

use crate::hosted_zone_records::{call, create_zone_ok, Reply};
use crate::key_signing_keys::{create_ksk_ok, create_signing_kms_key, emulator};
use crate::refusal_message_rules::message_of;
use crate::zone_refusal_messages::missing_zone_message;

/// The error class every key-addressed operation reports a missing key — or a missing zone —
/// under: the 404 each of them declares
/// (`smithy_query(query="operation",operation="ActivateKeySigningKey,DeactivateKeySigningKey,\
/// DeleteKeySigningKey")`).
const NO_SUCH_KEY: &str = "NoSuchKeySigningKey";

/// The one input error this service's model declares, which a fault of the request earns.
const INVALID_INPUT: &str = "InvalidInput";

/// The status every key-signing key is created with here. Only the ADDRESS is under test, so
/// the key's own status never matters.
const INACTIVE: &str = "INACTIVE";

/// The sentence a key-addressed operation reports a name that names no key of the addressed
/// zone with (`crate::state::signing_key::no_such_key_signing_key`).
fn missing_key_message(name: &str) -> String {
    format!("The Key Signing Key with name '{name}', could not be found.")
}

/// One key-addressed call, by the method and URI its modelled `@http` route publishes.
struct Addressed {
    operation: &'static str,
    method: &'static str,
    /// The path, with the two labels filled in by [`Addressed::call`].
    path: fn(&str, &str) -> String,
}

impl Addressed {
    /// Every operation whose route addresses a key by both halves of its address.
    fn all() -> [Self; 3] {
        [
            Addressed {
                operation: "ActivateKeySigningKey",
                method: "POST",
                path: |zone, name| format!("/2013-04-01/keysigningkey/{zone}/{name}/activate"),
            },
            Addressed {
                operation: "DeactivateKeySigningKey",
                method: "POST",
                path: |zone, name| format!("/2013-04-01/keysigningkey/{zone}/{name}/deactivate"),
            },
            Addressed {
                operation: "DeleteKeySigningKey",
                method: "DELETE",
                path: |zone, name| format!("/2013-04-01/keysigningkey/{zone}/{name}"),
            },
        ]
    }

    async fn call(&self, router: &MultiServiceRouter, zone: &str, name: &str) -> Reply {
        call(router, self.method, &(self.path)(zone, name), "").await
    }
}

/// A name of `length` characters, built from the forms `KeySigningKey$Name` allows ("Name
/// can include numbers, letters, and underscores (_)",
/// `smithy_query(query="doc",shape="KeySigningKey",member="Name")`).
fn name_of(length: usize) -> String {
    "k".repeat(length)
}

/// Every name the rows drive: two below `SigningKeyName`'s modelled minimum, one past its
/// maximum, and one well-formed name that simply names no key.
fn names() -> [(&'static str, String); 4] {
    [
        ("one character short of the modelled minimum", name_of(2)),
        ("a single character", name_of(1)),
        ("one character past the modelled maximum", name_of(129)),
        (
            "a well-formed name that names no key",
            "ksk_absent".to_string(),
        ),
    ]
}

#[tokio::test]
async fn a_zone_that_does_not_exist_is_reported_whatever_the_name_is() {
    // Step 2 of the address: the zone half is resolved first, so a zone id within its own
    // modelled bound that names no zone of the account is reported as the missing zone —
    // whatever the name looks like, including a name the model's own bounds would refuse.
    let router = emulator();
    let unknown_zone = "Z1D633PJN98FT9";

    for addressed in Addressed::all() {
        let operation = addressed.operation;
        for (named, name) in names() {
            let case = format!("{operation}: {named}");
            let reply = addressed.call(&router, unknown_zone, &name).await;
            assert_eq!(
                (reply.status, reply.error_code()),
                (404, NO_SUCH_KEY),
                "case {case:?}: expected 404 {NO_SUCH_KEY}, got body {}",
                reply.body
            );
            assert_eq!(
                message_of(&reply, &case),
                missing_zone_message(unknown_zone),
                "case {case:?}: expected the missing-zone sentence"
            );
        }
    }
}

#[tokio::test]
async fn a_zone_that_exists_holds_the_name_to_its_own_bound() {
    // Steps 3 and 4: once the zone resolved, the name is held to `SigningKeyName`'s modelled
    // bounds — a value outside them is a fault of the request — and a well-formed name the
    // zone carries no key for is the missing key.
    let router = emulator();

    for addressed in Addressed::all() {
        let operation = addressed.operation;
        // One zone per operation, each holding one key: a zone bounds how many keys it may
        // carry, and the delete takes its key away, so the rows of one operation cannot
        // disturb another's.
        let zone = create_zone_ok(
            &router,
            &format!("{}.example.com", operation.to_lowercase()),
            &format!("ref-{operation}"),
        )
        .await;
        let kms_arn = create_signing_kms_key(&router, operation).await;
        create_ksk_ok(&router, "the fixture key", &zone, "ksk_one", INACTIVE, &kms_arn).await;

        for (named, name) in names() {
            let case = format!("{operation}: {named}");
            let reply = addressed.call(&router, &zone, &name).await;
            // A name inside the modelled bounds reaches the key lookup; one outside them is
            // the request's own fault, stated at the member the clause names.
            let modelled = (3..=128).contains(&name.chars().count());
            if modelled {
                assert_eq!(
                    (reply.status, reply.error_code()),
                    (404, NO_SUCH_KEY),
                    "case {case:?}: expected 404 {NO_SUCH_KEY}, got body {}",
                    reply.body
                );
                assert_eq!(
                    message_of(&reply, &case),
                    missing_key_message(&name),
                    "case {case:?}: expected the missing-key sentence"
                );
            } else {
                assert_eq!(
                    (reply.status, reply.error_code()),
                    (400, INVALID_INPUT),
                    "case {case:?}: expected 400 {INVALID_INPUT}, got body {}",
                    reply.body
                );
                let message = message_of(&reply, &case);
                assert!(
                    message.contains("at 'name'") && message.contains("Member must have length"),
                    "case {case:?}: expected the name's own constraint clause, got {message:?}"
                );
            }
        }

        // The control: the key this zone holds is still addressable — so nothing above is
        // answered by refusing every name.
        let served = addressed.call(&router, &zone, "ksk_one").await;
        assert_eq!(
            served.status, 200,
            "case {operation:?}: a key of the zone must still be addressable, got {} with \
             body {}",
            served.status, served.body
        );
    }
}

#[tokio::test]
async fn a_request_that_breaks_a_rule_about_its_zone_id_is_still_a_request_fault() {
    // Step 1, which comes before the zone lookup: a zone id past `ResourceId`'s modelled
    // maximum is a fault of the request's own shape, and is refused as one — at the field
    // that identifier type is reported at — even when the name is outside its own bounds too.
    let router = emulator();
    let over_long_zone = "Z".repeat(33);

    for addressed in Addressed::all() {
        let operation = addressed.operation;
        for (case, name) in [
            ("with a well-formed name", "ksk_one".to_string()),
            ("with a name below the modelled minimum", name_of(2)),
        ] {
            let reply = addressed.call(&router, &over_long_zone, &name).await;
            let case = format!("{operation}: an over-long zone id {case}");
            assert_eq!(
                (reply.status, reply.error_code()),
                (400, INVALID_INPUT),
                "case {case:?}: expected 400 {INVALID_INPUT}, got body {}",
                reply.body
            );
            let message = message_of(&reply, &case);
            assert!(
                message.contains("at 'resourceId'")
                    && message.contains("Member must have length less than or equal to 32"),
                "case {case:?}: expected the zone id's own constraint clause, got {message:?}"
            );
        }
    }
}
