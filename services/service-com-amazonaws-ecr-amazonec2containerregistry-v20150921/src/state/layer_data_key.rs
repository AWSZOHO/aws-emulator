// SPDX-License-Identifier: CC0-1.0

//! The DATA KEY an object stored into a KMS-encrypted repository is wrapped under, and what
//! the account's event history says about the call that drew it.
//!
//! # The rule this module implements
//!
//! A repository whose `encryptionConfiguration` names a KMS encryption type has its contents
//! "encrypted at rest using server-side encryption with Key Management Service key stored in
//! KMS" (`smithy_query(query="shape",shape="EncryptionConfiguration")`), and that is ENVELOPE
//! encryption: the registry asks the repository's key for a data key, wraps the object it is
//! storing with it, and keeps the sealed copy of that data key beside the object so only that
//! key can open it again. A data key is drawn PER OBJECT — "GenerateDataKey returns a unique
//! symmetric data key for use outside of KMS" — so each distinct object a push stores draws
//! one, and an object the repository already holds is no new object and draws none.
//!
//! Every such call is made under the encryption context this service makes every call on a
//! repository's key under, which names BOTH the repository and the object: the repository's
//! own ARN, under the [`super::key_grant::REPOSITORY_ENCRYPTION_CONTEXT_KEY`] key — the entry
//! the grant a KMS-encrypted repository holds on that key is constrained by
//! ([`super::key_grant`]), which is what confines a key's use to ONE repository and what a key
//! owner groups the calls on their key by — and the object the data key is drawn for, under
//! [`OBJECT_ENCRYPTION_CONTEXT_KEY`], which is what tells one object's data key from another's
//! on the same key.
//!
//! The key is the one the repository's stored configuration reports — the ARN KMS resolved the
//! create's reference to ([`super::encryption_key`]), whichever form that reference took —
//! so every object of one repository is wrapped under that repository's key and under no
//! other. A repository encrypted with an Amazon S3-managed key is under no KMS key of the
//! account's and draws nothing.
//!
//! # Where the material comes from
//!
//! From the KEY SERVICE's own key record, over the shared engine: the data key is drawn from
//! that service's own randomness and sealed under the named key's own material, so the sealed
//! copy is one that service's `Decrypt` opens, and what a key admits is its own judgement —
//! a key of a kind no data key can be wrapped with, or one whose key state admits no
//! cryptographic operation at that moment, wraps nothing for as long as it stays that way.
//! An engine carrying no key service, and an identifier naming no key of this account and
//! Region, establish nothing and wrap nothing.
//!
//! The PLAINTEXT data key is never stored: it is drawn, sealed under the repository's key for
//! the object it was drawn for, and dropped with the call it was drawn for. What the repository
//! keeps is the sealed copy ([`SealedLayerKey`]), which only that key opens, and only under the
//! context the object's own entry is part of; the object's bytes stay in the registry's own
//! store.
//!
//! # What the account's event history says about these calls
//!
//! The call is not one a client made: the client called this service, and the data-key call
//! its object needed was made by this service FOR that client. CloudTrail records such a call
//! as a call of the service that was CALLED — `eventSource` `kms.amazonaws.com`, `eventName`
//! the KMS operation — with the CALLER's own `userIdentity` and `invokedBy` naming this
//! service, through the tree's one builder of such a record
//! ([`::service_common::on_behalf_of_calls`]). The record names the key in its `Resources`, so
//! a lookup by that key reports it, and carries the encryption context the call was made
//! under, so a key owner can tell which repository and which object each of their key's data
//! keys was drawn for. No record carries key material: the `responseElements` of a cryptographic operation
//! are left out of event history exactly as CloudTrail leaves them out. Recording is best
//! effort, like every recorder in this tree: an engine with no event history records nothing
//! and the push it was made for is served exactly as it would be otherwise.

use std::collections::HashMap;
use std::time::SystemTime;

use ::service_com_amazonaws_kms_trentservice::state as kms_store;
use ::service_common::management_events::AuditedResource;
use ::service_common::on_behalf_of_calls::{record_on_behalf_of, OnBehalfOfCall};

