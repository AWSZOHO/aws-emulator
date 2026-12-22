// SPDX-License-Identifier: CC0-1.0

//! @op UntagResource
//!
//! Removes the tag keys the request carries from the resource `resourceArn` names — a
//! credential provider pool, or a credential provider nested under its pool. "Keys
//! that are not present on the resource are ignored, so removing the same keys twice
//! succeeds", and a key the request does not name is left alone, so this is the exact
//! inverse of `TagResource` over the one record `ListTagsForResource` reads from. An
//! ARN that names no resource this account holds is the modelled 404, and one
//! embedding an id longer than a resource id can be is the modelled 400, exactly as
//! the tag write and the tag listing answer them.
//!
//! # Modeled contract for `UntagResource`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-credentialbrokercontrol-awstesseracontrolplane/smithy-model/com-amazonaws-credentialbrokercontrol-awstesseracontrolplane.json")
//! ```
//!
//! Removes tags from a credential provider pool or a credential provider. Keys that are not
//! present on the resource are ignored, so removing the same keys twice succeeds. Takes
//! effect immediately. The operation is idempotent.
//!
//! ## Input
//!
//! * `resourceArn` (ResourceArn, len 1..1010, pattern
//!   ^arn:(aws|aws-cn|aws-us-gov|aws-iso|aws-iso-b):credentialbroker:[a-z0-9-]*:[0-9]{12}:credentialproviderpool/[a-z0-9]+((/
//!   …) **required** — Amazon Resource Name of a taggable resource, either a credential
//!   provider pool or a credential provider within a pool.
//! * `tagKeys` (TagKeyList, len 1..50) **required** — A list of tag keys. Keys that are not
//!   present on the resource are ignored.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — The caller is not authorized to perform the
//!   request, or a resource the request depends on refused access. reason distinguishes a
//!   denial by this service from a denial reported by a dependency the caller configured,
//!   such as a customer-owned secret, KMS key, or external identity provider, which usually
//!   points at a permission or configuration fix outside this API.
//! * `InternalServerException` (HTTP 500) — The request failed because of an unexpected error
//!   in the service. Whether the request took effect is undefined, so for a create or update,
//!   read the resource back before retrying. Retryable: the same request may succeed later.
//! * `ResourceNotFoundException` (HTTP 404) — The requested resource does not exist, or the
//!   caller is not permitted to know that it exists. A resource that was deleted, or that is
//!   still being created, can also be reported this way.
//! * `ThrottlingException` (HTTP 429) — The request was denied because the caller exceeded a
//!   request rate limit. Nothing was changed. Retry with exponential backoff, honoring
//!   retryAfterSeconds when it is present.
//! * `ValidationException` (HTTP 400) — The request is not valid. The request was rejected
//!   before any change was made, so it is safe to correct the input and retry. Use reason to
//!   branch in code and message for the human-readable detail of which field or combination
//!   of fields was at fault.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `UntagResourceError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-credentialbrokercontrol-awstesseracontrolplane.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `UntagResourceError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.credentialbrokercontrol#UntagResource")]
#[derive(Debug)]
pub enum UntagResourceErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::untag_resource::UntagResourceError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type UntagResourceError = crate::scaffolded::Scaffolded<UntagResourceErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<UntagResourceErrorModeled> for UntagResourceError {
    fn from(modeled: UntagResourceErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `UntagResource` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct UntagResource<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> UntagResource<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for UntagResource<Eng>
{
    type Input = UntagResourceInput;
    type Output = UntagResourceOutput;
    type Error = UntagResourceError;

    const NAME: &'static str = "UntagResource";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::UNTAG_RESOURCE_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::UNTAG_RESOURCE_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let _ = ctx;
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(internal_server_error(
                "the credential broker store is unavailable on this engine",
            ));
        };

        // An ARN the pattern admits can still embed an id no resource could carry,
        // which is invalid input rather than a resource nobody holds, so it is
        // refused before the store is touched at all.
        if let Some(invalid) = crate::state::invalid_resource_arn(&input.resource_arn) {
            return Err(UntagResourceErrorModeled::ValidationException(invalid).into());
        }

        let mut store = state.lock();
        // Whatever the clock owed before this call is materialised first, so a
        // resource whose deletion has finished is already gone when the write looks
        // for it — which is what makes untagging it answer the 404 its own read
        // answers.
        store.settle(::std::time::SystemTime::now());
        match store.untag_resource(&input.resource_arn, &input.tag_keys) {
            // "Takes effect immediately": what is left is what a tag listing reports
            // from here on, and the response carries nothing else.
            Some(()) => Ok(UntagResourceOutput {}),
            None => Err(UntagResourceErrorModeled::ResourceNotFoundException(
                crate::state::tagged_resource_not_found(&input.resource_arn),
            )
            .into()),
        }
    }
}

/// A server-side failure this operation cannot serve through: the modelled 500.
fn internal_server_error(detail: &str) -> UntagResourceError {
    ::tracing::error!(
        operation = "UntagResource",
        detail = %detail,
        "failed to serve a tag removal"
    );
    UntagResourceErrorModeled::InternalServerException(InternalServerException {
        message: "An internal server error occurred. Retry the request.".to_string(),
        retry_after_seconds: None,
    })
    .into()
}
