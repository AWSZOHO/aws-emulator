// SPDX-License-Identifier: CC0-1.0

//! Every modelled operation of this service, served so that a constraint clause QUOTES the
//! value the request carried.
//!
//! # The rule
//!
//! An AWS constraint clause states the value that broke the constraint as the request sent
//! it — `<N> validation error(s) detected: Value '<the submitted value>' at '<member>' failed
//! to satisfy constraint: <requirement>` — however long that value was. The framework's own
//! validating walk does not: past an echo ceiling of its own it stores a byte-bounded prefix
//! plus a marker naming the whole value's byte count, which is wire text AWS never emits, so
//! a caller that reads the clause to report or repair the value it sent is shown a value it
//! never sent.
//!
//! # Why it is restored here
//!
//! `Service::override_refusal` is handed the violations ALONE — by then the elided value is
//! gone and the request it came from is out of reach — so the value is restored where the
//! request still is: around the operation, by the shared wrapper that owns that rule and
//! every bound on what one clause may quote
//! ([`service_common::quoted_refusals::QuotedRefusals`]). That wrapper re-reads the request
//! through the framework's OWN machinery, so it cannot find a different set of violations
//! from the walk behind it.
//!
//! [`QuotedRefusals::restoring_elided_values`] is the mode these refusals need: the clause
//! whose stored text IS the framework's elision of a value is restored to that value, and
//! every other clause keeps the framework's own text. Nothing about the WORDING is restated
//! here — the refusal is rendered through this service's own
//! [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) and the
//! generated envelope, exactly as the walk would have rendered it — and no ceiling of this
//! service's own is stated either: the longest `@length` maximum this model declares is the
//! tagging operations' `Resource` (10,000 characters;
//! `smithy_query(query="operation",operation="ListTags")`), which the shared ceiling
//! (`service_common::validation::MAX_RESTORED_ECHO`, 16 KiB) already quotes whole.
//!
//! # Why the wrapper is composed with the error-type locator
//!
//! A refusal this wrapper answers never reaches the operation behind it, and the one form
//! this service's wire names an error shape in ([`super::error_type_locator`]) is completed
//! per response. [`QualifyingQuotedRefusals`] applies that completion to whatever the wrapper
//! answered, so every response of this service — a success, a modelled error, a constraint
//! refusal — still names its error shape the one way this service names it.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::service_common::quoted_refusals::QuotedRefusals;
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, OperationContext, OperationRoutingTable, Service,
};
use ::std::sync::Arc;

/// One operation served behind [`QuotedRefusals`], with this service's own error-shape form
/// applied to whatever that wrapper answered (see the module docs).
///
/// Holds the wrapper rather than being generic over the operation, because [`QuotedRefusals`]
/// is itself ONE type for every operation it wraps: nothing in the body below is about which
/// type carried the request, so the test binary that links every service carries one copy of
/// it.
pub struct QualifyingQuotedRefusals {
    /// Re-reads the request and renders a constraint refusal whose clause quotes the
    /// submitted value; otherwise serves the operation it holds.
    quoting: QuotedRefusals,
    /// The locator every failure of this service qualifies its error shape with.
    locator: String,
}

impl QualifyingQuotedRefusals {
    /// Serve `quoting` with this service's own error-shape form.
    #[must_use]
    pub fn new(quoting: QuotedRefusals) -> Self {
        Self {
            quoting,
            locator: super::error_type_locator::locator(),
        }
    }
}

impl ErasedOperation for QualifyingQuotedRefusals {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let answered = self.quoting.run(svc, req, ctx).await;
            // Idempotent, so a refusal the wrapper rendered through the definition — which
            // already qualifies what it renders — is rewritten to itself rather than doubled.
            super::error_type_locator::with_error_type_locator(answered, &self.locator)
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.quoting.auth_schemes()
    }
}

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each built from the
/// SHARED engine and served behind [`QuotedRefusals`], keyed by its operation shape name —
/// the routing key `ServerHttpProtocol::routing_key` resolves and the generated table is
/// keyed by, so this resolves the operation that table would and never re-routes a request.
macro_rules! quoting_submitted_values {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                stringify!($operation),
                ::std::boxed::Box::new(QualifyingQuotedRefusals::new(
                    QuotedRefusals::restoring_elided_values(
                        crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                    ),
                )) as ::std::boxed::Box<dyn ErasedOperation>,
            );
        )+
    };
}

/// This service's modelled operations, each built from the SHARED engine and served behind
/// [`QuotedRefusals`].
pub fn operations<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    quoting_submitted_values!(
        table,
        engine,
        create_microvm_auth_token::CreateMicrovmAuthToken,
        create_microvm_image::CreateMicrovmImage,
        create_microvm_shell_auth_token::CreateMicrovmShellAuthToken,
        delete_microvm_image::DeleteMicrovmImage,
        delete_microvm_image_version::DeleteMicrovmImageVersion,
        get_microvm::GetMicrovm,
        get_microvm_image::GetMicrovmImage,
        get_microvm_image_build::GetMicrovmImageBuild,
        get_microvm_image_version::GetMicrovmImageVersion,
        list_managed_microvm_image_versions::ListManagedMicrovmImageVersions,
        list_managed_microvm_images::ListManagedMicrovmImages,
        list_microvm_image_builds::ListMicrovmImageBuilds,
        list_microvm_image_versions::ListMicrovmImageVersions,
        list_microvm_images::ListMicrovmImages,
        list_microvms::ListMicrovms,
        list_tags::ListTags,
        resume_microvm::ResumeMicrovm,
        run_microvm::RunMicrovm,
        suspend_microvm::SuspendMicrovm,
        tag_resource::TagResource,
        terminate_microvm::TerminateMicrovm,
        untag_resource::UntagResource,
        update_microvm_image::UpdateMicrovmImage,
        update_microvm_image_version::UpdateMicrovmImageVersion,
    );
    table
}
