// SPDX-License-Identifier: CC0-1.0

//! @op PutIntegration
//! Attaches a data source to a Customer Profiles domain: persists the integration on the
//! domain ([`crate::state::StoredIntegration`]) and, where the request carries a
//! `FlowDefinition`, has Amazon AppFlow create the flow that reads that source
//! ([`crate::state::put_integration_flow`]) — so the integration is addressed by the ARN
//! of a flow that service really holds and really describes.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `PutIntegration`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/smithy-model/com-amazonaws-customerprofiles-customerprofiles-20200815.json")
//! ```
//!
//! Adds an integration between the service and a third-party service, which includes Amazon
//! AppFlow and Amazon Connect. An integration can belong to only one domain. To add or
//! remove tags on an existing Integration, see TagResource / UntagResource.
//!
//! ## Input
//!
//! * `DomainName` (name, len 1..64, pattern ^[a-zA-Z0-9_-]+$) **required** — The unique name
//!   of the domain.
//! * `EventTriggerNames` (EventTriggerNames, len 1..1) — A list of unique names for active
//!   event triggers associated with the integration.
//! * `FlowDefinition` (FlowDefinition) — The configuration that controls how Customer
//!   Profiles retrieves data from the source.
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
//! * `Uri` (string1To255, len 1..255) — The URI of the S3 bucket or any other type of data
//!   source.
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
// `PutIntegrationError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-customerprofiles-customerprofiles-20200815.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `PutIntegrationError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.customerprofiles#PutIntegration")]
#[derive(Debug)]
pub enum PutIntegrationErrorModeled {
    AccessDeniedException(AccessDeniedException),
    BadRequestException(BadRequestException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::put_integration::PutIntegrationError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type PutIntegrationError = crate::scaffolded::Scaffolded<PutIntegrationErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<PutIntegrationErrorModeled> for PutIntegrationError {
    fn from(modeled: PutIntegrationErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `PutIntegration` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct PutIntegration<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> PutIntegration<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for PutIntegration<Eng>
{
    type Input = PutIntegrationInput;
    type Output = PutIntegrationOutput;
    type Error = PutIntegrationError;

    const NAME: &'static str = "PutIntegration";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::PUT_INTEGRATION_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::PUT_INTEGRATION_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        // A tag key is the one half of a tag map the boundary's constraint walk does not
        // validate, so the model's own bounds on it are applied here.
        if let Some(message) = crate::state::first_tag_key_violation("Tags", input.tags.as_ref()) {
            return Err(bad_request(message));
        }

        // An integration READS a source, so the put has to say which: a `Uri` naming one
        // directly, or the `FlowDefinition` this service creates an Amazon AppFlow flow
        // from. And the data it reads is mapped through a profile object type, which the
        // put states either as the one `ObjectTypeName` or as the per-event-type
        // `ObjectTypeNames` map.
        if input.uri.is_none() && input.flow_definition.is_none() {
            return Err(bad_request(
                crate::state::INTEGRATION_SOURCE_MISSING.to_string(),
            ));
        }
        if input.object_type_name.is_none() && input.object_type_names.is_none() {
            return Err(bad_request(
                crate::state::INTEGRATION_OBJECT_TYPE_MISSING.to_string(),
            ));
        }
        // A schedule is what makes a schedule-run flow run, so a flow definition that
        // names none is one no flow can be created from.
        if input
            .flow_definition
            .as_ref()
            .is_some_and(|flow| {
                crate::state::integration_flow_trigger_incomplete(&flow.trigger_config)
            })
        {
            return Err(bad_request(
                crate::state::FLOW_SCHEDULE_MISSING.to_string(),
            ));
        }

        let region = crate::state::request_region(ctx);
        let state = crate::state::service_state(&*self.engine).ok_or_else(unavailable)?;
        let now = ::std::time::SystemTime::now();

        // What this domain already holds decides two things before anything is created:
        // whether the put re-states an integration whose flow it may re-define, and
        // whether there is room for a new one. Judged first, so a refused put leaves no
        // flow behind.
        let redefining = {
            let store = state.lock();
            let domain = store
                .domain(&region, &input.domain_name)
                .ok_or_else(|| not_found(&input.domain_name))?;
            // The flow this domain's own records say was created for the flow this put
            // names: that integration is the one being re-stated, so its flow is
            // re-defined rather than collided with.
            let redefining = input.flow_definition.as_ref().and_then(|flow| {
                domain
                    .integrations
                    .values()
                    .find(|held| held.flow_name.as_deref() == Some(flow.flow_name.as_str()))
                    .and_then(|held| held.flow_name.clone())
            });
            let restates_integration = redefining.is_some()
                || input
                    .uri
                    .as_deref()
                    .is_some_and(|uri| domain.integration(uri).is_some());
            if !restates_integration
                && domain.integrations.len() >= crate::state::MAX_INTEGRATIONS_PER_DOMAIN
            {
                return Err(bad_request(crate::state::too_many_integrations(
                    &input.domain_name,
                )));
            }
            redefining
        };

        // The flow the integration reads its source through, created by Amazon AppFlow —
        // the service that owns it — which is what mints the ARN the integration is then
        // addressed by. This service's own guard is released first, so the write into that
        // service's store holds no lock of this one.
        let flow_arn = match &input.flow_definition {
            Some(flow) => match crate::state::put_integration_flow(
                &*self.engine,
                ctx,
                &region,
                now,
                crate::state::IntegrationFlowTarget {
                    domain_name: &input.domain_name,
                    object_type_name: input.object_type_name.as_deref(),
                    redefining: redefining.as_deref(),
                    tags: input.tags.as_ref(),
                },
                flow,
            ) {
                crate::state::IntegrationFlowWrite::Stored(flow_arn) => Some(flow_arn),
                crate::state::IntegrationFlowWrite::Refused(message) => {
                    return Err(bad_request(message))
                }
                crate::state::IntegrationFlowWrite::Unavailable => {
                    return Err(flows_unavailable())
                }
            },
            None => None,
        };

        // An integration whose source is read through a flow is addressed by that flow's
        // ARN: the flow IS the source this service reads, so the handle a reader of the
        // integration gets is the one AppFlow allocated for it. Only an integration
        // created from a `Uri` alone is addressed by the value the request carried.
        let uri = match (flow_arn, input.uri) {
            (Some(flow_arn), _) => flow_arn,
            (None, Some(uri)) => uri,
            (None, None) => {
                return Err(bad_request(
                    crate::state::INTEGRATION_SOURCE_MISSING.to_string(),
                ))
            }
        };

        let integration = crate::state::StoredIntegration {
            uri,
            object_type_name: input.object_type_name,
            object_type_names: input.object_type_names,
            role_arn: input.role_arn,
            // "The default value is PROFILE": the service fills the scope in, so the
            // integration it stores has one whether or not the request named it.
            scope: input
                .scope
                .unwrap_or_else(|| crate::state::SCOPE_PROFILE.to_string()),
            event_trigger_names: input.event_trigger_names,
            tags: input.tags,
            flow_name: input
                .flow_definition
                .as_ref()
                .map(|flow| flow.flow_name.clone()),
            created_at: now,
            last_updated_at: now,
        };

        let mut store = state.lock();
        let domain = store
            .domain_mut(&region, &input.domain_name)
            .ok_or_else(|| not_found(&input.domain_name))?;
        let uri = integration.uri.clone();
        if !domain.put_integration(integration) {
            return Err(bad_request(crate::state::too_many_integrations(
                &input.domain_name,
            )));
        }
        // The answer is the record that was just stored, so it is the same integration a
        // reader serves — including the `CreatedAt` a re-stated integration keeps from the
        // put that first attached it.
        let stored = domain.integration(&uri).ok_or_else(unavailable)?;
        Ok(PutIntegrationOutput {
            domain_name: input.domain_name,
            uri: stored.uri.clone(),
            object_type_name: stored.object_type_name.clone(),
            created_at: crate::state::to_date_time(stored.created_at),
            last_updated_at: crate::state::to_date_time(stored.last_updated_at),
            tags: stored.reported_tags(),
            object_type_names: stored.object_type_names.clone(),
            // `WorkflowId` identifies the ingestion WORKFLOW a
            // `CreateIntegrationWorkflow` runs; a put attaches an integration without
            // running one, so there is no workflow to name.
            workflow_id: None,
            is_unstructured: stored.is_unstructured(),
            role_arn: stored.role_arn.clone(),
            event_trigger_names: stored.event_trigger_names.clone(),
            scope: Some(stored.scope.clone()),
        })
    }
}

/// The request is invalid — HTTP 400, the error code a client branches on to learn that
/// the integration it asked for cannot be attached as asked.
fn bad_request(message: String) -> PutIntegrationError {
    PutIntegrationErrorModeled::BadRequestException(BadRequestException {
        message: Some(message),
    })
    .into()
}

/// The domain the request addressed is not stored.
fn not_found(domain_name: &str) -> PutIntegrationError {
    PutIntegrationErrorModeled::ResourceNotFoundException(ResourceNotFoundException {
        message: Some(crate::state::domain_not_found(domain_name)),
    })
    .into()
}

/// This service's store is unreachable — a server fault, not a bad request.
fn unavailable() -> PutIntegrationError {
    PutIntegrationErrorModeled::InternalServerException(crate::state::store_unavailable()).into()
}

/// The Amazon AppFlow store is unreachable, so the flow the integration reads through
/// could not be created — a fault of this emulator, like [`unavailable`], and never
/// anything the request carried.
fn flows_unavailable() -> PutIntegrationError {
    PutIntegrationErrorModeled::InternalServerException(InternalServerException {
        message: Some(
            "the Amazon AppFlow store this integration's flow is created in is unavailable"
                .to_string(),
        ),
    })
    .into()
}
