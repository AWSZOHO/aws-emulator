// SPDX-License-Identifier: CC0-1.0

//! The Hooks a CLOUD CONTROL API request invokes.
//!
//! ## The rule this module implements
//!
//! A Hook is a record of the ACCOUNT AND REGION, not of a stack: what decides WHICH surface it
//! runs on is its own `TargetOperations`, and `CLOUD_CONTROL` is the value that puts it on
//! Cloud Control API requests. So a `CreateResource`, `UpdateResource` or `DeleteResource` of a
//! resource type an activated Hook targets invokes that Hook before anything is provisioned,
//! exactly as a stack operation's resource action does ([`super::ran_before_create`]), and the
//! verdict decides what becomes of the request: a `FAIL`-mode Hook that refuses the resource
//! stops it, while a `WARN` one lets it go ahead with the refusal recorded.
//!
//! Every request carries a HOOKS OPERATION of its own — "the unique token representing the
//! Hooks operation for the request" (`ProgressEvent$HooksRequestToken`) — so the request's
//! answer carries that token, and the invocations it made are recorded under it: `TargetId` is
//! "the unique identifier of the Hook invocation target — the change set ARN for a change set,
//! the `HookRequestToken` for a Cloud Control API operation"
//! ([`crate::state::hook_results::StoredHookResult::target_id`]), under the `CLOUD_CONTROL`
//! target type. That is what lets a compliance workflow correlate
//! `cloudformation:ListHookResults(TargetType=CLOUD_CONTROL, TargetId=<that token>)` with the
//! Cloud Control request it was asked about.
//!
//! ## What is here, and what is not
//!
//! Here: the ONE entry point the Cloud Control API service calls ([`ran_before`]), which reads
//! the activated Hooks of the Region off this service's own store, invokes each one that
//! targets the request, records the invocation results and answers the token, the per-Hook
//! progress and the refusal.
//!
//! Not here: the Hook's own registry record, the handler that produces its verdict, and the
//! filters that decide whether it is invoked — all of which are the parent module's, so a Hook
//! cannot be invoked one way inside a stack and another way through Cloud Control API.
//!
//! ## Locking
//!
//! The store is locked to READ the activated Hooks and again to RECORD what they answered,
//! never across the invocation between the two: a Hook's handler is another service's whole
//! call. Call it with no store of the CALLING service locked either, for the same reason.

use ::serde_json::Value;
use ::std::collections::BTreeMap;
use ::std::time::SystemTime;

use super::{
    hook_refused_reason, invoke, ActivatedHook, HookTarget, MAX_STATUS_REASON_CHARS,
};
use crate::state::hook_results::{failure_mode, hook_status, invocation_point, target_type};
use crate::state::StoredResource;

/// What a Cloud Control API request asks the Hooks of the Region about: the ONE resource it
/// acts on.
#[derive(Debug, Clone)]
pub struct CloudControlOperation<'a> {
    /// The resource type the request names, which is what a Hook's `TargetNames` filter selects
    /// on.
    pub type_name: &'a str,
    /// The resource's primary identifier, where the request names or has resolved one; a create
    /// whose identifier the owning service has not assigned yet has none.
    pub identifier: Option<&'a str>,
    /// The action the request performs ([`crate::state::hook_results::target_action`]), which is
    /// what a Hook's `Actions` filter selects on.
    pub action: &'a str,
    /// The resource model the Hook is asked about: the state a create or a patch asks for, and
    /// the model IN FORCE for a delete — "the current model", which is what a delete hands the
    /// Hook, there being no desired state for one.
    pub properties: Value,
    /// The model that was in force BEFORE the request, for a request that changes a resource
    /// that already exists; `None` for a create, which has no previous state.
    pub previous_properties: Option<Value>,
}

