// SPDX-License-Identifier: CC0-1.0

//! The ADMINISTRATOR PASSWORD a Windows instance's boot generates, and the blob EC2 publishes
//! it as.
//!
//! "The Windows password is generated at boot by the EC2Config service or EC2Launch scripts …
//! This usually only happens the first time an instance is launched. … The password is
//! encrypted using the key pair that you specified when you launched the instance. You must
//! provide the corresponding key pair file" (`GetPasswordData`). So the blob is minted by the
//! LAUNCH, once, from two things the launch already decided — the AMI's `Image$Platform` and
//! the key pair its `KeyName` named — and the read that reports it writes nothing:
//!
//! * a launch from a WINDOWS image ([`super::IMAGE_PLATFORM_WINDOWS`]) that named an RSA key
//!   pair this account holds the public half of gets a password generated for it and stored
//!   encrypted under that public key, so the caller decrypts it with the private half the
//!   create handed it and nobody else can;
//! * every other launch gets none, which is the empty string `GetPasswordData` documents for
//!   an instance whose password is not available — a non-Windows image runs no Windows boot
//!   agent, a launch that named no key pair has no key to encrypt under, and an ED25519 key
//!   pair is not a key RSA encryption can be performed with.
//!
//! The generation is the BOOT's, so the blob falls due when the guest's own boot does
//! ([`super::TRANSITION_DELAY`] after the launch, the one span this crate owes a clock-driven
//! move): a caller that asks before then is answered the empty string, which is exactly what
//! "if you try to retrieve the password before it's available, the output returns an empty
//! string" describes — AWS's own latency for it being "a few minutes", which this emulator does
//! not model. The due instant is STORED and nothing sleeps for it, and it is derived from the
//! stored launch instant rather than from the clock of whoever read, so every read reports the
//! one `Timestamp`.
//!
//! The ciphertext is one RSA block under the key pair's own modulus, produced by the
//! `aws-lc-rs` RSA implementation this crate already generates its key pairs with, under
//! PKCS#1 v1.5 — the padding `openssl rsautl -decrypt` and the AWS CLI's
//! `get-password-data --priv-launch-key` read a password blob with. Nothing here is
//! synthesised to look encrypted: a caller holding the private half gets the password back,
//! and a caller holding another key pair's does not.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every other
//! primitive there.

use ::std::time::SystemTime;

use super::{ComAmazonawsEc2Amazonec2State, IMAGE_PLATFORM_WINDOWS, TRANSITION_DELAY};

/// How many characters the Administrator password a Windows boot generates is.
///
/// CHOSEN, not a documented figure: EC2 publishes no length for the password its boot agent
/// generates. It is long enough that the generated secret cannot be guessed and well inside one
/// RSA block under the smallest modulus a key pair of this service carries
/// ([`super::RSA_KEY_PAIR_MODULUS_BITS`]), which is what the blob has to fit in.
pub const ADMINISTRATOR_PASSWORD_LENGTH: usize = 32;

/// The characters that password is drawn from: the printable ASCII letters and digits with two
/// punctuation marks, and no whitespace — what a Windows logon prompt takes typed back.
///
/// Exactly 64 of them, so a uniformly random byte maps onto one without bias.
const ADMINISTRATOR_PASSWORD_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789%*";

/// The password data EC2 holds for ONE instance: the blob it publishes and the instant the
/// boot that generated it wrote it.
#[derive(Clone)]
pub struct WindowsPasswordData {
    /// "The password of the instance" (`GetPasswordDataResult$PasswordData`): the generated
    /// password encrypted under the launch key pair's public key, base64 encoded.
    pub password_data: String,
    /// "The time the data was last updated" (`GetPasswordDataResult$Timestamp`) — which is when
    /// the guest's boot generated the password, derived from the stored launch instant, and
    /// also the instant from which there is anything to report at all.
    pub generated_at: SystemTime,
}

/// Redacts the blob: a derived `Debug` would carry the encrypted password into any formatter
/// this value reaches, including a log line — the same reading
/// [`super::GeneratedKeyPair`] takes of the private half of a key pair.
impl ::std::fmt::Debug for WindowsPasswordData {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        f.debug_struct("WindowsPasswordData")
            .field("generated_at", &self.generated_at)
            .finish_non_exhaustive()
    }
}

