// SPDX-License-Identifier: CC0-1.0

//! @op DeleteIntegration
//! Removes one integration from a domain: drops the record `PutIntegration` persisted and,
//! for an integration whose source was read through an Amazon AppFlow flow this service had
//! created, drops that flow too — it existed to feed the integration that is now gone
//! ([`crate::state::delete_integration_flow`]).
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `DeleteIntegration`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/smithy-model/com-amazonaws-customerprofiles-customerprofiles-20200815.json")
//! ```
//!
//! Removes an integration from a specific domain.
//!
//! ## Input
//!
//! * `DomainName` (name, len 1..64, pattern ^[a-zA-Z0-9_-]+$) **required** — The unique name
//!   of the domain.
//! * `Uri` (string1To255, len 1..255) **required** — The URI of the S3 bucket or any other
//!   type of data source.
//!
//! ## Output
//!
//! * `Message` (message) **required** — A message that indicates the delete request is done.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — You do not have sufficient access to perform this
//!   action.
//! * `BadRequestException` (HTTP 400) — The input you provided is invalid.
//! * `InternalServerException` (HTTP 500) — An internal service error occurred.
//! * `ResourceNotFoundException` (HTTP 404) — The requested resource does not exist, or
//!   access was denied.
//! * `ThrottlingException` (HTTP 429) — You exceeded the maximum number of requests.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `DeleteIntegrationError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-customerprofiles-customerprofiles-20200815.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `DeleteIntegrationError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.customerprofiles#DeleteIntegration")]
#[derive(Debug)]
pub enum DeleteIntegrationErrorModeled {
    AccessDeniedException(AccessDeniedException),
    BadRequestException(BadRequestException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::delete_integration::DeleteIntegrationError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type DeleteIntegrationError = crate::scaffolded::Scaffolded<DeleteIntegrationErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<DeleteIntegrationErrorModeled> for DeleteIntegrationError {
    fn from(modeled: DeleteIntegrationErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `DeleteIntegration` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct DeleteIntegration<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> DeleteIntegration<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for DeleteIntegration<Eng>
{
    type Input = DeleteIntegrationInput;
    type Output = DeleteIntegrationOutput;
    type Error = DeleteIntegrationError;

    const NAME: &'static str = "DeleteIntegration";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::DELETE_INTEGRATION_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::DELETE_INTEGRATION_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let region = crate::state::request_region(ctx);
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            DeleteIntegrationErrorModeled::InternalServerException(
                crate::state::store_unavailable(),
            )
        })?;

        // The integration is removed under one hold of the store, which is what makes the
        // lookup and the removal atomic: a second delete of the same source finds nothing
        // and is refused. The domain is resolved FIRST, so a delete naming a domain that was
        // never created is refused for that domain rather than for the source inside it.
        let removed = {
            let mut store = state.lock();
            let domain = store
                .domain_mut(&region, &input.domain_name)
                .ok_or_else(|| domain_not_found(&input.domain_name))?;
            domain
                .remove_integration(&input.uri)
                .ok_or_else(integration_not_found)?
        };

        // The flow that read this integration's source has nothing left to feed, so it is
        // dropped from the service that holds it. This service's own guard is released
        // first, so the write into that service's store holds no lock of this one.
        if let Some(flow_name) = &removed.flow_name {
            crate::state::delete_integration_flow(&*self.engine, flow_name);
        }

        Ok(DeleteIntegrationOutput {
            message: crate::state::DELETE_ACKNOWLEDGEMENT.to_string(),
        })
    }
}

/// The domain the request addressed is not stored, so there is no integration lookup to
/// make inside it: the refusal names the absent domain.
fn domain_not_found(domain_name: &str) -> DeleteIntegrationError {
    DeleteIntegrationErrorModeled::ResourceNotFoundException(ResourceNotFoundException {
        message: Some(crate::state::integration_domain_not_found(domain_name)),
    })
    .into()
}

/// The domain resolved but holds no integration for the source the delete named — there is
/// nothing to delete. The sentence is fixed: the delete echoes neither the `Uri` it named
/// nor the `DomainName` its URI label carried.
fn integration_not_found() -> DeleteIntegrationError {
    DeleteIntegrationErrorModeled::ResourceNotFoundException(ResourceNotFoundException {
        message: Some(crate::state::INTEGRATION_NOT_FOUND.to_string()),
    })
    .into()
}
