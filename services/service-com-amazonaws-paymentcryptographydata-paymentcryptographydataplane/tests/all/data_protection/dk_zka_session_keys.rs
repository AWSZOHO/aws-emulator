// SPDX-License-Identifier: CC0-1.0

//! The DK (ZKA) session key derivation, end to end over the wire: `EncryptData` and
//! `DecryptData` with the `ZkaEncrypt` / `ZkaDecrypt` attribute sets, `GenerateMac` and
//! `VerifyMac` with `ZkaGenerate` / `ZkaVerify`, and `TranslatePinData` with
//! `IncomingZkaAttributes` / `OutgoingZkaAttributes`.
//!
//! The rule under test: a DK (ZKA) key is never used on the data itself — each call
//! derives a session key from that master key and ONE random value, drawn by the service
//! where the request names none and answered in the operation's `RandomValue`, so the
//! party holding the same master key and the same random value reproduces the same key.
//! That is what makes every one of these answers checkable: a `DecryptData` under the
//! random value an `EncryptData` answered with returns the plaintext, a `VerifyMac` under
//! the random value a `GenerateMac` answered with accepts that MAC, a PIN block
//! translated into a derived key reads back under the random value the translation
//! answered — and a DIFFERENT random value does none of those, because it is a different
//! key.
//!
//! Each case is one row of a table spanning what the rule generalises over: the whole
//! modelled `ZkaEncryptionMode` and `ZkaMacAlgorithm` catalogs, a random value the caller
//! sent and one the service drew, data of one, two and three cipher blocks, both
//! published bounds of the PIN a block carries, and each `KeyAlgorithm` and mode of use a
//! DK (ZKA) key has to carry or be refused for.
//!
//! The master key these cases work with is created through the control plane's own
//! `CreateKey` as a `TDES_2KEY` key that may DERIVE keys, which is what the derivation
//! requires of one ("`KeyAlgorithm` set to `TDES_2KEY`, and `KeyModesOfUse` set to
//! `DeriveKey`", each of the three operations' own documentation). The `KeyUsage` that
//! documentation also names is not a value the control plane's modelled `KeyUsage`
//! catalog carries, so no key in this emulator can hold it and none of these cases asks
//! for it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_paymentcryptographydata_paymentcryptographydataplane::ops::types::{
    ZKA_ENCRYPTION_MODE_VALUES, ZKA_MAC_ALGORITHM_VALUES,
};

use super::{
    create_key, data, decrypt_uri, derive_key, emulator, encrypt_decrypt, encrypt_uri, error_code,
    error_message, generate_verify, generated_pin_block, hex_data, invalid_key_modes, ok_data,
    pin_encryption_key, string, translation_attributes, visa_pin, Key,
    TRANSLATE_PIN_DATA_URI, USAGE_BASE_DERIVATION, USAGE_VISA_PIN_VERIFICATION,
};

/// `POST /mac/generate`, the URI the model binds `GenerateMac` to.
const GENERATE_MAC_URI: &str = "/mac/generate";

/// `POST /mac/verify`, the URI the model binds `VerifyMac` to.
const VERIFY_MAC_URI: &str = "/mac/verify";

/// How many characters a modelled `ZkaRandomValue` carries (`@length 32..32`, `@pattern
/// ^[0-9a-fA-F]{32}$`).
const RANDOM_VALUE_CHARACTERS: usize = 32;

/// A random value a caller sends, as the model's own pattern admits one.
const CALLER_RANDOM_VALUE: &str = "00112233445566778899AABBCCDDEEFF";

/// A random value spelled in lower case, which that pattern admits as well.
const LOWERCASE_RANDOM_VALUE: &str = "0f1e2d3c4b5a69788796a5b4c3d2e1f0";

/// Another random value, used where a case asserts that a session key is the random
/// value's and no other's.
const OTHER_RANDOM_VALUE: &str = "FFEEDDCCBBAA99887766554433221100";

/// An initialization vector of one Triple DES block, the length
/// `ZkaEncryptAttributes$InitializationVector` admits ("This value must be 16 hexadecimal
/// characters").
const INITIALIZATION_VECTOR: &str = "0A1B2C3D4E5F6071";

/// The `KeyAlgorithm` a DK (ZKA) master key has to carry: "KeyAlgorithm set to TDES_2KEY"
/// (`EncryptData`, `GenerateMac` and `TranslatePinData`, each in its own documentation).
const MASTER_KEY_ALGORITHM: &str = "TDES_2KEY";

