// SPDX-License-Identifier: CC0-1.0

//! @op UpdateAccessControl
//!
//! IMPLEMENTED: changes the access control configuration of one environment of one stored
//! app, and says so when the environment has none to change.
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
//! # Modeled contract for `UpdateAccessControl`
//!
//! From this service's Smithy model. For the FULL text of any one item:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-amplifygen3-omega/smithy-model/com-amazonaws-amplifygen3-omega.json")
//! ```
//!
//! Updates the access control configuration for an environment of a Gen 3 app.
//!
//! **Route:** `PATCH /apps/{AppName}/environments/{EnvironmentName}/access-control` -> 200,
//! `@idempotent`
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
#[smithy_macros::operation_error("com.amazonaws.amplifygen3#UpdateAccessControl")]
#[derive(Debug)]
pub enum UpdateAccessControlErrorModeled {
    AccessDeniedException(AccessDeniedException),
    ConflictException(ConflictException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it.
pub type UpdateAccessControlError = crate::scaffolded::Scaffolded<UpdateAccessControlErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel.
impl From<UpdateAccessControlErrorModeled> for UpdateAccessControlError {
    fn from(modeled: UpdateAccessControlErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `UpdateAccessControl` operation.
pub struct UpdateAccessControl<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> UpdateAccessControl<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for UpdateAccessControl<Eng>
{
    type Input = UpdateAccessControlInput;
    type Output = UpdateAccessControlOutput;
    type Error = UpdateAccessControlError;

    const NAME: &'static str = "UpdateAccessControl";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        crate::service::types_local::UPDATE_ACCESS_CONTROL_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        crate::service::types_local::UPDATE_ACCESS_CONTROL_OUTPUT_SCHEMA;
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

        // This call changes a configuration that is in place; it does not put one there.
        // An environment that has none is one there is nothing to update on, and is
        // refused with the same sentence every read of such an environment answers.
        let held = environment
            .access_control
            .as_mut()
            .filter(|control| control.in_force(now));
        let Some(control) = held else {
            return Err(not_found(crate::state::access_control_not_enabled_message(
                &input.app_name,
                &input.environment_name,
            )));
        };

        // A `ClientToken` makes a REPEAT of one request the same request: "a unique,
        // case-sensitive identifier that you provide to ensure the idempotency of the
        // request". A retry carrying the token the stored configuration was last written
        // under is that write arriving twice, so the configuration is left exactly as it
        // is — the instant it was written and the instant it settles included — and the
        // status it already carries is reported again.
        if replays(control.client_token.as_deref(), input.client_token.as_deref()) {
            return Ok(reported(control.reported_status(now)));
        }

        control.update(input.scope, input.rule, input.client_token, now);
        let status = control.reported_status(now);
        environment.updated_at = now;

        Ok(reported(status))
    }
}

/// Whether a request carrying `submitted` is a RETRY of the write that last stored a
/// configuration under `stored`: both name a token, and it is the same one.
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
fn reported(status: String) -> UpdateAccessControlOutput {
    UpdateAccessControlOutput {
        status,
        status_reason: None,
    }
}

/// The 404 for an app, an environment of that app, or an access control configuration of
/// that environment this service holds none of.
fn not_found(message: String) -> UpdateAccessControlError {
    UpdateAccessControlErrorModeled::ResourceNotFoundException(ResourceNotFoundException {
        message,
    })
    .into()
}

/// The 500 for a service mounted on an engine that holds no state for it.
fn internal_failure() -> UpdateAccessControlError {
    UpdateAccessControlErrorModeled::InternalServerException(InternalServerException {
        message: crate::state::state_unavailable_message(),
        retry_after_seconds: None,
    })
    .into()
}
