// SPDX-License-Identifier: CC0-1.0

//! @op GetIntegration
//! Serves one integration of a domain from the record `PutIntegration` persisted
//! ([`crate::state::StoredIntegration`]), addressed by the `Uri` that integration reads —
//! for an integration whose source is read through Amazon AppFlow, the ARN of the flow
//! that service holds for it. Reporting only: it changes nothing.
//!
//! AWS answers this read with one member beside the ones the model below declares: the
//! top-level `Stats` object carrying the integration's ingestion backlog, declared from
//! this crate's overlay model in `super::types::integration_stats_types` (see
//! `smithy-model/LOCAL-ADDITIONS.md`).
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `GetIntegration`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/smithy-model/com-amazonaws-customerprofiles-customerprofiles-20200815.json")
//! ```
//!
//! Returns an integration for a domain.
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
//! * `CreatedAt` (timestamp) **required** — The timestamp of when the domain was created.
//! * `DomainName` (name, len 1..64, pattern ^[a-zA-Z0-9_-]+$) **required** — The unique name
//!   of the domain.
//! * `EventTriggerNames` (EventTriggerNames, len 1..1) — A list of unique names for active
//!   event triggers associated with the integration. This list would be empty if no Event
//!   Trigger is associated with the integration.
//! * `IsUnstructured` (optionalBoolean) — Boolean that shows if the Flow that's associated
//!   with the Integration is created in Amazon Appflow, or with ObjectTypeName equals
//!   _unstructured via API/CLI in flowDefinition.
//! * `LastUpdatedAt` (timestamp) **required** — The timestamp of when the domain was most
//!   recently edited.
//! * `ObjectTypeName` (typeName, len 1..255, pattern ^[a-zA-Z_][a-zA-Z_0-9-]*$) — The name of
//!   the profile object type.
//! * `ObjectTypeNames` (ObjectTypeNames) — A map in which each key is an event type from an
//!   external application such as Segment or Shopify, and each value is an ObjectTypeName
//!   (template) used to ingest the event. It supports the following event types:
//!   SegmentIdentify, ShopifyCreateCustomers, ShopifyUpdateCustomers,
//!   ShopifyCreateDraftOrders, ShopifyUpdateDraftOrders, ShopifyCreateOrders, and
//!   ShopifyUpdatedOrders.
//! * `RoleArn` (RoleArn, len 0..512, pattern ^arn:aws:iam:.*:[0-9]+:) — The Amazon Resource
//!   Name (ARN) of the IAM role. The Integration uses this role to make Customer Profiles
//!   requests on your behalf.
//! * `Scope` (Scope, one of: DOMAIN | PROFILE) — Specifies whether the integration applies to
//!   profile level data (associated with profiles) or domain level data (not associated with
//!   any specific profile). The default value is PROFILE.
//! * `Tags` (TagMap, len 1..50) — The tags used to organize, track, or control access for
//!   this resource.
//! * `Uri` (string1To255, len 1..255) **required** — The URI of the S3 bucket or any other
//!   type of data source.
//! * `WorkflowId` (string1To255, len 1..255) — Unique identifier for the workflow.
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
// `GetIntegrationError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-customerprofiles-customerprofiles-20200815.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `GetIntegrationError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.customerprofiles#GetIntegration")]
#[derive(Debug)]
pub enum GetIntegrationErrorModeled {
    AccessDeniedException(AccessDeniedException),
    BadRequestException(BadRequestException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::get_integration::GetIntegrationError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type GetIntegrationError = crate::scaffolded::Scaffolded<GetIntegrationErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<GetIntegrationErrorModeled> for GetIntegrationError {
    fn from(modeled: GetIntegrationErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `GetIntegration` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct GetIntegration<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> GetIntegration<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for GetIntegration<Eng>
{
    type Input = GetIntegrationInput;
    type Output = GetIntegrationOutput;
    type Error = GetIntegrationError;

    const NAME: &'static str = "GetIntegration";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::GET_INTEGRATION_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::GET_INTEGRATION_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let region = crate::state::request_region(ctx);
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            GetIntegrationErrorModeled::InternalServerException(crate::state::store_unavailable())
        })?;

        let store = state.lock();
        // A domain is a regional resource, so it is reached only through the Region it was
        // created in; an integration is a resource OF that domain, addressed by the source
        // it reads. The domain is resolved FIRST: a request naming a domain that was never
        // created is refused for that domain, because there is no integration lookup to
        // make inside a domain the service does not hold.
        let domain = store
            .domain(&region, &input.domain_name)
            .ok_or_else(|| {
                GetIntegrationErrorModeled::ResourceNotFoundException(ResourceNotFoundException {
                    message: Some(crate::state::integration_domain_not_found(
                        &input.domain_name,
                    )),
                })
            })?;
        let integration = domain.integration(&input.uri).ok_or_else(|| {
            GetIntegrationErrorModeled::ResourceNotFoundException(ResourceNotFoundException {
                message: Some(crate::state::integration_not_found(
                    &input.uri,
                    &input.domain_name,
                )),
            })
        })?;

        Ok(GetIntegrationOutput {
            domain_name: input.domain_name,
            uri: integration.uri.clone(),
            object_type_name: integration.object_type_name.clone(),
            created_at: crate::state::to_date_time(integration.created_at),
            last_updated_at: crate::state::to_date_time(integration.last_updated_at),
            tags: integration.reported_tags(),
            object_type_names: integration.object_type_names.clone(),
            // No ingestion workflow was run for an integration a put attached, so there is
            // none to name — the same answer `PutIntegration` gave for it.
            workflow_id: None,
            is_unstructured: integration.is_unstructured(),
            role_arn: integration.role_arn.clone(),
            event_trigger_names: integration.event_trigger_names.clone(),
            scope: Some(integration.scope.clone()),
            // The ingestion backlog this read publishes, counted off the data the domain
            // has been handed to ingest and has not ingested yet — reported on every read,
            // at 0 when there is nothing waiting.
            stats: Some(domain.integration_stats()),
        })
    }
}
