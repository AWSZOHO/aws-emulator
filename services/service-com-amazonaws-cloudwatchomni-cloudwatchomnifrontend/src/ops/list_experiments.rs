// SPDX-License-Identifier: CC0-1.0

//! @op ListExperiments
//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `ListExperiments::new(engine)` and drives it through the centralized request walk:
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
//! # Modeled contract for `ListExperiments`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend/smithy-model/com-amazonaws-cloudwatchomni-cloudwatchomnifrontend.json")
//! ```
//!
//! Lists the experiments of the account, newest first. Call GetExperiment for the full
//! experiment.
//!
//! ## Input
//!
//! * `maxResults` (Integer, range 1..100, default 50) — The maximum number of experiments to
//!   return in one page.
//! * `nextToken` (NextToken, len 1..2048) — A token to retrieve the next page of results.
//! * `experimentType` (ExperimentType, one of: DATASET) — Filter by experiment type.
//! * `targetServiceName` (String, len 1..256) — Filter by target service name.
//! * `createdAfter` (Timestamp) — Returns only experiments created after this time.
//! * `createdBefore` (Timestamp) — Returns only experiments created before this time.
//!
//! ## Output
//!
//! * `items` (ExperimentSummaryList, max 100) **required** — The list of experiment summaries
//!   on this page, newest first.
//! * `nextToken` (NextToken, len 1..2048) — A token to retrieve the next page of results, or
//!   null if there are no more results.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — The caller is not authorized to perform this
//!   action.
//! * `InternalServerException` (HTTP 500) — An unexpected error occurred while processing the
//!   request.
//! * `ThrottlingException` (HTTP 429) — The request was throttled due to exceeding the
//!   allowed request rate.
//! * `ValidationException` (HTTP 400) — A parameter is specified incorrectly.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-cloudwatchomni-cloudwatchomnifrontend.json");

// The operation's MODELED errors.
#[smithy_macros::operation_error("com.amazonaws.cloudwatchomni#ListExperiments")]
#[derive(Debug)]
pub enum ListExperimentsErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalServerException(InternalServerException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::list_experiments::ListExperimentsError`).
pub type ListExperimentsError = crate::scaffolded::Scaffolded<ListExperimentsErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel.
impl From<ListExperimentsErrorModeled> for ListExperimentsError {
    fn from(modeled: ListExperimentsErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `ListExperiments` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type.
pub struct ListExperiments<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ListExperiments<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ListExperiments<Eng>
{
    type Input = ListExperimentsInput;
    type Output = ListExperimentsOutput;
    type Error = ListExperimentsError;

    const NAME: &'static str = "ListExperiments";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::LIST_EXPERIMENTS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::LIST_EXPERIMENTS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let _ = ctx;
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            ListExperimentsError::from(ListExperimentsErrorModeled::InternalServerException(
                InternalServerException {
                    message: "the CloudWatchOmni store is unavailable".to_string(),
                    error_code: None,
                },
            ))
        })?;

        // A token this service did not mint for an experiment listing cannot name a resume
        // point, so it is a bad request rather than an empty page — as in every other paged
        // read of this service.
        let already_reported = match input.next_token.as_deref() {
            None => 0_usize,
            Some(token) => crate::state::decode_experiment_page_token(token)
                .and_then(|returned| usize::try_from(returned).ok())
                .ok_or_else(|| {
                    ListExperimentsError::from(ListExperimentsErrorModeled::ValidationException(
                        ValidationException {
                            message: crate::state::INVALID_NEXT_TOKEN_MESSAGE.to_string(),
                            error_code: None,
                        },
                    ))
                })?,
        };

        // "The maximum number of experiments to return in one page, from 1 to 100. Defaults
        // to 50" — the `@range` is already enforced at the boundary, and a request that
        // carries no page size takes the default the member declares.
        let page_size = usize::try_from(input.max_results)
            .ok()
            .filter(|size| *size > 0)
            .unwrap_or_else(|| {
                usize::try_from(crate::state::DEFAULT_EXPERIMENT_PAGE_SIZE).unwrap_or(1)
            });

        let store = state.lock();
        let matched = store.experiments_newest_first(
            input.experiment_type.as_deref(),
            input.target_service_name.as_deref(),
            input.created_after,
            input.created_before,
        );
        // The page resumes where the last one stopped: the cursor counts the matches already
        // reported, so a page past the end of the sequence is an empty page rather than a
        // failure.
        let remaining = matched.get(already_reported..).unwrap_or(&[]);
        let page_len = page_size.min(remaining.len());
        let items: Vec<ExperimentSummary> = remaining[..page_len]
            .iter()
            .map(|stored| experiment_summary(stored))
            .collect();
        // A token only when experiments remain beyond this page.
        let next_token = (remaining.len() > page_len).then(|| {
            crate::state::encode_experiment_page_token(
                u64::try_from(already_reported + page_len).unwrap_or(u64::MAX),
            )
        });

        Ok(ListExperimentsOutput { items, next_token })
    }
}

/// The persisted experiment as this operation reports it.
///
/// `ExperimentSummary`'s doc is "Summary of an experiment, as returned by ListExperiments.
/// Call GetExperiment for the full experiment", and the members it declares are the ones
/// `ExperimentDetails` declares without `description` and `updatedAt` — so the projection is
/// read off the RECORD, exactly as the full read is, and a listing never reports a value
/// `GetExperiment` does not.
fn experiment_summary(stored: &crate::state::StoredExperiment) -> ExperimentSummary {
    let details = crate::state::experiment_details(stored);
    ExperimentSummary {
        experiment_id: details.experiment_id,
        experiment_arn: details.experiment_arn,
        name: details.name,
        target: details.target,
        experiment_type: details.experiment_type,
        experiment_config: details.experiment_config,
        run_count: details.run_count,
        target_run_count: details.target_run_count,
        latest_run: details.latest_run,
        baseline_run_id: details.baseline_run_id,
        created_at: details.created_at,
    }
}