use super::*;
// The `eventSource` of the service these calls are made TO, and the service that MADE them as
// the record's `userIdentity.invokedBy` names it: the two this crate's other KMS hop already
// states (`super::key_grant`), so the grant and the calls it authorizes cannot drift apart.
use super::key_grant::{AUDITED_AS, KMS_EVENT_SOURCE};

/// The KMS operation that draws and wraps a data key, as KMS's model names it.
const GENERATE_DATA_KEY_OPERATION: &str = "GenerateDataKey";

/// The resource type a record of a call on a KMS key names it by, in the
/// `AWS::<service>::<resource>` form CloudTrail reports in an event's `Resources`.
const KMS_KEY_RESOURCE_TYPE: &str = "AWS::KMS::Key";

/// The encryption-context key the OBJECT a data key is drawn for is named under.
///
/// A data key is drawn per object, and the entry that says WHICH object is what binds that
/// object's data key to it: material sealed for one object cannot be opened by presenting
/// another's context. It is also why the grant a KMS-encrypted repository holds on its key
/// confines the key by an encryption context SUBSET rather than by the whole context
/// (`GrantConstraints$EncryptionContextSubset`, [`super::key_grant`]) — a constraint naming
/// the repository alone holds for every call on every one of its objects, each of which
/// carries its own object beside the repository.
///
/// A repository's objects are stored as objects of the layer bucket Amazon ECR keeps a
/// registry's layers in ([`object_bucket`]), so the object is named under the entry an object
/// being encrypted at rest is named under, `aws:s3:arn`.
const OBJECT_ENCRYPTION_CONTEXT_KEY: &str = "aws:s3:arn";

/// The bucket Amazon ECR stores the layers of `region`'s registries in: the layer bucket AWS
/// names in the Amazon S3 gateway-endpoint policy it publishes for a VPC whose instances pull
/// from Amazon ECR (`arn:aws:s3:::prod-<region>-starport-layer-bucket/*`), which is where a
/// registry's layer objects live.
fn object_bucket(region: &str) -> String {
    format!("prod-{region}-starport-layer-bucket")
}

/// How the object a data key is drawn for is named: the object of [`object_bucket`] holding
/// it, beneath the registry that owns it, addressed by the content digest this registry
/// addresses the object by.
///
/// Composed from stored facts alone — the Region, the registry and the digest the registry
/// computed over the object's bytes — so two calls for one object name one object and two
/// objects never name the same.
#[must_use]
pub fn object_arn(region: &str, registry_id: &str, digest: &str) -> String {
    format!(
        "arn:aws:s3:::{}/{registry_id}/{digest}",
        object_bucket(region)
    )
}

/// The data key spec this service asks for: a 256-bit symmetric key, which is what a
/// symmetric encryption KMS key wraps (`GenerateDataKeyRequest$KeySpec`'s own value set is
/// `AES_128 | AES_256`).
const DATA_KEY_SPEC: &str = "AES_256";

/// How many bytes that spec is: 256 bits.
const DATA_KEY_BYTES: usize = 32;

/// Whether a cryptographic operation on a KMS key only REPORTS the key: it changes nothing
/// the account holds, which is what CloudTrail records as the event's `readOnly`.
const A_KEY_CALL_IS_READ_ONLY: bool = true;

/// The data key ONE stored object is wrapped under, as the repository keeps it.
///
/// It names the data key rather than holding it: what is kept is the SEALED copy, which only
/// the repository's own key opens, and only under the encryption context it was sealed under
/// — so the repository records which data key an object belongs to while holding no usable
/// material.
#[derive(Clone)]
pub struct SealedLayerKey {
    /// The ARN of the KMS key the data key was drawn from and sealed under, as the key
    /// service reports that key.
    pub key_arn: String,
    /// The repository the data key was drawn for: the value of the
    /// [`super::key_grant::REPOSITORY_ENCRYPTION_CONTEXT_KEY`] entry the sealed copy
    /// authenticates, which an open has to present again.
    pub repository_arn: String,
    /// The OBJECT the data key was drawn for, as this registry addresses content by: the value
    /// of the [`OBJECT_ENCRYPTION_CONTEXT_KEY`] entry the sealed copy authenticates, which is
    /// what binds one object's data key to that object.
    pub object_id: String,
    /// The Region the key lives in, which is where the call was made and the Region the
    /// record of it is filed in.
    pub region: String,
    /// The sealed copy of the data key.
    sealed: Vec<u8>,
}

