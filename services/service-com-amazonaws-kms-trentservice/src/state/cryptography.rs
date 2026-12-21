// SPDX-License-Identifier: CC0-1.0

//! The ciphertext envelope a symmetric KMS key seals a plaintext in: what `Encrypt`
//! writes, what `Decrypt` reads, and the encryption context both of them authenticate.
//!
//! # The shape of the envelope
//!
//! A KMS ciphertext is OPAQUE: "KMS encrypts the plaintext … KMS also adds metadata that
//! it adds to the symmetric ciphertext blob"
//! (`smithy_query(query="doc",shape="Encrypt")`), and the model states only its length
//! bound (`CiphertextType`, `@length(1, 6144)` —
//! `smithy_query(query="shape",shape="CiphertextType")`) and nothing about its layout. The
//! layout below is therefore read from the ciphertexts KMS is RECORDED answering with: a
//! fixed signature ([`ENVELOPE_SIGNATURE`]), then a key-material region of the length that
//! signature states, then the sealed body. Two properties of it are what a client depends
//! on and this service has to hold:
//!
//! * the opening bytes are the SAME for every ciphertext, which is what lets a caller
//!   recognise a stored blob as KMS ciphertext before it calls `Decrypt`;
//! * nothing in it is readable — which key sealed a ciphertext is named by a one-way
//!   HANDLE ([`key_handle`]) and never by the key's identifier, so the blob discloses no
//!   key identity, and `Decrypt` resolves the key by matching that handle against the keys
//!   this endpoint holds.
//!
//! The concrete bytes are per-run: the sealing randomness and the sealed body differ on
//! every call, and nothing here is reproduced from any one ciphertext.
//!
//! One concern of [`super`]'s store, in its own file: the records and helpers here are
//! reached as `crate::state::…` exactly as they were before, because the parent
//! re-exports them. The AEAD, the digest and the CSPRNG come from maintained crates —
//! this module composes the envelope, it implements no cryptography of its own.

use super::*;

/// The bytes every ciphertext of a symmetric encryption KMS key opens with: the format
/// version, the ciphertext type, and the length of the key-material region that follows
/// (big-endian, [`HANDLE_REGION_LEN`]).
///
/// They are the signature of a KMS ciphertext — the same leading bytes on every recorded
/// one — so a blob that does not carry them is no ciphertext this scheme produced and is
/// rejected rather than mis-parsed.
const ENVELOPE_SIGNATURE: [u8; 5] = [0x01, 0x02, 0x02, 0x00, 0x78];

/// How long the key-material region after [`ENVELOPE_SIGNATURE`] is, which is the length
/// that signature's own last two bytes state.
const HANDLE_REGION_LEN: usize = 120;

/// How long a one-way handle is: SHA-256's output, which is what [`key_handle`] and
/// [`material_handle`] produce.
const HANDLE_LEN: usize = 32;

/// The sealing randomness every envelope carries, minted per call: its first
/// [`NONCE_LEN_BYTES`] bytes are the AEAD nonce, and the whole of it is authenticated with
/// the body, so no two sealings of one plaintext under one key, material and encryption
/// context produce the same header.
const SEAL_RANDOM_LEN: usize = HANDLE_REGION_LEN - 3 * HANDLE_LEN;

/// How long the whole header is: the signature and the region it states the length of.
const HEADER_LEN: usize = ENVELOPE_SIGNATURE.len() + HANDLE_REGION_LEN;

/// AES-GCM's nonce length, as `ring::aead` defines it for `AES_256_GCM`.
const NONCE_LEN_BYTES: usize = NONCE_LEN;

/// AES-GCM's authentication tag length (`AES_256_GCM.tag_len()`).
const TAG_LEN: usize = 16;

/// A parsed ciphertext envelope: its header, what the header names, and the sealed bytes.
pub struct Envelope {
    /// The whole [`HEADER_LEN`]-byte header exactly as it travelled, which is
    /// authenticated with the body — so no byte of it can be altered without the body
    /// failing to open.
    header: Vec<u8>,
    /// The one-way handle of the key whose material sealed this ciphertext
    /// ([`key_handle`]), which is how [`sealing_key`] finds that key.
    key_handle: [u8; HANDLE_LEN],
    /// The one-way handle of the key material VERSION that sealed it
    /// ([`material_handle`]), which is how [`unseal`] picks the version to open with
    /// rather than trying each in turn.
    material_handle: [u8; HANDLE_LEN],
    /// The digest of the encryption context the ciphertext was sealed under
    /// ([`context_digest`]), which tells a context that differs from the sealed one apart
    /// from material this key no longer holds.
    context_digest: [u8; HANDLE_LEN],
    nonce: [u8; NONCE_LEN_BYTES],
    body: Vec<u8>,
}

/// `material` as an AES-256-GCM key, or `None` when it is not AES material and so
/// has nothing to seal or open with.
fn cipher(material: &KeyMaterial) -> Option<LessSafeKey> {
    UnboundKey::new(&AES_256_GCM, material.aes256()?)
        .ok()
        .map(LessSafeKey::new)
}