/// What ONE Hook invocation of such a request reported, as the Cloud Control API
/// `HookProgressEvent` carries it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookProgress {
    /// `HookTypeName`: "the type name of the Hook being invoked".
    pub type_name: String,
    /// `HookTypeVersionId`: "the type version of the Hook being invoked".
    pub type_version_id: String,
    /// `HookTypeArn`: "the ARN of the Hook being invoked".
    pub type_arn: String,
    /// `InvocationPoint`: "states whether the Hook is invoked before or after resource
    /// provisioning".
    pub invocation_point: String,
    /// `HookStatus`: the status the invocation reached ([`hook_status`]).
    pub status: String,
    /// `HookStatusMessage`: "the message explaining the current Hook status" — what the
    /// handler reported, where it reported anything.
    pub status_message: Option<String>,
    /// `FailureMode`: "the failure mode of the invocation" ([`failure_mode`]).
    pub failure_mode: String,
    /// `HookEventTime`: "the time that the Hook invocation request initiated".
    pub event_time: SystemTime,
}

/// What the Hooks operation of one Cloud Control API request amounts to.
#[derive(Debug, Clone)]
pub struct CloudControlHooks {
    /// `ProgressEvent$HooksRequestToken`: "the unique token representing the Hooks operation
    /// for the request", which is also the `TargetId` the invocation results are recorded
    /// under.
    pub request_token: String,
    /// One entry per Hook that was invoked, in the order the Region's stacks activated them.
    pub invocations: Vec<HookProgress>,
    /// The reason the REQUEST failed, where a `FAIL`-mode Hook refused the resource; `None`
    /// when the request may go ahead.
    pub refused: Option<String>,
}

