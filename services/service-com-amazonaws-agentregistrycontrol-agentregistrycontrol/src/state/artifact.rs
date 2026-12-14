// SPDX-License-Identifier: CC0-1.0

//! The skill package a registry record carries: what a write admits, what the store keeps
//! for one, where a read points a caller at its bytes, and the address those bytes are served
//! from.
//!
//! An artifact is "a ZIP archive of a skill that follows the Agent Skills specification",
//! uploaded with the record. Both operations that take one — the create and the edit — admit
//! it on the same terms, so the checks and the stored form live here rather than in either
//! handler.
//!
//! WHAT IS KEPT IS THE ARCHIVE AND ITS CHECKSUM. `RegistryRecordArtifactDownload` is "the
//! skill package of a registry record, as a short-lived download URL and the package's SHA-256
//! checksum", and a download URL has to be one a caller can actually fetch the archive from,
//! so the bytes are held with the record that carries them ([`StoredArtifact`]) and served at
//! the address a read announces ([`skill_package_path`]). They are held in memory with the
//! record, never on a file and never in a log; deleting the record, or replacing its package,
//! drops them with it.
//!
//! TWO BOUNDS KEEP THAT OFF THE DEVELOPER'S MACHINE. One upload is at most
//! [`MAX_ARTIFACT_BYTES`], and the archives this store RETAINS across every registry and record
//! together are at most [`MAX_RETAINED_ARTIFACT_BYTES`]: a write that carries the total past
//! that budget releases the bytes of the least recently written archives until it is back under
//! it ([`release_artifacts_past_budget`]). What a release drops is the ARCHIVE alone — the
//! record keeps its package and every read keeps reporting its checksum and its address — so the
//! store's size is bounded by the budget rather than by what callers uploaded, and a download of
//! a released archive is answered as the location that holds nothing, which is what the download
//! route answers for every address it has no bytes for.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use ::aws_smithy_types::DateTime;
use ::smithy_server_runtime::{OperationContext, SignError, SignedUrlRequest};

use crate::ops::types::{RegistryRecordArtifactDownload, RegistryRecordArtifactUpload};

/// The largest skill package a write admits: "the ZIP archive of the skill package, up to 5
/// MiB (5,242,880 bytes)", counted over the archive's own bytes rather than over the base64
/// text a JSON request carries them in. DOCUMENTED, not modelled: `ArtifactContent` declares
/// no `@length`, so the bound is this handler's to apply.
pub const MAX_ARTIFACT_BYTES: usize = 5_242_880;

/// One skill package as the store keeps it: the archive's own bytes and the checksum of those
/// bytes.
///
/// The two travel together because a read reports both — the checksum, and a URL the archive
/// is downloaded from. The archive is what the aggregate budget may release
/// ([`release_artifacts_past_budget`]), which is why it alone is optional: the record goes on
/// carrying the package and reporting its checksum either way.
#[derive(Debug, Clone)]
pub struct StoredArtifact {
    /// The SHA-256 checksum of the archive, in the form `Sha256Hash` declares.
    pub sha256: String,
    /// The archive's own bytes while this store retains them, or `None` once the aggregate
    /// budget released them. Shared, so publishing a revision of the record, or answering a
    /// download, copies no archive.
    pub content: Option<Arc<[u8]>>,
    /// When these bytes were written, which is the order a release goes in: the least recently
    /// written archive is released first.
    pub stored_at: DateTime,
}

/// The SHA-256 checksum of `content`, "as 64 lowercase hexadecimal characters" — the form
/// `Sha256Hash` declares.
pub fn artifact_checksum(content: &[u8]) -> String {
    use ::sha2::Digest;

    ::hex::encode(::sha2::Sha256::digest(content))
}

