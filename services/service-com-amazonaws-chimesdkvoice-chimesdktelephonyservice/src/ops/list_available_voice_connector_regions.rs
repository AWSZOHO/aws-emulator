// SPDX-License-Identifier: CC0-1.0

//! @op ListAvailableVoiceConnectorRegions
//! Reports the catalog of AWS Regions a Voice Connector may be created in: every value the
//! model's `VoiceConnectorAwsRegion` enum declares ([`crate::state::VOICE_CONNECTOR_AWS_REGIONS`]),
//! which is exactly the set `CreateVoiceConnector` admits for `AwsRegion` — so the Region of
//! every stored Voice Connector, and the one a create that named none is given, is in it.
//!
//! Purely reporting: the catalog is the MODEL's rather than per-account state, so this
//! handler takes no lock and writes nothing, and two reads answer alike whatever the store
//! holds. The operation takes no input and models no not-found error, so an authenticated
//! caller is always answered the modelled 200.
//!
//! Hand-authored rather than scaffolded: the op-stub generator declined this operation
//! because its input is `smithy.api#Unit` (recorded in `src/ops/SKIPPED_STUBS.md`), so it had
//! no handler file and no entry in the service's `operations(...)` allow-list and was answered
//! by the framework's unroutable-operation path — an HTTP 501 that is not one of this
//! operation's modelled outcomes. `build.rs` derives that allow-list from the `//! @op <Name>`
//! header of every `src/ops/*.rs`, so this file is what wires it.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request. Reach the
//! store through [`crate::state::service_state`]; never construct an engine in a handler.
//! This operation needs no store entry, so it reads none.
//!
//! `ctx` ([`smithy_server_runtime::OperationContext`]) carries request metadata only.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `ListAvailableVoiceConnectorRegions`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-chimesdkvoice-chimesdktelephonyservice/smithy-model/com-amazonaws-chimesdkvoice-chimesdktelephonyservice.json")
//! ```
//!
//! Lists the available AWS Regions in which you can create an Amazon Chime SDK Voice
//! Connector.
//!
//! ## Input
//!
//! `smithy.api#Unit` — no members.
//!
//! ## Output
//!
//! * `VoiceConnectorRegions` (VoiceConnectorAwsRegionList) — The list of AWS Regions.
//!
//! ## Errors
//!
//! * `BadRequestException` (HTTP 400) — The input parameters don't match the service's
//!   restrictions.
//! * `ForbiddenException` (HTTP 403) — The client is permanently forbidden from making the
//!   request.
//! * `ServiceFailureException` (HTTP 500) — The service encountered an unexpected error.
//! * `ServiceUnavailableException` (HTTP 503) — The service is currently unavailable.
//! * `ThrottledClientException` (HTTP 429) — The number of customer requests exceeds the
//!   request rate limit.
//! * `UnauthorizedClientException` (HTTP 401) — The client isn't authorized to request a
//!   resource.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `ListAvailableVoiceConnectorRegionsError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-chimesdkvoice-chimesdktelephonyservice.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation.
#[smithy_macros::operation_error("com.amazonaws.chimesdkvoice#ListAvailableVoiceConnectorRegions")]
#[derive(Debug)]
pub enum ListAvailableVoiceConnectorRegionsErrorModeled {
    BadRequestException(BadRequestException),
    ForbiddenException(ForbiddenException),
    ServiceFailureException(ServiceFailureException),
    ServiceUnavailableException(ServiceUnavailableException),
    ThrottledClientException(ThrottledClientException),
    UnauthorizedClientException(UnauthorizedClientException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::list_available_voice_connector_regions::ListAvailableVoiceConnectorRegionsError`).
pub type ListAvailableVoiceConnectorRegionsError =
    crate::scaffolded::Scaffolded<ListAvailableVoiceConnectorRegionsErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so the handler
/// writes `Err(SomeModeledError.into())` rather than naming the wrapper variant.
impl From<ListAvailableVoiceConnectorRegionsErrorModeled>
    for ListAvailableVoiceConnectorRegionsError
{
    fn from(modeled: ListAvailableVoiceConnectorRegionsErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `ListAvailableVoiceConnectorRegions` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type.
pub struct ListAvailableVoiceConnectorRegions<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ListAvailableVoiceConnectorRegions<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ListAvailableVoiceConnectorRegions<Eng>
{
    type Input = ListAvailableVoiceConnectorRegionsInput;
    type Output = ListAvailableVoiceConnectorRegionsOutput;
    type Error = ListAvailableVoiceConnectorRegionsError;

    const NAME: &'static str = "ListAvailableVoiceConnectorRegions";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::LIST_AVAILABLE_VOICE_CONNECTOR_REGIONS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::LIST_AVAILABLE_VOICE_CONNECTOR_REGIONS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        // The input is `smithy.api#Unit`, so there is nothing to read from it, and `ctx`
        // carries request metadata only: the signature is verified centrally before
        // dispatch, and this operation addresses no resource to authorize against. The
        // answer is the Region catalog the model declares, which no store entry and no
        // request header takes part in — so nothing here locks the store either, and a read
        // of it cannot change what a later caller sees.
        let _ = (&input, ctx, &self.engine);

        Ok(ListAvailableVoiceConnectorRegionsOutput {
            voice_connector_regions: Some(
                crate::state::VOICE_CONNECTOR_AWS_REGIONS
                    .iter()
                    .map(|region| (*region).to_string())
                    .collect(),
            ),
        })
    }
}
