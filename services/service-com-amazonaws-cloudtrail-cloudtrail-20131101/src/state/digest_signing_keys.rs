// SPDX-License-Identifier: CC0-1.0

//! The digest-signing key pairs of a Region: the pairs CloudTrail signs that Region's digest
//! files with, and whose public halves `ListPublicKeys` reports.
//!
//! "CloudTrail uses different private and public key pairs per Region. Each digest file is
//! signed with a private key unique to its Region", and the public half "is needed to validate
//! digest files that were signed with its corresponding private key". A reported key is
//! therefore only a key if the service HOLDS the pair: a client finds it by the fingerprint a
//! digest file records ([`key_pair_by_fingerprint`]) and checks that digest's signature with
//! the body the listing carried. So a pair here is GENERATED — a real RSA key pair whose
//! private half stays in this store and whose public half is what a listing reports — and
//! never computed out of the Region and the clock, which yields a body that is not a key and
//! against which no signature can be checked.
//!
//! A Region's pairs are minted in SETS: one rotation of a Region's schedule mints
//! [`KEYS_PER_ROTATION`] pairs together, and they are valid over the same range — which is why
//! the entries of one listing carry one validity range rather than being spread across the
//! window asked about. The next rotation's set takes over when that range ends, so which
//! pairs exist follows from the Region and the clock alone and nothing a caller stored.
//!
//! Minting is the only write on this path, and it is one the CLOCK owes: a rotation whose
//! instant has passed happened whether or not anybody asked, and the set it minted is kept
//! here so that every later reader is answered the very same keys. Nothing a request carries
//! decides what is minted.

use std::collections::BTreeMap;

use ::md5::Digest as _;
use ::service_common::jws_signing::{SigningKey, RS256};

use crate::ops::types::PublicKey;

/// The first instant of a Region's key schedule: the date of the API version this service's
/// model is named for (`CloudTrail_20131101`, API version 2013-11-01), in whole milliseconds
/// since the epoch. No digest file — and so no key that signed one — predates the service
/// itself, which is what bounds how far back a listing can reach.
pub const SCHEDULE_START_MILLIS: i64 = 1_383_264_000_000;

/// How long one set of a Region's key pairs stays valid: 30 days, the span each key a recorded
/// listing reports is valid for, counted from the instant the set was minted rather than from
/// any calendar boundary.
pub const VALIDITY_SPAN_MILLIS: i64 = 30 * 24 * 60 * 60 * 1_000;

/// How many pairs one rotation of a Region's schedule mints: four, the number of entries a
/// recorded listing of a single window reports, all of them sharing that set's validity range.
pub const KEYS_PER_ROTATION: usize = 4;

/// One digest-signing key pair of a Region: the pair itself and the range it is valid over.
///
/// Only the PUBLIC half ever leaves the store as bytes ([`Self::public_key_der`],
/// [`Self::fingerprint`]); the private half is reachable only through [`Self::sign`], which
/// answers a signature and never the key.
#[derive(Debug, Clone)]
pub struct DigestSigningKeyPair {
    /// The generated pair, held by the one signing-key type this workspace mints and signs
    /// with ([`service_common::jws_signing::SigningKey`]).
    key: SigningKey,
    /// "The starting time of validity of the public key": the instant the set this pair
    /// belongs to was minted.
    validity_start_millis: i64,
    /// "The ending time of validity of the public key": one validity span after that.
    validity_end_millis: i64,
}

impl DigestSigningKeyPair {
    /// "The DER encoded public key value in PKCS#1 format" (`PublicKey$Value`): the RFC 8017
    /// `RSAPublicKey` body of this pair's public half, as the cryptography library encodes the
    /// key it generated.
    #[must_use]
    pub fn public_key_der(&self) -> Vec<u8> {
        self.key.public_key_der()
    }

    /// "The fingerprint of the public key" (`PublicKey$Fingerprint`): the MD5 digest of that
    /// DER body, hex-encoded — the form a digest file records the key that signed it by, so a
    /// client can match the two.
    #[must_use]
    pub fn fingerprint(&self) -> String {
        fingerprint_of(&self.public_key_der())
    }

    /// The instant this pair's validity begins, in whole milliseconds since the epoch.
    #[must_use]
    pub fn validity_start_millis(&self) -> i64 {
        self.validity_start_millis
    }

    /// The instant this pair's validity ends.
    #[must_use]
    pub fn validity_end_millis(&self) -> i64 {
        self.validity_end_millis
    }

