// SPDX-License-Identifier: CC0-1.0

//! The DK (ZKA) session key derivation: the key a DK (ZKA) master key and one random
//! value produce, which is the key the data, the MAC and the PIN block of a DK (ZKA)
//! call are actually computed under.
//!
//! A DK (ZKA) master key never computes over the data itself. Each call carries a RANDOM
//! VALUE — drawn by whichever party starts the exchange — and both parties derive the
//! same session key from the master key they share and that value, which is why every
//! operation taking a DK (ZKA) attribute set either accepts a `RandomValue` or answers
//! the one it generated: "The random value to derive the data session key. If no value is
//! provided, Amazon Web Services Payment Cryptography generates one and returns it in the
//! response" (`ZkaEncryptAttributes$RandomValue`), against "The random value that you
//! receive from the encrypting party to derive the data session key"
//! (`ZkaDecryptAttributes$RandomValue`).
//!
//! The derivation is the master key's own Triple DES cipher over that value: a
//! `ZkaRandomValue` is sixteen bytes (`@length 32..32` hexadecimal characters, two to the
//! byte), which is two Triple DES blocks, and each block enciphered under the master key
//! is one half of the derived DOUBLE-LENGTH Triple DES session key — the key length the
//! master key itself carries ("KeyAlgorithm set to TDES_2KEY", `EncryptData`'s own
//! documentation).
//!
//! Nothing here is stored: a session key is a function of the master key's working
//! material and the random value alone, so the same pair always derives the same key.
//! That is what makes the answer checkable — a `DecryptData` under the random value an
//! `EncryptData` answered with returns the plaintext bit for bit, a `VerifyMac` under the
//! random value a `GenerateMac` answered with recomputes that MAC, and a PIN block
//! translated under a derived key reads back under the same random value.

use ::rand::RngCore;

use super::{each_block, BlockCipher, HEX_CHARACTERS_PER_BYTE};

/// The modelled `KeyAlgorithm` a DK (ZKA) master key carries: "you must already have a
/// DK (ZKA) key in your account with ... `KeyAlgorithm` set to `TDES_2KEY`"
/// (`EncryptData`, `GenerateMac` and `TranslatePinData`, each in its own documentation).
pub const MASTER_KEY_ALGORITHM: &str = "TDES_2KEY";

/// The modelled `KeyAlgorithm` the DERIVED session key is keyed as: the double-length
/// Triple DES key this derivation produces, which is what a caller then runs a cipher, a
/// MAC or a PIN block computation under.
pub const SESSION_KEY_ALGORITHM: &str = "TDES_2KEY";

/// How many bytes a modelled `ZkaRandomValue` carries: its `@length` is exactly 32
/// hexadecimal characters (`@pattern ^[0-9a-fA-F]{32}$`), two characters to the byte.
const RANDOM_VALUE_BYTES: usize = 32 / HEX_CHARACTERS_PER_BYTE;

/// A random value for a request that named none, as the uppercase hex a
/// `ZkaRandomValue` admits.
///
/// DRAWN rather than derived: it is what makes two calls under one master key run under
/// different session keys, so a value either party could compute from the request would
/// defeat the exchange it is part of.
#[must_use]
pub fn drawn_random_value() -> String {
    let mut value = [0u8; RANDOM_VALUE_BYTES];
    ::rand::rng().fill_bytes(&mut value);
    hex::encode_upper(value)
}

/// The bytes of the `RandomValue` a request carries, or the reason it carries none this
/// derivation runs over.
///
/// The LENGTH and the coding are modelled rules rather than ones restated here — every
/// member carrying one targets `ZkaRandomValue`, so a value that is not 32 hexadecimal
/// characters is already refused at the boundary (`crate::service::validation`) and never
/// reaches this computation. What is decided here is the same requirement for a value
/// this emulator drew or a model that widens that shape later: the derivation enciphers
/// the value block by block, so a value that is not the full two blocks derives no key at
/// all.
pub fn decoded_random_value(value: &str) -> Result<Vec<u8>, String> {
    match hex::decode(value) {
        Ok(decoded) if decoded.len() == RANDOM_VALUE_BYTES => Ok(decoded),
        _ => Err(format!(
            "RandomValue must be {} hexadecimal characters.",
            RANDOM_VALUE_BYTES * HEX_CHARACTERS_PER_BYTE
        )),
    }
}

