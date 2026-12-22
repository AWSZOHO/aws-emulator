// SPDX-License-Identifier: CC0-1.0

//! A pool's encryption configuration as it is PERSISTED: the key a
//! customer-managed configuration names, resolved to the key itself.
//!
//! `CustomerManagedEncryption$kmsKeyIdentifier` "accepts a key ARN
//! (`...:key/<id>`), an alias ARN (`...:alias/<name>`), or a bare alias name
//! (`alias/<name>`). Any alias is dereferenced to its underlying key ARN via
//! `kms:DescribeKey` at create/update time, and only the resolved key ARN is
//! persisted and returned" — because "a KMS alias is a mutable pointer, so pinning
//! the key ARN keeps the configuration stable".
//!
//! One place, reached by both the create and the update, so a pool's stored key
//! cannot depend on which operation last wrote it. KMS is asked over the same hop
//! every question about a caller-supplied key is asked over in this tree
//! ([`::service_common::kms_key`]), which reads the identifier the one way and
//! resolves an ARN in the Region that ARN names.

use crate::ops::types::{
    CustomerManagedEncryption, EncryptionConfiguration, ServiceManagedEncryption,
    ValidationException,
};

use super::kms_key_not_found;

/// The configuration to persist for `configuration`, with any customer-managed key
/// identifier replaced by the ARN of the key KMS resolved it to.
///
/// A service-managed configuration names no key, so it is persisted as it arrived.
///
/// Three answers, and each is what KMS said rather than a reading of the text:
///
/// * KMS resolved the identifier — the key's own ARN is persisted, whichever of the
///   four forms the request spelled it in, so a later read reports the key and not a
///   pointer that can be repointed;
/// * KMS answered that no such key exists — the modelled 400, whose `reason` says
///   which check failed ("The customer-managed KMS key ARN is malformed or does not
///   exist");
/// * KMS stated nothing about the key at all (a key of another account, which is not
///   this emulator's to hold, or no KMS to ask) — nothing is established, so the
///   identifier is persisted as the request spelled it rather than being refused on
///   an answer nobody gave.
///
/// The configuration a pool HAS, for the one its create or update resolved: a pool
/// that named none still has one.
///
/// `EncryptionConfiguration` is documented "How cached tokens are encrypted at rest
/// for the providers in this pool. Omit to encrypt with a service-owned key", and
/// `serviceManaged` is "a service-owned, AWS-managed key" that "carries no
/// parameters" — so an omitted member is not an absent setting but that variant.
/// Resolved HERE, where the record is written, so the stored pool carries the union a
/// read reports and every projection of it (the create, the read, the update) answers
/// the same resolved value for the whole life of the pool.
pub fn or_service_managed(
    configuration: Option<EncryptionConfiguration>,
) -> EncryptionConfiguration {
    configuration.unwrap_or(EncryptionConfiguration::ServiceManaged(
        ServiceManagedEncryption {},
    ))
}

/// Call it with NO state guard held: it awaits.
pub async fn resolved(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    configuration: Option<EncryptionConfiguration>,
) -> Result<Option<EncryptionConfiguration>, ValidationException> {
    let customer_managed = match configuration {
        Some(EncryptionConfiguration::CustomerManaged(customer_managed)) => customer_managed,
        // A service-managed configuration, and no configuration at all, name no key.
        other => return Ok(other),
    };
    let identifier = customer_managed.kms_key_identifier;
    let key_arn = match ::service_common::kms_key::described_key(ctx, region, &identifier).await {
        ::service_common::kms_key::KeyAnswer::Described(key) => key.key_arn,
        ::service_common::kms_key::KeyAnswer::Absent => {
            return Err(kms_key_not_found(&identifier));
        }
        ::service_common::kms_key::KeyAnswer::Unknown => identifier,
    };
    Ok(Some(EncryptionConfiguration::CustomerManaged(
        CustomerManagedEncryption {
            kms_key_identifier: key_arn,
        },
    )))
}
