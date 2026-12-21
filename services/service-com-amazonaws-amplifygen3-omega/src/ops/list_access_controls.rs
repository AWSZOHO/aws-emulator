// SPDX-License-Identifier: CC0-1.0

//! @op ListAccessControls
//!
//! IMPLEMENTED: reports the access control configurations of one stored app, one per
//! environment that has one, in the order environments are addressed by name.
//!
//! Hand-authored: the scaffold op-stub generator declined this operation
//! (`src/ops/SKIPPED_STUBS.md`) because the `AccessControlRule` each summary reports has a
//! member targeting the Smithy prelude shape `smithy.api#Unit`, which the model snapshot
//! does not define. This file is patterned on the rendered siblings in this directory and is
//! the ONLY file to touch for this operation.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request. Reach the
//! store through [`crate::state::service_state`]. `ctx`
//! ([`smithy_server_runtime::OperationContext`]) carries request metadata only.
//!
//! ---
//!
//! # Modeled contract for `ListAccessControls`
//!
//! From this service's Smithy model. For the FULL text of any one item:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-amplifygen3-omega/smithy-model/com-amazonaws-amplifygen3-omega.json")
//! ```
//!
//! Returns a list of the access control configurations for a Gen 3 app.
//!
//! **Route:** `GET /apps/{AppName}/access-controls` -> 200, `@readonly`,
//! `@paginated(inputToken=NextToken, outputToken=NextToken, items=AccessControls,
//! pageSize=MaxResults)`
//!
//! ## Input
//!
//! * `AppName` (AppName, len 1..40, @httpLabel) **required** — The name of the app.
//! * `MaxResults` (MaxResults, range 1..50, @httpQuery(maxResults)) — The maximum number of
//!   results to return.
//! * `NextToken` (NextToken, len 1..2000, @httpQuery(nextToken)) — The pagination token
//!   returned in a previous response.
//!
//! ## Output
//!
//! * `AccessControls` (AccessControlSummaryList) **required** — The access control
//!   configurations.
//! * `NextToken` (NextToken, len 1..2000) — The pagination token returned in a previous
//!   response, used to retrieve the next page of results.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — You do not have sufficient permissions to perform
//!   this action.
//! * `InternalServerException` (HTTP 500) — An internal error occurred. Retry the request.
//! * `ResourceNotFoundException` (HTTP 404) — The requested resource was not found.
//! * `ThrottlingException` (HTTP 429) — The request was denied because the request rate
//!   exceeds the allowed limit.
//! * `ValidationException` (HTTP 400) — The request contains invalid parameters or is
//!   otherwise malformed.

#[allow(unused_imports)]
use super::types::*;

// The shapes of this operation the scaffold declines to render; see
// `crate::service::types_local` for why they are declared there.
#[allow(unused_imports)]
use crate::service::types_local::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative `smithy!`
// macro, which this line is what emits into the module.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-amplifygen3-omega.json");

