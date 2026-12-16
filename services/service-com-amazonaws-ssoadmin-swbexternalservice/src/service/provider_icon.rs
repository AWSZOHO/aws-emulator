// SPDX-License-Identifier: CC0-1.0

//! Serves the PORTAL ICON of an application-provider catalog entry at the address the two
//! provider reads publish for it.
//!
//! `DisplayData$IconUrl` is an absolute URL a client fetches next, and the icon it names is an
//! artifact of the catalog this service owns: so the address those reads publish
//! (`crate::state::provider_icon_url`) names the endpoint this emulator answers requests at,
//! and this route answers a `GET` on it with the image that entry's icon is
//! (`crate::state::provider_icon_image`). Nothing a client is handed leaves the endpoint it is
//! already talking to.
//!
//! The model binds no operation to that path — an icon is not an API call, it is the artifact
//! an API member points at — so the route is claimed through
//! [`::smithy_server_runtime::Service::override_operation`] rather than through the generated
//! routing table. That seam is where the framework NAMES the operation a request is served by,
//! and it verifies the caller of whatever it names before running it: the published address is
//! an unsigned address of this emulator, so a client sends a normally signed request to it and
//! this surface is admitted exactly as every modelled operation of this service is — no icon
//! byte is served ahead of the emulator's own front door, and nothing here weakens the auth
//! schemes the model declares ([`ErasedOperation::auth_schemes`] keeps the framework's own
//! decision).
//!
//! WHICH icon a request may then reach is decided by the published catalog: only a `GET` whose
//! path names an asset some entry of it publishes is claimed and served
//! (`crate::state::provider_icon_asset_in_path` and
//! `crate::state::provider_published_under_asset`), so an address this emulator never published
//! names nothing, resolves no operation, and is answered exactly as the framework answers an
//! address nobody published. What a verified caller reaches is one picture of one entry of a
//! FIXED, AWS-owned catalog: this route reads no store and reports nothing of any account.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use ::aws_smithy_types::body::SdkBody;
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

use crate::state::{
    provider_icon_asset_in_path, provider_icon_image, provider_published_under_asset,
    PROVIDER_ICON_MEDIA_TYPE, PROVIDER_ICON_METHOD,
};

/// Serves the portal icon of one application-provider catalog entry.
///
/// Holds nothing: the catalog those addresses are published from is this service's fixed,
/// AWS-owned catalog (`crate::state::BUILT_IN_APPLICATION_PROVIDERS`), the same one both
/// provider reads report, so a read and a fetch of the address it handed out cannot disagree
/// about an entry's icon.
pub struct ProviderIconRoute;

impl ProviderIconRoute {
    /// The asset id whose icon `req` asks for, or `None` when the request is not a fetch this
    /// route serves.
    ///
    /// Three things make it one: the method the address is published for, a path of the form
    /// this service publishes — read by the workspace's one reader of a raw request target, so
    /// a request that carries its endpoint in an absolute-form URI is read exactly like one
    /// that carries it in the host — and an asset some entry of the published catalog publishes
    /// an icon under. Everything else resolves no operation here, exactly as it does in the
    /// generated table.
    pub fn claims<'r>(&self, req: &'r RtRequest) -> Option<&'r str> {
        if req.method() != PROVIDER_ICON_METHOD {
            return None;
        }
        let asset_id = provider_icon_asset_in_path(::service_common::request_path(req.uri()))?;
        provider_published_under_asset(asset_id).map(|_| asset_id)
    }
}

impl ErasedOperation for ProviderIconRoute {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        _ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // The context is not consulted: WHO is served was settled before this route ran — the
        // framework verified the caller of the operation it named — and WHICH icon is served is
        // decided by the catalog that published the address, from the asset the path names.
        let answer = match self.claims(req).and_then(provider_icon_image) {
            Some(image) => served(image),
            // Unreachable through an `override_operation` that hands this route only the
            // requests it claims; answered as the framework answers a request that named no
            // operation rather than guessed at.
            None => svc.definition().routing_error_response(req),
        };
        Box::pin(async move { answer })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` keeps the framework's own decision for this service: the icon is served to a
        // caller the framework has verified, exactly as every modelled operation is, and
        // nothing here may weaken that.
        None
    }
}

/// Serve `image` as the icon: the bytes, their length and their type.
fn served(image: Vec<u8>) -> RtResponse {
    let length = image.len();
    let mut response = RtResponse::new(icon_status(200), SdkBody::from(image));
    response
        .headers_mut()
        .insert("content-type", PROVIDER_ICON_MEDIA_TYPE);
    response
        .headers_mut()
        .insert("content-length", length.to_string());
    response
}

/// A status this route answers with. Every call site passes a constant, so the conversion
/// cannot fail.
fn icon_status(code: u16) -> StatusCode {
    StatusCode::try_from(code).expect("a provider icon fetch answers constant statuses")
}
