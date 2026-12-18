// SPDX-License-Identifier: CC0-1.0

//! The private key a caller hands SES for Bring Your Own DKIM, and whether it is one SES
//! can sign a message with.
//!
//! `DkimSigningAttributes$DomainSigningPrivateKey` is "[Bring Your Own DKIM] A private key
//! that's used to generate a DKIM signature", and the member's own documentation states
//! what such a key has to be: "The private key must use 1024 or 2048-bit RSA encryption,
//! and must be encoded using base64 encoding"
//! (`smithy_query(query="doc",shape="DkimSigningAttributes",member="DomainSigningPrivateKey")`).
//! The model's constraints get the request as far as a base64 alphabet of at most 20480
//! characters; which KEY those characters carry is what this module reads, so a caller that
//! hands over a key of another algorithm, a key of a length SES does not sign with, or
//! bytes that are no key at all is told so instead of being left with a configuration that
//! can sign nothing.
//!
//! The key is READ, never kept: the structure is parsed to decide the request and the bytes
//! are dropped with it, so the `@sensitive` member reaches no record, no response and no
//! log.
//!
//! The parse itself is the maintained PKCS crates' — `pkcs8` for the `PrivateKeyInfo`
//! wrapper a key is issued in today and `pkcs1` for the RSA structure inside it (and for a
//! key handed over in that structure alone) — so what counts as an RSA private key, and
//! what its modulus is, is their rule rather than a second reading of the DER here.
//!
//! Split out of the state module root so this one concern lives in its own file; every item
//! is re-exported from [`crate::state`], so a caller still reaches it as `crate::state::…`.

/// The modulus lengths, in bits, of a BYODKIM private key SES signs with: "The private key
/// must use 1024 or 2048-bit RSA encryption."
pub const BYO_DKIM_KEY_BITS: [u32; 2] = [1024, 2048];

/// The modulus length, in bits, of the RSA private key `value` carries — and `None` when
/// `value` carries no RSA private key at all.
///
/// `value` is the member as the request spelled it: the base64 encoding of the key's DER.
/// Both structures a key is handed over in are read ([`rsa_private_key`]); anything else —
/// a key of another algorithm, text that is not base64, base64 that is not a key — has no
/// modulus to report.
pub fn byo_dkim_private_key_bits(value: &str) -> Option<u32> {
    let der = ::aws_smithy_types::base64::decode(value).ok()?;
    Some(modulus_bits(&rsa_private_key(&der)?))
}

/// Whether `value` is a private key SES can generate this identity's DKIM signatures with:
/// an RSA key, at one of the lengths SES signs with ([`BYO_DKIM_KEY_BITS`]).
pub fn byo_dkim_private_key_is_signable(value: &str) -> bool {
    byo_dkim_private_key_bits(value).is_some_and(|bits| BYO_DKIM_KEY_BITS.contains(&bits))
}

/// How SES words `BadRequestException` for Bring Your Own DKIM signing attributes it cannot
/// configure a setup from: a private key it cannot sign with, or a pair with one of its two
/// members missing.
///
/// One sentence with no variable part, which names the PAIR a caller has to supply rather
/// than which half of it was wrong — and nothing of the key: `DomainSigningPrivateKey` is
/// `@sensitive`, so neither it nor any part of it is echoed back. This is the sentence this
/// surface is RECORDED answering for the class, so every operation that takes these
/// attributes states it.
pub const BYO_DKIM_SIGNING_ATTRIBUTES_INVALID: &str =
    "Please provide a valid DomainSigningSelector and DomainSigningPrivateKey.";

/// The RSA private key `der` carries, in either structure a caller strips the PEM armour
/// off.
///
/// A key issued today is a PKCS#8 `PrivateKeyInfo` (the `BEGIN PRIVATE KEY` block), which
/// NAMES the algorithm of the key inside it, so one naming any algorithm other than RSA is
/// not an RSA key however well formed it is. A key issued in the traditional form (the
/// `BEGIN RSA PRIVATE KEY` block) is the PKCS#1 `RSAPrivateKey` structure on its own.
fn rsa_private_key(der: &[u8]) -> Option<::pkcs1::RsaPrivateKey<'_>> {
    use ::pkcs1::der::Decode as _;

    if let Ok(info) = ::pkcs8::PrivateKeyInfo::try_from(der) {
        if info.algorithm.oid != ::pkcs1::ALGORITHM_OID {
            return None;
        }
        return ::pkcs1::RsaPrivateKey::from_der(info.private_key).ok();
    }
    ::pkcs1::RsaPrivateKey::from_der(der).ok()
}

/// How many bits the modulus of `key` is wide.
///
/// The DER integer carries the modulus big-endian with no leading zero octet, so its width
/// is every octet below the leading one plus the bits that leading octet itself carries.
fn modulus_bits(key: &::pkcs1::RsaPrivateKey<'_>) -> u32 {
    let bytes = key.modulus.as_bytes();
    match bytes.split_first() {
        Some((leading, rest)) => rest.len() as u32 * 8 + (u8::BITS - leading.leading_zeros()),
        None => 0,
    }
}