impl ::std::fmt::Debug for SealedLayerKey {
    /// The sealed copy is rendered as its LENGTH: it is a ciphertext rather than key
    /// material, and nothing reads a wrapped key out of a debug line.
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("SealedLayerKey")
            .field("key_arn", &self.key_arn)
            .field("repository_arn", &self.repository_arn)
            .field("object_id", &self.object_id)
            .field("region", &self.region)
            .field("sealed_bytes", &self.sealed.len())
            .finish()
    }
}

impl SealedLayerKey {
    /// How many bytes the sealed copy carries, which is what a reader of this record can
    /// learn about it without the key that opens it.
    #[must_use]
    pub fn sealed_len(&self) -> usize {
        self.sealed.len()
    }
}

/// The encryption context a call on the key of the repository `repository_arn` is made under
/// for the object `object_id` (see the module docs): the repository the key is being used on
/// behalf of, and the object the data key is drawn for.
#[must_use]
pub fn encryption_context(repository_arn: &str, object_id: &str) -> HashMap<String, String> {
    HashMap::from([
        (
            super::key_grant::REPOSITORY_ENCRYPTION_CONTEXT_KEY.to_string(),
            repository_arn.to_string(),
        ),
        (OBJECT_ENCRYPTION_CONTEXT_KEY.to_string(), object_id.to_string()),
    ])
}

impl ComAmazonawsEcrAmazonec2containerregistryV20150921State {
    /// Keep `data_key` as the data key the object `digest` of `repository_name` is wrapped
    /// under, and answer whether it was kept.
    ///
    /// Keeps nothing for a repository this registry no longer holds and for a digest it holds
    /// no object under: the key belongs to a STORED object, so there is nothing to wrap
    /// otherwise.
    pub fn keep_object_data_key(
        &mut self,
        region: &str,
        repository_name: &str,
        digest: &str,
        data_key: SealedLayerKey,
    ) -> bool {
        let Ok(repo) = self.repository_mut(region, repository_name) else {
            return false;
        };
        if !repo.layer_blobs.contains_key(digest) {
            return false;
        }
        repo.object_data_keys.insert(digest.to_string(), data_key);
        true
    }
}

/// Draw the data key the newly stored object `digest` of `repository_name` is wrapped under,
/// keep it with that object, and answer it so the caller can record the call it was.
///
/// `None` — and nothing kept — for every repository that draws none: one encrypted with an
/// Amazon S3-managed key, one whose key the key service holds nothing of, and one whose key
/// admits no cryptographic operation right now (see the module docs). `None` as well where the
/// object itself is gone by the time the key is kept, so nothing reports a call for an object
/// this registry no longer holds. The registry's own store is reached twice, each time under
/// its own guard, because the key service is asked with NO guard of this store held.
pub fn wrap_stored_object<Eng: Send + Sync + 'static>(
    engine: &Eng,
    state: &::engine::ServiceState<ComAmazonawsEcrAmazonec2containerregistryV20150921State>,
    region: &str,
    repository_name: &str,
    digest: &str,
) -> Option<SealedLayerKey> {
    let (repository_arn, encryption) = {
        let store = state.lock();
        let repo = store.repository(region, repository_name).ok()?;
        (repo.arn.clone(), repo.encryption_config.clone())
    };
    let data_key = generated_for_object(engine, region, &repository_arn, digest, &encryption)?;
    let kept = state.lock().keep_object_data_key(
        region,
        repository_name,
        digest,
        data_key.clone(),
    );
    kept.then_some(data_key)
}