/// A DK (ZKA) master key: one that may DERIVE keys, which is the mode of use the
/// derivation needs of it.
async fn master_key(router: &MultiServiceRouter, key_algorithm: &str) -> Key {
    create_key(router, key_algorithm, USAGE_BASE_DERIVATION, derive_key()).await
}

/// The `ZkaEncrypt` attribute set, carrying only the members a case names.
fn zka_encrypt_attributes(mode: &str, random_value: Option<&str>, iv: Option<&str>) -> Value {
    let mut set = json!({"Mode": mode});
    if let Value::Object(target) = &mut set {
        if let Some(random_value) = random_value {
            target.insert("RandomValue".to_string(), json!(random_value));
        }
        if let Some(iv) = iv {
            target.insert("InitializationVector".to_string(), json!(iv));
        }
    }
    set
}

/// The `EncryptData` body for one DK (ZKA) call.
fn zka_encrypt_body(
    plain_text: &str,
    mode: &str,
    random_value: Option<&str>,
    iv: Option<&str>,
) -> Value {
    json!({
        "PlainText": plain_text,
        "EncryptionAttributes": {"ZkaEncrypt": zka_encrypt_attributes(mode, random_value, iv)},
    })
}

/// The `DecryptData` body for one DK (ZKA) call, whose random value is always the one the
/// encrypting party sent.
fn zka_decrypt_body(cipher_text: &str, mode: &str, random_value: &str, iv: Option<&str>) -> Value {
    let mut set = json!({"Mode": mode, "RandomValue": random_value});
    if let (Some(iv), Value::Object(target)) = (iv, &mut set) {
        target.insert("InitializationVector".to_string(), json!(iv));
    }
    json!({"CipherText": cipher_text, "DecryptionAttributes": {"ZkaDecrypt": set}})
}

/// The `GenerateMac` body for one DK (ZKA) call.
fn zka_generate_mac_body(
    key_identifier: &str,
    message: &str,
    algorithm: &str,
    random_value: Option<&str>,
    mac_length: Option<i64>,
) -> Value {
    let mut set = json!({"Algorithm": algorithm});
    if let (Some(random_value), Value::Object(target)) = (random_value, &mut set) {
        target.insert("RandomValue".to_string(), json!(random_value));
    }
    let mut body = json!({
        "KeyIdentifier": key_identifier,
        "MessageData": message,
        "GenerationAttributes": {"ZkaGenerate": set},
    });
    if let (Some(length), Value::Object(target)) = (mac_length, &mut body) {
        target.insert("MacLength".to_string(), json!(length));
    }
    body
}

/// The `VerifyMac` body for one DK (ZKA) call.
fn zka_verify_mac_body(
    key_identifier: &str,
    message: &str,
    mac: &str,
    algorithm: &str,
    random_value: &str,
    mac_length: Option<i64>,
) -> Value {
    let mut body = json!({
        "KeyIdentifier": key_identifier,
        "MessageData": message,
        "Mac": mac,
        "VerificationAttributes": {
            "ZkaVerify": {"Algorithm": algorithm, "RandomValue": random_value},
        },
    });
    if let (Some(length), Value::Object(target)) = (mac_length, &mut body) {
        target.insert("MacLength".to_string(), json!(length));
    }
    body
}

/// The `TranslatePinData` body for one leg derived from a DK (ZKA) key: `incoming_zka`
/// carries the incoming leg's random value where that is the derived leg, and
/// `outgoing_zka` asks for the outgoing one to be derived.
fn zka_translate_body(
    incoming_key: &str,
    outgoing_key: &str,
    incoming_member: &str,
    outgoing_member: &str,
    encrypted_pin_block: &str,
    incoming_zka: Option<&str>,
    outgoing_zka: bool,
) -> Value {
    let mut body = json!({
        "IncomingKeyIdentifier": incoming_key,
        "OutgoingKeyIdentifier": outgoing_key,
        "IncomingTranslationAttributes": translation_attributes(incoming_member),
        "OutgoingTranslationAttributes": translation_attributes(outgoing_member),
        "EncryptedPinBlock": encrypted_pin_block,
    });
    if let Value::Object(target) = &mut body {
        if let Some(random_value) = incoming_zka {
            target.insert(
                "IncomingZkaAttributes".to_string(),
                json!({"RandomValue": random_value}),
            );
        }
        if outgoing_zka {
            target.insert("OutgoingZkaAttributes".to_string(), json!({}));
        }
    }
    body
}