/// Why a write may not store `upload`, or `None` where it may: the archive is over the
/// documented size, or the checksum the request supplied is not the checksum of the content
/// it supplied ("if it doesn't match the content, the request fails with a
/// ValidationException").
///
/// The ONE check a record write runs its artifact through, so a create and an edit admit the
/// same packages.
pub fn artifact_refusal(upload: &RegistryRecordArtifactUpload) -> Option<String> {
    if upload.content.len() > MAX_ARTIFACT_BYTES {
        return Some(format!(
            "artifact content is {} bytes; a skill package is at most {MAX_ARTIFACT_BYTES} bytes",
            upload.content.len()
        ));
    }
    let computed = artifact_checksum(&upload.content);
    match upload.sha256.as_deref() {
        Some(supplied) if supplied != computed => Some(format!(
            "artifact sha256 {supplied} is not the SHA-256 checksum of the content supplied \
             with it ({computed})"
        )),
        _ => None,
    }
}

/// What the store keeps for `upload`: its bytes, under the checksum computed over them rather
/// than the checksum the request stated — that one is optional, and one that was stated has
/// already been checked against the content ([`artifact_refusal`]).
///
/// `stored_at` is the instant the write that carries it stamps on the record, which is the
/// order the aggregate budget releases archives in.
pub fn stored_artifact(upload: &RegistryRecordArtifactUpload, stored_at: DateTime) -> StoredArtifact {
    StoredArtifact {
        sha256: artifact_checksum(&upload.content),
        content: Some(Arc::from(upload.content.as_slice())),
        stored_at,
    }
}

/// How many bytes of skill-package archives this store retains across every registry and
/// record together, before a write releases the least recently written ones
/// ([`release_artifacts_past_budget`]).
///
/// CHOSEN, not documented, and a bound on THIS EMULATOR rather than on the service: the record
/// quotas bound how many packages a caller may store, and this bounds the memory those packages
/// may occupy on the machine the emulator runs on, which no count of records can.
pub const MAX_RETAINED_ARTIFACT_BYTES: usize = 64 * 1024 * 1024;

/// Which archive of a record a release is about: the package the record holds now, or the
/// package the revision its approval published carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ArtifactHold {
    /// The record's own package.
    Live,
    /// The package of the revision the approval workflow published.
    Published,
}

/// One retained archive as [`release_artifacts_past_budget`] weighs it: when its bytes were
/// written, how many they are, and every hold that pins them.
#[derive(Debug)]
struct RetainedArchive {
    /// The instant the write that produced these bytes stamped, which orders the release.
    stored_at: DateTime,
    /// The archive's length, counted once however many holds pin it.
    bytes: usize,
    /// Every (registry id, record id, hold) that pins this archive.
    holds: Vec<(String, String, ArtifactHold)>,
}

/// Bring the retained archives back within [`MAX_RETAINED_ARTIFACT_BYTES`], releasing the bytes
/// of the least recently written ones first.
///
/// Call it from every write that stores an archive, under the same lock, so the store is within
/// the budget by the time that write answers. A release drops the archive's BYTES and nothing
/// else: the record keeps the package, every read keeps reporting its checksum and the address
/// it is downloaded from, and that address answers as a location holding nothing — the same
/// answer it gives for a package this store never held.
///
/// Bytes are counted once per archive, however many holds pin it: a record that has published
/// the package it still holds pins one archive through both of its holds, and releasing either
/// hold frees nothing while the other keeps it, so both are released together.
pub fn release_artifacts_past_budget(
    store: &mut super::ComAmazonawsAgentregistrycontrolAgentregistrycontrolState,
) {
    release_artifacts_past(store, MAX_RETAINED_ARTIFACT_BYTES);
}

