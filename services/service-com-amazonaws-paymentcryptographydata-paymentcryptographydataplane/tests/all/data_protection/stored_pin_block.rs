// SPDX-License-Identifier: CC0-1.0

//! Verifying a PIN by COMPARING TWO PIN BLOCKS, end to end over the wire.
//!
//! The rule under test: the `StoredPinBlock` member of the modelled
//! `PinVerificationAttributes` verifies the PIN the request's own block carries — read
//! under the `EncryptionKeyIdentifier` key in the request's `PinBlockFormat` — against the
//! PIN a SECOND block carries, read under the `VerificationKeyIdentifier` key in that
//! block's own format. What is compared is the two PINs and not the two ciphertexts, so
//! equal PINs verify whichever ISO 9564 format and whichever PIN encryption key either
//! block was written under, and a stored block carrying any other PIN is the modelled
//! `VerificationFailedException` naming the PIN as the datum that failed.
//!
//! Three requirements come with that method rather than with the PIN block format, each
//! one a row below: both keys are PIN ENCRYPTION keys the stored block is read under, the
//! account number both blocks bind is required of the request whatever format its own
//! block is in, and no leg of the comparison is protected by a key derived per
//! transaction.
//!
//! Every case is one row of a table spanning the formats a stored block is written in and
//! the PIN lengths the published range admits, rather than the single pairing a recording
//! carried.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_paymentcryptographydata_paymentcryptographydataplane::ops::types::PIN_BLOCK_FORMAT_FOR_PIN_DATA_VALUES;

use super::{
    create_key, data, emulator, error_code, error_message, generate_verify, generated_pin_block,
    ibm3624_attributes, invalid_key_modes, invalid_key_usage, pin_block_formats,
    pin_encryption_key, stepped, string, verify_pin_data_body, Key, USAGE_IBM3624_PIN_VERIFICATION,
    USAGE_PIN_ENCRYPTION, USAGE_VISA_PIN_VERIFICATION, VERIFY_PIN_DATA_URI,
};

/// The ISO 9564 formats a STORED PIN block is written in, each with the `KeyAlgorithm` a
/// PIN encryption key must carry to read a block of it.
///
/// Source: the modelled `StoredPinBlockVerification$PinBlockFormat` — "Must be
/// `ISO_FORMAT_0`, `ISO_FORMAT_3`, or `ISO_FORMAT_4`" — read against
/// [`super::pin_block_formats`], which already owns the pairing of each format with its
/// cipher, so one table serves both.
fn stored_block_formats() -> Vec<(&'static str, &'static str)> {
    pin_block_formats()
        .into_iter()
        .filter(|(format, _)| *format != NO_ACCOUNT_NUMBER_FORMAT)
        .collect()
}

/// The one modelled `PinBlockFormatForPinData` value a stored block is NOT written in:
/// the format whose PIN field stands alone, binding no account number.
const NO_ACCOUNT_NUMBER_FORMAT: &str = "ISO_FORMAT_1";

/// The offsets the cases recover a PIN from, one per PIN length: both published bounds of
/// the PIN a block carries and one between them (`IntegerRangeBetween4And12`, range
/// 4..12), since an IBM 3624 offset is as long as the PIN it describes.
const OFFSETS: [&str; 3] = ["1357", "024680", "987654321098"];

/// The `Ibm3624PinFromOffset` generation attributes that recover one PIN from `offset`.
///
/// Two blocks generated from the SAME offset under the same IBM 3624 key carry the same
/// PIN, whichever key each block is encrypted under and whichever format it is written
/// in; two blocks generated from offsets that differ at a digit carry different PINs. That
/// is what gives each case below a stored block whose PIN is known to be the presented
/// one, or known not to be.
fn from_offset(offset: &str) -> Value {
    ibm3624_attributes("Ibm3624PinFromOffset", &[("PinOffset", json!(offset))])
}

/// The `StoredPinBlock` verification attributes naming one stored block and the format it
/// was written in.
fn stored_pin_block(encrypted_pin_block: &str, pin_block_format: &str) -> Value {
    json!({"StoredPinBlock": {
        "EncryptedPinBlock": encrypted_pin_block,
        "PinBlockFormat": pin_block_format,
    }})
}

