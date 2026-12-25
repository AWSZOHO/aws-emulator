// SPDX-License-Identifier: CC0-1.0

//! The codes this service PUBLISHES for the AWS resources that back a customer's
//! Lightsail resources: the support code every record reports, and the handle the
//! object-storage plane holds a bucket's store under.
//!
//! Both are opaque tokens: a caller reads a value it can quote back to the
//! service and parse nothing out of. What identifies a resource to a CALLER — the
//! name it chose, the record's own id in its ARN, the account the call was signed
//! for — is reported by the members that carry those, and never composed into one
//! of these codes.

use super::*;

/// Domain separation for the digest behind a support code, so the code of a
/// record and any other value this store digests from the same backing
/// identifier cannot coincide.
const SUPPORT_CODE_LABEL: &[u8] = b"lightsail-support-code";

/// Domain separation for the digest behind a bucket's store handle
/// ([`backing_bucket_store_id`]), so a bucket's store handle and its support code
/// are two values rather than one.
const BUCKET_STORE_LABEL: &[u8] = b"lightsail-bucket-store";

/// How many hexadecimal characters an AWS resource id carries after its type
/// prefix: 17, the long-id form (`vol-0123456789abcdef0`).
const BACKING_RESOURCE_ID_HEX: usize = 17;

/// The hexadecimal characters an opaque code carries, and where its fields are
/// cut: 32, in fields of 8, 4, 4, 4 and 12 — the form every identifier this
/// service mints for a resource of its own is written in (the id an ARN carries,
/// as the modelled `Instance$arn` documentation shows it).
const OPAQUE_CODE_HEX: usize = 32;
/// See [`OPAQUE_CODE_HEX`].
const OPAQUE_CODE_FIELDS: [usize; 5] = [8, 4, 4, 4, 12];

/// The support code a resource reports: "The support code. Include this code in
/// your email to support when you have questions about an instance or another
/// resource in Lightsail. This code enables our support team to look up your
/// Lightsail information" (`Disk$supportCode`, and the same sentence on every
/// resource that carries one).
///
/// It is an OPAQUE code: the one thing a caller does with it is quote it back to
/// the service, which is what looks the resource up by it — so the value itself
/// carries no field a client can read a resource, an account or a name out of.
/// It is therefore neither the caller's account id, nor the name the caller chose
/// for the resource, nor the Lightsail record's own id (that one is the ARN's),
/// nor any composition of those.
///
/// What the code is KEYED to is `backing`: the AWS resource that backs this
/// Lightsail resource, as the service that runs it identifies that resource — an
/// AWS resource id where it has one ([`backing_volume_id`] and its siblings), the
/// store handle for a bucket ([`backing_bucket_store_id`]), the resource's own
/// name where the backing service addresses it by name (an EC2 key pair, a DNS
/// zone, a managed database), and the ADDRESS itself for a reserved public
/// address. Keyed through a ONE-WAY digest, so one resource reports one code for
/// its whole lifetime, no two resources share one, and nothing of what the code
/// is keyed to can be read back out of it.
///
/// The ONE owner of that form, so every resource of this service that carries a
/// support code reports one built the same way.
pub fn support_code(backing: &str) -> String {
    opaque_code(SUPPORT_CODE_LABEL, backing)
}

/// An opaque code for `seed`, under the domain `label`: [`OPAQUE_CODE_HEX`]
/// hexadecimal characters of a one-way digest, cut into [`OPAQUE_CODE_FIELDS`].
///
/// One `seed` gives one code, every time: the value a record publishes is stable
/// across reads and across this store's own restarts of the same record, which is
/// what lets a caller quote it later.
fn opaque_code(label: &[u8], seed: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(label);
    hasher.update(seed.as_bytes());
    let hex = hex::encode(hasher.finalize());
    let mut code = String::with_capacity(OPAQUE_CODE_HEX + OPAQUE_CODE_FIELDS.len() - 1);
    let mut cut = 0;
    for (position, field) in OPAQUE_CODE_FIELDS.iter().enumerate() {
        if position > 0 {
            code.push('-');
        }
        code.push_str(&hex[cut..cut + field]);
        cut += field;
    }
    code
}

/// The id of the AWS resource of type `prefix` that backs the Lightsail record
/// `id`: `<prefix>-<17 hexadecimal characters>`, the long-id form AWS issues
/// ids in.
///
/// Cut from a ONE-WAY digest of the record's own id, so the backing resource
/// keeps one id for the Lightsail resource's lifetime — every read reports the
/// same support code — while the record's internal identifier cannot be read
/// back out of what that id is keyed to.
fn backing_resource_id(prefix: &str, id: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(SUPPORT_CODE_LABEL);
    hasher.update(prefix.as_bytes());
    hasher.update(id.as_bytes());
    let hex = hex::encode(hasher.finalize());
    format!("{prefix}-{}", &hex[..BACKING_RESOURCE_ID_HEX])
}

/// The id of the block storage volume a Lightsail disk IS — the disk a Lightsail
/// block storage disk is, as the service's own account holds it.
pub fn backing_volume_id(id: &str) -> String {
    backing_resource_id("vol", id)
}

/// The id of the volume snapshot a Lightsail disk snapshot IS.
pub fn backing_snapshot_id(id: &str) -> String {
    backing_resource_id("snap", id)
}

/// The id of the virtual machine a Lightsail instance RUNS as.
pub fn backing_instance_id(id: &str) -> String {
    backing_resource_id("i", id)
}

/// The id of the machine image a Lightsail instance snapshot IS: an instance
/// snapshot is the image an instance is recreated from, so the backing resource
/// is an image rather than a volume snapshot.
pub fn backing_image_id(id: &str) -> String {
    backing_resource_id("ami", id)
}

/// The handle the object-storage plane holds a Lightsail bucket's store under, in
/// the service's own account.
///
/// A bucket's store is NOT addressed by the name the caller gave the bucket: that
/// name is the bucket's address in the Lightsail control plane and in the object
/// endpoint a client signs its object requests to, while the store behind it is
/// one the service holds under a handle of its own. An object store is not an
/// AWS resource with a type-prefixed resource id ([`backing_resource_id`]) — the
/// plane that serves it holds it under an opaque handle, the same form every
/// other code this module publishes is written in.
///
/// That handle is what the entries of the calls that plane serves DETAIL, and
/// what the bucket's support code is keyed to, so neither member publishes a
/// value the caller already holds.
pub fn backing_bucket_store_id(id: &str) -> String {
    opaque_code(BUCKET_STORE_LABEL, id)
}