/// Assert that `answered` is a value the modelled `ZkaRandomValue` admits.
fn carries_a_random_value(case: &str, answered: &str) {
    assert!(
        answered.len() == RANDOM_VALUE_CHARACTERS
            && answered.chars().all(|c| c.is_ascii_hexdigit()),
        "case {case:?}: expected {RANDOM_VALUE_CHARACTERS} hexadecimal characters of \
         RandomValue, got {answered:?}"
    );
}

#[tokio::test]
async fn dk_zka_data_encryption_round_trips_under_the_random_value_it_answered() {
    let router = emulator();
    // The whole modelled `ZkaEncryptionMode` catalog: a value the model gains later is
    // tested by this loop rather than going untested.
    assert!(
        !ZKA_ENCRYPTION_MODE_VALUES.is_empty(),
        "the modelled ZkaEncryptionMode catalog must name at least one mode"
    );
    let key = master_key(&router, MASTER_KEY_ALGORITHM).await;
    // (case, plaintext blocks, the random value the request names, the IV it names)
    let rows: &[(&str, usize, Option<&str>, Option<&str>)] = &[
        ("one block, the service draws the random value", 1, None, None),
        ("two blocks, the caller's own random value", 2, Some(CALLER_RANDOM_VALUE), None),
        ("three blocks, a lowercase random value", 3, Some(LOWERCASE_RANDOM_VALUE), None),
        (
            "an initialization vector of the caller's own",
            2,
            Some(CALLER_RANDOM_VALUE),
            Some(INITIALIZATION_VECTOR),
        ),
    ];
    for mode in ZKA_ENCRYPTION_MODE_VALUES {
        for (row, blocks, random_value, iv) in rows {
            let case = format!("{row} in {mode}");
            // The derived session key is a double-length Triple DES key, so the data is a
            // whole number of eight-byte blocks.
            let plain_text = hex_data(blocks * 8);
            let encrypted = ok_data(
                &router,
                &encrypt_uri(&key.arn),
                &zka_encrypt_body(&plain_text, mode, *random_value, *iv),
            )
            .await;
            let answered = string(&encrypted, "RandomValue").to_string();
            carries_a_random_value(&case, &answered);
            if let Some(provided) = random_value {
                assert_eq!(
                    &answered, provided,
                    "case {case:?}: expected the random value the request named, got {answered:?}"
                );
            }
            assert_eq!(
                string(&encrypted, "KeyArn"),
                key.arn,
                "case {case:?}: expected the canonical ARN of the master key, got {encrypted}"
            );
            assert_eq!(
                string(&encrypted, "KeyCheckValue"),
                key.key_check_value,
                "case {case:?}: expected the master key's own check value, got {encrypted}"
            );
            let cipher_text = string(&encrypted, "CipherText").to_string();
            assert!(
                !cipher_text.eq_ignore_ascii_case(&plain_text),
                "case {case:?}: expected a ciphertext, got the plaintext back: {cipher_text:?}"
            );

            // The round trip: the same master key and the random value the encrypt
            // answered derive the same session key.
            let decrypted = ok_data(
                &router,
                &decrypt_uri(&key.arn),
                &zka_decrypt_body(&cipher_text, mode, &answered, *iv),
            )
            .await;
            assert!(
                string(&decrypted, "PlainText").eq_ignore_ascii_case(&plain_text),
                "case {case:?}: expected {plain_text:?} back, got {decrypted}"
            );
            assert!(
                decrypted.get("RandomValue").is_none(),
                "case {case:?}: DecryptData carries no RandomValue member, got {decrypted}"
            );

            // And a different random value is a different session key, so it does not
            // recover the plaintext.
            let other = ok_data(
                &router,
                &decrypt_uri(&key.arn),
                &zka_decrypt_body(&cipher_text, mode, OTHER_RANDOM_VALUE, *iv),
            )
            .await;
            assert!(
                !string(&other, "PlainText").eq_ignore_ascii_case(&plain_text),
                "case {case:?}: expected another random value to recover another plaintext, \
                 got {other}"
            );
        }
    }
}

