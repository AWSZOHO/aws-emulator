// SPDX-License-Identifier: CC0-1.0

//! Serves a registry record's skill package at the presigned URL a read of that record hands
//! out for it.
//!
//! `RegistryRecordArtifactDownload$downloadUrl` is "a presigned Amazon S3 URL that downloads
//! the package", and the only location this emulator can serve an archive from is this
//! emulator itself: it is reached on its own endpoint, and no production AWS hostname resolves
//! to it. So a read presigns the archive's own path against that endpoint
//! ([`crate::state::skill_package_download_url`], which is where the path form is stated) and
//! this route answers a `GET` of that address with the archive this store holds for the record.
//!
//! The archives are THIS service's: a record's package is uploaded with the record and held
//! with it ([`crate::state::artifact`]), so this is where a download of one is served — for the
//! URL this plane's own `GetRegistryRecord` announces and for the one the DISCOVERY plane
//! announces from the same stored record, which are one address answered from one archive.
//!
//! The model binds no operation to those paths — an archive is not an API call, it is what the
//! API points at — so the route is claimed through
//! [`smithy_server_runtime::Service::override_operation`] rather than through the generated
//! routing table, and the path space it claims is one no operation of either Agent Registry
//! model binds. Only a PRESIGNED fetch reaches an archive ([`claimed_target`]): the emulator's
//! front door verifies the signature, its expiry and the method and path it was minted for
//! before this route runs, so an archive's only address is a URL this emulator signed for it,
//! for as long as that URL is valid. The route only READS.

use std::sync::Arc;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use aws_smithy_types::body::SdkBody;
use smithy_server_runtime::{http, BoxFuture, ErasedOperation, OperationContext, Service};

/// The method an archive is fetched on.
const DOWNLOAD_METHOD: &str = "GET";

/// The media type an archive is served as: a skill package is "a ZIP archive of a skill that
/// follows the Agent Skills specification".
const ARCHIVE_MEDIA_TYPE: &str = "application/zip";

/// The media type every answer of this route that is not an archive is served as.
const PLAIN_MEDIA_TYPE: &str = "text/plain; charset=utf-8";

/// What this route answers for an address no stored package is reachable at. A presigned
/// download URL is fetched by a plain HTTP client rather than by an AWS SDK, so the answer is
/// the status with a one-line reason and no API error envelope.
const NO_PACKAGE: &str = "no skill package at this location\n";

/// What it answers for a method a download does not answer.
const METHOD_NOT_ALLOWED: &str = "a skill package is downloaded with GET\n";

