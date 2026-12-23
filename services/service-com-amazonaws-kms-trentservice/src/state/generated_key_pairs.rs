// SPDX-License-Identifier: CC0-1.0

//! WHICH key specs name a key pair this service generates, and which name one no
//! library reachable from here produces.
//!
//! One concern of [`super`]'s store, in its own file: the helpers here are reached as
//! `crate::state::…` exactly as they were before, because the parent re-exports them.

use super::*;

/// Whether a key pair of `key_spec` is one this service GENERATES
/// ([`generate_key_pair`] is the generator, [`MlKemKeyPair::generate`] the one for a
/// key-encapsulation pair).
///
/// A spec whose signature scheme no library in this workspace implements names a key
/// pair nothing here can produce: a KMS key of such a spec is real and holds
/// [`KeyMaterial::KeyPairNotGenerated`] in place of a private half, and an operation
/// that would hand a CALLER a fresh pair of that spec says the capability is not
/// written yet rather than answering bytes that are not a key pair of it.
///
/// `false` for a spec that names no key pair at all — a symmetric or HMAC spec, or a
/// value that is not a key spec of this service — since there is no pair to generate
/// for one either.
pub fn generates_key_pair(key_spec: &str) -> bool {
    match key_spec_profile(key_spec).map(|profile| profile.material) {
        Some(MaterialKind::KeyPair) => key_pair_kind(key_spec).is_some(),
        Some(MaterialKind::MlKemKeyPair) => true,
        Some(MaterialKind::Aes256 | MaterialKind::Hmac(_)) | None => false,
    }
}
