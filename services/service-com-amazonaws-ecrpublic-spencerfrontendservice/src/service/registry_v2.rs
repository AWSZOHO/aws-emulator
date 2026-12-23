// SPDX-License-Identifier: CC0-1.0

//! The gallery's registry API at the emulator's OWN endpoint: which requests the front door
//! claims for it, and how they are answered.
//!
//! The address this registry PUBLISHES is a socket of the gallery's own
//! (`crate::state::gallery_socket`), and that socket is where a client that read
//! `registryUri` or `repositoryUri` speaks the registry API. A client may also reach this
//! emulator at its own endpoint and compose the same path there — a pull reference written by
//! hand, a tool pointed at the emulator's front door — so the same routes are answered here
//! too, from the same plane (`crate::state::gallery_plane`), and nothing about a pull is
//! decided twice.
//!
//! HOW NARROWLY the claim is drawn is the whole of what this module decides, because the `/v2`
//! path space is NOT this gallery's alone: the PRIVATE registry
//! (`service-com-amazonaws-ecr-amazonec2containerregistry-v20150921`) publishes its own `/v2`
//! plane and claims a registry-shaped path at this endpoint as well, and two claimants make a
//! request ambiguous. So only the paths that name THIS gallery unambiguously are claimed:
//!
//! * the TOKEN endpoint, which is a public registry's own — a private registry's client
//!   presents its `docker login` credential as Basic authorization on every request instead of
//!   exchanging it, so nothing else in this emulator serves that path;
//! * a path whose leading segment is this registry's own ALIAS, which is what a reference into
//!   this gallery carries where a private registry's path carries a repository name.
//!
//! `GET /v2/` itself names no registry at all, so it is NOT claimed here: the address a client
//! dialled is the only thing that says which registry's version check it asked for, and this
//! gallery's is answered at the address this gallery publishes.
//!
//! A request carrying a resolved route key is an AWS API client's and is left to the modelled
//! routing table; a registry client presents no `X-Amz-Target` and no SigV4 scope, so its
//! request resolves no key at all.

use super::*;

use crate::state::gallery_plane::GalleryV2Target;

/// Whether this service claims `parts` as a request to the gallery's registry API, as narrowly
/// as the module docs set out.
pub(super) fn claims_gallery_v2<Eng: Send + Sync + 'static>(
    engine: &Eng,
    parts: &http::request::Parts,
) -> bool {
    if smithy_server_runtime::resolve_route_key(parts).is_some() {
        return false;
    }
    let alias = match crate::state::gallery_plane::gallery_v2_target(parts.uri.path()) {
        // The token endpoint is this gallery's own.
        Some(GalleryV2Target::Token) => return true,
        Some(
            GalleryV2Target::Manifest { alias, .. }
            | GalleryV2Target::Blob { alias, .. }
            | GalleryV2Target::Tags { alias, .. }
            | GalleryV2Target::BlobUploads { alias, .. }
            | GalleryV2Target::BlobUploadSession { alias, .. },
        ) => alias,
        // The version check, an endpoint of the API this gallery does not serve, and every path
        // that addresses no endpoint of it at all.
        Some(GalleryV2Target::Version | GalleryV2Target::Unserved) | None => return false,
    };
    crate::state::service_state(engine)
        .is_some_and(|state| state.lock().is_this_registry(&alias))
}

impl<Eng: Send + Sync + 'static> EmulatedService<Eng> {
    /// Answer a claimed registry-API request from the gallery's own plane
    /// (`crate::state::gallery_plane`), or `None` when this request is not one.
    ///
    /// The plane is handed the request's own method, path and fields, and the answer is
    /// re-framed in the response type this seam returns. The scheme is this endpoint's own:
    /// the emulator's front door is served over HTTPS, which is the scheme a `401` challenge
    /// then names its realm under.
    pub(super) fn serve_gallery_v2(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        if !crate::state::gallery_plane::addresses_the_gallery_api(path_of(req)) {
            return None;
        }
        let state = crate::state::service_state(&*self.engine)?;
        let mut builder = ::http::Request::builder()
            .method(req.method())
            // The request's own target, QUERY included: a blob upload is closed by a `PUT`
            // whose `digest` parameter states what the uploaded content has to hash to, so the
            // query is part of what the plane reads.
            .uri(req.uri());
        for (name, value) in req.headers().iter() {
            builder = builder.header(name, value);
        }
        let (parts, ()) = builder.body(()).ok()?.into_parts();
        let body = req.body().bytes().unwrap_or_default();
        let answered = crate::state::gallery_plane::answer(&state, &parts, body, true);
        let status =
            aws_smithy_runtime_api::http::StatusCode::try_from(answered.status().as_u16()).ok()?;
        let (parts, body) = answered.into_parts();
        let mut response = aws_smithy_runtime_api::http::Response::new(
            status,
            ::aws_smithy_types::body::SdkBody::from(body),
        );
        let headers = response.headers_mut();
        for (name, value) in parts.headers.iter() {
            if let Ok(value) = value.to_str() {
                headers.insert(name.as_str().to_string(), value.to_string());
            }
        }
        Some(response)
    }
}
