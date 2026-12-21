// SPDX-License-Identifier: CC0-1.0

//! @op EnableAccessControl
//!
//! IMPLEMENTED: puts an access control configuration in place on one environment of one
//! stored app, which is what the reads of that environment then report.
//!
//! Hand-authored: the scaffold op-stub generator declined this operation
//! (`src/ops/SKIPPED_STUBS.md`) because the `AccessControlRule` it takes has a member
//! targeting the Smithy prelude shape `smithy.api#Unit`, which the model snapshot does not
//! define. This file is patterned on the rendered siblings in this directory and is the ONLY
//! file to touch for this operation.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request. Reach the
//! store through [`crate::state::service_state`]. `ctx`
//! ([`smithy_server_runtime::OperationContext`]) carries request metadata only.
//!
//! ---
//!
//! # Modeled contract for `EnableAccessControl`
//!
//! From this service's Smithy model. For the FULL text of any one item:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-amplifygen3-omega/smithy-model/com-amazonaws-amplifygen3-omega.json")
//! ```
//!
//! Enables access control for an environment of a Gen 3 app so that only authorized users
//! can access it.
//!
//! **Route:** `POST /apps/{AppName}/environments/{EnvironmentName}/access-control` -> 200
//!
//! ## Input
//!
//! * `AppName` (AppName, len 1..40, @httpLabel) **required** — The name of the app.
//! * `EnvironmentName` (EnvironmentName, len 1..40, @httpLabel) **required** — The name of
//!   the environment.
//! * `Scope` (AccessControlScope, one of: ALL_DEPLOYMENTS | NON_ACTIVE_DEPLOYMENTS) — The
//!   scope that the access control configuration applies to.
//! * `Rule` (AccessControlRule) — The rule that determines which users are granted access.
//! * `ClientToken` (ClientToken, len 1..64) — A unique, case-sensitive identifier that you
//!   provide to ensure the idempotency of the request.
//!
//! ## Output
//!
//! * `Status` (AccessControlStatus) **required** — The status of the access control
//!   configuration.
//! * `StatusReason` (String) — The reason for the status.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — You do not have sufficient permissions to perform
//!   this action.
//! * `ConflictException` (HTTP 409) — The request conflicts with the current state of the
//!   resource.
//! * `InternalServerException` (HTTP 500) — An internal error occurred. Retry the request.
//! * `ResourceNotFoundException` (HTTP 404) — The requested resource was not found.
//! * `ServiceQuotaExceededException` (HTTP 402) — The request would exceed a service quota.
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
#[smithy_macros::operation_error("com.amazonaws.amplifygen3#EnableAccessControl")]
#[derive(Debug)]
pub enum EnableAccessControlErrorModeled {
    AccessDeniedException(AccessDeniedException),
    ConflictException(ConflictException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ServiceQuotaExceededException(ServiceQuotaExceededException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it.
pub type EnableAccessControlError = crate::scaffolded::Scaffolded<EnableAccessControlErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel.
impl From<EnableAccessControlErrorModeled> for EnableAccessControlError {
    fn from(modeled: EnableAccessControlErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `EnableAccessControl` operation.
pub struct EnableAccessControl<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> EnableAccessControl<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for EnableAccessControl<Eng>
{
    type Input = EnableAccessControlInput;
    type Output = EnableAccessControlOutput;
    type Error = EnableAccessControlError;

    const NAME: &'static str = "EnableAccessControl";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        crate::service::types_local::ENABLE_ACCESS_CONTROL_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        crate::service::types_local::ENABLE_ACCESS_CONTROL_OUTPUT_SCHEMA;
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

        let now = crate::state::now();
        let mut store = state.lock();
        let Some(app) = store.app_mut(&input.app_name) else {
            return Err(not_found(crate::state::app_not_found_message(
                &input.app_name,
            )));
        };
        let Some(environment) = app.environments.get_mut(&input.environment_name) else {
            return Err(not_found(crate::state::environment_not_found_message(
                &input.app_name,
                &input.environment_name,
            )));
        };

        // An environment that already has a configuration is one this call cannot put a
        // configuration in place on: enabling is what CREATES it, and changing it is
        // `UpdateAccessControl`. A retry carrying the `ClientToken` the stored
        // configuration was written under is that one request arriving twice, so it leaves
        // the configuration exactly as it is and reports the status it already carries.
        if let Some(held) = environment
            .access_control
            .as_ref()
            .filter(|control| control.in_force(now))
        {
            if replays(held.client_token.as_deref(), input.client_token.as_deref()) {
                return Ok(reported(held.reported_status(now)));
            }
            return Err(conflict(
                crate::state::access_control_already_enabled_message(
                    &input.app_name,
                    &input.environment_name,
                ),
            ));
        }

        let stored =
            crate::state::AccessControl::enabled(input.scope, input.rule, input.client_token, now);
        let status = stored.reported_status(now);
        environment.access_control = Some(stored);
        environment.updated_at = now;

        Ok(reported(status))
    }
}

/// Whether a request carrying `submitted` is a RETRY of the write that stored a
/// configuration under `stored`: both name a token, and it is the same one.
///
/// A request carrying no token names no earlier request to be a retry of, and a stored
/// configuration written without one was not written under any token a retry could repeat.
fn replays(stored: Option<&str>, submitted: Option<&str>) -> bool {
    match (stored, submitted) {
        (Some(stored), Some(submitted)) => stored == submitted,
        _ => false,
    }
}

/// The response for a configuration reporting `status`.
///
/// `StatusReason` is "the reason for the status", which a configuration that is applying or
/// in force has none of: it is what a failed one carries.
fn reported(status: String) -> EnableAccessControlOutput {
    EnableAccessControlOutput {
        status,
        status_reason: None,
    }
}

/// The 404 for an app, or an environment of that app, this service holds none of.
fn not_found(message: String) -> EnableAccessControlError {
    EnableAccessControlErrorModeled::ResourceNotFoundException(ResourceNotFoundException {
        message,
    })
    .into()
}

/// The 409 for an environment whose current state this call conflicts with.
fn conflict(message: String) -> EnableAccessControlError {
    EnableAccessControlErrorModeled::ConflictException(ConflictException { message }).into()
}

/// The 500 for a service mounted on an engine that holds no state for it.
fn internal_failure() -> EnableAccessControlError {
    EnableAccessControlErrorModeled::InternalServerException(InternalServerException {
        message: crate::state::state_unavailable_message(),
        retry_after_seconds: None,
    })
    .into()
}