/// The one-way handle of the key `key_id`: a digest, so the envelope names which key
/// sealed a ciphertext without carrying anything a reader can recover the key's identity
/// from.
fn key_handle(key_id: &str) -> [u8; HANDLE_LEN] {
    digest(&[b"kms-ciphertext-key\0", key_id.as_bytes()])
}

/// The one-way handle of one VERSION of a key's material, over the material id KMS already
/// identifies that version by ([`KeyMaterial::id`]). Material that has no id — which is
/// material no symmetric ciphertext can be sealed under — handles as the empty value.
fn material_handle(material: &KeyMaterial) -> [u8; HANDLE_LEN] {
    let id = material.id().unwrap_or_default();
    digest(&[b"kms-ciphertext-material\0", id.as_bytes()])
}

/// The digest of an encryption context, over the same canonical bytes it is authenticated
/// as ([`encryption_context_aad`]), so an absent context and an empty one digest alike.
fn context_digest(context: Option<&HashMap<String, String>>) -> [u8; HANDLE_LEN] {
    digest(&[
        b"kms-ciphertext-context\0",
        encryption_context_aad(context).as_slice(),
    ])
}

/// The SHA-256 of `parts`, as bytes: the one digest the envelope's handles are built with.
fn digest(parts: &[&[u8]]) -> [u8; HANDLE_LEN] {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part);
    }
    hasher.finalize().into()
}

/// Seal `plaintext` under `key`'s material, binding `context` and the envelope's whole
/// header into the ciphertext as additional authenticated data.
///
/// Returns `None` only if the AEAD itself refuses the input (a plaintext larger
/// than AES-GCM can carry), which the modelled 4096-byte bound already excludes, or if the
/// platform refuses to produce entropy.
pub fn seal(
    key: &Cmk,
    plaintext: &[u8],
    context: Option<&HashMap<String, String>>,
) -> Option<Vec<u8>> {
    let material = key.effective_material();
    let cipher = cipher(material)?;
    let mut random = [0u8; SEAL_RANDOM_LEN];
    SystemRandom::new().fill(&mut random).ok()?;
    let nonce: [u8; NONCE_LEN_BYTES] = random[..NONCE_LEN_BYTES].try_into().ok()?;

    let mut blob = Vec::with_capacity(HEADER_LEN + plaintext.len() + TAG_LEN);
    blob.extend_from_slice(&ENVELOPE_SIGNATURE);
    blob.extend_from_slice(&key_handle(&key.key_id));
    blob.extend_from_slice(&material_handle(material));
    blob.extend_from_slice(&context_digest(context));
    blob.extend_from_slice(&random);
    let aad = sealed_aad(&blob, context);

    // `seal_in_place_append_tag` leaves `body` holding the ciphertext followed by
    // the 16-byte authentication tag.
    let mut body = plaintext.to_vec();
    cipher
        .seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(aad.as_slice()),
            &mut body,
        )
        .ok()?;
    blob.extend_from_slice(&body);
    Some(blob)
}

/// Read the envelope a `CiphertextBlob` carries, or `None` when the bytes are not
/// one — which is what makes a foreign or truncated blob an
/// `InvalidCiphertextException` instead of a panic.
///
/// What this answers is also what tells the two ciphertext FORMS a KMS key opens apart
/// (see [`crate::ops::decrypt`]): bytes carrying this scheme's signature and a whole header
/// were sealed by the key their key handle names, and bytes that do not were produced
/// outside KMS under the public half of a key pair. A ciphertext produced under a public
/// half is uniformly random to this reader, so the chance of its leading bytes being taken
/// for the signature is that of guessing all five of them.
pub fn parse_envelope(blob: &[u8]) -> Option<Envelope> {
    if blob.len() < HEADER_LEN + TAG_LEN || !blob.starts_with(&ENVELOPE_SIGNATURE) {
        return None;
    }
    let (header, body) = blob.split_at(HEADER_LEN);
    let region = &header[ENVELOPE_SIGNATURE.len()..];
    let key_handle: [u8; HANDLE_LEN] = region[..HANDLE_LEN].try_into().ok()?;
    let material_handle: [u8; HANDLE_LEN] = region[HANDLE_LEN..2 * HANDLE_LEN].try_into().ok()?;
    let context_digest: [u8; HANDLE_LEN] =
        region[2 * HANDLE_LEN..3 * HANDLE_LEN].try_into().ok()?;
    let nonce: [u8; NONCE_LEN_BYTES] =
        region[3 * HANDLE_LEN..3 * HANDLE_LEN + NONCE_LEN_BYTES].try_into().ok()?;
    Some(Envelope {
        header: header.to_vec(),
        key_handle,
        material_handle,
        context_digest,
        nonce,
        body: body.to_vec(),
    })
}