/// [`release_artifacts_past_budget`] against `budget`, which is the whole of its body: one
/// statement of the rule, called with this store's own budget and exercised by the tests below
/// against a small one, so the release order is checked without allocating the budget itself.
fn release_artifacts_past(
    store: &mut super::ComAmazonawsAgentregistrycontrolAgentregistrycontrolState,
    budget: usize,
) {
    let mut archives: BTreeMap<usize, RetainedArchive> = BTreeMap::new();
    for (registry_id, registry) in &store.registries {
        for (record_id, record) in &registry.records {
            let holds = [
                (ArtifactHold::Live, record.artifact.as_ref()),
                (
                    ArtifactHold::Published,
                    record
                        .approved_revision
                        .as_ref()
                        .and_then(|revision| revision.artifact.as_ref()),
                ),
            ];
            for (hold, artifact) in holds.into_iter().filter_map(|(hold, artifact)| {
                artifact.map(|artifact| (hold, artifact))
            }) {
                let Some(content) = artifact.content.as_ref() else {
                    continue;
                };
                // The archive is keyed by the BYTES it is: two holds on one archive share one
                // allocation, so counting the address once is what keeps the total honest.
                let address = Arc::as_ptr(content).cast::<u8>() as usize;
                let entry = archives.entry(address).or_insert(RetainedArchive {
                    stored_at: artifact.stored_at,
                    bytes: content.len(),
                    holds: Vec::new(),
                });
                // The oldest hold on one archive says when its bytes were written.
                if artifact.stored_at.as_nanos() < entry.stored_at.as_nanos() {
                    entry.stored_at = artifact.stored_at;
                }
                entry
                    .holds
                    .push((registry_id.clone(), record_id.clone(), hold));
            }
        }
    }

    let mut retained: usize = archives.values().map(|archive| archive.bytes).sum();
    if retained <= budget {
        return;
    }
    let mut oldest_first: Vec<RetainedArchive> = archives.into_values().collect();
    oldest_first.sort_by_key(|archive| archive.stored_at.as_nanos());
    for archive in oldest_first {
        if retained <= budget {
            return;
        }
        for (registry_id, record_id, hold) in archive.holds {
            let Some(record) = store
                .registries
                .get_mut(&registry_id)
                .and_then(|registry| registry.records.get_mut(&record_id))
            else {
                continue;
            };
            let artifact = match hold {
                ArtifactHold::Live => record.artifact.as_mut(),
                ArtifactHold::Published => record
                    .approved_revision
                    .as_mut()
                    .and_then(|revision| revision.artifact.as_mut()),
            };
            if let Some(artifact) = artifact {
                artifact.content = None;
            }
        }
        retained = retained.saturating_sub(archive.bytes);
    }
}

/// How long a download URL announced for a package stays valid: `PresignedDownloadUrl` is "a
/// presigned Amazon S3 URL that downloads the package. The URL is valid for up to 5 minutes",
/// and the discovery model's batch read states the same window for the artifact it returns.
pub const DOWNLOAD_URL_VALIDITY: Duration = Duration::from_secs(5 * 60);

/// The first path segment every package download is addressed under.
///
/// A path space of its own: neither Agent Registry model binds an operation to a URI opening
/// with this segment, which is what tells a download of an archive from an API call to the
/// same endpoint.
pub const SKILL_PACKAGE_PATH_SEGMENT: &str = "skill-packages";

/// The path the package `sha256` of the record `record_id` in the registry `registry_id` is
/// downloaded at.
///
/// ONE place states the form, so the URL a read hands out and the request the download route
/// claims back cannot disagree about it (see [`parse_skill_package_path`]). The address names
/// the RECORD and the checksum of the archive, so it addresses one stored package and stops
/// resolving once that record no longer carries it.
///
/// Every segment is interpolated as it stands, which is what lets the reader take it back
/// verbatim: a registry id is `^[a-zA-Z0-9]{12,16}$` and a record id `^[a-zA-Z0-9]{12}$`
/// (`RegistryId` / `RegistryRecordId`), and a checksum is 64 hexadecimal characters, so no
/// value this service holds carries a path separator, a query or a fragment to encode.
#[must_use]
pub fn skill_package_path(registry_id: &str, record_id: &str, sha256: &str) -> String {
    format!("/{SKILL_PACKAGE_PATH_SEGMENT}/{registry_id}/{record_id}/{sha256}")
}

/// What a package download URL names: the record whose package it is, and the checksum of the
/// archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillPackageTarget {
    /// The registry the record belongs to, by id.
    pub registry_id: String,
    /// The record that carries the package, by id.
    pub record_id: String,
    /// The checksum of the archive, which is what says WHICH package of that record is
    /// addressed: a record's live package and the package of its published revision are not
    /// always the same archive.
    pub sha256: String,
}