    /// The signature over `payload` made with this pair's PRIVATE half — what signing a digest
    /// file with it produces, and what the reported public half verifies.
    ///
    /// `None` when the library could not sign, so there is either a signature or nothing.
    #[must_use]
    pub fn sign(&self, payload: &[u8]) -> Option<Vec<u8>> {
        self.key.sign(payload)
    }

    /// This pair's public half as the modelled `PublicKey` a listing reports.
    fn reported(&self) -> PublicKey {
        let value = self.public_key_der();
        PublicKey {
            fingerprint: Some(fingerprint_of(&value)),
            value: Some(value),
            validity_start_time: Some(::aws_smithy_types::DateTime::from_millis(
                self.validity_start_millis,
            )),
            validity_end_time: Some(::aws_smithy_types::DateTime::from_millis(
                self.validity_end_millis,
            )),
        }
    }
}

/// Every key pair a Region has minted, keyed by Region and then by the rotation that minted
/// the set — the shape [`crate::state::ComAmazonawsCloudtrailCloudtrail20131101State`] holds
/// them in.
pub type MintedKeyPairs = BTreeMap<String, BTreeMap<i64, Vec<DigestSigningKeyPair>>>;

/// "The fingerprint of the public key": the MD5 digest of a DER public key, hex-encoded.
#[must_use]
pub fn fingerprint_of(der: &[u8]) -> String {
    ::hex::encode(::md5::Md5::digest(der))
}

/// Why a Region's keys could not be reported: not an answer a listing can give, so the
/// operation states a modelled failure rather than a short list, which a client would read as
/// "this Region has no keys in that window".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeysUnavailable {
    /// The engine carries no store for this service, so there is no Region to report for.
    NoStore,
    /// The store already holds [`RETAINED_KEY_PAIR_LIMIT`] key pairs, so this rotation's set
    /// was not generated. Nothing a listing can answer: the set exists on the schedule, and
    /// the emulator will not claim the Region has no keys there.
    KeyMaterialExhausted,
}

/// The public keys of `region` whose validity range overlaps the window `[from, to]`, the set
/// minted earliest first — "all public keys whose private keys were used to sign the digest
/// files within the specified time range".
///
/// Two bounds hold whatever the request asks for: nothing before the schedule's start exists,
/// and neither does a set minted after `now`, because CloudTrail has not generated it yet. So
/// however wide a window is, it reaches no more than the rotations the schedule has had since
/// [`SCHEDULE_START_MILLIS`], each of which is generated once and then read from the store —
/// and generating a key pair is CPU-bound work, which is why the caller runs this off the
/// async worker.
pub fn keys_in_window<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    from: i64,
    to: i64,
    now: i64,
) -> Result<Vec<PublicKey>, KeysUnavailable> {
    let state = super::service_state(engine).ok_or(KeysUnavailable::NoStore)?;
    let mut reported = Vec::new();
    for rotation in rotations_overlapping(from, to, now) {
        for pair in rotation_of(&state, region, rotation)? {
            reported.push(pair.reported());
        }
    }
    Ok(reported)
}

/// The pair of `region` whose public half has this `fingerprint`, if the Region has minted it:
/// the lookup a client validating a digest file makes, since a digest file names its signing
/// key by fingerprint and `ListPublicKeys` is how that name is resolved to a key.
pub fn key_pair_by_fingerprint<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    fingerprint: &str,
) -> Option<DigestSigningKeyPair> {
    let state = super::service_state(engine)?;
    let store = state.lock();
    store
        .digest_signing_keys
        .get(region)?
        .values()
        .flatten()
        .find(|pair| pair.fingerprint() == fingerprint)
        .cloned()
}

/// How many rotations of the schedule one listing reads: three spans, so a window selects at
/// most the sets of five consecutive rotations — the three the span covers, the one its end
/// falls in and the one its start can open on — and one call generates at most
/// `KEYS_PER_ROTATION * 5` key pairs.
///
/// A bound the emulator sets, not one the service publishes: generating a key pair is real
/// CPU-bound work, and without it the instants a request writes would decide how many pairs
/// the process generates — one per rotation of a schedule that is years long and grows every
/// month. `InvalidTimeRangeException` is the modelled refusal for a window past it
/// ([`window_exceeds_reported_span`]), the arm that "occurs if … the time range is outside the
/// range of possible values".
pub const MAX_ROTATIONS_PER_LISTING: i64 = 3;

/// The widest span of the schedule one listing reads, in milliseconds: the rotations
/// [`MAX_ROTATIONS_PER_LISTING`] allows.
pub const MAX_WINDOW_SPAN_MILLIS: i64 = MAX_ROTATIONS_PER_LISTING * VALIDITY_SPAN_MILLIS;