/// The IBM 3624 PIN verification key every PIN below is recovered from an offset under:
/// one key, so the natural PIN its validation data computes to is the same for every
/// block, which is what makes two blocks of the same offset carry the same PIN.
async fn pin_source(router: &MultiServiceRouter) -> Key {
    create_key(
        router,
        "TDES_2KEY",
        USAGE_IBM3624_PIN_VERIFICATION,
        generate_verify(),
    )
    .await
}

#[tokio::test]
async fn a_stored_pin_block_verifies_the_pin_it_carries_whatever_either_block_was_written_under() {
    let router = emulator();
    let source = pin_source(&router).await;
    // Every ORDERED PAIR of the formats a stored block is written in: the presented block
    // is in the first, the stored block in the second, and the two formats differing is
    // exactly what the model admits — "It can differ from the PinBlockFormat value
    // specified in the VerifyPinData request"
    // (`StoredPinBlockVerification$PinBlockFormat`).
    for (presented_format, presented_algorithm) in stored_block_formats() {
        for (index, (stored_format, stored_algorithm)) in
            stored_block_formats().into_iter().enumerate()
        {
            // One PIN length per row, so the table spans the published range as well as
            // the format pairs.
            let offset = OFFSETS[index % OFFSETS.len()];
            let case =
                format!("{presented_format} against a stored {stored_format} block carrying a PIN of {} digits", offset.len());
            // The two PIN encryption keys: each block is read under its own, and they are
            // different keys of possibly different algorithms, so nothing about the
            // comparison can be the ciphertexts matching.
            let encryption = pin_encryption_key(&router, presented_algorithm).await;
            let verification = pin_encryption_key(&router, stored_algorithm).await;
            let presented = generated_pin_block(
                &router,
                &source.arn,
                &encryption.arn,
                from_offset(offset),
                presented_format,
                None,
            )
            .await;
            let stored = generated_pin_block(
                &router,
                &source.arn,
                &verification.arn,
                from_offset(offset),
                stored_format,
                None,
            )
            .await;

            let (status, parsed) = data(
                &router,
                VERIFY_PIN_DATA_URI,
                &verify_pin_data_body(
                    &verification.arn,
                    &encryption.arn,
                    stored_pin_block(&stored, stored_format),
                    presented_format,
                    &presented,
                ),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case}: the same PIN in both blocks must verify, got {status} {parsed}"
            );
            assert_eq!(
                (
                    string(&parsed, "VerificationKeyArn"),
                    string(&parsed, "VerificationKeyCheckValue"),
                    string(&parsed, "EncryptionKeyArn"),
                    string(&parsed, "EncryptionKeyCheckValue"),
                ),
                (
                    verification.arn.as_str(),
                    verification.key_check_value.as_str(),
                    encryption.arn.as_str(),
                    encryption.key_check_value.as_str(),
                ),
                "case {case}: the answer must come from the two keys it ran under, got {parsed}"
            );

            // A stored block of the same format under the same key carrying ANOTHER PIN:
            // one digit of the offset the PIN was recovered from is away, so the PIN the
            // issuer holds is not the presented one.
            let other = generated_pin_block(
                &router,
                &source.arn,
                &verification.arn,
                from_offset(&stepped(offset)),
                stored_format,
                None,
            )
            .await;
            let (status, parsed) = data(
                &router,
                VERIFY_PIN_DATA_URI,
                &verify_pin_data_body(
                    &verification.arn,
                    &encryption.arn,
                    stored_pin_block(&other, stored_format),
                    presented_format,
                    &presented,
                ),
            )
            .await;
            assert_eq!(
                (status, error_code(&parsed).as_str()),
                (400, "VerificationFailedException"),
                "case {case}: another PIN in the stored block must fail verification, got \
                 {status} {parsed}"
            );
            assert_eq!(
                string(&parsed, "Reason"),
                "INVALID_PIN",
                "case {case}: expected the PIN as the datum that failed, got {parsed}"
            );
            assert_eq!(
                string(&parsed, "Message"),
                "Pin block verification failed.",
                "case {case}: a failed PIN verification states its own class, got {parsed}"
            );
        }
    }
}