/// Serves a download of one registry record's skill package.
///
/// Owns the shared engine, as this service's operations do, because the archive it serves is
/// the one stored with the record: nothing is held beside that record, so a download and a read
/// of the same record cannot disagree about which package it carries.
pub struct SkillPackageDownload<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> SkillPackageDownload<Eng> {
    /// Build the route from the shared engine, as this service's operations are built.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// The archive `target` names, or `None` where this store holds no such package.
    fn held(&self, target: &crate::state::SkillPackageTarget) -> Option<Arc<[u8]>> {
        let state = crate::state::service_state(&*self.engine)?;
        let store = state.lock();
        crate::state::held_skill_package(&store, target)
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for SkillPackageDownload<Eng> {
    fn run<'r>(
        &'r self,
        _svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // The caller's IDENTITY is not consulted: a presigned fetch carries none for this route
        // to hold, and what the front door verified before it ran is a signature over this
        // method and this path. WHICH archive an address reaches is decided by the address,
        // which only a URL this emulator signed can carry.
        let answer = if req.method() != DOWNLOAD_METHOD {
            // An archive is READ, so every other method is refused as the method it is rather
            // than answered as an address that holds nothing.
            served(405, PLAIN_MEDIA_TYPE, METHOD_NOT_ALLOWED.into())
        } else {
            let target = claimed_target(req, ctx.identity().signing_name());
            match target.as_ref().and_then(|target| self.held(target)) {
                Some(content) => {
                    // What was served, named by the record and the checksum of the archive and
                    // its length — the identifiers, never the archive and never the signed URL
                    // (`downloadUrl` is `@sensitive`, and anyone holding one can fetch the
                    // package until it expires).
                    if let Some(target) = target {
                        ::tracing::info!(
                            operation = "SkillPackageDownload",
                            registry = %target.registry_id,
                            record = %target.record_id,
                            sha256 = %target.sha256,
                            bytes = content.len(),
                            "served the skill package of a registry record"
                        );
                    }
                    served(200, ARCHIVE_MEDIA_TYPE, content.to_vec())
                }
                // The address is not one a read announced — it carries no presigned
                // credential, or names no package of a record this store holds, or names a
                // package an edit has since replaced or a record that was deleted. Each is
                // the same answer: there is nothing at this location.
                None => served(404, PLAIN_MEDIA_TYPE, NO_PACKAGE.into()),
            }
        };
        Box::pin(async move { answer })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The SAME scheme the model declares for every operation of this service
        // (`smithy_query(query="service_info")`: `authSchemes: ["sigv4"]`), stated here rather
        // than left to the framework's default, so this unmodelled route is on the record as
        // one the emulator's own request authentication holds: a fetch reaches it only once the
        // front door has verified a SigV4 credential — in the presigned query a read's URL
        // carries, or in an `Authorization` header — together with that signature's expiry and
        // the method and path it was minted for. Nothing here may weaken that, and an empty
        // list would be exactly the weakening (it would serve stored archives to a caller
        // presenting nothing).
        Some(&["sigv4"])
    }
}

/// The package a download request names, or `None` when the request is not a download this
/// route serves an archive to.
///
/// Two things make it one: the PATH, read back by the same statement of the address a read
/// hands out ([`crate::state::parse_skill_package_path`]), and a complete SigV4 query
/// presentation naming this service, read by the one place this tree states what such a
/// presentation is ([`service_common::sigv4_presentation`]).
///
/// What that reader answers is whether the URL IS a presigned request at all, never whether its
/// signature is good: the emulator's own front door verifies the signature, over this method
/// and this path, before the route runs. What it adds here is that nothing which is not a
/// presigned request is served an archive — not a request signed as an API call, and not one
/// carrying no credential whatever.
fn claimed_target(req: &RtRequest, signing_name: &str) -> Option<crate::state::SkillPackageTarget> {
    let uri = req.uri().parse::<http::Uri>().ok()?;
    if !service_common::sigv4_presentation::presigned_presentation_is_complete(
        &uri,
        signing_name,
        std::time::SystemTime::now(),
    ) {
        return None;
    }
    crate::state::parse_skill_package_path(service_common::request_path(req.uri()))
}

/// Whether `parts` addresses this route's path space: the first path segment every download
/// URL a read of this service announces carries.
///
/// The claim is on the PATH SPACE and not on one well-formed address, so a request this
/// emulator did not sign, or one naming a package no record holds, is answered by this route
/// as the archive it does not hold rather than by the router as a request naming no operation.
pub fn addresses_skill_package(parts: &http::request::Parts) -> bool {
    crate::state::addresses_skill_package(parts.uri.path())
}

/// Whether `req` is addressed to this route's path space, for the one seam that is handed a
/// whole request rather than its parts.
pub fn addresses_request(req: &RtRequest) -> bool {
    crate::state::addresses_skill_package(service_common::request_path(req.uri()))
}

/// One answer of this route: the bytes, their media type and their length.
fn served(status: u16, media_type: &str, body: Vec<u8>) -> RtResponse {
    let length = body.len();
    let mut response = RtResponse::new(download_status(status), SdkBody::from(body));
    response
        .headers_mut()
        .insert("content-type", media_type.to_string());
    response
        .headers_mut()
        .insert("content-length", length.to_string());
    response
}

/// A status this route answers with. Every call site passes a constant, so the conversion
/// cannot fail.
fn download_status(code: u16) -> StatusCode {
    StatusCode::try_from(code).expect("a skill package download answers constant statuses")
}