/// The most key pairs this store retains, over every Region together: enough for the whole
/// schedule of a dozen Regions, which is far more than a client reads, and a ceiling the store
/// cannot grow past however many Regions a caller signs for.
///
/// The Region a listing answers for is the one its credential scope names, which no registry
/// bounds, so without this the Regions a caller can name would decide how much key material
/// the process holds. Nothing is evicted — a key a listing reported stays the key it reported
/// — so what the limit does is stop MINTING: past it a rotation the store does not already
/// hold is [`KeysUnavailable::KeyMaterialExhausted`], which the operation states as a modelled
/// failure rather than answering a Region's window with keys missing from it.
pub const RETAINED_KEY_PAIR_LIMIT: usize = 8_192;

/// Whether the window `[from, to]` reaches over more of the schedule than one listing reads
/// ([`MAX_ROTATIONS_PER_LISTING`]).
///
/// Measured over the part of the window that can hold keys — from its start to the instant of
/// the call, since no key minted after that exists — so a window reaching into the future is
/// no wider here than one ending now.
#[must_use]
pub fn window_exceeds_reported_span(from: i64, to: i64, now: i64) -> bool {
    to.min(now).saturating_sub(from) > MAX_WINDOW_SPAN_MILLIS
}

/// Which rotations of a Region's schedule a window selects: every one whose set is valid over
/// an instant of `[from, to]` and was minted no later than `now`.
///
/// Pure arithmetic over the schedule, so a window selects its rotations before any pair is
/// minted for it — a rotation no listing reaches mints nothing.
fn rotations_overlapping(from: i64, to: i64, now: i64) -> Vec<i64> {
    // A set CloudTrail has not minted yet is no part of any answer, so the window reaches no
    // further than the instant of the call however far ahead its end lies.
    let latest = to.min(now);
    let last = rotations_by(latest);
    // The set before the one the window opens in ends exactly where that one begins, so it
    // still overlaps a window opening on that instant; the test below drops it otherwise.
    let first = rotations_by(from).saturating_sub(1).max(0);
    // However wide the window, a listing reads no more of the schedule than
    // [`MAX_ROTATIONS_PER_LISTING`] spans — the same bound the operation refuses a wider window
    // past, applied again here so this function cannot be asked for more work than that
    // whatever reaches it. The one extra rotation is what keeps the clamp from ever cutting a
    // set the overlap rule includes: a window of the full span can open exactly on a rotation
    // instant, and the set before that one ends on it.
    let first = first.max(last.saturating_sub(MAX_ROTATIONS_PER_LISTING + 1));
    if first > last {
        return Vec::new();
    }
    (first..=last)
        .filter(|&rotation| {
            let start = rotation_start_millis(rotation);
            start <= latest && validity_end_millis(start) >= from
        })
        .collect()
}

/// How many rotations the schedule has had by the instant `millis`, counted from
/// [`SCHEDULE_START_MILLIS`]. Negative for an instant before the schedule began, which is how
/// [`rotations_overlapping`] reads a window reaching back past it.
fn rotations_by(millis: i64) -> i64 {
    millis
        .saturating_sub(SCHEDULE_START_MILLIS)
        .div_euclid(VALIDITY_SPAN_MILLIS)
}

/// The instant `rotation` minted its set: the schedule's own cadence counted from its start,
/// which is one validity span — the next set takes over as the one in use runs out.
fn rotation_start_millis(rotation: i64) -> i64 {
    SCHEDULE_START_MILLIS.saturating_add(rotation.saturating_mul(VALIDITY_SPAN_MILLIS))
}

/// The instant the set minted at `start` stops being valid: exactly one validity span later.
fn validity_end_millis(start: i64) -> i64 {
    start.saturating_add(VALIDITY_SPAN_MILLIS)
}

