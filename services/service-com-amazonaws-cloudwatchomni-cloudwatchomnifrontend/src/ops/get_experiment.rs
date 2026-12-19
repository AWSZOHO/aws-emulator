// SPDX-License-Identifier: CC0-1.0

//! @op GetExperiment
//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `GetExperiment::new(engine)` and drives it through the centralized request walk:
//! deserialize → validate → `handle` → serialize. You write ONLY the `handle` body.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request. Reach the
//! store through [`crate::state::service_state`] and read it through the guard it hands
//! back.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `GetExperiment`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend/smithy-model/com-amazonaws-cloudwatchomni-cloudwatchomnifrontend.json")
//! ```
//!
//! Retrieves an experiment, including its target, its configuration and the counts of its
//! runs.
//!
//! ## Input
//!
//! * `experimentId` (ExperimentId, len 30..30, pattern ^exp-[0-9A-Z]{26}$) **required** —
//!   The ID of the experiment to retrieve.
//!
//! ## Output
//!
//! * `experiment` (ExperimentDetails) **required** — The experiment.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — The caller is not authorized to perform this
//!   action.
//! * `InternalServerException` (HTTP 500) — An unexpected error occurred while processing the
//!   request.
//! * `ResourceNotFoundException` (HTTP 404) — The specified resource does not exist.
//! * `ThrottlingException` (HTTP 429) — The request was throttled due to exceeding the
//!   allowed request rate.
//! * `ValidationException` (HTTP 400) — A parameter is specified incorrectly.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-cloudwatchomni-cloudwatchomnifrontend.json");

// The operation's MODELED errors.
#[smithy_macros::operation_error("com.amazonaws.cloudwatchomni#GetExperiment")]
#[derive(Debug)]
pub enum GetExperimentErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::get_experiment::GetExperimentError`).
pub type GetExperimentError = crate::scaffolded::Scaffolded<GetExperimentErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel.
impl From<GetExperimentErrorModeled> for GetExperimentError {
    fn from(modeled: GetExperimentErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `GetExperiment` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type.
pub struct GetExperiment<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> GetExperiment<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for GetExperiment<Eng>
{
    type Input = GetExperimentInput;
    type Output = GetExperimentOutput;
    type Error = GetExperimentError;

    const NAME: &'static str = "GetExperiment";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::GET_EXPERIMENT_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::GET_EXPERIMENT_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            GetExperimentError::from(GetExperimentErrorModeled::InternalServerException(
                InternalServerException {
                    message: "the CloudWatchOmni store is unavailable".to_string(),
                    error_code: None,
                },
            ))
        })?;

        let store = state.lock();

        // An experiment is addressed by the id the backend minted for it, so an id the store
        // holds nothing under names no experiment — the same miss every other experiment
        // operation reports for it.
        let Some(stored) = store.experiments.get(&input.experiment_id) else {
            drop(store);
            audit(ctx, &input.experiment_id, "refused_unknown_experiment");
            return Err(GetExperimentErrorModeled::ResourceNotFoundException(
                ResourceNotFoundException {
                    message: crate::state::experiment_not_found_message(&input.experiment_id),
                    resource_type: Some(crate::state::EXPERIMENT_RESOURCE_TYPE.to_string()),
                    resource_id: Some(input.experiment_id.clone()),
                    error_code: None,
                },
            )
            .into());
        };

        // Every member is read off the RECORD, so a create and the read that follows it
        // report one experiment.
        let output = GetExperimentOutput {
            experiment: crate::state::experiment_details(stored),
        };
        drop(store);

        audit(ctx, &input.experiment_id, "read");
        Ok(output)
    }
}

/// Record this read the way this service's other reads record one: which access key id the
/// request presented, what it asked for, and the outcome.
fn audit(ctx: &smithy_server_runtime::OperationContext<'_>, experiment_id: &str, outcome: &str) {
    ::tracing::info!(
        operation = "GetExperiment",
        access_key_id = %::emulator_server::extract_akid(&ctx.parts().headers),
        experiment_id = %experiment_id,
        outcome = %outcome,
        "cloudwatchomni read"
    );
}