/// The package a download request names, or `None` when the path names none this service
/// publishes.
///
/// Read from the same three parts [`skill_package_path`] writes, so a URL a read announced
/// resolves here and nothing else does. Any signature the URL carries is not part of WHICH
/// package it names, so it plays no part here.
#[must_use]
pub fn parse_skill_package_path(path: &str) -> Option<SkillPackageTarget> {
    let rest = path.strip_prefix('/')?.strip_prefix(SKILL_PACKAGE_PATH_SEGMENT)?;
    let mut segments = rest.strip_prefix('/')?.split('/');
    let (Some(registry_id), Some(record_id), Some(sha256), None) = (
        segments.next(),
        segments.next(),
        segments.next(),
        segments.next(),
    ) else {
        return None;
    };
    if !is_identifier(registry_id) || !is_identifier(record_id) || !is_checksum(sha256) {
        return None;
    }
    Some(SkillPackageTarget {
        registry_id: registry_id.to_string(),
        record_id: record_id.to_string(),
        sha256: sha256.to_string(),
    })
}

/// Whether `path` addresses the package download space at all — its first segment is the one
/// [`skill_package_path`] opens with.
///
/// The SEGMENT is what makes a request a download rather than an API call, so it is what the
/// service claims a request on; which package the address names, and whether this store holds
/// one, is read afterwards.
#[must_use]
pub fn addresses_skill_package(path: &str) -> bool {
    path.strip_prefix('/')
        .and_then(|rest| rest.split('/').next())
        .is_some_and(|segment| segment == SKILL_PACKAGE_PATH_SEGMENT)
}