/// The session key `material` — a DK (ZKA) master key's working material — derives for
/// the random value `random_value`, or `None` when that material keys no Triple DES
/// cipher.
///
/// `random_value` is [`decoded_random_value`]'s output. `None` is this emulator's own
/// invariant rather than anything the caller asked for: the key's algorithm is judged
/// before the derivation is reached, and the working material of a `TDES_2KEY` key is
/// always the sixteen bytes that cipher takes.
#[must_use]
pub fn session_key(material: &[u8], random_value: &[u8]) -> Option<Vec<u8>> {
    let cipher = BlockCipher::new(MASTER_KEY_ALGORITHM, material)?;
    if random_value.is_empty() || !random_value.len().is_multiple_of(cipher.block_len()) {
        return None;
    }
    Some(each_block(&cipher, random_value, |cipher, block| {
        cipher.encrypt_block(block);
    }))
}

#[cfg(test)]
mod tests {
    use super::{decoded_random_value, drawn_random_value, session_key, RANDOM_VALUE_BYTES};

    /// A DK (ZKA) master key's working material: sixteen bytes, which is all these cases
    /// need of one — the derivation is a function of the bytes and of nothing about where
    /// they came from.
    fn material(seed: u8) -> Vec<u8> {
        (0..16u8)
            .map(|index| index.wrapping_mul(7).wrapping_add(seed))
            .collect()
    }

    /// RULE: the session key is a function of the master key and the random value alone,
    /// so the same pair derives the same key every time and a different value — or a
    /// different master key — derives a different one.
    #[test]
    fn a_session_key_is_the_master_key_and_the_random_value_and_nothing_else() {
        // (case, master key seed, random value)
        let rows: &[(&str, u8, &str)] = &[
            ("all zeros", 1, "00000000000000000000000000000000"),
            ("all ones", 1, "FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF"),
            ("mixed case", 1, "0123456789abcdefFEDCBA9876543210"),
            ("another master key", 9, "0123456789ABCDEFFEDCBA9876543210"),
        ];
        let mut derived: Vec<(&str, Vec<u8>)> = Vec::new();
        for (case, seed, random_value) in rows {
            let decoded = decoded_random_value(random_value)
                .unwrap_or_else(|refusal| panic!("case {case:?}: {refusal}"));
            let key = session_key(&material(*seed), &decoded)
                .unwrap_or_else(|| panic!("case {case:?}: the derivation answered no key"));
            assert_eq!(
                key.len(),
                RANDOM_VALUE_BYTES,
                "case {case:?}: expected a {RANDOM_VALUE_BYTES}-byte session key, got {} bytes",
                key.len()
            );
            let again = session_key(&material(*seed), &decoded)
                .unwrap_or_else(|| panic!("case {case:?}: the second derivation answered no key"));
            assert_eq!(
                key, again,
                "case {case:?}: expected the same pair to derive one key, got two"
            );
            for (other, previous) in &derived {
                assert_ne!(
                    &key, previous,
                    "case {case:?}: expected a key of its own, got the one case {other:?} derived"
                );
            }
            derived.push((case, key));
        }
    }

    /// RULE: a random value outside what `ZkaRandomValue` carries derives no key, and the
    /// refusal states the length in the unit the caller sent its value in.
    #[test]
    fn a_random_value_of_another_length_derives_no_key() {
        // (case, the value)
        let rows: &[(&str, &str)] = &[
            ("empty", ""),
            ("one block", "0123456789ABCDEF"),
            ("three blocks", "0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF"),
            ("not hexadecimal", "0123456789ABCDEFGHIJKLMNOPQRSTUV"),
        ];
        for (case, value) in rows {
            let refused = decoded_random_value(value);
            assert!(
                refused.is_err(),
                "case {case:?}: expected a refusal, got {refused:?}"
            );
        }
    }

    /// RULE: the random value a request names none of is DRAWN, so two calls do not run
    /// under the same session key.
    #[test]
    fn each_call_without_a_random_value_draws_its_own() {
        let first = drawn_random_value();
        let again = drawn_random_value();
        assert_eq!(
            first.len(),
            RANDOM_VALUE_BYTES * 2,
            "case {:?}: expected {} characters, got {first:?}",
            "a drawn random value",
            RANDOM_VALUE_BYTES * 2
        );
        assert_ne!(
            first, again,
            "case {:?}: expected two draws to differ, got {first:?} twice",
            "two calls that name no random value"
        );
        assert!(
            decoded_random_value(&first).is_ok(),
            "case {:?}: expected a drawn value to decode, got {first:?}",
            "a drawn random value"
        );
    }
}
