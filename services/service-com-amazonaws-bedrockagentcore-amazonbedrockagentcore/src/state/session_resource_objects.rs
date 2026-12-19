// SPDX-License-Identifier: CC0-1.0

//! The Amazon S3 OBJECTS a session's `extensions` and `enterprisePolicies` stand on: the read
//! that establishes each one exists, may be read, and is no larger than the service loads.
//!
//! `BrowserExtension$location` and `BrowserEnterprisePolicy$location` are a `ResourceLocation`,
//! whose only member is an `S3Location` of a `bucket`, a `prefix`/key and an optional
//! `versionId` (source: smithy_query query="shape"
//! shape="BrowserExtension,BrowserEnterprisePolicy,ResourceLocation,S3Location"). A session
//! configured with one is configured FROM that object, so the object is resolved where it
//! lives — this emulator's own Amazon S3, reached the way every emulated service reaches
//! another ([`::service_common::s3_client`], the AWS SDK over the in-process callback
//! transport, which opens no socket and resolves no name) — BEFORE any session state is
//! allocated:
//!
//! * the object store authorizes the read like any other signed request, against the policies
//!   in force and against the BUCKET's own policy, so a bucket that denies the read refuses
//!   the start instead of handing back a running session configured from data that could not
//!   be fetched;
//! * the address has to name an object the store HOLDS, so a key nothing stands at refuses the
//!   start rather than producing an unpoliced session;
//! * the object has to be no larger than the ceiling published for that kind of configuration
//!   ([`MAX_BROWSER_EXTENSION_BYTES`], [`MAX_BROWSER_ENTERPRISE_POLICY_BYTES`]), because a
//!   session cannot carry data the service would not load;
//! * and a location that names a `versionId` is resolved AT that version, so a caller pinning
//!   one gets that version's properties and not whatever the current object holds.
//!
//! The read is a `HeadObject` — "you must have the `s3:GetObject` permission" for it, and it
//! reports the object's own `Content-Length` — because the three questions above are all
//! questions about the object's existence, its readability and its size, and none of them is
//! about its bytes. It changes nothing a later caller of this service or of the object store
//! sees.
//!
//! What the store ANSWERED decides the outcome, through the tree's one reading of such an
//! answer ([`::service_common::s3_object_read::answered_refusal`]), so this service and every
//! other one take an S3 answer to mean the same thing. An answer that establishes NOTHING — no
//! object store mounted to ask, an answer no object can be read through — refuses nothing: a
//! refusal is grounded in what the owning service said, which is the rule every cross-service
//! pre-condition in this tree follows.
//!
//! Which modelled error each outcome travels in is the operation's own choice
//! ([`crate::ops::start_browser_session`]), and the sentence it carries is the one the service
//! words for that member: an Amazon S3 object a configuration member names and the service's
//! read did not serve is refused in the sentence the sibling create of the very same member
//! carries ([`s3_object_not_found_message`]), so this plane and the control plane cannot word
//! one location's refusal two ways.
//!
//! Nothing here holds a store guard: every question is awaited.

use ::aws_smithy_schema_server::constraints::path;

use crate::ops::types::{BrowserEnterprisePolicy, BrowserExtension, ResourceLocation, S3Location};

/// The member path `StartBrowserSession` carries the browser extensions in, up to the list
/// itself; the element's position and the step into it are appended per entry.
const EXTENSIONS_MEMBER: &str = "extensions";

/// The member path the same operation carries the enterprise policy files in.
const ENTERPRISE_POLICIES_MEMBER: &str = "enterprisePolicies";

/// The member path the location of ONE of either stands at under its list element: the `s3`
/// variant of the `ResourceLocation` union the member targets.
const LOCATION_MEMBER: &str = "location.s3";

