// SPDX-License-Identifier: CC0-1.0

//! The SHAPE of the ciphertext a symmetric encryption KMS key answers with, driven
//! end-to-end over the wire through the shared [`super::harness`].
//!
//! # The rule
//!
//! A KMS ciphertext is an OPAQUE envelope of one shape, whatever produced it: every
//! `CiphertextBlob` this service answers with opens with the same fixed signature
//! ([`ENVELOPE_SIGNATURE`]), stays inside `CiphertextType`'s modelled length bound
//! (`smithy_query(query="shape",shape="CiphertextType")`, blob `@length(1, 6144)`), carries
//! nothing a reader can recover the sealing key's identity from — neither its key id nor its
//! key ARN appears in the bytes — and repeats on no two sealings of the same plaintext. The
//! blob is real ciphertext rather than decoration: it opens again through `Decrypt`, and it
//! opens only intact, so altering any byte of the envelope's head refuses the open.
//!
//! The concrete bytes are per-run and are asserted on by NO row here: what each row asserts
//! is the shape.
//!
//! The rows differ along what the rule generalises over: which operation produced the blob,
//! how large the plaintext behind it is, and whether an encryption context is bound into it.

use serde_json::{json, Value};

use super::harness::{b64, call, contains, create_key, ok, router, text, unb64, REGION};

/// The bytes every KMS ciphertext opens with: the recorded KMS ciphertexts of the wire
/// corpus all carry this five-byte signature — the format version, the ciphertext type and
/// the length of the key-material region behind it — and nothing of one run's ciphertext
/// beside it, which is why it is the one thing a client can recognise a stored blob by.
const ENVELOPE_SIGNATURE: [u8; 5] = [0x01, 0x02, 0x02, 0x00, 0x78];

/// The fewest bytes an envelope can be: the signature, the region its length field states,
/// and the AEAD tag of a zero-length body.
const SMALLEST_ENVELOPE: usize = ENVELOPE_SIGNATURE.len() + 0x78 + 16;

/// `CiphertextType`'s modelled maximum, which every blob this service answers with has to
/// fit inside (`smithy_query(query="shape",shape="CiphertextType")`).
const LARGEST_CIPHERTEXT: usize = 6144;

/// The largest plaintext `Encrypt` takes (`PlaintextType`, `@length(1, 4096)` —
/// `smithy_query(query="shape",shape="PlaintextType")`), which is the row that puts the
/// envelope nearest the ciphertext bound.
const LARGEST_PLAINTEXT: usize = 4096;

/// Assert the shape of one answered blob: the signature, the modelled bound, and that the
/// sealing key's identifiers are nowhere in it.
fn assert_envelope_shape(case: &str, blob: &[u8], key_id: &str, key_arn: &str) {
    assert!(
        blob.starts_with(&ENVELOPE_SIGNATURE),
        "case {case}: expected the envelope signature {ENVELOPE_SIGNATURE:02x?}, got {:02x?}",
        &blob[..blob.len().min(ENVELOPE_SIGNATURE.len())]
    );
    assert!(
        (SMALLEST_ENVELOPE..=LARGEST_CIPHERTEXT).contains(&blob.len()),
        "case {case}: expected between {SMALLEST_ENVELOPE} and {LARGEST_CIPHERTEXT} bytes, \
         got {}",
        blob.len()
    );
    for (what, identifier) in [("key id", key_id), ("key ARN", key_arn)] {
        assert!(
            !contains(blob, identifier.as_bytes()),
            "case {case}: the envelope must disclose no key identity, but it carries the \
             {what} {identifier}"
        );
    }
}