/// The operation's MODELED errors.
#[smithy_macros::operation_error("com.amazonaws.amplifygen3#ListAccessControls")]
#[derive(Debug)]
pub enum ListAccessControlsErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it.
pub type ListAccessControlsError = crate::scaffolded::Scaffolded<ListAccessControlsErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel.
impl From<ListAccessControlsErrorModeled> for ListAccessControlsError {
    fn from(modeled: ListAccessControlsErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `ListAccessControls` operation.
pub struct ListAccessControls<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ListAccessControls<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ListAccessControls<Eng>
{
    type Input = ListAccessControlsInput;
    type Output = ListAccessControlsOutput;
    type Error = ListAccessControlsError;

    const NAME: &'static str = "ListAccessControls";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        crate::service::types_local::LIST_ACCESS_CONTROLS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        crate::service::types_local::LIST_ACCESS_CONTROLS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let _ = ctx;
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(internal_failure());
        };

        // A READ: it reports the app's access control configurations as they stand and
        // writes nothing.
        let now = crate::state::now();
        let store = state.lock();
        let Some(app) = store.app(&input.app_name) else {
            return Err(not_found(crate::state::app_not_found_message(
                &input.app_name,
            )));
        };

        // "The type of identity provider" is the APP's — the provider an admitted user
        // signs in at — so every summary of this app reports the same one.
        let provider_type = crate::state::reported_provider_type(app.identity_provider.as_ref());

        // The sequence carries the app, so a token one app's listing issued names no
        // position in another app's listing; a token this listing did not issue is refused
        // rather than silently restarting the walk from the first environment.
        let sequence = crate::state::access_controls_sequence(&input.app_name);
        let key = store.page_token_key();
        let resume_after = match input.next_token.as_deref() {
            None => None,
            Some(token) => Some(
                crate::state::decode_next_token(&key, &sequence, token).ok_or_else(|| {
                    invalid(crate::state::invalid_next_token_message(Self::NAME))
                })?,
            ),
        };

        // `environments` is ordered by the name each environment is addressed by, so
        // resuming is taking the names strictly after the one the token carries. Only an
        // environment whose configuration is in force is reported: one access control was
        // never enabled on, and one whose disable has settled, have none — which is what
        // makes an app with none answer the EMPTY list the `@required` member still carries.
        let page_size = crate::state::page_size(input.max_results);
        let walked = match resume_after.as_deref() {
            None => app.environments.range::<str, _>(..),
            Some(cursor) => app.environments.range::<str, _>((
                ::std::ops::Bound::Excluded(cursor),
                ::std::ops::Bound::Unbounded,
            )),
        };
        let mut remaining = walked.filter_map(|(_, environment)| {
            let control = environment
                .access_control
                .as_ref()
                .filter(|control| control.in_force(now))?;
            Some(summarise(environment, control, now, &provider_type))
        });

        let mut access_controls: Vec<AccessControlSummary> = Vec::new();
        for summary in remaining.by_ref().take(page_size) {
            access_controls.push(summary);
        }
        // A `NextToken` only when a configuration is left past this page; the last page
        // carries none.
        let next_token = remaining.next().and_then(|_| {
            access_controls.last().map(|last| {
                crate::state::encode_next_token(&key, &sequence, &last.environment_name)
            })
        });

        Ok(ListAccessControlsOutput {
            access_controls,
            next_token,
        })
    }
}

/// A stored configuration as the listing's summary view reports it.
///
/// The summary carries neither the app's name nor `StatusReason` and `UpdatedAt`, which
/// only the full read models (`smithy_query shape=AccessControlSummary`); every member it
/// does carry is the one the full read reports, because both project the same record.
fn summarise(
    environment: &crate::state::Environment,
    control: &crate::state::AccessControl,
    now: ::std::time::SystemTime,
    provider_type: &Option<String>,
) -> AccessControlSummary {
    AccessControlSummary {
        environment_name: environment.environment_name.clone(),
        provider_type: provider_type.clone(),
        scope: control.scope.clone(),
        rule: control.rule.clone(),
        status: control.reported_status(now),
        enabled_at: Some(crate::state::wire_timestamp(control.enabled_at)),
    }
}

/// The 404 for an app name this service holds no app under.
fn not_found(message: String) -> ListAccessControlsError {
    ListAccessControlsErrorModeled::ResourceNotFoundException(ResourceNotFoundException { message })
        .into()
}

/// A 400 `ValidationException` carrying `message`.
fn invalid(message: String) -> ListAccessControlsError {
    ListAccessControlsErrorModeled::ValidationException(ValidationException { message }).into()
}

/// The 500 for a service mounted on an engine that holds no state for it.
fn internal_failure() -> ListAccessControlsError {
    ListAccessControlsErrorModeled::InternalServerException(InternalServerException {
        message: crate::state::state_unavailable_message(),
        retry_after_seconds: None,
    })
    .into()
}