/// Whether `value` has the shape of a registry or record id: the characters `RegistryId`
/// (`^[a-zA-Z0-9]{12,16}$`) and `RegistryRecordId` (`^[a-zA-Z0-9]{12}$`) admit, which is what
/// [`skill_package_path`] interpolates unencoded. The LENGTH is not read here: which record an
/// address names is the store's answer, and an id of another length simply names none.
fn is_identifier(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

/// Whether `value` is a checksum in the form `Sha256Hash` declares: "64 lowercase hexadecimal
/// characters" (`^[0-9a-f]{64}$`).
fn is_checksum(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// The URL the package `sha256` of a record is downloaded from, presigned against the base URL
/// this emulator is reached on and valid for [`DOWNLOAD_URL_VALIDITY`].
///
/// Signed through the framework's URL signer, which is what makes it both a presigned URL and
/// one this emulator ANSWERS: it signs for the emulator's current base URL, so the announced
/// host is the host the caller reached the service on rather than a host only AWS serves, and
/// the emulator's front door verifies the signature, its expiry and the method and path it was
/// minted for before any archive is served.
///
/// The URL is signed under the signing name the request being served reached its service on.
/// Both Agent Registry planes sign as that one name, so a URL either of them announces resolves
/// the endpoint this service serves downloads on.
///
/// # Errors
///
/// [`SignError`] where the request cannot be signed at all. The reads that announce a download
/// answer their own modelled server error for that rather than reporting a package with no
/// location.
pub fn skill_package_download_url(
    ctx: &OperationContext<'_>,
    registry_id: &str,
    record_id: &str,
    sha256: &str,
) -> Result<String, SignError> {
    let path = skill_package_path(registry_id, record_id, sha256);
    let request = SignedUrlRequest::new(
        ::smithy_server_runtime::http::Method::GET,
        ctx.identity().signing_name(),
        &path,
    );
    Ok(ctx
        .url_signer()
        .sign(request, DOWNLOAD_URL_VALIDITY)?
        .as_str()
        .to_string())
}

/// What a read of a record reports for the package it carries: the checksum of the archive,
/// and the short-lived URL the archive itself is downloaded from.
///
/// # Errors
///
/// [`SignError`] where no download URL could be produced, which is the one case a read never
/// reports a package without one in.
pub fn artifact_download(
    ctx: &OperationContext<'_>,
    registry_id: &str,
    record_id: &str,
    artifact: &StoredArtifact,
) -> Result<RegistryRecordArtifactDownload, SignError> {
    Ok(RegistryRecordArtifactDownload {
        sha256: Some(artifact.sha256.clone()),
        download_url: Some(skill_package_download_url(
            ctx,
            registry_id,
            record_id,
            &artifact.sha256,
        )?),
    })
}

/// The archive `target` names, or `None` where this store holds no such package — a record
/// that no longer carries that archive, one that never did, or one whose bytes the aggregate
/// budget released ([`release_artifacts_past_budget`]).
///
/// A package is reachable at its address while the record still carries that archive — as its
/// live package, or as the package of the revision the approval workflow published — so a URL
/// announced for a package an edit has since replaced, or for a record that was deleted, names
/// nothing. READ ONLY: serving an archive changes nothing a later caller sees.
#[must_use]
pub fn held_skill_package(
    store: &super::ComAmazonawsAgentregistrycontrolAgentregistrycontrolState,
    target: &SkillPackageTarget,
) -> Option<Arc<[u8]>> {
    let record = store
        .registries
        .get(&target.registry_id)?
        .records
        .get(&target.record_id)?;
    [
        record.artifact.as_ref(),
        record
            .approved_revision
            .as_ref()
            .and_then(|revision| revision.artifact.as_ref()),
    ]
    .into_iter()
    .flatten()
    .find(|artifact| artifact.sha256 == target.sha256)
    .and_then(|artifact| artifact.content.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// A registry holding `records`, with every other member of one left as a create would
    /// leave it for a registry nothing else is asked of here.
    fn registry(registry_id: &str, records: BTreeMap<String, super::super::RegistryRecord>) -> super::super::Registry {
        super::super::Registry {
            registry_id: registry_id.to_string(),
            registry_arn: String::new(),
            name: registry_id.to_string(),
            description: None,
            encryption_configuration: None,
            discovery_configuration: None,
            approval_configuration: None,
            custom_metadata_schema_configuration: None,
            auto_detection: None,
            status: super::super::REGISTRY_READY.to_string(),
            status_reason: None,
            created_at: DateTime::from_secs(0),
            updated_at: DateTime::from_secs(0),
            tags: BTreeMap::new(),
            record_visibility: super::super::RecordVisibility::default(),
            records,
            pending: None,
        }
    }

    /// A record carrying `archive` as its package, written at `stored_at`, and the same
    /// package published as its approved revision when `published` — the two holds one archive
    /// can have.
    fn record(
        record_id: &str,
        archive: &[u8],
        stored_at: DateTime,
        published: bool,
    ) -> super::super::RegistryRecord {
        let artifact = StoredArtifact {
            sha256: artifact_checksum(archive),
            content: Some(Arc::from(archive)),
            stored_at,
        };
        super::super::RegistryRecord {
            record_id: record_id.to_string(),
            record_arn: String::new(),
            registry_arn: String::new(),
            name: record_id.to_string(),
            display_name: None,
            description: None,
            record_type: "SKILL".to_string(),
            descriptors: None,
            record_version: "1".to_string(),
            status: super::super::RECORD_DRAFT.to_string(),
            status_reason: None,
            provenance: Vec::new(),
            custom_metadata: None,
            created_by: None,
            created_by_auto_detection: None,
            created_at: stored_at,
            updated_at: stored_at,
            tags: BTreeMap::new(),
            pending: None,
            artifact: Some(artifact.clone()),
            approved_revision: published.then(|| super::super::ApprovedRevision {
                name: record_id.to_string(),
                display_name: None,
                description: None,
                record_type: "SKILL".to_string(),
                descriptors: None,
                record_version: "1".to_string(),
                custom_metadata: None,
                // The same archive, pinned a second time: publishing a revision shares the
                // bytes rather than copying them.
                artifact: Some(artifact),
                updated_at: stored_at,
            }),
            holds_unpublished_edit: false,
            quarantine: None,
        }
    }

    /// Which records still retain their archive's bytes, by record id.
    fn retaining(
        store: &super::super::ComAmazonawsAgentregistrycontrolAgentregistrycontrolState,
    ) -> Vec<String> {
        store
            .registries
            .values()
            .flat_map(|registry| registry.records.values())
            .filter(|record| {
                record
                    .artifact
                    .as_ref()
                    .is_some_and(|artifact| artifact.content.is_some())
            })
            .map(|record| record.record_id.clone())
            .collect()
    }

    #[test]
    fn the_least_recently_written_archives_are_released_first_until_the_budget_holds() {
        // Four archives of a known size each, written one after another, in two registries —
        // so the release is over the store as a whole and not over one registry. The budget
        // admits two of them, so the two oldest lose their bytes.
        let archive = |fill: u8| vec![fill; 8];
        let mut store =
            super::super::ComAmazonawsAgentregistrycontrolAgentregistrycontrolState::default();
        let mut first = BTreeMap::new();
        first.insert(
            "oldest".to_string(),
            record("oldest", &archive(1), DateTime::from_secs(10), false),
        );
        first.insert(
            "older".to_string(),
            // Published as well as held: one archive, two holds, counted once.
            record("older", &archive(2), DateTime::from_secs(20), true),
        );
        let mut second = BTreeMap::new();
        second.insert(
            "newer".to_string(),
            record("newer", &archive(3), DateTime::from_secs(30), false),
        );
        second.insert(
            "newest".to_string(),
            record("newest", &archive(4), DateTime::from_secs(40), false),
        );
        store.registries.insert("regone".to_string(), registry("regone", first));
        store.registries.insert("regtwo".to_string(), registry("regtwo", second));

        release_artifacts_past(&mut store, 16);

        assert_eq!(
            retaining(&store),
            vec!["newer".to_string(), "newest".to_string()],
            "the budget admits two 8-byte archives, so the two least recently written ones \
             are released"
        );
        // A released archive keeps its package: the record still reports the checksum, and
        // only the bytes are gone.
        let released = &store.registries["regone"].records["oldest"];
        let artifact = released
            .artifact
            .as_ref()
            .expect("the record keeps the package it carries");
        assert_eq!(
            (artifact.sha256.as_str(), artifact.content.is_none()),
            (artifact_checksum(&archive(1)).as_str(), true),
            "a release drops the archive's bytes and keeps its checksum, got {artifact:?}"
        );
        // Both holds on one archive are released together, so its bytes are actually freed.
        let published = &store.registries["regone"].records["older"];
        assert!(
            published
                .approved_revision
                .as_ref()
                .and_then(|revision| revision.artifact.as_ref())
                .is_some_and(|artifact| artifact.content.is_none()),
            "the published revision's hold on the released archive is released too, got \
             {published:?}"
        );
        // And the download of a released archive is a location holding nothing.
        assert!(
            held_skill_package(
                &store,
                &SkillPackageTarget {
                    registry_id: "regone".to_string(),
                    record_id: "oldest".to_string(),
                    sha256: artifact_checksum(&archive(1)),
                },
            )
            .is_none(),
            "a released archive is served from nowhere"
        );
    }

    #[test]
    fn a_store_within_the_budget_keeps_every_archive() {
        let mut store =
            super::super::ComAmazonawsAgentregistrycontrolAgentregistrycontrolState::default();
        let mut records = BTreeMap::new();
        records.insert(
            "kept".to_string(),
            record("kept", b"PK\x03\x04", DateTime::from_secs(1), true),
        );
        store.registries.insert("regone".to_string(), registry("regone", records));

        release_artifacts_past(&mut store, MAX_RETAINED_ARTIFACT_BYTES);

        assert_eq!(
            retaining(&store),
            vec!["kept".to_string()],
            "nothing is released while the store is within the budget"
        );
        assert!(
            held_skill_package(
                &store,
                &SkillPackageTarget {
                    registry_id: "regone".to_string(),
                    record_id: "kept".to_string(),
                    sha256: artifact_checksum(b"PK\x03\x04"),
                },
            )
            .is_some(),
            "the retained archive is still served at its address"
        );
    }
}