/// Every blob this service seals carries the envelope's shape, whichever operation produced
/// it and whatever it sealed — and the blob `Encrypt` answers opens again through `Decrypt`.
#[tokio::test]
async fn every_sealed_ciphertext_carries_the_envelope_shape() {
    let router = router();
    let created = create_key(&router, &json!({"Description": "envelope shape"})).await;
    let key_id = text("setup", &created, "KeyId");
    let key_arn = text("setup", &created, "Arn");
    let context = json!({"app": "demo"});

    // (case, operation, request, the member the blob arrives in)
    let rows: Vec<(String, &str, Value, &str)> = vec![
        (
            "Encrypt of one byte".to_string(),
            "Encrypt",
            json!({"KeyId": key_id, "Plaintext": b64(b"x")}),
            "CiphertextBlob",
        ),
        (
            "Encrypt under an encryption context".to_string(),
            "Encrypt",
            json!({"KeyId": key_id, "Plaintext": b64(b"sixteen bytes!!!"),
                   "EncryptionContext": context}),
            "CiphertextBlob",
        ),
        (
            format!("Encrypt of the largest plaintext, {LARGEST_PLAINTEXT} bytes"),
            "Encrypt",
            json!({"KeyId": key_id, "Plaintext": b64(&vec![b'p'; LARGEST_PLAINTEXT])}),
            "CiphertextBlob",
        ),
        (
            "GenerateDataKey".to_string(),
            "GenerateDataKey",
            json!({"KeyId": key_id, "KeySpec": "AES_256"}),
            "CiphertextBlob",
        ),
        (
            "GenerateDataKeyWithoutPlaintext".to_string(),
            "GenerateDataKeyWithoutPlaintext",
            json!({"KeyId": key_id, "KeySpec": "AES_128"}),
            "CiphertextBlob",
        ),
        (
            "GenerateDataKeyPair".to_string(),
            "GenerateDataKeyPair",
            json!({"KeyId": key_id, "KeyPairSpec": "ECC_NIST_P256"}),
            "PrivateKeyCiphertextBlob",
        ),
    ];

    for (case, operation, request, member) in rows {
        let answer = ok(&router, operation, &request).await;
        let blob = unb64(&case, &answer, member);
        assert_envelope_shape(&case, &blob, &key_id, &key_arn);
    }

    // The blob is the ciphertext of what was sealed, not an ornament: the same bytes open
    // again, under the same encryption context.
    let plaintext = b"round trip".to_vec();
    let sealed = ok(
        &router,
        "Encrypt",
        &json!({"KeyId": key_id, "Plaintext": b64(&plaintext),
                "EncryptionContext": context}),
    )
    .await;
    let blob = unb64("round trip", &sealed, "CiphertextBlob");
    assert!(
        !contains(&blob, &plaintext),
        "case round trip: the envelope must not carry the plaintext it sealed"
    );
    let opened = ok(
        &router,
        "Decrypt",
        &json!({"CiphertextBlob": b64(&blob), "EncryptionContext": context}),
    )
    .await;
    assert_eq!(
        unb64("round trip", &opened, "Plaintext"),
        plaintext,
        "case round trip: Decrypt must answer the plaintext the envelope sealed"
    );
    assert_eq!(
        opened["KeyId"], json!(key_arn),
        "case round trip: Decrypt must name the key that sealed the envelope, got {opened}"
    );
}

/// Two sealings of the same plaintext, under the same key and encryption context, answer
/// different envelopes — so a ciphertext is no function of its plaintext.
#[tokio::test]
async fn no_two_sealings_answer_the_same_envelope() {
    let router = router();
    let key_id = text(
        "setup",
        &create_key(&router, &json!({"Description": "unique envelopes"})).await,
        "KeyId",
    );
    let request = json!({"KeyId": key_id, "Plaintext": b64(b"the same plaintext")});

    let first = unb64("first", &ok(&router, "Encrypt", &request).await, "CiphertextBlob");
    let second = unb64("second", &ok(&router, "Encrypt", &request).await, "CiphertextBlob");
    assert_eq!(
        first.len(),
        second.len(),
        "case two sealings: expected one plaintext to seal to one length, got {} and {}",
        first.len(),
        second.len()
    );
    assert_ne!(
        first, second,
        "case two sealings: expected two different envelopes for one plaintext"
    );
    // The difference is not only in the sealed body: the HEAD of the envelope differs too,
    // past the signature every ciphertext shares.
    assert_ne!(
        first[..SMALLEST_ENVELOPE - 16],
        second[..SMALLEST_ENVELOPE - 16],
        "case two sealings: expected the envelope heads to differ as well"
    );
}

/// The whole envelope is authenticated, not only its body: a ciphertext with any byte of
/// its head altered does not open, whichever part of the head it is.
#[tokio::test]
async fn an_altered_envelope_head_refuses_the_open() {
    let router = router();
    let key_id = text(
        "setup",
        &create_key(&router, &json!({"Description": "authenticated head"})).await,
        "KeyId",
    );
    let sealed = ok(
        &router,
        "Encrypt",
        &json!({"KeyId": key_id, "Plaintext": b64(b"authenticated")}),
    )
    .await;
    let blob = unb64("setup", &sealed, "CiphertextBlob");

    // The rows are the offsets of each part of the head: the signature, and each field of
    // the region behind it.
    let rows: [(&str, usize); 4] = [
        ("the signature", 1),
        ("the key handle", ENVELOPE_SIGNATURE.len()),
        ("the material handle", ENVELOPE_SIGNATURE.len() + 32),
        ("the sealing randomness", ENVELOPE_SIGNATURE.len() + 96),
    ];
    for (case, offset) in rows {
        let mut altered = blob.clone();
        altered[offset] ^= 0x01;
        let (status, payload) = call(
            &router,
            REGION,
            "Decrypt",
            &json!({"CiphertextBlob": b64(&altered)}),
        )
        .await;
        assert_ne!(
            status, 200,
            "case {case} altered: expected the open to be refused, got {status} with {payload}"
        );
    }
}
