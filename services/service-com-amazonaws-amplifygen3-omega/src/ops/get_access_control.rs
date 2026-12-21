// SPDX-License-Identifier: CC0-1.0

//! @op GetAccessControl
//!
//! IMPLEMENTED: reports the access control configuration of one environment of one stored
//! app, and says so when the environment has none.
//!
//! Hand-authored: the scaffold op-stub generator declined this operation
//! (`src/ops/SKIPPED_STUBS.md`) because the `AccessControlRule` it reports has a member
//! targeting the Smithy prelude shape `smithy.api#Unit`, which the model snapshot does not
//! define. This file is patterned on the rendered siblings in this directory and is the
//! ONLY file to touch for this operation; the shapes it exchanges live in
//! `src/ops/types/access_control_shapes.rs` and `src/ops/types/get_access_control_types.rs`.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request. Reach the
//! store through [`crate::state::service_state`]. `ctx`
//! ([`smithy_server_runtime::OperationContext`]) carries request metadata only.
//!
//! ---
//!
//! # Modeled contract for `GetAccessControl`
//!
//! From this service's Smithy model. For the FULL text of any one item:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-amplifygen3-omega/smithy-model/com-amazonaws-amplifygen3-omega.json")
//! ```
//!
//! Retrieves the access control configuration for an environment of a Gen 3 app.
//!
//! **Route:** `GET /apps/{AppName}/environments/{EnvironmentName}/access-control` -> 200,
//! `@readonly`
//!
//! ## Input
//!
//! * `AppName` (AppName, len 1..40, @httpLabel) **required** — The name of the app.
//! * `EnvironmentName` (EnvironmentName, len 1..40, @httpLabel) **required** — The name of
//!   the environment.
//!
//! ## Output
//!
//! * `AppName` (AppName, len 1..40) **required** — The name of the app.
//! * `EnvironmentName` (EnvironmentName, len 1..40) **required** — The name of the
//!   environment.
//! * `ProviderType` (ProviderType, one of: OIDC | IAM_IDENTITY_CENTER) — The type of
//!   identity provider.
//! * `Scope` (AccessControlScope, one of: ALL_DEPLOYMENTS | NON_ACTIVE_DEPLOYMENTS) — The
//!   scope that the access control configuration applies to.
//! * `Rule` (AccessControlRule) — The rule that determines which users are granted access.
//! * `Status` (AccessControlStatus) **required** — The status of the access control
//!   configuration.
//! * `StatusReason` (String) — The reason for the status.
//! * `EnabledAt` (Timestamp) — The time at which access control was enabled for the
//!   environment.
//! * `UpdatedAt` (Timestamp) — The time at which the access control configuration was last
//!   updated. The value is in ISO-8601 format.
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

// The shapes of this operation the scaffold declines to render, declared from a model in
// this crate's own source; `crate::service` is where that module is declared, because the
// `@generated` `types/mod.rs` cannot keep a `mod` line.
#[allow(unused_imports)]
use crate::service::types_local::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative `smithy!`
// macro, which this line is what emits into the module.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-amplifygen3-omega.json");

/// The operation's MODELED errors.
#[smithy_macros::operation_error("com.amazonaws.amplifygen3#GetAccessControl")]
#[derive(Debug)]
pub enum GetAccessControlErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it.
pub type GetAccessControlError = crate::scaffolded::Scaffolded<GetAccessControlErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel.
impl From<GetAccessControlErrorModeled> for GetAccessControlError {
    fn from(modeled: GetAccessControlErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `GetAccessControl` operation.
pub struct GetAccessControl<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> GetAccessControl<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for GetAccessControl<Eng>
{
    type Input = GetAccessControlInput;
    type Output = GetAccessControlOutput;
    type Error = GetAccessControlError;

    const NAME: &'static str = "GetAccessControl";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        crate::service::types_local::GET_ACCESS_CONTROL_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        crate::service::types_local::GET_ACCESS_CONTROL_OUTPUT_SCHEMA;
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

        // A READ: it reports the configuration as it stands and writes nothing. The status
        // it reports is the transition the CLOCK owes (`crate::state::access_control`), so
        // two reads at one instant agree and nothing is moved by having been read.
        let now = crate::state::now();
        let store = state.lock();
        let Some(app) = store.app(&input.app_name) else {
            return Err(not_found(crate::state::app_not_found_message(
                &input.app_name,
            )));
        };
        let Some(environment) = app.environment(&input.environment_name) else {
            return Err(not_found(crate::state::environment_not_found_message(
                &input.app_name,
                &input.environment_name,
            )));
        };

        // `Status` is `@required`, so there is nothing to report for an environment that
        // has no configuration: a read of one says access control is not enabled on it.
        let in_force = environment
            .access_control
            .as_ref()
            .filter(|control| control.in_force(now));
        let Some(control) = in_force else {
            return Err(not_found(crate::state::access_control_not_enabled_message(
                &input.app_name,
                &input.environment_name,
            )));
        };

        Ok(GetAccessControlOutput {
            app_name: environment.app_name.clone(),
            environment_name: environment.environment_name.clone(),
            // "The type of identity provider" — the app's, which is where an admitted user
            // signs in; absent for an app that has none configured.
            provider_type: crate::state::reported_provider_type(app.identity_provider.as_ref()),
            scope: control.scope.clone(),
            rule: control.rule.clone(),
            status: control.reported_status(now),
            // "The reason for the status", which a configuration that is applying or in
            // force has none of: it is what a failed one carries.
            status_reason: None,
            enabled_at: Some(crate::state::wire_timestamp(control.enabled_at)),
            updated_at: Some(crate::state::wire_timestamp(control.updated_at)),
        })
    }
}

/// The 404 for an app, an environment of that app, or an access control configuration of
/// that environment this service holds none of.
fn not_found(message: String) -> GetAccessControlError {
    GetAccessControlErrorModeled::ResourceNotFoundException(ResourceNotFoundException { message })
        .into()
}

/// The 500 for a service mounted on an engine that holds no state for it.
fn internal_failure() -> GetAccessControlError {
    GetAccessControlErrorModeled::InternalServerException(InternalServerException {
        message: crate::state::state_unavailable_message(),
        retry_after_seconds: None,
    })
    .into()
}
