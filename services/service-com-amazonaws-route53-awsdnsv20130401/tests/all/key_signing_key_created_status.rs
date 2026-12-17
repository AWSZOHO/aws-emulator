// SPDX-License-Identifier: CC0-1.0

//! RULE: a status a `CreateKeySigningKey` request ASKS a new key to be created in that is
//! not one a key can be created in is refused in terms of that request — the status it
//! sent and the statuses the operation accepts — rather than with the error shape's own
//! documentation sentence, which is about a key ANOTHER request left in error.
//!
//! `CreateKeySigningKeyRequest$Status` is "a string specifying the initial status of the
//! key-signing key (KSK). You can set the value to ACTIVE or INACTIVE"
//! (`smithy_query(query="doc",shape="CreateKeySigningKeyRequest",member="Status")`), and
//! the operation models `InvalidKeySigningKeyStatus` (HTTP 400) for a status it cannot
//! use. The shape's documentation — "The key-signing key (KSK) status isn't valid or
//! another KSK has the status INTERNAL_FAILURE." — describes the error CLASS, and it
//! sends an operator looking at other keys instead of at the field it sent; the refusal
//! of a value the request chose states that value and the two it may choose from.
//!
//! The rows span what the rule generalises over: a status of another value set the model
//! declares, one in the wrong case, one that is a status a key can REACH but not be
//! created in, and one that resembles neither — each inside `SigningKeyStatus`'s own
//! length facets, so every row reaches the handler rather than the request schema
//! (`request_schema_facets` owns that half). The control row is the other half: a status
//! the operation accepts creates the key.
//!
//! The harness comes from `key_signing_keys`, so every request goes through the same
//! router and the same KMS-backed key material the sibling suites use.

use super::hosted_zone_records::create_zone_ok;
use super::key_signing_keys::{create_ksk, create_signing_kms_key, emulator};

/// The modelled error a status this operation cannot use is refused with.
const INVALID_STATUS: &str = "InvalidKeySigningKeyStatus";

/// The sentence the error SHAPE documents, which answers the condition no request field
/// chose and must not answer this one.
const SHAPE_DOCUMENTATION: &str =
    "The key-signing key (KSK) status isn't valid or another KSK has the status \
     INTERNAL_FAILURE.";

#[tokio::test]
async fn a_status_a_key_cannot_be_created_in_is_refused_in_the_requests_own_terms() {
    let router = emulator();
    let zone = create_zone_ok(&router, "ksk-status.example.com", "ref-ksk-status").await;
    let kms_arn = create_signing_kms_key(&router, "the status suite").await;

    // Each status is 5..150 characters, which is what `SigningKeyStatus` admits, so the
    // handler is what refuses them.
    let rows = [
        ("a status of the key's own value set that no create may ask for", "DELETING"),
        ("the status a failed key carries", "INTERNAL_FAILURE"),
        ("an accepted status in the wrong case", "active"),
        ("a status one character short of an accepted one", "ACTIV"),
        ("a status that resembles none of them", "ENABLED"),
    ];

    for (case, status) in rows {
        let reply = create_ksk(&router, &zone, "ksk_status", status, &kms_arn).await;
        assert_eq!(
            (reply.status, reply.error_code()),
            (400, INVALID_STATUS),
            "case {case:?}: expected 400 {INVALID_STATUS}, got {} with body {}",
            reply.status,
            reply.body
        );
        let expected = format!(
            "Key Signing Key cannot be created with status: '{status}'. Please use either \
             ACTIVE or INACTIVE."
        );
        let message = reply.first("Error/Message").unwrap_or_default();
        assert_eq!(
            message, expected,
            "case {case:?}: expected the refusal to state the status it sent and the \
             statuses it may send, got {message:?}"
        );
        assert_ne!(
            message, SHAPE_DOCUMENTATION,
            "case {case:?}: the shape's documentation sentence is about another condition"
        );
    }
}

#[tokio::test]
async fn a_status_the_operation_accepts_creates_the_key() {
    // The other half of the rule: only a status outside the accepted pair is refused.
    let router = emulator();
    let zone = create_zone_ok(&router, "ksk-accepted.example.com", "ref-ksk-accepted").await;

    for (index, status) in ["ACTIVE", "INACTIVE"].into_iter().enumerate() {
        // A key publishes the public half of ONE customer managed key, so each row names
        // a key of its own.
        let kms_arn = create_signing_kms_key(&router, status).await;
        let reply = create_ksk(
            &router,
            &zone,
            &format!("ksk_accepted_{index}"),
            status,
            &kms_arn,
        )
        .await;
        assert_eq!(
            reply.status, 201,
            "case {status:?}: an accepted status must create the key, got {} with body {}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.first("KeySigningKey/Status"),
            Some(status),
            "case {status:?}: the key must carry the status the request asked for; body {}",
            reply.body
        );
    }
}