#[tokio::test]
async fn a_stored_block_in_a_format_that_binds_no_account_number_is_refused() {
    let router = emulator();
    // The format this case names is one the model really carries, so the refusal is of a
    // value a caller can send rather than of a name nothing uses.
    assert!(
        PIN_BLOCK_FORMAT_FOR_PIN_DATA_VALUES.contains(&NO_ACCOUNT_NUMBER_FORMAT),
        "{NO_ACCOUNT_NUMBER_FORMAT} must be a modelled PinBlockFormatForPinData value, the \
         catalog is {PIN_BLOCK_FORMAT_FOR_PIN_DATA_VALUES:?}"
    );
    let source = pin_source(&router).await;
    for (presented_format, algorithm) in stored_block_formats() {
        let encryption = pin_encryption_key(&router, algorithm).await;
        let verification = pin_encryption_key(&router, algorithm).await;
        let presented = generated_pin_block(
            &router,
            &source.arn,
            &encryption.arn,
            from_offset(OFFSETS[0]),
            presented_format,
            None,
        )
        .await;
        // A block the verification key really wrote, so the only thing wrong with the
        // request is the format the stored block is declared in.
        let stored = generated_pin_block(
            &router,
            &source.arn,
            &verification.arn,
            from_offset(OFFSETS[0]),
            presented_format,
            None,
        )
        .await;
        let (status, parsed) = data(
            &router,
            VERIFY_PIN_DATA_URI,
            &verify_pin_data_body(
                &verification.arn,
                &encryption.arn,
                stored_pin_block(&stored, NO_ACCOUNT_NUMBER_FORMAT),
                presented_format,
                &presented,
            ),
        )
        .await;
        let case = format!("a stored {NO_ACCOUNT_NUMBER_FORMAT} block against {presented_format}");
        assert_eq!(
            (status, error_code(&parsed).as_str()),
            (400, "ValidationException"),
            "case {case}: expected a 400 ValidationException, got {status} {parsed}"
        );
        assert_eq!(
            error_message(&parsed),
            format!(
                "PinBlockFormat {NO_ACCOUNT_NUMBER_FORMAT} is not valid for the StoredPinBlock \
                 verification method."
            ),
            "case {case}: expected the format the method does not admit, got {parsed}"
        );
    }
}

#[tokio::test]
async fn the_comparison_requires_an_account_number_whatever_the_request_block_binds() {
    let router = emulator();
    let source = pin_source(&router).await;
    // The one format whose own block binds no account number, so the format requires none
    // of the request and the METHOD is the only thing that can: "To use the StoredPinBlock
    // verification method, you must specify the PAN"
    // (`VerifyPinData$PrimaryAccountNumber`).
    let encryption = pin_encryption_key(&router, "TDES_2KEY").await;
    let verification = pin_encryption_key(&router, "TDES_2KEY").await;
    let presented = generated_pin_block(
        &router,
        &source.arn,
        &encryption.arn,
        from_offset(OFFSETS[0]),
        NO_ACCOUNT_NUMBER_FORMAT,
        None,
    )
    .await;
    let stored = generated_pin_block(
        &router,
        &source.arn,
        &verification.arn,
        from_offset(OFFSETS[0]),
        "ISO_FORMAT_0",
        None,
    )
    .await;
    let (status, parsed) = data(
        &router,
        VERIFY_PIN_DATA_URI,
        // The modelled `PrimaryAccountNumber` is OPTIONAL, so a request without one is a
        // request the model admits and the method's own requirement is what judges it.
        &json!({
            "VerificationKeyIdentifier": verification.arn,
            "EncryptionKeyIdentifier": encryption.arn,
            "VerificationAttributes": stored_pin_block(&stored, "ISO_FORMAT_0"),
            "PinBlockFormat": NO_ACCOUNT_NUMBER_FORMAT,
            "EncryptedPinBlock": presented,
        }),
    )
    .await;
    assert_eq!(
        (status, error_code(&parsed).as_str()),
        (400, "ValidationException"),
        "a comparison with no account number must be refused, got {status} {parsed}"
    );
    assert_eq!(
        error_message(&parsed),
        "PrimaryAccountNumber is required for the StoredPinBlock verification method.",
        "expected the account number the method requires, got {parsed}"
    );
}

