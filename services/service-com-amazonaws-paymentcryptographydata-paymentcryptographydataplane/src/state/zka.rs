// SPDX-License-Identifier: CC0-1.0

//! The one reading of a DK (ZKA) attribute set, for every operation that takes one:
//! `EncryptData` and `DecryptData` (`ZkaEncrypt` and `ZkaDecrypt`), `GenerateMac` and
//! `VerifyMac` (`ZkaGenerate` and `ZkaVerify`), and `TranslatePinData`
//! (`IncomingZkaAttributes` and `OutgoingZkaAttributes`).
//!
//! Every one of those members says the same thing: the key the request named is a DK
//! (ZKA) MASTER key, and what the call actually computes under is the session key that
//! master key and one random value derive ([`crypto::zka`]). So the reading is one
//! reading — judge the key, take or draw the random value, derive — and each operation
//! differs only in what it does with the derived key and whether the random value it used
//! appears in the answer.
//!
//! What a DK (ZKA) key has to be is the model's own statement, repeated in the
//! documentation of each of those three operations: "you must already have a DK (ZKA) key
//! in your account with `KeyUsage` set to `TR31_11_ZKA_MASTER_KEY`, `KeyAlgorithm` set to
//! `TDES_2KEY`, and `KeyModesOfUse` set to `DeriveKey`". Two of those three are enforced
//! here, against the key the control plane holds. The `KeyUsage` is not: that usage is
//! not among the values the key store's own modelled `KeyUsage` admits, so no key in this
//! emulator can carry it, and a check for it would refuse every DK (ZKA) request rather
//! than the ones using the wrong key. The key's ALGORITHM and its mode of use are
//! enforced because a key can both carry and fail them.

use super::crypto::zka as derivation;
use super::{missing_mode, KeyRefusal, ResolvedKey};

/// The session key one DK (ZKA) attribute set names, and the random value it was derived
/// from.
pub struct SessionKey {
    /// The derived key's bytes. Private, so a caller reaches them only through
    /// [`Self::material`] and no formatter can put them anywhere.
    material: Vec<u8>,
    /// The random value this key was derived from: the one the request carried, or the
    /// one drawn for a request that carried none — which is the value the operations that
    /// have a `RandomValue` in their output answer with.
    pub random_value: String,
}

impl ::std::fmt::Debug for SessionKey {
    /// Reports neither the key nor the random value, both of which the model marks
    /// `@sensitive`.
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        f.debug_struct("SessionKey")
            .field("material", &format_args!("<redacted {} bytes>", self.material.len()))
            .field(
                "random_value",
                &format_args!("<{} characters>", self.random_value.len()),
            )
            .finish()
    }
}

impl SessionKey {
    /// This session key's bytes, for one computation.
    #[must_use]
    pub fn material(&self) -> &[u8] {
        &self.material
    }
}

/// The session key the DK (ZKA) master key `key` derives for `random_value`, drawing a
/// random value when the request named none.
///
/// The refusals are [`KeyRefusal`]'s, which every operation that reaches this already
/// lifts into its own modelled error channel: a `ValidationException` for a key this
/// derivation does not run under or a random value it does not run over, and an
/// `InternalServerException` for working material that cannot key the derivation at all —
/// this emulator's own invariant rather than anything the caller asked for.
pub fn session_key(
    key: &ResolvedKey,
    random_value: Option<&str>,
) -> Result<SessionKey, KeyRefusal> {
    if key.key_algorithm != derivation::MASTER_KEY_ALGORITHM {
        return Err(KeyRefusal::NotUsable(format!(
            "KeyAlgorithm {} is not valid for DK (ZKA) session key derivation. Please use a \
             valid {} Key.",
            key.key_algorithm,
            derivation::MASTER_KEY_ALGORITHM
        )));
    }
    // The master key is used to DERIVE the session key, whatever the derived key then
    // computes, so the mode of use a DK (ZKA) request needs is `DeriveKey` and not the
    // Encrypt, Decrypt, Generate or Verify the same operation needs of a key it runs
    // under directly.
    if !key.modes.derive_key() {
        return Err(KeyRefusal::NotUsable(missing_mode(&key.key_arn)));
    }
    let random_value = match random_value {
        Some(value) => value.to_string(),
        None => derivation::drawn_random_value(),
    };
    let decoded = derivation::decoded_random_value(&random_value).map_err(KeyRefusal::NotUsable)?;
    let Some(material) = derivation::session_key(key.material(), &decoded) else {
        return Err(KeyRefusal::Unavailable(format!(
            "The working material held for this {} key does not key the DK (ZKA) session key \
             derivation.",
            key.key_algorithm
        )));
    };
    Ok(SessionKey {
        material,
        // Answered as the request spelled it: "If you provided a RandomValue in the
        // request, this is the same value" (`EncryptDataOutput$RandomValue`).
        random_value,
    })
}
