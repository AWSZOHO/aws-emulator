// SPDX-License-Identifier: CC0-1.0

//! Where an archived message's DOCUMENT is downloaded from: the locator
//! `GetArchiveMessage` publishes, and what a request presenting it has to carry.
//!
//! `GetArchiveMessageResponse$MessageDownloadLink` is "a pre-signed URL to temporarily download
//! the full message content", and AWS answers an Amazon S3 pre-signed URL there: an `https` URL
//! addressing the stored message and carrying the SigV4 presigning query. This emulator
//! provisions no object store, so the URL addresses the archived message on the emulator's OWN
//! base URL and this service serves the document on that path itself (see `crate::service`) — a
//! URL a client can really fetch the message from, rather than one pointing at the real service
//! — and it is pre-signed by the emulator's own signer, so a client that checks a URL is
//! pre-signed, or reads its expiry, finds what it requires. Nothing here writes a signature: the
//! framework computes it ([`smithy_server_runtime::UrlSigner`]) for the `GET` and the path it is
//! minted for.
//!
//! The locator also carries its own CAPABILITY, exactly as an import job's upload locator does
//! ([`super::import_job_upload_token`]): its last path segment is the `ArchivedMessageId`
//! authenticated under this store's download key, no caller can produce that authenticator for
//! an id of its own, and no modelled operation reports the token — so holding the locator, and
//! not merely knowing an `ArchivedMessageId`, is what addresses a download.

use super::{decode_page_token, encode_page_token, PageTokenKey};

/// The segment that names THIS service's archived-message download plane behind the reserved
/// data-plane path namespace (`::service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE`),
/// so the locator published below and the route that serves it (`crate::service`) cannot drift,
/// and so the path collides with no modelled route of any service.
pub const ARCHIVED_MESSAGE_DOWNLOAD_PLANE: &str = "archived-messages";

/// How long the published locator of an archived message stays usable.
///
/// CHOSEN, not documented: the model says the URL provides "temporary download access" and
/// publishes no validity for it. Fifteen minutes is long enough for a client to read the answer
/// and fetch the message it was handed the link to, and short enough that a link copied out of a
/// log stops working within the hour; it is well inside the seven days a signed URL of this
/// emulator may carry at most. Shorter than an import job's upload window
/// ([`super::IMPORT_JOB_UPLOAD_URL_EXPIRY`]) because the client of this one already holds
/// everything it needs to follow the link.
pub const ARCHIVED_MESSAGE_DOWNLOAD_EXPIRY: ::std::time::Duration =
    ::std::time::Duration::from_secs(15 * 60);

/// The capability the published locator of the archived message `archived_message_id` carries in
/// its last path segment: that id AUTHENTICATED under this store's download key, in this
/// service's opaque spelling ([`encode_page_token`]).
pub fn download_token(key: &PageTokenKey, archived_message_id: &str) -> String {
    encode_page_token(key, archived_message_id)
}

/// The `ArchivedMessageId` the locator token `download_token` carries, or `None` for any value
/// THIS store's download key did not mint — a token a caller assembled, one whose authenticator
/// does not match the id it travels with, and one minted by another store (another emulator
/// process, a restarted one).
///
/// The comparison is the authenticator's own constant-time one, so a refusal tells a caller
/// nothing about how close its value was.
pub fn archived_message_of_download_token(
    key: &PageTokenKey,
    download_token: &str,
) -> Option<String> {
    decode_page_token(key, download_token)
}

/// The path the document behind the locator `download_token` is fetched at:
/// `/_aws/{plane}/{resource}`, the reserved shape for a data plane this emulator serves on its
/// one endpoint.
pub fn download_path(download_token: &str) -> String {
    super::data_plane_path(ARCHIVED_MESSAGE_DOWNLOAD_PLANE, download_token)
}

/// The download token `path` presents, or `None` for every other path; see
/// [`super::parse_import_job_upload_path`], which reads its own plane the same way.
pub fn parse_download_path(path: &str) -> Option<&str> {
    super::parse_data_plane_path(path, ARCHIVED_MESSAGE_DOWNLOAD_PLANE)
}

/// Where a client downloads the full content of the archived message the locator
/// `download_token` addresses: `GetArchiveMessageResponse$MessageDownloadLink`, pre-signed for
/// the `GET` that fetches it (see this module's header).
///
/// `None` for a request that cannot be signed, which leaves the read reporting no download link
/// rather than one that verifies nowhere.
pub fn download_url(
    signer: &smithy_server_runtime::UrlSigner,
    signing_name: &str,
    download_token: &str,
) -> Option<String> {
    let path = download_path(download_token);
    let request = smithy_server_runtime::SignedUrlRequest::new(
        smithy_server_runtime::http::Method::GET,
        signing_name,
        &path,
    );
    match signer.sign(request, ARCHIVED_MESSAGE_DOWNLOAD_EXPIRY) {
        Ok(signed) => Some(signed.as_str().to_string()),
        Err(error) => {
            ::tracing::warn!(%error, "an archived message's download locator could not be signed");
            None
        }
    }
}