/// The most bytes a browser EXTENSION archive may hold — 10 MiB.
///
/// `BrowserExtension$location` publishes no `@length` of its own (the member names a location,
/// not the archive), so the ceiling is the service's own for the extension bundle it loads
/// into the session, and a start naming a larger archive is refused with no session created.
pub const MAX_BROWSER_EXTENSION_BYTES: u64 = 10 * 1024 * 1024;

/// The most bytes ONE enterprise policy file may hold — 5 MiB, the service's own ceiling for
/// the policy document it loads into the session, stated here for the same reason.
pub const MAX_BROWSER_ENTERPRISE_POLICY_BYTES: u64 = 5 * 1024 * 1024;

/// The most objects ONE start resolves.
///
/// The published bounds put a start's locations at 110 at most — `extensions` is 1..10 entries
/// and `enterprisePolicies` 0..100 (source: smithy_query query="shape"
/// shape="BrowserExtensions,BrowserEnterprisePolicies") — so this ceiling is above every start
/// the model admits. It is stated in HOST code all the same: each location costs one read of
/// the object store, and what one request may spend is decided here rather than by the request.
pub const MAX_OBJECTS_READ_PER_START: usize = 128;

/// The fixed text the refusal of an Amazon S3 object this account's object storage did not
/// serve carries, around the two values the request named it by.
///
/// The service words such a refusal ONE way for this member: it is the sentence the sibling
/// create of the very same `enterprisePolicies` member is refused in
/// (`service-com-amazonaws-bedrockagentcorecontrol`'s `state::s3_object_not_found_message`,
/// "S3 object not found - bucket: <bucket>, key: <key>"), so a location the browser tool
/// refuses at create and a location a session refuses at start read alike. It covers the store
/// holding nothing at the address and the version the location pinned not being one of that
/// object's, because each is the same fact about the address: no object stands there.
#[must_use]
pub fn s3_object_not_found_message(bucket: &str, key: &str) -> String {
    format!("S3 object not found - bucket: {bucket}, key: {key}")
}

/// The fixed text the refusal of an object the store would NOT LET THIS READ reach carries,
/// around the same two values — told apart from [`s3_object_not_found_message`] because the two
/// are different facts about the address which a caller fixes differently: one by staging the
/// object, the other by opening the read to the principal the start is made by.
#[must_use]
pub fn s3_object_access_denied_message(bucket: &str, key: &str) -> String {
    format!("Access denied to S3 object - bucket: {bucket}, key: {key}")
}

/// The fixed text the refusal of an object the read DID serve and that holds more bytes than
/// the configuration may load carries, around those same two values: the third fact this
/// resolution can establish about an address, worded in the same form as the other two.
#[must_use]
pub fn s3_object_too_large_message(bucket: &str, key: &str) -> String {
    format!("S3 object too large - bucket: {bucket}, key: {key}")
}

/// Why no session may be created for a request: an object one of its locations names cannot be
/// loaded into the session.
///
/// Carries the member that named it and the whole sentence, so the start operation only decides
/// which of its own modelled errors each travels in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnresolvedSessionObject {
    /// The request member the unusable location is, as a `fieldList` entry names one.
    pub member: String,
    pub message: String,
}

/// What a resolution of one configured object established.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResolvedObject {
    /// The store served the object's own metadata: it is there, it may be read, and it holds
    /// this many bytes.
    Readable(u64),
    /// The store holds nothing at the address — at the version the location named, when it
    /// named one — or the address names no object anywhere.
    Absent,
    /// The store answered that the read is not permitted.
    Denied,
    /// Nothing about the object was established: no object store mounted to ask, or an answer
    /// no object can be read through.
    Unestablished,
}