/// Run every Hook of `region` that targets this Cloud Control API request at `PRE_PROVISION`,
/// record what each one answered, and answer the request's Hooks operation.
///
/// Called BEFORE anything is asked of the service that owns the type, which is what
/// `PRE_PROVISION` means: a resource a Hook vetoes is never created anywhere.
///
/// A request no Hook of the Region targets still has a Hooks operation — the registry was
/// consulted for it — so the token is answered either way; what it resolves to in
/// `ListHookResults` is the invocations that were really made, which for such a request is
/// none.
///
/// `engine` is the shared engine this service's store lives in. An engine holding no store of
/// this service invokes nothing and reports nothing, rather than claiming a Hooks operation
/// that never looked at a registry.
pub async fn ran_before<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &CloudControlOperation<'_>,
) -> Option<CloudControlHooks> {
    let state = crate::state::service_state(engine)?;
    // Read under the lock and released before the first handler runs: the Hooks the request is
    // held to are the ones activated when it arrived.
    let activated: Vec<ActivatedHook> = state
        .lock()
        .activated_hooks(region)
        .into_iter()
        .filter(|hook| {
            hook.targets_cloud_control(
                operation.action,
                invocation_point::PRE_PROVISION,
                operation.type_name,
            )
        })
        .collect();

    let request_token = crate::state::new_identifier("hooks-request");
    let resource = targeted_resource(operation);
    let target = HookTarget::CloudControl {
        resource: &resource,
        properties: &operation.properties,
        previous_properties: operation.previous_properties.as_ref(),
    };

    let mut invocations: Vec<HookProgress> = Vec::new();
    let mut refused: Option<String> = None;
    let mut recorded: Vec<Recorded> = Vec::new();
    for hook in &activated {
        let invoked_at = SystemTime::now();
        let verdict = invoke(
            ctx,
            region,
            hook,
            // A Cloud Control API request is no stack operation: there is no stack to name, so
            // the invocation document reports none rather than inventing one.
            None,
            &target,
            operation.action,
            invocation_point::PRE_PROVISION,
        )
        .await;
        let status_message = verdict
            .reason
            .as_ref()
            .map(|reason| reason.chars().take(MAX_STATUS_REASON_CHARS).collect());
        invocations.push(HookProgress {
            type_name: hook.type_name.clone(),
            type_version_id: crate::state::registry::AWS_PUBLISHED_VERSION_ID.to_string(),
            type_arn: hook.type_arn.clone(),
            invocation_point: invocation_point::PRE_PROVISION.to_string(),
            status: verdict.status.to_string(),
            status_message: status_message.clone(),
            failure_mode: hook.failure_mode.clone(),
            event_time: invoked_at,
        });
        recorded.push(Recorded {
            invocation_id: crate::state::new_identifier("hook-invocation"),
            type_name: hook.type_name.clone(),
            type_arn: hook.type_arn.clone(),
            status: verdict.status.to_string(),
            status_reason: status_message,
            failure_mode: hook.failure_mode.clone(),
            target_type_name: operation.type_name.to_string(),
            action: operation.action.to_string(),
            invoked_at,
        });
        // "FAIL: this will fail the Hook invocation and the request associated with it. WARN:
        // this will fail the Hook invocation, but not the request associated with it"
        // (`HookProgressEvent$FailureMode`): the first `FAIL`-mode Hook that refused the
        // resource is what the request fails with, and the Hooks after it are still invoked —
        // each is a record of its own about this request.
        if verdict.status != hook_status::COMPLETE_SUCCEEDED && hook.failure_mode != failure_mode::WARN
        {
            refused = refused
                .or_else(|| Some(hook_refused_reason(&hook.type_name, verdict.reason.as_deref())));
        }
    }

    // Written under the lock, once every handler has answered: an invocation result belongs to
    // the account and Region and outlives the request that made it.
    if !recorded.is_empty() {
        let mut store = state.lock();
        for record in &recorded {
            let mut result = crate::state::hook_results::StoredHookResult::new(
                record.invocation_id.clone(),
                region,
                record.type_name.clone(),
                record.type_arn.clone(),
                crate::state::registry::AWS_PUBLISHED_VERSION_ID,
                // "CUSTOM: results from all other Hooks, including Amazon Web Services
                // published Hooks that you activate": a Hook this account activated is one of
                // those.
                crate::state::hook_results::hook_category::CUSTOM,
                record.status.clone(),
                target_type::CLOUD_CONTROL,
                request_token.clone(),
                record.invoked_at,
            );
            result.failure_mode = record.failure_mode.clone();
            result.hook_status_reason = record.status_reason.clone();
            // "The Amazon Resource Name (ARN) of the target stack or request token of the Cloud
            // Control API operation": this invocation targeted no stack, so what it reports is
            // the request token of the Hooks operation it belongs to.
            result.hook_execution_target = Some(request_token.clone());
            result.target = Some(crate::state::hook_results::StoredHookTarget {
                target_type: target_type::CLOUD_CONTROL.to_string(),
                target_type_name: record.target_type_name.clone(),
                target_id: request_token.clone(),
                action: record.action.clone(),
            });
            store.record_hook_result(result);
        }
    }

    Some(CloudControlHooks {
        request_token,
        invocations,
        refused,
    })
}

/// One invocation this request made, held until every handler has answered so the store is
/// locked once rather than across a handler's call.
struct Recorded {
    invocation_id: String,
    type_name: String,
    type_arn: String,
    status: String,
    status_reason: Option<String>,
    failure_mode: String,
    target_type_name: String,
    action: String,
    invoked_at: SystemTime,
}

/// The resource a Hook of such a request is handed, as the record every Hook target is framed
/// as.
///
/// A Cloud Control API request names no logical id — there is no template — so what identifies
/// the resource is its own primary identifier, which is what a request acting on a resource
/// that exists carries; a create whose identifier the owning service has not assigned yet names
/// the empty one, exactly as a stack's `PRE_PROVISION` event reports no physical resource.
fn targeted_resource(operation: &CloudControlOperation<'_>) -> StoredResource {
    let identifier = operation.identifier.unwrap_or_default().to_string();
    StoredResource {
        logical_id: identifier.clone(),
        resource_type: operation.type_name.to_string(),
        physical_resource_id: identifier,
        attributes: BTreeMap::new(),
        metadata: None,
        properties: operation.properties.clone(),
        // Nothing has been created: this record exists to carry the target of an invocation
        // made before anything is provisioned.
        materialised: false,
        deletion_policy: None,
        update_replace_policy: None,
    }
}