#[tokio::test]
async fn the_comparison_admits_no_key_derived_per_transaction() {
    let router = emulator();
    let source = pin_source(&router).await;
    let encryption = pin_encryption_key(&router, "TDES_2KEY").await;
    let verification = pin_encryption_key(&router, "TDES_2KEY").await;
    let block = generated_pin_block(
        &router,
        &source.arn,
        &encryption.arn,
        from_offset(OFFSETS[0]),
        "ISO_FORMAT_0",
        None,
    )
    .await;
    let mut body = verify_pin_data_body(
        &verification.arn,
        &encryption.arn,
        stored_pin_block(&block, "ISO_FORMAT_0"),
        "ISO_FORMAT_0",
        &block,
    );
    // The modelled `DukptAttributes`: a key serial number and the derivation type its
    // block travels under. "You can't use DUKPT with this method"
    // (`StoredPinBlockVerification`), so the request is refused rather than served.
    if let Value::Object(target) = &mut body {
        target.insert(
            "DukptAttributes".to_string(),
            json!({
                "KeySerialNumber": "FFFF9876543210E00001",
                "DukptDerivationType": "TDES_2KEY",
            }),
        );
    }
    let (status, parsed) = data(&router, VERIFY_PIN_DATA_URI, &body).await;
    assert_eq!(
        (status, error_code(&parsed).as_str()),
        (400, "ValidationException"),
        "a comparison under a derived key must be refused, got {status} {parsed}"
    );
    assert_eq!(
        error_message(&parsed),
        "DukptAttributes is not valid for the StoredPinBlock verification method.",
        "expected the member the method does not admit, got {parsed}"
    );
}

#[tokio::test]
async fn the_stored_block_is_read_under_a_pin_encryption_key_that_may_decrypt() {
    let router = emulator();
    let source = pin_source(&router).await;
    let encryption = pin_encryption_key(&router, "TDES_2KEY").await;
    let block = generated_pin_block(
        &router,
        &source.arn,
        &encryption.arn,
        from_offset(OFFSETS[0]),
        "ISO_FORMAT_0",
        None,
    )
    .await;
    // "Both the VerificationKeyIdentifier and EncryptionKeyIdentifier must be PIN
    // Encryption Keys (PEKs)" (`StoredPinBlockVerification`), and reading the stored block
    // under one is that key's Decrypt mode: a key of another usage, and a PIN encryption
    // key that may only write a block, each name no key this comparison can run under.
    let wrong_usage = create_key(
        &router,
        "TDES_2KEY",
        USAGE_VISA_PIN_VERIFICATION,
        generate_verify(),
    )
    .await;
    let write_only = create_key(
        &router,
        "TDES_2KEY",
        USAGE_PIN_ENCRYPTION,
        json!({"Encrypt": true}),
    )
    .await;
    for (case, key, expected) in [
        (
            "a verification key that is not a PIN encryption key",
            &wrong_usage,
            invalid_key_usage(&wrong_usage.arn),
        ),
        (
            "a PIN encryption key that may not decrypt",
            &write_only,
            invalid_key_modes(&write_only.arn),
        ),
    ] {
        let (status, parsed) = data(
            &router,
            VERIFY_PIN_DATA_URI,
            &verify_pin_data_body(
                &key.arn,
                &encryption.arn,
                stored_pin_block(&block, "ISO_FORMAT_0"),
                "ISO_FORMAT_0",
                &block,
            ),
        )
        .await;
        assert_eq!(
            (status, error_code(&parsed).as_str()),
            (400, "ValidationException"),
            "case {case}: expected a 400 ValidationException, got {status} {parsed}"
        );
        assert_eq!(
            error_message(&parsed),
            expected,
            "case {case}: expected the refusal of that key, got {parsed}"
        );
    }
}