#[tokio::test]
async fn a_request_naming_no_random_value_draws_one_of_its_own() {
    let router = emulator();
    let key = master_key(&router, MASTER_KEY_ALGORITHM).await;
    let plain_text = hex_data(8);
    let mode = ZKA_ENCRYPTION_MODE_VALUES
        .first()
        .expect("the modelled ZkaEncryptionMode catalog names a mode");
    let first = ok_data(
        &router,
        &encrypt_uri(&key.arn),
        &zka_encrypt_body(&plain_text, mode, None, None),
    )
    .await;
    let again = ok_data(
        &router,
        &encrypt_uri(&key.arn),
        &zka_encrypt_body(&plain_text, mode, None, None),
    )
    .await;
    let case = "two encrypts that name no random value";
    assert_ne!(
        string(&first, "RandomValue"),
        string(&again, "RandomValue"),
        "case {case:?}: expected each call to draw its own random value, got {first} twice"
    );
    assert_ne!(
        string(&first, "CipherText"),
        string(&again, "CipherText"),
        "case {case:?}: expected two session keys, so two ciphertexts, got {first} and {again}"
    );
}

#[tokio::test]
async fn a_dk_zka_mac_verifies_under_the_random_value_it_answered() {
    let router = emulator();
    let key = master_key(&router, MASTER_KEY_ALGORITHM).await;
    let message = hex_data(16);
    let tampered = {
        let mut flipped = message.clone();
        flipped.replace_range(0..1, if message.starts_with('0') { "1" } else { "0" });
        flipped
    };
    // (case, the random value the request names, the MacLength it asks for)
    let rows: &[(&str, Option<&str>, Option<i64>)] = &[
        ("the service draws the random value", None, None),
        ("the caller's own random value", Some(CALLER_RANDOM_VALUE), None),
        ("a lowercase random value", Some(LOWERCASE_RANDOM_VALUE), None),
        ("a truncated MAC", Some(CALLER_RANDOM_VALUE), Some(8)),
    ];
    // The whole modelled `ZkaMacAlgorithm` catalog.
    for algorithm in ZKA_MAC_ALGORITHM_VALUES {
        for (row, random_value, mac_length) in rows {
            let case = format!("{row} with {algorithm}");
            let generated = ok_data(
                &router,
                GENERATE_MAC_URI,
                &zka_generate_mac_body(&key.arn, &message, algorithm, *random_value, *mac_length),
            )
            .await;
            let answered = string(&generated, "RandomValue").to_string();
            carries_a_random_value(&case, &answered);
            if let Some(provided) = random_value {
                assert_eq!(
                    &answered, provided,
                    "case {case:?}: expected the random value the request named, got {answered:?}"
                );
            }
            let mac = string(&generated, "Mac").to_string();
            if let Some(length) = mac_length {
                assert_eq!(
                    i64::try_from(mac.len()).unwrap_or_default(),
                    *length,
                    "case {case:?}: expected a MAC of {length} characters, got {mac:?}"
                );
            }
            assert_eq!(
                string(&generated, "KeyArn"),
                key.arn,
                "case {case:?}: expected the canonical ARN of the master key, got {generated}"
            );

            // The same master key and the same random value recompute the MAC.
            let verified = ok_data(
                &router,
                VERIFY_MAC_URI,
                &zka_verify_mac_body(&key.arn, &message, &mac, algorithm, &answered, *mac_length),
            )
            .await;
            assert_eq!(
                string(&verified, "KeyCheckValue"),
                key.key_check_value,
                "case {case:?}: expected the master key's own check value, got {verified}"
            );

            // Another random value is another session key, and a changed message is
            // another message: neither recomputes this MAC.
            for (what, message, random_value) in [
                ("another random value", message.as_str(), OTHER_RANDOM_VALUE),
                ("a tampered message", tampered.as_str(), answered.as_str()),
            ] {
                let (status, parsed) = data(
                    &router,
                    VERIFY_MAC_URI,
                    &zka_verify_mac_body(
                        &key.arn,
                        message,
                        &mac,
                        algorithm,
                        random_value,
                        *mac_length,
                    ),
                )
                .await;
                assert_eq!(
                    (status, error_code(&parsed).as_str()),
                    (400, "VerificationFailedException"),
                    "case {case:?} with {what}: expected a failed verification, got {status} \
                     {parsed}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_pin_block_translates_into_and_out_of_a_dk_zka_derived_key() {
    let router = emulator();
    let pek = pin_encryption_key(&router, MASTER_KEY_ALGORITHM).await;
    let pvk = create_key(
        &router,
        MASTER_KEY_ALGORITHM,
        USAGE_VISA_PIN_VERIFICATION,
        generate_verify(),
    )
    .await;
    let dk = master_key(&router, MASTER_KEY_ALGORITHM).await;
    // Both published bounds of the PIN a block carries (`IntegerRangeBetween4And12` on
    // `PinDataLength`): the block carries the PIN's own length, so a translation through a
    // derived key has to preserve it whatever it is.
    for length in [4i64, 12] {
        let case = format!("a PIN of {length} digits through a DK (ZKA) key");
        let block = generated_pin_block(
            &router,
            &pvk.arn,
            &pek.arn,
            visa_pin(),
            "ISO_FORMAT_0",
            Some(length),
        )
        .await;

        // Out: the PIN encryption key's block, rewritten under the session key the DK
        // (ZKA) key derives for the random value this call draws.
        let translated = ok_data(
            &router,
            TRANSLATE_PIN_DATA_URI,
            &zka_translate_body(
                &pek.arn,
                &dk.arn,
                "IsoFormat0",
                "IsoFormat0",
                &block,
                None,
                true,
            ),
        )
        .await;
        let random_value = string(&translated, "RandomValue").to_string();
        carries_a_random_value(&case, &random_value);
        assert_eq!(
            string(&translated, "KeyArn"),
            dk.arn,
            "case {case:?}: expected the OUTGOING key's canonical ARN, got {translated}"
        );
        let derived_block = string(&translated, "PinBlock").to_string();
        assert_ne!(
            derived_block, block,
            "case {case:?}: a block under the derived key is not the block it came from, \
             got {translated}"
        );

        // Back: the same master key and the random value that translation answered derive
        // the same session key, so the PIN comes back into the key it started under — and
        // an ISO format 0 block of one PIN under one key is one block, so it is the very
        // block this case started with.
        let returned = ok_data(
            &router,
            TRANSLATE_PIN_DATA_URI,
            &zka_translate_body(
                &dk.arn,
                &pek.arn,
                "IsoFormat0",
                "IsoFormat0",
                &derived_block,
                Some(&random_value),
                false,
            ),
        )
        .await;
        assert_eq!(
            string(&returned, "PinBlock"),
            block,
            "case {case:?}: expected the PIN back in the block it started in, got {returned}"
        );
        assert!(
            returned.get("RandomValue").is_none(),
            "case {case:?}: only an OUTGOING DK (ZKA) key answers a random value, got {returned}"
        );

        // A different random value is a different session key: it does not read this PIN,
        // so the translation either refuses the block or answers another one.
        let (status, parsed) = data(
            &router,
            TRANSLATE_PIN_DATA_URI,
            &zka_translate_body(
                &dk.arn,
                &pek.arn,
                "IsoFormat0",
                "IsoFormat0",
                &derived_block,
                Some(OTHER_RANDOM_VALUE),
                false,
            ),
        )
        .await;
        if status == 200 {
            assert_ne!(
                string(&parsed, "PinBlock"),
                block,
                "case {case:?}: expected another random value to read another PIN, got {parsed}"
            );
        } else {
            assert_eq!(
                (status, error_code(&parsed).as_str()),
                (400, "ValidationException"),
                "case {case:?}: expected the block to be refused as invalid, got {status} \
                 {parsed}"
            );
        }
    }
}

/// One refusal this scheme answers: where it is addressed, what it carries, and the
/// sentence it must be refused with.
struct Refusal {
    case: &'static str,
    uri: String,
    body: Value,
    message: String,
}

#[tokio::test]
async fn the_dk_zka_requests_this_scheme_does_not_admit_are_refused() {
    let router = emulator();
    let key = master_key(&router, MASTER_KEY_ALGORITHM).await;
    let pek = pin_encryption_key(&router, MASTER_KEY_ALGORITHM).await;
    let pvk = create_key(
        &router,
        MASTER_KEY_ALGORITHM,
        USAGE_VISA_PIN_VERIFICATION,
        generate_verify(),
    )
    .await;
    let block = generated_pin_block(
        &router,
        &pvk.arn,
        &pek.arn,
        visa_pin(),
        "ISO_FORMAT_0",
        Some(4),
    )
    .await;
    let mode = ZKA_ENCRYPTION_MODE_VALUES
        .first()
        .expect("the modelled ZkaEncryptionMode catalog names a mode");
    let algorithm = ZKA_MAC_ALGORITHM_VALUES
        .first()
        .expect("the modelled ZkaMacAlgorithm catalog names an algorithm");
    let message = hex_data(16);
    let plain_text = hex_data(8);
    // A key of every other `KeyAlgorithm` a derivation could be asked for, each refused by
    // the algorithm the derivation needs. Source: the control plane's modelled
    // `SymmetricKeyAlgorithm`, less the one algorithm a DK (ZKA) key carries.
    let mut rows: Vec<Refusal> = Vec::new();
    for key_algorithm in ["TDES_3KEY", "AES_128", "AES_256"] {
        let other = master_key(&router, key_algorithm).await;
        rows.push(Refusal {
            case: "a master key of another KeyAlgorithm",
            uri: encrypt_uri(&other.arn),
            body: zka_encrypt_body(&plain_text, mode, Some(CALLER_RANDOM_VALUE), None),
            message: format!(
                "KeyAlgorithm {key_algorithm} is not valid for DK (ZKA) session key derivation. \
                 Please use a valid {MASTER_KEY_ALGORITHM} Key."
            ),
        });
    }
    // A key that cannot derive another key: the mode of use the derivation needs.
    let no_derive = create_key(
        &router,
        MASTER_KEY_ALGORITHM,
        USAGE_BASE_DERIVATION,
        encrypt_decrypt(),
    )
    .await;
    rows.push(Refusal {
        case: "a master key whose modes of use exclude DeriveKey, encrypting",
        uri: encrypt_uri(&no_derive.arn),
        body: zka_encrypt_body(&plain_text, mode, Some(CALLER_RANDOM_VALUE), None),
        message: invalid_key_modes(&no_derive.arn),
    });
    rows.push(Refusal {
        case: "a master key whose modes of use exclude DeriveKey, computing a MAC",
        uri: GENERATE_MAC_URI.to_string(),
        body: zka_generate_mac_body(
            &no_derive.arn,
            &message,
            algorithm,
            Some(CALLER_RANDOM_VALUE),
            None,
        ),
        message: invalid_key_modes(&no_derive.arn),
    });
    // Each member names the one direction it serves, so the other direction refuses it.
    rows.push(Refusal {
        case: "ZkaDecrypt on EncryptData",
        uri: encrypt_uri(&key.arn),
        body: json!({
            "PlainText": plain_text,
            "EncryptionAttributes": {
                "ZkaDecrypt": {"Mode": mode, "RandomValue": CALLER_RANDOM_VALUE},
            },
        }),
        message: "ZkaDecrypt parameters can only be used with DecryptData.".to_string(),
    });
    rows.push(Refusal {
        case: "ZkaEncrypt on DecryptData",
        uri: decrypt_uri(&key.arn),
        body: json!({
            "CipherText": plain_text,
            "DecryptionAttributes": {
                "ZkaEncrypt": zka_encrypt_attributes(mode, Some(CALLER_RANDOM_VALUE), None),
            },
        }),
        message: "ZkaEncrypt parameters can only be used with EncryptData.".to_string(),
    });
    rows.push(Refusal {
        case: "ZkaVerify on GenerateMac",
        uri: GENERATE_MAC_URI.to_string(),
        body: json!({
            "KeyIdentifier": key.arn,
            "MessageData": message,
            "GenerationAttributes": {
                "ZkaVerify": {"Algorithm": algorithm, "RandomValue": CALLER_RANDOM_VALUE},
            },
        }),
        message: "ZkaVerify parameters can only be used with VerifyMac.".to_string(),
    });
    rows.push(Refusal {
        case: "ZkaGenerate on VerifyMac",
        uri: VERIFY_MAC_URI.to_string(),
        body: json!({
            "KeyIdentifier": key.arn,
            "MessageData": message,
            "Mac": "0123456789ABCDEF",
            "VerificationAttributes": {
                "ZkaGenerate": {"Algorithm": algorithm, "RandomValue": CALLER_RANDOM_VALUE},
            },
        }),
        message: "ZkaGenerate parameters can only be used with GenerateMac.".to_string(),
    });
    // "Only one side of the translation can use a DK (ZKA) key."
    let mut both_sides = zka_translate_body(
        &key.arn,
        &key.arn,
        "IsoFormat0",
        "IsoFormat0",
        &block,
        Some(CALLER_RANDOM_VALUE),
        true,
    );
    if let Value::Object(target) = &mut both_sides {
        target.insert("OutgoingZkaAttributes".to_string(), json!({}));
    }
    rows.push(Refusal {
        case: "a DK (ZKA) key on both sides of a translation",
        uri: TRANSLATE_PIN_DATA_URI.to_string(),
        body: both_sides,
        message: "Only one side of the translation can use a DK (ZKA) key.".to_string(),
    });
    // "Amazon Web Services Payment Cryptography generates this value. You can't specify
    // it" (`OutgoingZkaPekDerivationAttributes$RandomValue`).
    let mut outgoing_value = zka_translate_body(
        &pek.arn,
        &key.arn,
        "IsoFormat0",
        "IsoFormat0",
        &block,
        None,
        true,
    );
    if let Value::Object(target) = &mut outgoing_value {
        target.insert(
            "OutgoingZkaAttributes".to_string(),
            json!({"RandomValue": CALLER_RANDOM_VALUE}),
        );
    }
    rows.push(Refusal {
        case: "an outgoing random value the caller chose",
        uri: TRANSLATE_PIN_DATA_URI.to_string(),
        body: outgoing_value,
        message: "RandomValue cannot be provided in OutgoingZkaAttributes. Amazon Web Services \
                  Payment Cryptography generates it."
            .to_string(),
    });
    // "the PIN block on that side must use ISO 9564 format 0", for each side and each
    // other ISO member of the modelled `TranslationIsoFormats`.
    for (member, format) in [("IsoFormat1", "ISO_FORMAT_1"), ("IsoFormat3", "ISO_FORMAT_3")] {
        rows.push(Refusal {
            case: "an incoming DK (ZKA) leg in another PIN block format",
            uri: TRANSLATE_PIN_DATA_URI.to_string(),
            body: zka_translate_body(
                &key.arn,
                &pek.arn,
                member,
                "IsoFormat0",
                &block,
                Some(CALLER_RANDOM_VALUE),
                false,
            ),
            message: format!(
                "IncomingTranslationAttributes must name PinBlockFormat ISO_FORMAT_0 for a \
                 translation under a DK (ZKA) key, not {format}."
            ),
        });
        rows.push(Refusal {
            case: "an outgoing DK (ZKA) leg in another PIN block format",
            uri: TRANSLATE_PIN_DATA_URI.to_string(),
            body: zka_translate_body(
                &pek.arn,
                &key.arn,
                "IsoFormat0",
                member,
                &block,
                None,
                true,
            ),
            message: format!(
                "OutgoingTranslationAttributes must name PinBlockFormat ISO_FORMAT_0 for a \
                 translation under a DK (ZKA) key, not {format}."
            ),
        });
    }
    // "You can't use a DK (ZKA) key in a translation that specifies
    // IncomingAs2805Attributes."
    let mut with_as2805 = zka_translate_body(
        &pek.arn,
        &key.arn,
        "IsoFormat0",
        "IsoFormat0",
        &block,
        None,
        true,
    );
    if let Value::Object(target) = &mut with_as2805 {
        target.insert(
            "IncomingAs2805Attributes".to_string(),
            // The members `As2805PekDerivationAttributes` requires, each as its own
            // modelled pattern and length admit it (six digits, then twelve).
            json!({"SystemTraceAuditNumber": "000001", "TransactionAmount": "000000001000"}),
        );
    }
    rows.push(Refusal {
        case: "a DK (ZKA) key beside IncomingAs2805Attributes",
        uri: TRANSLATE_PIN_DATA_URI.to_string(),
        body: with_as2805,
        message: "A DK (ZKA) key cannot be used in a translation that specifies \
                  IncomingAs2805Attributes."
            .to_string(),
    });

    for row in rows {
        let (status, parsed) = data(&router, &row.uri, &row.body).await;
        assert_eq!(
            (status, error_code(&parsed).as_str()),
            (400, "ValidationException"),
            "case {:?}: expected a 400 ValidationException, got {status} {parsed}",
            row.case
        );
        assert_eq!(
            error_message(&parsed),
            row.message,
            "case {:?}: expected {:?}, got {parsed}",
            row.case,
            row.message
        );
    }
}
