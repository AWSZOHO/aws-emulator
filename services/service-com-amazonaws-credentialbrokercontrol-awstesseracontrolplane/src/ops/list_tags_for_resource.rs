// SPDX-License-Identifier: CC0-1.0

//! @op ListTagsForResource
//!
//! Reports the tag set persisted on the resource `resourceArn` names — a credential
//! provider pool, or a credential provider nested under its pool — and an EMPTY map
//! when that resource carries no tags. An ARN that names no resource this account
//! holds is the modelled 404, and one embedding an id longer than a resource id can
//! be is the modelled 400; the tags live on the record the create stored them on,
//! so this operation reads [`crate::state`] and writes nothing but what the clock
//! already made due.
//!
//! # Modeled contract for `ListTagsForResource`
//!
//! Lists the tags attached to a credential provider pool or a credential provider. Returns
//! an empty map when the resource has no tags. `@readonly`.
//!
//! ## Input
//!
//! * `resourceArn` (ResourceArn, len 1..1010, pattern
//!   ^arn:(aws|aws-cn|aws-us-gov|aws-iso|aws-iso-b):credentialbroker:[a-z0-9-]*:[0-9]{12}:credentialproviderpool/[a-z0-9]+((/
//!   …) **required** — Amazon Resource Name of a taggable resource, either a credential
//!   provider pool or a credential provider within a pool.
//!
//! ## Output
//!
//! * `tags` (TagMap, len 0..50) **required** — Tags attached to a resource, as key-value
//!   pairs. Keys are unique within a resource and are case-sensitive. Use tags to categorize
//!   resources and to control access with tag-based IAM policies.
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
// `ListTagsForResourceError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-credentialbrokercontrol-awstesseracontrolplane.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `ListTagsForResourceError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.credentialbrokercontrol#ListTagsForResource")]
#[derive(Debug)]
pub enum ListTagsForResourceErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::list_tags_for_resource::ListTagsForResourceError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type ListTagsForResourceError = crate::scaffolded::Scaffolded<ListTagsForResourceErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<ListTagsForResourceErrorModeled> for ListTagsForResourceError {
    fn from(modeled: ListTagsForResourceErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `ListTagsForResource` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct ListTagsForResource<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ListTagsForResource<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ListTagsForResource<Eng>
{
    type Input = ListTagsForResourceInput;
    type Output = ListTagsForResourceOutput;
    type Error = ListTagsForResourceError;

    const NAME: &'static str = "ListTagsForResource";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::LIST_TAGS_FOR_RESOURCE_OUTPUT_SCHEMA;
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
        // refused before the store is read at all.
        if let Some(invalid) = crate::state::invalid_resource_arn(&input.resource_arn) {
            return Err(ListTagsForResourceErrorModeled::ValidationException(invalid).into());
        }

        let mut store = state.lock();
        // `@readonly`: the only write is materialising what the CLOCK already made
        // due, so a resource whose deletion has finished is reported as absent here
        // exactly as its own read reports it.
        store.settle(::std::time::SystemTime::now());
        let Some(tags) = store.resource_tags(&input.resource_arn) else {
            return Err(ListTagsForResourceErrorModeled::ResourceNotFoundException(
                crate::state::tagged_resource_not_found(&input.resource_arn),
            )
            .into());
        };
        // A resource that carries no tags answers the EMPTY map the model's
        // `len 0..50` admits: "Returns an empty map when the resource has no tags."
        Ok(ListTagsForResourceOutput {
            tags: tags
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
        })
    }
}

/// A server-side failure this operation cannot serve through: the modelled 500.
fn internal_server_error(detail: &str) -> ListTagsForResourceError {
    ::tracing::error!(
        operation = "ListTagsForResource",
        detail = %detail,
        "failed to serve a tag listing"
    );
    ListTagsForResourceErrorModeled::InternalServerException(InternalServerException {
        message: "An internal server error occurred. Retry the request.".to_string(),
        retry_after_seconds: None,
    })
    .into()
}