/// The set `region` minted at `rotation`, minting it first if this Region has not reached that
/// rotation in this store yet.
///
/// The pairs are generated with NO lock held and the store keeps whichever set reached it
/// first, so two callers racing on the same rotation are answered the same keys and a reader
/// never sees a Region's rotation change under it.
///
/// Nothing is minted once the store holds [`RETAINED_KEY_PAIR_LIMIT`] pairs, which is what
/// keeps the key material this process generates and retains bounded whatever Regions and
/// windows reach it; a rotation that could not be minted is
/// [`KeysUnavailable::KeyMaterialExhausted`] rather than a set with nothing in it.
fn rotation_of(
    state: &::engine::ServiceState<super::ComAmazonawsCloudtrailCloudtrail20131101State>,
    region: &str,
    rotation: i64,
) -> Result<Vec<DigestSigningKeyPair>, KeysUnavailable> {
    {
        let store = state.lock();
        if let Some(minted) = store
            .digest_signing_keys
            .get(region)
            .and_then(|rotations| rotations.get(&rotation))
        {
            return Ok(minted.clone());
        }
        if retained_key_pairs(&store) >= RETAINED_KEY_PAIR_LIMIT {
            return Err(KeysUnavailable::KeyMaterialExhausted);
        }
    }
    let pairs = mint_rotation(rotation);
    let mut store = state.lock();
    Ok(store
        .digest_signing_keys
        .entry(region.to_string())
        .or_default()
        .entry(rotation)
        .or_insert(pairs)
        .clone())
}

/// How many key pairs this store holds over every Region together, which is what
/// [`RETAINED_KEY_PAIR_LIMIT`] bounds.
fn retained_key_pairs(store: &super::ComAmazonawsCloudtrailCloudtrail20131101State) -> usize {
    store
        .digest_signing_keys
        .values()
        .flat_map(::std::collections::BTreeMap::values)
        .map(Vec::len)
        .sum()
}

