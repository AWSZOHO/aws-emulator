// SPDX-License-Identifier: CC0-1.0

//! The CloudFormation HOOKS a resource operation request of this API invokes.
//!
//! ## The rule this module carries
//!
//! A Hook is a record of the CloudFormation extension registry of the account and Region, not
//! of this service: "the Hook is invoked against a Cloud Control API operation" is a value of
//! its own `TargetOperations`, so WHICH Hooks a `CreateResource`, `UpdateResource` or
//! `DeleteResource` invokes, WHETHER each one admits the resource, and WHAT a refusal does are
//! all decided by the service that holds the registry. This module is the seam that asks it:
//! the invocation itself, the filters that select a Hook and the handler that produces its
//! verdict live THERE
//! ([`::service_com_amazonaws_cloudformation_cloudformation::state::provisioning::hooks`]), so
//! a Hook cannot judge a resource one way inside a stack and another way through this API.
//!
//! Every accepted request carries a Hooks operation of its own — "the unique token
//! representing the Hooks operation for the request" (`ProgressEvent$HooksRequestToken`) — and
//! the invocations that operation made are recorded against that token, which is what
//! `cloudformation:ListHookResults(TargetType=CLOUD_CONTROL, TargetId=<that token>)` reports.
//!
//! ## When it runs
//!
//! At `PRE_PROVISION`, before anything is asked of the service that owns the resource type: a
//! resource a `FAIL`-mode Hook refuses is never created anywhere, so the request is recorded
//! in its terminal `FAILED` status ([`crate::state::RequestRecord::vetoed`]) and nothing is
//! owed. A `WARN` Hook's refusal is reported by its invocation and changes nothing else.
//!
//! Called with NO store of this service locked — a Hook's handler is another service's whole
//! call — and skipped for a retry whose `ClientToken` replays a request this store already
//! served, whose Hooks operation has already run.

pub use ::service_com_amazonaws_cloudformation_cloudformation::state::provisioning::hooks::cloud_control::{
    CloudControlHooks, HookProgress,
};

use ::service_com_amazonaws_cloudformation_cloudformation::state::provisioning::hooks::cloud_control;

/// Run the Hooks operation of one resource operation request and answer what it amounts to.
///
/// `action` is this request's own resource action ([`crate::state::OPERATION_CREATE`] and its
/// siblings, which are the values a Hook's `Actions` filter selects on), `properties` the
/// resource model the Hook is asked about — the state a create or a patch asks for, and the
/// model IN FORCE for a delete, there being no desired state for one — and `previous` the model
/// that was in force before a request that changes a resource that already exists.
///
/// `None` when the registry's own store is not mounted beside this one: nothing was consulted,
/// so no Hooks operation is claimed for the request.
#[allow(clippy::too_many_arguments)]
pub async fn ran_before<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    type_name: &str,
    identifier: Option<&str>,
    action: &str,
    properties: ::serde_json::Value,
    previous: Option<::serde_json::Value>,
) -> Option<CloudControlHooks> {
    cloud_control::ran_before(
        engine,
        ctx,
        region,
        &cloud_control::CloudControlOperation {
            type_name,
            identifier,
            action,
            properties,
            previous_properties: previous,
        },
    )
    .await
}

/// The `HookProgressEvent` list `GetResourceRequestStatus` reports for a request: "a list of
/// Hook invocation information for the resource specified in the request since the same target
/// can invoke multiple Hooks".
///
/// `None` for a request whose Hooks operation invoked nothing, which is a request no Hook of
/// the account and Region targeted: there is no invocation to report, and an empty list would
/// claim one was reported empty.
pub fn progress_events(
    invocations: &[HookProgress],
) -> Option<Vec<crate::ops::types::HookProgressEvent>> {
    if invocations.is_empty() {
        return None;
    }
    Some(
        invocations
            .iter()
            .map(|invocation| crate::ops::types::HookProgressEvent {
                hook_type_name: Some(invocation.type_name.clone()),
                hook_type_version_id: Some(invocation.type_version_id.clone()),
                hook_type_arn: Some(invocation.type_arn.clone()),
                invocation_point: Some(invocation.invocation_point.clone()),
                hook_status: Some(invocation.status.clone()),
                // Reported at the resolution this API states an instant to, never at the host
                // clock's own ([`crate::state::reported_instant`]).
                hook_event_time: Some(crate::state::reported_instant(invocation.event_time)),
                hook_status_message: invocation.status_message.clone(),
                failure_mode: Some(invocation.failure_mode.clone()),
            })
            .collect(),
    )
}
