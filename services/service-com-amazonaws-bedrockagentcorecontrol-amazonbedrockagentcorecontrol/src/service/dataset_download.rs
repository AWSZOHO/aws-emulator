// SPDX-License-Identifier: CC0-1.0

//! The ROUTE that answers at the address a dataset read announces its
//! consolidated file at.
//!
//! `GetDataset` reports `downloadUrl` for a client to FETCH, and this emulator
//! publishes that address on its own endpoint
//! ([`crate::state::dataset_download_path`]) because AWS serves it from Amazon
//! S3, a host this emulator neither owns nor answers on. This module is the other
//! half of that address: the claim that says a fetch of it is this service's to
//! answer, and the answer itself — the consolidated file of the version the path
//! names, computed from the examples that version holds
//! ([`crate::state::consolidated_dataset_file`]), and a not-found answer for a
//! path naming a dataset or a version this emulator no longer holds.
//!
//! The announced URL is QUERY-PRESIGNED, so a fetch of it carries this
//! emulator's own SigV4 credential in the query rather than in an
//! `Authorization` header. The plane is therefore named as an OPERATION
//! ([`Service::override_operation`]) rather than
//! answered from the routing-error seam: the router authenticates what it names
//! an operation for, so the signature, its expiry and the method and path it was
//! minted for are verified before any example is served, and a fetch presenting
//! no credential at all is refused there.
//! [`DatasetDownloadPlane::auth_schemes`] names this
//! service's own scheme because a request to this path resolves no modelled
//! operation for the router to read the schemes from.
//!
//! A READ of the store, apart from the clock-owed removal every reader of a
//! dataset materialises, so following a download URL changes nothing a later
//! caller sees.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use smithy_server_runtime::{http, BoxFuture, ErasedOperation, OperationContext, Service};
use std::sync::Arc;

/// The scheme a fetch of this plane is verified under: this service's own, as
/// the model declares it for every operation of it.
const DATASET_DOWNLOAD_AUTH_SCHEMES: &[&str] = &["aws.auth#sigv4"];

/// The media type the answer to a path this emulator holds no dataset version
/// for is written in: a sentence, not a dataset file.
const NOT_FOUND_MEDIA_TYPE: &str = "text/plain; charset=utf-8";

/// What that answer says. Nothing of the path is echoed: the address was minted
/// by this service for one version, so the only thing a client can do about it
/// is read the dataset again for a current one.
const NOT_FOUND_DOCUMENT: &str = "No dataset file is held at this address.\n";

/// Whether `parts` addresses a dataset file this service publishes, for a
/// request that resolved no routing key of its own: a `GET` (or the `HEAD` that
/// asks only what is there) of exactly the path
/// [`crate::state::dataset_download_path`] mints.
pub fn claimed(parts: &http::request::Parts) -> bool {
    (parts.method == http::Method::GET || parts.method == http::Method::HEAD)
        && crate::state::dataset_download_route(&parts.uri.to_string()).is_some()
}

/// Whether `req` addresses one, read from the request the serving seam is
/// handed, so the claim and the route cannot disagree about which fetches
/// belong to this plane.
pub fn serves(req: &RtRequest) -> bool {
    matches!(req.method(), "GET" | "HEAD")
        && crate::state::dataset_download_route(req.uri()).is_some()
}

/// Serves the consolidated file of one dataset version, as one operation the
/// router can authenticate and run.
///
/// Holds the SAME shared engine every modelled operation of this service was
/// constructed from, so the file a fetch yields is computed from the one store
/// the dataset handlers write.
pub struct DatasetDownloadPlane<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> DatasetDownloadPlane<Eng> {
    /// Construct from the shared engine, like every operation in this crate.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// The consolidated file the path of `req` names, or `None` when this
    /// emulator holds no such dataset or no such version of it — a dataset that
    /// was never created, one whose deletion has completed, or a version number
    /// nothing published.
    fn consolidated_file(&self, req: &RtRequest) -> Option<String> {
        let (dataset_id, dataset_version) = crate::state::dataset_download_route(req.uri())?;
        let state = crate::state::service_state(&*self.engine)?;
        let now = ::std::time::SystemTime::now();
        let mut store = state.lock();
        // A dataset whose removal the clock has already made due is gone before
        // this fetch looks for it, exactly as it is gone before a read of the
        // dataset looks for it.
        store.expire_deleted_datasets(now);
        let record = store.datasets.get(dataset_id)?;
        let version = match dataset_version {
            crate::state::DATASET_VERSION_DRAFT => None,
            published => Some(record.version(published.parse::<u32>().ok()?)?),
        };
        Some(crate::state::consolidated_dataset_file(
            record.version_examples(version),
        ))
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for DatasetDownloadPlane<Eng> {
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // A request to this path names no modelled operation, so the router has
        // none to read the schemes from and falls back to this one. Naming it is
        // what makes the router verify the signature the announced URL carries
        // in its query before this plane serves anything.
        Some(DATASET_DOWNLOAD_AUTH_SCHEMES)
    }

    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        let _ = ctx;
        Box::pin(async move {
            // A `HEAD` asks only what is there, which is answered with the
            // file's own status and size and no body.
            let body_wanted = req.method() != "HEAD";
            let file = self.consolidated_file(req);
            let (status, media_type, document) = match &file {
                Some(file) => (
                    super::served_page::PAGE_FOUND,
                    crate::state::DATASET_DOWNLOAD_MEDIA_TYPE,
                    file.as_str(),
                ),
                None => (
                    super::served_page::PAGE_NOT_FOUND,
                    NOT_FOUND_MEDIA_TYPE,
                    NOT_FOUND_DOCUMENT,
                ),
            };
            // The same one answer every address this service publishes is served
            // in, so a header or a status is decided in one place.
            super::served_page::served_page(status, media_type, document, body_wanted)
                // Unreachable: both statuses above are status codes. A request
                // that could not be answered at all is left to the answer it
                // would otherwise get.
                .unwrap_or_else(|| svc.definition().routing_error_response(req))
        })
    }
}