/// A freshly generated Administrator password: [`ADMINISTRATOR_PASSWORD_LENGTH`] characters
/// drawn uniformly from [`ADMINISTRATOR_PASSWORD_ALPHABET`].
///
/// The bytes come from the cryptographic generator this crate already mints its secrets with
/// (`aws_lc_rs::rand`), never from the request: the password is a secret of the MACHINE and
/// nothing a caller sent decides it. `None` when that generator does not answer, which is a
/// password this service never had rather than a weak one.
fn generate_administrator_password() -> Option<String> {
    let mut bytes = [0u8; ADMINISTRATOR_PASSWORD_LENGTH];
    ::aws_lc_rs::rand::fill(&mut bytes).ok()?;
    Some(
        bytes
            .iter()
            .map(|byte| {
                char::from(
                    ADMINISTRATOR_PASSWORD_ALPHABET
                        [usize::from(*byte) % ADMINISTRATOR_PASSWORD_ALPHABET.len()],
                )
            })
            .collect(),
    )
}

/// `password` encrypted to the key pair whose public half is the OpenSSH public key line
/// `public_key`, as the base64 text `GetPasswordData` publishes — or `None` when that key
/// encrypts nothing (an ED25519 key pair, or material that does not read back as a key).
///
/// One RSA block under that key's own modulus, PKCS#1 v1.5 padded: the ciphertext is exactly
/// `(modulus bit length + 7) / 8` bytes, which is what a client that decrypts it with the
/// private half expects to be handed.
pub fn encrypted_password_data(public_key: &str, password: &str) -> Option<String> {
    use ::base64::Engine as _;

    let parsed = ::ssh_key::PublicKey::from_openssh(public_key).ok()?;
    let ::ssh_key::public::KeyData::Rsa(rsa) = parsed.key_data() else {
        // Windows password retrieval is RSA's: there is no RSA block to publish under an
        // Edwards curve key, so such an instance has no password data — the documented empty
        // string rather than a blob nothing could decrypt.
        return None;
    };
    let encrypting = ::aws_lc_rs::rsa::Pkcs1PublicEncryptingKey::new(
        ::aws_lc_rs::rsa::PublicEncryptingKey::from_der(&super::rsa_subject_public_key_info(rsa)?)
            .ok()?,
    )
    .ok()?;
    let mut block = vec![0u8; encrypting.key_size_bytes()];
    let written = encrypting.encrypt(password.as_bytes(), &mut block).ok()?.len();
    block.truncate(written);
    Some(::base64::engine::general_purpose::STANDARD.encode(&block))
}

impl ComAmazonawsEc2Amazonec2State {
    /// Mint the password data the launch of `instance_id` owes it, if it owes any.
    ///
    /// Called by the store's ONE writer of a launched instance
    /// ([`Self::insert_launched_instance`]), so every launch path — a caller's own, a fleet's —
    /// mints a Windows instance's password by the same rule and no launch path can store a
    /// Windows instance whose boot generates no password.
    ///
    /// Writes nothing for a launch that owes none (see the module docs), and nothing for an
    /// instance this store already holds password data for: "this usually only happens the
    /// first time an instance is launched", so the blob a boot generated is the blob every
    /// later read reports.
    pub(super) fn mint_windows_password_data(&mut self, instance_id: &str) {
        if self.windows_password_data.contains_key(instance_id) {
            return;
        }
        let Some(instance) = self.instances.get(instance_id) else {
            return;
        };
        let runs_windows = instance
            .image_id
            .as_deref()
            .and_then(|image_id| self.images.get(image_id))
            .and_then(|image| image.platform.as_deref())
            .is_some_and(|platform| platform.eq_ignore_ascii_case(IMAGE_PLATFORM_WINDOWS));
        if !runs_windows {
            return;
        }
        let generated_at = instance.launch_time + TRANSITION_DELAY;
        let Some(key_name) = instance.key_name.clone() else {
            return;
        };
        // The key pair is resolved in the Region the instance runs in, which is the Region its
        // launch named the pair from ([`super::instance_region`]): a key pair of another Region
        // is another Region's resource and encrypts nothing here.
        let region = super::instance_region(instance).to_string();
        let Some(public_key) = self
            .key_pair_id_for_name(&region, &key_name)
            .and_then(|key_pair_id| self.key_pairs.get(&key_pair_id))
            .map(|record| record.public_key.clone())
        else {
            return;
        };
        let Some(password_data) = generate_administrator_password()
            .as_deref()
            .and_then(|password| encrypted_password_data(&public_key, password))
        else {
            return;
        };
        self.windows_password_data.insert(
            instance_id.to_string(),
            WindowsPasswordData {
                password_data,
                generated_at,
            },
        );
    }

