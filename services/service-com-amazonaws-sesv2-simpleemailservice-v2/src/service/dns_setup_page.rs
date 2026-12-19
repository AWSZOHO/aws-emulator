// SPDX-License-Identifier: CC0-1.0

//! Serves the DNS setup of a domain identity at the signed URL `CreateDnsSetupUrl` hands out
//! for it.
//!
//! "Returns a DNS setup URL that you open at the DNS provider of a domain identity to review
//! and approve the DNS records that Amazon SES recommends." The URL a caller opens has to
//! lead back to THIS emulator, so `CreateDnsSetupUrl` signs one addressing the path
//! [`crate::state::dns_setup_path`] builds for the identity, and this route answers a `GET`
//! on that path with the records the setup it created asks for — the Easy DKIM CNAMEs of the
//! identity's own tokens, the MX and SPF records of its custom MAIL FROM domain, and the
//! DMARC, tracking and BIMI records the request supplied the values for
//! ([`crate::state::dns_setup_records`]).
//!
//! The model binds no operation to that path — the page is not an API call, it is the
//! artifact the API points at — so the route is claimed through
//! [`smithy_server_runtime::Service::override_operation`], exactly as the export file's
//! download is ([`super::export_download`]), and only for a PRE-SIGNED request, whose
//! signature and expiry window the framework verifies before the route runs. So the setup's
//! only address is the URL `CreateDnsSetupUrl` handed out for it.

use std::sync::Arc;

use smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};

/// The method a setup page is opened on.
const OPEN_METHOD: &str = "GET";

/// The media type the page is served as: the records are read by the person who opens the
/// URL at their DNS provider, so the page is text.
const PAGE_MEDIA_TYPE: &str = "text/plain; charset=utf-8";

/// What this route answers a URL that names no setup.
const NO_SETUP: &str = "no DNS setup at this location\n";

/// The first line of the page, which says what the records below are.
const PAGE_HEADING: &str = "Amazon SES recommends the following DNS records";

/// Serves the DNS setup page of one domain identity.
///
/// Owns the shared engine, as an operation does, because the records it serves are the
/// identity record's: nothing is held beside that record, so the page carries exactly the
/// records the identity's stored setup asks for.
pub struct DnsSetupRoute<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> DnsSetupRoute<Eng> {
    /// Build the route from the shared engine, as the service's operations are built.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// The identity whose setup `req` asks for, or `None` when the request is not a setup
    /// page this route serves.
    ///
    /// Two things make it one: the path, read the way the signer wrote it
    /// ([`crate::state::dns_setup_path_identity`]), and the SigV4 query authentication of a
    /// PRE-SIGNED request. Nothing else is served from this path at all, so the setup is
    /// reachable only through a URL `CreateDnsSetupUrl` handed out for that one identity,
    /// whose signature the framework verifies over this method and this path before this
    /// route runs.
    pub fn claims(&self, req: &RtRequest) -> Option<String> {
        if req.method() != OPEN_METHOD || !super::export_download::is_presigned(req.uri()) {
            return None;
        }
        let segments = super::export_download::decoded_segments(req.uri());
        crate::state::dns_setup_path_identity(&segments).map(str::to_string)
    }

    /// The page for `identity`, or `None` when the Region this call belongs to holds no such
    /// identity, no setup has been created for it, or the call is not scoped to the account
    /// whose store this is.
    ///
    /// `scope` is the account and Region the CALL belongs to, read from the request rather
    /// than from anything it carries, exactly as the export file's download reads it: this
    /// emulator serves ONE account, and the invariant is checked rather than assumed.
    fn page(&self, scope: &crate::state::CallerScope, identity: &str) -> Option<String> {
        if scope.account_id != ::emulator_server::emulator_account_id() {
            return None;
        }
        let state = crate::state::service_state(&*self.engine)?;
        let mut store = state.lock();
        // The one thing this materialises is the progress the clock had already made at this
        // instant — the searches that settle a domain's own setup — so the page and a read of
        // the identity agree about what is still to publish.
        store.settle(::std::time::SystemTime::now());
        let record = store.identity_in(&scope.region, identity)?;
        let setup = record.dns_setup.as_ref()?;
        let records = crate::state::dns_setup_records(record, setup, &scope.region);
        let mut page = format!("{PAGE_HEADING} for {}:\n", record.name);
        for (name, record_type, value) in records {
            page.push_str(&format!("{name}\t{record_type}\t{value}\n"));
        }
        Some(page)
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for DnsSetupRoute<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // The account and Region this call belongs to, which is what decides whose identity
        // the path may name; nothing this route does waits on anything.
        let scope = crate::state::CallerScope::of(ctx.parts());
        let answer = match self.claims(req) {
            Some(identity) => match self.page(&scope, &identity) {
                Some(page) => super::export_download::file_response(
                    200,
                    PAGE_MEDIA_TYPE,
                    page.into_bytes(),
                ),
                // The URL names an identity this caller's account does not hold in this
                // Region, or one no setup has been created for: there is nothing here.
                None => super::export_download::file_response(
                    404,
                    PAGE_MEDIA_TYPE,
                    NO_SETUP.as_bytes().to_vec(),
                ),
            },
            // Unreachable through an `override_operation` that hands this route only the
            // requests it claims; answered as the framework answers a request that named no
            // operation rather than guessed at.
            None => svc.definition().routing_error_response(req),
        };
        Box::pin(async move { answer })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` keeps the framework's own decision for this service: the URL this route
        // serves is SigV4 query-signed, and nothing here may weaken that.
        None
    }
}