/// The [`KEYS_PER_ROTATION`] pairs one rotation mints, all carrying that rotation's own
/// validity range.
///
/// A pair the library could not generate is left out rather than replaced by something that is
/// not a key: the Region then reports the pairs it does hold, and nothing claims a key exists
/// that cannot sign or verify anything.
fn mint_rotation(rotation: i64) -> Vec<DigestSigningKeyPair> {
    let validity_start_millis = rotation_start_millis(rotation);
    let validity_end_millis = validity_end_millis(validity_start_millis);
    (0..KEYS_PER_ROTATION)
        .filter_map(|_| {
            Some(DigestSigningKeyPair {
                // RSASSA-PKCS1-v1_5 over SHA-256 with a 2048-bit modulus: the key family a
                // CloudTrail digest file's signature is made and checked under.
                key: SigningKey::generate(RS256)?,
                validity_start_millis,
                validity_end_millis,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the pairs of one rotation are minted together and share that rotation's validity
    /// range, which runs for exactly one span, and each pair is a real RSA key pair — its
    /// private half signs what its reported public half verifies.
    ///
    /// The rows differ along what the rule generalises over: WHICH rotation of the schedule is
    /// minted — its first, one in the middle, and the one in progress at the time of the test.
    #[test]
    fn a_rotation_mints_one_set_of_real_pairs_over_one_validity_range() {
        let current = rotations_by(crate::state::millis_of(::std::time::SystemTime::now()));
        for rotation in [0_i64, 17, current] {
            let case = format!("rotation {rotation}");
            let pairs = mint_rotation(rotation);
            assert_eq!(
                pairs.len(),
                KEYS_PER_ROTATION,
                "case {case}: expected {KEYS_PER_ROTATION} pairs in the set, got {}",
                pairs.len()
            );
            let expected_start = rotation_start_millis(rotation);
            let mut fingerprints = Vec::new();
            for pair in &pairs {
                assert_eq!(
                    (pair.validity_start_millis(), pair.validity_end_millis()),
                    (expected_start, expected_start + VALIDITY_SPAN_MILLIS),
                    "case {case}: expected the set's one validity range, got {pair:?}"
                );
                // The reported body is the public half of the pair the store holds: a
                // signature made with the private half verifies under it.
                let der = pair.public_key_der();
                let payload = b"a CloudTrail digest file";
                let signature = pair
                    .sign(payload)
                    .unwrap_or_else(|| panic!("case {case}: the pair signed nothing"));
                ::aws_lc_rs::signature::UnparsedPublicKey::new(
                    &::aws_lc_rs::signature::RSA_PKCS1_2048_8192_SHA256,
                    &der,
                )
                .verify(payload, &signature)
                .unwrap_or_else(|error| {
                    panic!("case {case}: the reported key verifies nothing: {error}")
                });
                assert_eq!(
                    pair.fingerprint(),
                    fingerprint_of(&der),
                    "case {case}: expected the fingerprint of the reported body, got {pair:?}"
                );
                fingerprints.push(pair.fingerprint());
            }
            fingerprints.sort();
            let minted = fingerprints.len();
            fingerprints.dedup();
            assert_eq!(
                fingerprints.len(),
                minted,
                "case {case}: expected a distinct pair per key of the set, got {fingerprints:?}"
            );
        }
    }

    /// RULE: the key material this store retains is bounded, and the bound is never answered as
    /// a Region whose window simply has no keys: a rotation the store cannot mint any more is
    /// reported as unavailable, while a rotation it already holds is still answered.
    #[test]
    fn a_full_store_reports_a_rotation_it_cannot_mint_rather_than_no_keys() {
        const REGION: &str = "us-east-1";
        const ELSEWHERE: &str = "eu-west-1";
        /// A rotation the filled store holds, and one it does not.
        const HELD_FROM: i64 = 1_000;
        let held_rotation = HELD_FROM;
        let unheld_rotation = HELD_FROM - 1;

        let engine = ::engine::InMemoryEngine::new();
        let state = crate::state::service_state(&engine).expect("the engine carries this store");
        // One generated set, repeated up to the limit: a pair holds its private key behind an
        // `Arc`, so filling the store this way generates one set rather than thousands.
        let set = mint_rotation(held_rotation);
        {
            let mut store = state.lock();
            let rotations = store
                .digest_signing_keys
                .entry(REGION.to_string())
                .or_default();
            let mut retained = 0;
            let mut rotation = held_rotation;
            while retained < RETAINED_KEY_PAIR_LIMIT {
                rotations.insert(rotation, set.clone());
                retained += set.len();
                rotation += 1;
            }
        }

        for (case, region, rotation, expected) in [
            (
                "a rotation the full store already holds",
                REGION,
                held_rotation,
                Ok(set.len()),
            ),
            (
                "a rotation the full store would have to mint",
                REGION,
                unheld_rotation,
                Err(KeysUnavailable::KeyMaterialExhausted),
            ),
            (
                "another Region of the full store",
                ELSEWHERE,
                held_rotation,
                Err(KeysUnavailable::KeyMaterialExhausted),
            ),
        ] {
            let answered = rotation_of(&state, region, rotation).map(|pairs| pairs.len());
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }

        // And a listing over a window of the rotation it cannot mint states that rather than
        // reporting the Region with those keys missing.
        let unheld_start = rotation_start_millis(unheld_rotation);
        let answered = keys_in_window(
            &engine,
            REGION,
            unheld_start,
            unheld_start,
            unheld_start + VALIDITY_SPAN_MILLIS / 2,
        )
        .map(|keys| keys.len());
        assert_eq!(
            answered,
            Err(KeysUnavailable::KeyMaterialExhausted),
            "case a window of a rotation the full store cannot mint: expected it reported \
             unavailable, got {answered:?}"
        );
    }

    /// RULE: a window selects every rotation whose validity range overlaps it and none minted
    /// after the call, so the selection follows from the schedule alone.
    ///
    /// The rows differ along what the rule generalises over: how wide the window is, where it
    /// sits (before the schedule, inside it, straddling the call, wholly ahead) and whether its
    /// bounds coincide with a rotation instant.
    #[test]
    fn a_window_selects_the_rotations_its_instants_fall_in() {
        let now = rotation_start_millis(40) + VALIDITY_SPAN_MILLIS / 2;
        // (case, from, to, the rotations the window must select)
        let cases: [(&str, i64, i64, Vec<i64>); 7] = [
            ("the instant of the call", now, now, vec![40]),
            (
                "a window inside one rotation",
                now - 1_000,
                now + 1_000,
                vec![40],
            ),
            (
                "a window opening exactly on a rotation instant",
                rotation_start_millis(40),
                rotation_start_millis(40),
                vec![39, 40],
            ),
            (
                "three rotations back to the call",
                rotation_start_millis(38),
                now,
                vec![37, 38, 39, 40],
            ),
            (
                "a window of the full span opening exactly on a rotation instant",
                rotation_start_millis(37),
                rotation_start_millis(40),
                vec![36, 37, 38, 39, 40],
            ),
            (
                "a window reaching past the call",
                now,
                now + 10 * VALIDITY_SPAN_MILLIS,
                vec![40],
            ),
            (
                "a window before the schedule began",
                SCHEDULE_START_MILLIS - 10 * VALIDITY_SPAN_MILLIS,
                SCHEDULE_START_MILLIS - VALIDITY_SPAN_MILLIS - 1,
                Vec::new(),
            ),
        ];
        for (case, from, to, expected) in cases {
            let selected = rotations_overlapping(from, to, now);
            assert_eq!(
                selected, expected,
                "case {case:?}: expected the rotations {expected:?}, got {selected:?}"
            );
        }
    }
}