    /// The password data EC2 PUBLISHES for `instance_id` at `now`, or `None` when it publishes
    /// none — an instance whose boot generates no password at all, and one whose boot has not
    /// generated it yet.
    ///
    /// A pure read: the blob and its instant were written by the launch, so two calls about one
    /// instance answer the same thing and a read can never change what a later caller sees.
    pub fn published_password_data(
        &self,
        instance_id: &str,
        now: SystemTime,
    ) -> Option<&WindowsPasswordData> {
        self.windows_password_data
            .get(instance_id)
            .filter(|held| held.generated_at <= now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{
        generate_key_pair, KEY_FORMAT_PEM, KEY_TYPE_ED25519, KEY_TYPE_RSA,
        RSA_KEY_PAIR_MODULUS_BITS,
    };

    /// How many bytes one RSA block under a key pair of this service's modulus is:
    /// `(modulus bit length + 7) / 8`, which is what a client that decrypts the blob expects
    /// to be handed.
    fn block_bytes() -> usize {
        (RSA_KEY_PAIR_MODULUS_BITS as usize).div_ceil(8)
    }

    /// `blob`, as the ciphertext bytes its base64 text carries.
    fn decoded(blob: &str) -> Vec<u8> {
        use ::base64::Engine as _;

        ::base64::engine::general_purpose::STANDARD
            .decode(blob)
            .expect("the published blob is base64 text")
    }

    /// `pem`, the PKCS#1 private key `CreateKeyPair` hands a caller, as the PKCS#8 DER the RSA
    /// implementation reads a private key from — the conversion a client does for itself when
    /// it feeds the key it saved to a decryption tool.
    fn pkcs8_of(pem: &str) -> Vec<u8> {
        use ::pkcs1::der::Encode as _;

        let (_, pkcs1) = ::pkcs1::der::Document::from_pem(pem).expect("a PEM private key");
        ::pkcs8::PrivateKeyInfo::new(
            ::pkcs8::AlgorithmIdentifierRef {
                oid: ::pkcs1::ALGORITHM_OID,
                parameters: Some(::pkcs1::der::asn1::AnyRef::NULL),
            },
            pkcs1.as_bytes(),
        )
        .to_der()
        .expect("the PKCS#8 wrapper of that key")
    }

    /// What `blob` decrypts to under the private key `pem` carries, or `None` when that key
    /// does not decrypt it — which is what a caller holding ANOTHER key pair's private half
    /// gets.
    fn decrypted(pem: &str, blob: &str) -> Option<String> {
        let private = ::aws_lc_rs::rsa::Pkcs1PrivateDecryptingKey::new(
            ::aws_lc_rs::rsa::PrivateDecryptingKey::from_pkcs8(&pkcs8_of(pem)).ok()?,
        )
        .ok()?;
        let mut plaintext = vec![0u8; private.key_size_bytes()];
        let written = private.decrypt(&decoded(blob), &mut plaintext).ok()?.len();
        plaintext.truncate(written);
        String::from_utf8(plaintext).ok()
    }

    /// A generated password is one a Windows logon prompt takes typed back: printable, with no
    /// whitespace, and long enough not to be guessed.
    ///
    /// Several draws, so the assertion is about the generator rather than about one password.
    #[test]
    fn a_generated_password_is_printable_and_long_enough() {
        for draw in 0..8 {
            let password =
                generate_administrator_password().expect("the generator answers a password");
            assert_eq!(
                password.chars().count(),
                ADMINISTRATOR_PASSWORD_LENGTH,
                "draw {draw}: expected {ADMINISTRATOR_PASSWORD_LENGTH} characters, got \
                 {} in {password:?}",
                password.chars().count()
            );
            assert!(
                password
                    .chars()
                    .all(|character| character.is_ascii_graphic()),
                "draw {draw}: expected printable, whitespace-free characters, got {password:?}"
            );
        }
    }

    /// Two launches do not get one password: the secret is drawn per machine.
    #[test]
    fn two_generated_passwords_differ() {
        let first = generate_administrator_password().expect("a password");
        let second = generate_administrator_password().expect("a password");
        assert_ne!(
            first, second,
            "two draws must differ, got {first:?} twice over"
        );
    }

    /// The blob is one RSA block under the launch key pair's own modulus, and the private half
    /// that key pair's create handed the caller decrypts it back to the password — while a
    /// SECOND key pair's private half does not.
    #[test]
    fn the_blob_decrypts_under_the_launch_key_pair_and_under_no_other() {
        let launch_key = generate_key_pair(KEY_TYPE_RSA, KEY_FORMAT_PEM, "launch-key")
            .expect("an RSA key pair");
        let other_key =
            generate_key_pair(KEY_TYPE_RSA, KEY_FORMAT_PEM, "other-key").expect("an RSA key pair");
        let password = generate_administrator_password().expect("a password");

        let blob = encrypted_password_data(&launch_key.public_key, &password)
            .expect("an RSA public key publishes a blob");
        assert_eq!(
            decoded(&blob).len(),
            block_bytes(),
            "expected exactly one {}-byte RSA block, got {} bytes",
            block_bytes(),
            decoded(&blob).len()
        );
        assert_eq!(
            decrypted(&launch_key.key_material, &blob).as_deref(),
            Some(password.as_str()),
            "the launch key pair's private half must decrypt the blob back to the password, \
             got {:?}",
            decrypted(&launch_key.key_material, &blob)
        );
        assert_eq!(
            decrypted(&other_key.key_material, &blob),
            None,
            "another key pair's private half must not decrypt the blob, got {:?}",
            decrypted(&other_key.key_material, &blob)
        );
    }

    /// Two blobs of one password under one key are not the same bytes: PKCS#1 v1.5 padding is
    /// randomised, so the ciphertext says nothing about how long the password is.
    #[test]
    fn two_blobs_of_one_password_are_not_the_same_bytes() {
        let key = generate_key_pair(KEY_TYPE_RSA, KEY_FORMAT_PEM, "repeat-key")
            .expect("an RSA key pair");
        let password = generate_administrator_password().expect("a password");
        let first = encrypted_password_data(&key.public_key, &password).expect("a blob");
        let second = encrypted_password_data(&key.public_key, &password).expect("a blob");
        assert_ne!(
            first, second,
            "two encryptions of one password must differ, got {first:?} twice over"
        );
        for (case, blob) in [("the first", &first), ("the second", &second)] {
            assert_eq!(
                decrypted(&key.key_material, blob).as_deref(),
                Some(password.as_str()),
                "case {case:?}: both blobs must decrypt to the password, got {:?}",
                decrypted(&key.key_material, blob)
            );
        }
    }

    /// A key that is not an RSA key publishes no blob at all: there is no RSA block to produce
    /// under an Edwards curve key, so such an instance reports the documented empty string.
    #[test]
    fn a_key_that_cannot_carry_an_rsa_block_publishes_none() {
        let ed25519 = generate_key_pair(KEY_TYPE_ED25519, KEY_FORMAT_PEM, "edwards-key")
            .expect("an ED25519 key pair");
        // The rows differ along what a public key can be: another algorithm's real key, a line
        // that is no key at all, and no material.
        for (case, public_key) in [
            ("an ED25519 key pair", ed25519.public_key.as_str()),
            ("material that is no public key", "not-a-public-key"),
            ("no material at all", ""),
        ] {
            assert_eq!(
                encrypted_password_data(public_key, "whatever-the-password"),
                None,
                "case {case:?}: expected no blob, got {:?}",
                encrypted_password_data(public_key, "whatever-the-password")
            );
        }
    }

    /// The blob is PUBLISHED only once the boot that generated it has fallen due: before that
    /// instant the service reports nothing, which is the empty string
    /// "if you try to retrieve the password before it's available".
    #[test]
    fn password_data_is_published_only_from_the_instant_it_was_generated() {
        let mut store = ComAmazonawsEc2Amazonec2State::default();
        let generated_at = SystemTime::UNIX_EPOCH + ::std::time::Duration::from_secs(1_700_000_000);
        store.windows_password_data.insert(
            "i-0123456789abcdef0".to_string(),
            WindowsPasswordData {
                password_data: "a-blob".to_string(),
                generated_at,
            },
        );
        // The rows span the instants either side of the one the data was written at, and an
        // instance nothing was ever written for.
        for (case, instance_id, now, expected) in [
            (
                "a moment before the boot generated it",
                "i-0123456789abcdef0",
                generated_at - ::std::time::Duration::from_millis(1),
                None,
            ),
            (
                "the instant it was generated",
                "i-0123456789abcdef0",
                generated_at,
                Some("a-blob"),
            ),
            (
                "well after it was generated",
                "i-0123456789abcdef0",
                generated_at + ::std::time::Duration::from_secs(86_400),
                Some("a-blob"),
            ),
            (
                "an instance no password was generated for",
                "i-0fedcba9876543210",
                generated_at + ::std::time::Duration::from_secs(86_400),
                None,
            ),
        ] {
            let published = store
                .published_password_data(instance_id, now)
                .map(|held| held.password_data.clone());
            assert_eq!(
                published.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {published:?}"
            );
        }
    }
}