/// Resolve every Amazon S3 object the start of a browser session is configured with.
///
/// `extensions` and `enterprise_policies` are the request's own members and `request_region` is
/// the Region the request was signed for, which is the Region of the object store the locations
/// are resolved against. `Ok(())` for a start every location resolved for — and for one whose
/// locations nothing was established about; the one refusal otherwise.
///
/// Call it with NO state guard held — it awaits.
pub async fn session_resource_objects(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    request_region: &str,
    extensions: Option<&[BrowserExtension]>,
    enterprise_policies: Option<&[BrowserEnterprisePolicy]>,
) -> Result<(), UnresolvedSessionObject> {
    let mut read = 0usize;
    for (position, extension) in extensions.unwrap_or_default().iter().enumerate() {
        if read >= MAX_OBJECTS_READ_PER_START {
            break;
        }
        read = read.saturating_add(1);
        let ResourceLocation::S3(location) = &extension.location;
        refused_location(
            ctx,
            request_region,
            location,
            MAX_BROWSER_EXTENSION_BYTES,
            &extension_member_path(position),
        )
        .await?;
    }
    for (position, policy) in enterprise_policies.unwrap_or_default().iter().enumerate() {
        if read >= MAX_OBJECTS_READ_PER_START {
            break;
        }
        read = read.saturating_add(1);
        let ResourceLocation::S3(location) = &policy.location;
        refused_location(
            ctx,
            request_region,
            location,
            MAX_BROWSER_ENTERPRISE_POLICY_BYTES,
            &enterprise_policy_member_path(position),
        )
        .await?;
    }
    Ok(())
}

/// `Err` when the object `location` names cannot be loaded into the session under the ceiling
/// `max_bytes`, attributed to `member`.
async fn refused_location(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    request_region: &str,
    location: &S3Location,
    max_bytes: u64,
    member: &str,
) -> Result<(), UnresolvedSessionObject> {
    let message = match resolve_object(ctx, request_region, location).await {
        // The object is there and within the ceiling: the session can be configured from it.
        ResolvedObject::Readable(bytes) if bytes <= max_bytes => return Ok(()),
        ResolvedObject::Readable(_) => {
            s3_object_too_large_message(location.bucket.trim(), location.prefix.trim())
        }
        ResolvedObject::Absent => {
            s3_object_not_found_message(location.bucket.trim(), location.prefix.trim())
        }
        ResolvedObject::Denied => {
            s3_object_access_denied_message(location.bucket.trim(), location.prefix.trim())
        }
        // Nothing was established about the object, so nothing is the caller's fault and the
        // start is not refused.
        ResolvedObject::Unestablished => return Ok(()),
    };
    Err(UnresolvedSessionObject {
        member: member.to_string(),
        message,
    })
}

/// What the object `location` names IS, read through this emulator's own Amazon S3 in the
/// Region the request was signed for.
///
/// The address is checked for being an address at all before anything is asked of the store: a
/// blank bucket or key, and a bucket name Amazon S3 holds no bucket under, name no object
/// anywhere, which is the same reading [`::service_common::s3_object_read::read_object`] makes
/// of such a value. A Region that is not a Region LABEL would re-point the authority of the
/// endpoint URL the client carries, so nothing is asked of it and nothing is established.
async fn resolve_object(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    request_region: &str,
    location: &S3Location,
) -> ResolvedObject {
    let (bucket, key) = (location.bucket.trim(), location.prefix.trim());
    if bucket.is_empty()
        || key.is_empty()
        || !::service_common::s3_bucket_name::is_well_formed(bucket)
    {
        return ResolvedObject::Absent;
    }
    let Some(region) = ::service_common::arn::region_label(request_region) else {
        return ResolvedObject::Unestablished;
    };
    let mut head = ::service_common::s3_client::s3_client(ctx.callback(), region)
        .head_object()
        .bucket(bucket)
        .key(key);
    // A location that pins a version is resolved AT that version, so what the start is checked
    // against is the version the caller named rather than the current object.
    if let Some(version) = location.version_id.as_deref().map(str::trim) {
        if !version.is_empty() {
            head = head.version_id(version);
        }
    }
    let answered = match head.send().await {
        Ok(answered) => answered,
        Err(failure) => {
            return match ::service_common::s3_object_read::answered_refusal(&failure) {
                ::service_common::s3_object_read::ObjectRead::Absent => ResolvedObject::Absent,
                ::service_common::s3_object_read::ObjectRead::Denied => ResolvedObject::Denied,
                _ => ResolvedObject::Unestablished,
            };
        }
    };
    // The store served the object's metadata, so it is there and may be read. An answer that
    // states no length at all states nothing about the size, and an empty object holds none.
    ResolvedObject::Readable(
        answered
            .content_length()
            .and_then(|length| u64::try_from(length).ok())
            .unwrap_or_default(),
    )
}