/// The data key an object of the repository `repository_arn` is wrapped under, drawn from the
/// key `encryption` reports for that repository's contents.
///
/// The one place this service asks for a data key, so every plane a push arrives on asks for
/// the same thing of the same key under the same encryption context.
pub fn generated_for_object<Eng: Send + Sync + 'static>(
    engine: &Eng,
    request_region: &str,
    repository_arn: &str,
    digest: &str,
    encryption: &EncryptionConfiguration,
) -> Option<SealedLayerKey> {
    if !super::encryption_key::under_a_kms_key(encryption) {
        return None;
    }
    let identifier = encryption
        .kms_key
        .as_deref()
        .map(str::trim)
        .filter(|key| !key.is_empty())?;
    let region = key_region(request_region, identifier)?;
    let keys = kms_store::service_state(engine)?;
    let object_id = object_arn(request_region, super::registry_id(), digest);
    let context = encryption_context(repository_arn, &object_id);
    // The guard on the key service's store is BOUND to this block, so it is released before
    // anything is recorded with what was drawn under it.
    let (key_arn, sealed) = {
        let store = keys.lock();
        let kms_store::KeyRef::Found(key) = store.resolve(region, identifier) else {
            return None;
        };
        // What a key admits is the key service's own judgement, made per call: "you must use a
        // symmetric encryption KMS key to encrypt data keys", and a key whose own key state
        // admits no cryptographic operation admits none of these either.
        if !key.is_symmetric_encryption() || !key.is_usable() {
            return None;
        }
        let sealed = kms_store::random_bytes(DATA_KEY_BYTES)
            .and_then(|plaintext| kms_store::seal(key, &plaintext, Some(&context)))?;
        (key.arn.clone(), sealed)
    };
    Some(SealedLayerKey {
        key_arn,
        repository_arn: repository_arn.to_string(),
        object_id,
        region: region.to_string(),
        sealed,
    })
}

/// Record the data-key call `data_key` came from in the account's event history, as a call
/// this service made for the caller of `parts` (see the module docs).
pub fn record_generated<Eng: Send + Sync + 'static>(
    engine: &Eng,
    parts: &::http::request::Parts,
    data_key: &SealedLayerKey,
    now: SystemTime,
) {
    record_on_behalf_of(
        engine,
        parts,
        OnBehalfOfCall {
            event_name: GENERATE_DATA_KEY_OPERATION.to_string(),
            event_source: KMS_EVENT_SOURCE.to_string(),
            invoked_by: AUDITED_AS.to_string(),
            aws_region: data_key.region.clone(),
            read_only: A_KEY_CALL_IS_READ_ONLY,
            request_parameters: ::serde_json::json!({
                "keyId": data_key.key_arn,
                "keySpec": DATA_KEY_SPEC,
                "encryptionContext": {
                    super::key_grant::REPOSITORY_ENCRYPTION_CONTEXT_KEY: data_key.repository_arn,
                    OBJECT_ENCRYPTION_CONTEXT_KEY: data_key.object_id,
                },
            }),
            // The answer is a data key, whose two copies no record carries.
            response_elements: None,
            // The key the call was made on, which this service RESOLVED before it made the
            // call: a lookup by that key reports this record.
            resources: vec![AuditedResource::new(
                KMS_KEY_RESOURCE_TYPE,
                &data_key.key_arn,
            )],
            // Only a call the key service SERVED is recorded here.
            answered_as: None,
        },
        now,
    );
}

/// The Region the key `identifier` lives in: the one its own ARN names, read as a Region
/// LABEL, and the Region the request was signed for where the identifier carries none —
/// which is also the Region ECR requires the key to be in ("the key must exist in the same
/// Region as the repository").
///
/// `None` where the identifier names no key of this emulator at all: a key of another
/// account, and a Region field that would name something other than a Region.
fn key_region<'value>(request_region: &'value str, identifier: &'value str) -> Option<&'value str> {
    let Some(arn) = ::service_common::arn::parse(identifier) else {
        return Some(request_region);
    };
    if !arn.account.is_empty() && arn.account != ::engine::emulator_account_id() {
        return None;
    }
    if arn.region.is_empty() {
        return Some(request_region);
    }
    ::service_common::arn::region_label(arn.region)
}