/// The key of `region`'s endpoint whose material sealed `envelope`, or `None` when this
/// endpoint holds no such key.
///
/// The envelope names it by a one-way handle rather than by its key id, so the key is
/// found by handling the keys this endpoint holds — the lookup a ciphertext needs, which
/// names a key and nothing else. Material the keys of a multi-Region set SHARE is held by
/// every member under the set's shared key id, so a replica answers for its primary's
/// ciphertexts here as usual.
pub fn sealing_key<'a>(
    state: &'a ComAmazonawsKmsTrentserviceState,
    region: &str,
    envelope: &Envelope,
) -> Option<&'a Cmk> {
    state
        .keys
        .values()
        .find(|key| key.region == region && key_handle(&key.key_id) == envelope.key_handle)
}

/// What opening a ciphertext envelope yielded: the plaintext, and which version of
/// the key's material opened it.
pub struct Opened {
    /// The recovered plaintext.
    pub plaintext: Vec<u8>,
    /// The `KeyMaterialId` of the material that opened the ciphertext — the
    /// material that sealed it, which after a rotation need not be the key's
    /// current one.
    pub key_material_id: Option<String>,
}

/// Open an envelope with `key`'s material under `context`.
///
/// The version of the key's material that sealed it is the one its material handle names,
/// out of the versions the key still holds: the one current now, and the ones rotation
/// replaced. A KMS key keeps the material it has encrypted under, so a ciphertext sealed
/// before a rotation still decrypts after it.
///
/// `None` means the ciphertext does not open: it was sealed under a different encryption
/// context, under material this key no longer holds, or it has been altered — the
/// authentication tag covers the whole header beside the body, so altering any of it is
/// the same answer.
pub fn unseal(
    key: &Cmk,
    envelope: &Envelope,
    context: Option<&HashMap<String, String>>,
) -> Option<Opened> {
    if context_digest(context) != envelope.context_digest {
        return None;
    }
    let aad = sealed_aad(&envelope.header, context);
    key.open_candidates()
        .into_iter()
        .filter(|material| material_handle(material) == envelope.material_handle)
        .find_map(|material| {
            let cipher = cipher(material)?;
            let mut body = envelope.body.clone();
            let plaintext = cipher
                .open_in_place(
                    Nonce::assume_unique_for_key(envelope.nonce),
                    Aad::from(aad.as_slice()),
                    &mut body,
                )
                .ok()?;
            Some(Opened {
                plaintext: plaintext.to_vec(),
                key_material_id: material.id(),
            })
        })
}

/// What a sealing authenticates: the envelope's whole header, then the canonical
/// encryption context. Binding the header is what makes every byte of it — the key and
/// material handles, the context digest and the sealing randomness — part of what the
/// authentication tag covers.
fn sealed_aad(header: &[u8], context: Option<&HashMap<String, String>>) -> Vec<u8> {
    let mut aad = header.to_vec();
    aad.extend_from_slice(&encryption_context_aad(context));
    aad
}

/// The encryption context as additional authenticated data.
///
/// The context is an unordered map, so it is canonicalized before it is
/// authenticated: entries sorted by key, each key and value length-prefixed so no
/// two different maps can encode to the same bytes. An absent context and an empty
/// one authenticate identically, which is what makes them interchangeable.
fn encryption_context_aad(context: Option<&HashMap<String, String>>) -> Vec<u8> {
    let mut entries: Vec<(&str, &str)> = context
        .map(|context| {
            context
                .iter()
                .map(|(key, value)| (key.as_str(), value.as_str()))
                .collect()
        })
        .unwrap_or_default();
    entries.sort_unstable();

    let mut aad = Vec::new();
    for (key, value) in entries {
        for part in [key, value] {
            let len = u32::try_from(part.len()).unwrap_or(u32::MAX);
            aad.extend_from_slice(&len.to_be_bytes());
            aad.extend_from_slice(part.as_bytes());
        }
    }
    aad
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The region the signature states the length of is the region the envelope writes, and
    /// the header is the two together — so a reader that trusts the length field reads
    /// exactly the bytes this module wrote.
    #[test]
    fn the_signature_states_the_length_of_the_region_that_follows_it() {
        let stated = usize::from(u16::from_be_bytes([
            ENVELOPE_SIGNATURE[3],
            ENVELOPE_SIGNATURE[4],
        ]));
        // (what the region holds, how many bytes of it)
        let members: [(&str, usize); 4] = [
            ("the key handle", HANDLE_LEN),
            ("the material handle", HANDLE_LEN),
            ("the context digest", HANDLE_LEN),
            ("the sealing randomness", SEAL_RANDOM_LEN),
        ];
        let written: usize = members.iter().map(|(_, len)| len).sum();
        assert_eq!(
            stated, written,
            "case the region's members: the signature states {stated} bytes and the region \
             writes {written} ({members:?})"
        );
        assert_eq!(
            stated + ENVELOPE_SIGNATURE.len(),
            HEADER_LEN,
            "case the header: expected the signature and the region it states, got {HEADER_LEN}"
        );
        let random = members
            .iter()
            .find(|(what, _)| *what == "the sealing randomness")
            .map_or(0, |(_, len)| *len);
        assert!(
            random >= NONCE_LEN_BYTES,
            "case the sealing randomness: it has to carry the {NONCE_LEN_BYTES}-byte nonce, \
             got {random}"
        );
    }
}