/// Which member of the request an extension's location is, as the `fieldList` entry names it:
/// the list, the element's 1-based position in the spelling every refusal of this framework
/// names a collection position by ([`path::element`]), and the `s3` variant of the
/// `ResourceLocation` union the member targets — the same path the sibling create of the very
/// same member names it by.
fn extension_member_path(position: usize) -> String {
    format!(
        "{EXTENSIONS_MEMBER}.{}.{LOCATION_MEMBER}",
        path::element(position + 1)
    )
}

/// Likewise for one enterprise policy's location.
fn enterprise_policy_member_path(position: usize) -> String {
    format!(
        "{ENTERPRISE_POLICIES_MEMBER}.{}.{LOCATION_MEMBER}",
        path::element(position + 1)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a refused object is named by the bucket and the key the request carried, in the
    /// sentence the service words such a refusal in — fixed text around those two values. The
    /// expected sentences are spelled out here rather than built from the formatters under
    /// test, so a changed template fails this test.
    ///
    /// The rows differ along what the rule generalises over: the shape of the key (flat and
    /// nested), and — for a size refusal — which configuration's ceiling was passed and by how
    /// much.
    #[test]
    fn a_refused_object_is_named_in_the_sentence_the_service_words_it_in() {
        for (case, actual, expected) in [
            (
                "an object the store did not serve, at a flat key",
                s3_object_not_found_message("policies", "recommended.json"),
                "S3 object not found - bucket: policies, key: recommended.json",
            ),
            (
                "the same, at a nested key",
                s3_object_not_found_message("policies", "browser/managed/policy.json"),
                "S3 object not found - bucket: policies, key: browser/managed/policy.json",
            ),
            (
                "an object the store would not let the read reach",
                s3_object_access_denied_message("policies", "guarded/recommended.json"),
                "Access denied to S3 object - bucket: policies, key: guarded/recommended.json",
            ),
            (
                "an object past the ceiling its configuration may load, at a flat key",
                s3_object_too_large_message("extensions", "bundle.zip"),
                "S3 object too large - bucket: extensions, key: bundle.zip",
            ),
            (
                "the same, at a nested key",
                s3_object_too_large_message("policies", "over-limit/recommended.json"),
                "S3 object too large - bucket: policies, key: over-limit/recommended.json",
            ),
        ] {
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a location is attributed to the member of the request it stands in, by its 1-based
    /// position in that member's list.
    #[test]
    fn a_location_is_attributed_to_the_member_it_stands_in() {
        for (position, extension, policy) in [
            (
                0,
                "extensions.1.member.location.s3",
                "enterprisePolicies.1.member.location.s3",
            ),
            (
                3,
                "extensions.4.member.location.s3",
                "enterprisePolicies.4.member.location.s3",
            ),
            (
                99,
                "extensions.100.member.location.s3",
                "enterprisePolicies.100.member.location.s3",
            ),
        ] {
            let named = extension_member_path(position);
            assert_eq!(
                named, extension,
                "case {position}: expected {extension:?}, got {named:?}"
            );
            let named = enterprise_policy_member_path(position);
            assert_eq!(
                named, policy,
                "case {position}: expected {policy:?}, got {named:?}"
            );
        }
    }
}
